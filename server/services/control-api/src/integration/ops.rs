use axum::http::{Method, StatusCode};
use serde_json::json;
use server_common::gpu_lock;
use server_common::subjects;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, ResponseTemplate};

use super::harness::Harness;

fn frame(stream: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![stream, 0, 0, 0];
    out.extend_from_slice(&u32::try_from(payload.len()).expect("small").to_be_bytes());
    out.extend_from_slice(payload);
    out
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_status_report_aggregates_every_source() {
    let harness = Harness::start().await;
    sqlx::query("INSERT INTO heartbeat (service, at) VALUES ('collector', now()), ('bot', now() - interval '100 seconds'), ('agent', now() - interval '10 minutes')")
        .execute(harness.pool())
        .await
        .expect("heartbeats");
    sqlx::query("INSERT INTO failed_jobs (stream, subject, error, attempts) VALUES ('MSG', 'msg.x', 'boom', 5)")
        .execute(harness.pool())
        .await
        .expect("a failed job");
    let guard = gpu_lock::try_acquire(&harness.state.bus, "transcriber")
        .await
        .expect("the GPU lock");
    let (status, report) = harness.get("/v1/status").await;
    assert_eq!(status, StatusCode::OK);
    let state_of = |name: &str| {
        report["services"]
            .as_array()
            .expect("services")
            .iter()
            .find(|service| service["service"] == name)
            .map(|service| service["state"].as_str().expect("a state").to_string())
    };
    assert_eq!(state_of("collector").as_deref(), Some("up"));
    assert_eq!(state_of("bot").as_deref(), Some("late"));
    assert_eq!(state_of("agent").as_deref(), Some("down"));
    assert_eq!(state_of("vision").as_deref(), Some("unknown"));
    assert_eq!(report["gpu"]["holder"], "transcriber");
    assert_eq!(report["gpu"]["night_window"], "01:00-07:00");
    assert_eq!(report["failed_jobs_24h"], 1);
    assert!(report["collector"].is_null());
    assert!(report["last_wake"].is_null());
    if cfg!(unix) {
        assert!(
            report["disk"]["total_bytes"]
                .as_u64()
                .is_some_and(|bytes| bytes > 0)
        );
    } else {
        assert!(
            report["disk"].is_null(),
            "no disk call off Unix: {}",
            report["disk"]
        );
    }
    guard.release().await;
    let (_, after) = harness.get("/v1/status").await;
    assert!(after["gpu"]["holder"].is_null());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_status_report_includes_consumers_that_exist() {
    let harness = Harness::start().await;
    let stream = harness
        .state
        .bus
        .jetstream()
        .get_stream("LINK")
        .await
        .expect("a stream");
    stream
        .create_consumer(async_nats::jetstream::consumer::pull::Config {
            durable_name: Some("linker".into()),
            ..Default::default()
        })
        .await
        .expect("a consumer");
    harness
        .state
        .bus
        .emit(
            subjects::LINK_FOUND,
            subjects::LINK_FOUND,
            json!({ "url": "https://example.org" }),
        )
        .await
        .expect("a message");
    let (_, report) = harness.get("/v1/status").await;
    let queue = report["queues"]
        .as_array()
        .expect("queues")
        .iter()
        .find(|queue| queue["consumer"] == "linker")
        .expect("the linker queue");
    assert_eq!(queue["stream"], "LINK");
    assert_eq!(queue["pending"], 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn jobs_are_listed_and_a_manual_run_publishes_its_event() {
    let harness = Harness::start().await;
    let (_, jobs) = harness.get("/v1/jobs").await;
    assert_eq!(jobs.as_array().expect("an array").len(), harness.jobs());
    assert_eq!(
        harness.post("/v1/jobs/nope/run", None).await.0,
        StatusCode::NOT_FOUND
    );
    let (status, body) = harness.post("/v1/jobs/reconcile/run", None).await;
    assert_eq!(
        (status, body["detail"].as_str()),
        (StatusCode::OK, Some("started"))
    );
    super::harness::eventually(|| async {
        harness.last_event("JOBS", subjects::JOB_RECONCILE).await
    })
    .await;
    let event = harness
        .last_event("JOBS", subjects::JOB_RECONCILE)
        .await
        .expect("an event");
    assert_eq!(event["payload"]["requested_by"], "tg:1");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_reindex_names_its_chat_and_start() {
    let harness = Harness::start().await;
    assert_eq!(
        harness
            .post("/v1/reindex", Some(json!({ "from": "yesterday-ish" })))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        harness
            .post("/v1/reindex", Some(json!({ "chat": "@nobody" })))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let (status, _) = harness
        .post("/v1/reindex", Some(json!({ "from": "2026-12-01" })))
        .await;
    assert_eq!(status, StatusCode::OK);
    let event = harness
        .last_event("JOBS", subjects::JOB_REINDEX)
        .await
        .expect("an event");
    assert!(
        event["payload"]["from"]
            .as_str()
            .expect("a time")
            .starts_with("2026-12-01T03:00:00"),
        "midnight in Montevideo"
    );
    assert!(event["payload"]["chat_id"].is_null());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_media_overview_counts_by_status_and_lists_recent_errors() {
    let harness = Harness::start().await;
    sqlx::query("INSERT INTO message_media (chat_id, msg_id, date, type, status, error) VALUES (1, 1, now(), 'voice', 'pending', NULL), (1, 2, now(), 'voice', 'failed', 'decoder'), (1, 3, now(), 'photo', 'done', NULL), (1, 4, now(), 'voice', 'deferred', NULL), (1, 5, now(), 'voice', 'deferred', 'part_offline')")
        .execute(harness.pool())
        .await
        .expect("media");
    sqlx::query("INSERT INTO links (url_hash, url, domain, status) VALUES ('h1', 'https://a.example', 'a.example', 'ok'), ('h2', 'https://b.example', 'b.example', 'blocked')")
        .execute(harness.pool())
        .await
        .expect("links");
    sqlx::query("INSERT INTO failed_jobs (stream, subject, payload, error, attempts) VALUES ('LINK', 'link.found', '{\"payload\":{\"url_hash\":\"h2\"}}', 'timeout', 5)")
        .execute(harness.pool())
        .await
        .expect("a failed job");
    let (status, media) = harness.get("/v1/media/queues").await;
    assert_eq!(status, StatusCode::OK);
    let count = |list: &str, kind: &str, state: &str| {
        media[list]
            .as_array()
            .expect("a list")
            .iter()
            .find(|row| row["kind"] == kind && row["status"] == state)
            .map(|row| row["count"].as_i64())
    };
    assert_eq!(count("by_status", "voice", "failed"), Some(Some(1)));
    assert_eq!(count("by_status", "photo", "done"), Some(Some(1)));
    assert_eq!(count("links_by_status", "link", "blocked"), Some(Some(1)));
    let waiting: Vec<&str> = media["by_status"]
        .as_array()
        .expect("a list")
        .iter()
        .filter(|row| row["status"] == "deferred")
        .filter_map(|row| row["reason"].as_str())
        .collect();
    assert_eq!(waiting, ["night_window", "part_offline"]);
    let errors = media["recent_errors"].as_array().expect("errors");
    assert!(
        errors
            .iter()
            .any(|error| error["key"] == "h2" && error["error"] == "timeout")
    );
    assert!(errors.iter().any(|error| error["key"] == "1:2"));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn usage_reads_the_spend_log_per_provider_and_model() {
    let harness = Harness::start().await;
    sqlx::query("CREATE TABLE \"LiteLLM_SpendLogs\" (custom_llm_provider text, model text, model_group text, prompt_tokens int, completion_tokens int, \"startTime\" timestamp, metadata jsonb)")
        .execute(harness.pool())
        .await
        .expect("a table");
    sqlx::query("INSERT INTO \"LiteLLM_SpendLogs\" VALUES
        ('groq', 'llama', 'smart', 100, 20, (now() at time zone 'utc'), '{\"status\":\"success\"}'),
        ('groq', 'llama', 'smart', 50, 0, (now() at time zone 'utc'), '{\"status\":\"failure\"}'),
        ('ollama', 'gemma', 'local-small', 10, 5, (now() at time zone 'utc') - interval '3 days', '{}')")
        .execute(harness.pool())
        .await
        .expect("rows");
    let (status, day) = harness.get("/v1/usage?period=day").await;
    assert_eq!(status, StatusCode::OK);
    let rows = day["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0]["provider"].as_str(),
            rows[0]["model_group"].as_str()
        ),
        (Some("groq"), Some("smart"))
    );
    assert_eq!(
        (
            rows[0]["requests"].as_i64(),
            rows[0]["prompt_tokens"].as_i64(),
            rows[0]["failures"].as_i64()
        ),
        (Some(2), Some(150), Some(1))
    );
    let (_, week) = harness.get("/v1/usage?period=week").await;
    assert_eq!(week["rows"].as_array().expect("rows").len(), 2);
    assert_eq!(
        harness.get("/v1/usage?period=year").await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn usage_answers_502_when_the_spend_log_is_unreadable() {
    let harness = Harness::start().await;
    let (status, body) = harness.get("/v1/usage").await;
    assert_eq!(
        (status, body["code"].as_str()),
        (StatusCode::BAD_GATEWAY, Some("upstream"))
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn interests_show_the_file_and_the_learned_examples() {
    let harness = Harness::start().await;
    let toml = "[[topic]]\nname = \"banks\"\ndescription = \"Cuentas\"\npositive = [\"BROU\"]\nnegative = [\"vino\"]\n";
    std::fs::write(harness.dir.path().join("config/interests.toml"), toml).expect("a file");
    let add = |topic: &str, polarity: &str, text: &str| json!({ "topic": topic, "polarity": polarity, "text": text });
    assert_eq!(
        harness
            .post(
                "/v1/interests/examples",
                Some(add("banks", "positive", "Abrir cuenta sin residencia"))
            )
            .await
            .1["detail"],
        "added"
    );
    assert_eq!(
        harness
            .post(
                "/v1/interests/examples",
                Some(add("banks", "positive", "Abrir cuenta sin residencia"))
            )
            .await
            .1["detail"],
        "already present"
    );
    assert_eq!(
        harness
            .post(
                "/v1/interests/examples",
                Some(add("nope", "positive", "texto largo"))
            )
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        harness
            .post(
                "/v1/interests/examples",
                Some(add("banks", "maybe", "texto largo"))
            )
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        harness
            .post(
                "/v1/interests/examples",
                Some(add("banks", "negative", "ab"))
            )
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let (status, view) = harness.get("/v1/interests").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        view["threshold"]
            .as_f64()
            .map(|value| (value * 100.0).round()),
        Some(45.0)
    );
    assert_eq!(view["topics"][0]["name"], "banks");
    assert_eq!(view["topics"][0]["learned_positive"], 1);
    assert_eq!(view["topics"][0]["learned_negative"], 0);
    let (vec_is_null,): (bool,) =
        sqlx::query_as("SELECT vec IS NULL FROM interest_examples WHERE source = 'feedback'")
            .fetch_one(harness.pool())
            .await
            .expect("a row");
    assert!(vec_is_null, "the enricher fills the vector");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn settings_are_layered_validated_and_confirmed() {
    let harness = Harness::start().await;
    let (_, view) = harness.get("/v1/settings").await;
    assert_eq!(
        (view["timezone"].as_str(), view["digest_mode"].as_str()),
        (Some("America/Montevideo"), Some("manual"))
    );
    assert_eq!(
        view["schedules"].as_array().expect("jobs").len(),
        harness.jobs()
    );
    let patch = |body| {
        harness.call(
            Method::PATCH,
            "/v1/settings",
            "tg:1",
            Some("bot"),
            Some(body),
        )
    };
    assert_eq!(
        patch(json!({ "relevance_threshold": 1.5 })).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        patch(json!({ "auto_publish_after_hours": 0 })).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        patch(json!({ "default_target": "bad\u{7}target" })).await.0,
        StatusCode::BAD_REQUEST
    );
    let (status, view) = patch(json!({ "relevance_threshold": 0.6, "default_target": " @chan ", "auto_publish_after_hours": 12 })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["default_target"], "@chan");
    assert_eq!(view["auto_publish_after_hours"], 12);
    assert!((view["relevance_threshold"].as_f64().expect("a number") - 0.6).abs() < 1e-6);
    let (status, view) = patch(json!({ "digest_mode": "auto", "confirm": true })).await;
    assert_eq!(
        (status, view["digest_mode"].as_str()),
        (StatusCode::OK, Some("auto"))
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn logs_come_from_the_docker_proxy_demultiplexed_and_trimmed() {
    let harness = Harness::start().await;
    let mut body = frame(1, b"one\ntwo\n");
    body.extend(frame(2, b"three\n"));
    Mock::given(method("GET"))
        .and(path("/containers/homedeck-server-bot-1/logs"))
        .and(query_param("stdout", "1"))
        .and(query_param("stderr", "1"))
        .and(query_param("tail", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(body))
        .mount(&harness.docker)
        .await;
    let (status, logs) = harness.get("/v1/logs/bot?n=2").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(logs["service"], "bot");
    assert_eq!(logs["lines"], json!(["two", "three"]));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn logs_refuse_unknown_services_and_report_proxy_trouble() {
    let harness = Harness::start().await;
    assert_eq!(
        harness.get("/v1/logs/not-a-service").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        harness.get("/v1/logs/..%2Fetc").await.0,
        StatusCode::NOT_FOUND
    );
    Mock::given(method("GET"))
        .and(path("/containers/homedeck-server-collector-1/logs"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&harness.docker)
        .await;
    Mock::given(method("GET"))
        .and(path("/containers/homedeck-server-agent-1/logs"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&harness.docker)
        .await;
    assert_eq!(
        harness.get("/v1/logs/collector").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        harness.get("/v1/logs/agent").await.0,
        StatusCode::BAD_GATEWAY
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_restart_goes_only_to_allowlisted_services_and_only_when_confirmed() {
    let harness = Harness::start().await;
    Mock::given(method("POST"))
        .and(path("/containers/homedeck-server-bot-1/restart"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&harness.docker)
        .await;
    let (status, _) = harness
        .post("/v1/services/bot/restart", Some(json!({ "confirm": true })))
        .await;
    assert_eq!(status, StatusCode::OK);
    for service in ["postgres", "nats", "control-api", "unknown"] {
        let (status, _) = harness
            .post(
                &format!("/v1/services/{service}/restart"),
                Some(json!({ "confirm": true })),
            )
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{service}");
    }
    let received = harness
        .docker
        .received_requests()
        .await
        .expect("requests are recorded");
    assert_eq!(received.len(), 1, "nothing else reached the proxy");
}
