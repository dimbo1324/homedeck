use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use serde_json::json;

use super::harness::{Collector, Harness, TOKEN, always_done};

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_request_without_a_valid_token_or_actor_is_refused_before_anything_runs() {
    let harness = Harness::start().await;
    let plain = |auth: Option<&str>, actor: Option<&str>| {
        let mut builder = Request::builder().method(Method::GET).uri("/v1/status");
        if let Some(auth) = auth {
            builder = builder.header("authorization", auth);
        }
        if let Some(actor) = actor {
            builder = builder.header("x-actor", actor);
        }
        builder.body(Body::empty()).expect("a request")
    };
    let (status, body) = harness.send(plain(None, Some("cli"))).await;
    assert_eq!(
        (status, body["code"].as_str()),
        (StatusCode::UNAUTHORIZED, Some("unauthorized"))
    );
    let (status, _) = harness.send(plain(Some("Bearer nope"), Some("cli"))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = harness
        .send(plain(Some(&format!("Bearer {TOKEN}")), None))
        .await;
    assert_eq!(
        (status, body["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("forbidden"))
    );
    let (status, _) = harness
        .send(plain(Some(&format!("Bearer {TOKEN}")), Some("bad actor")))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(
        harness.audit_rows().await.is_empty(),
        "refused calls write nothing"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_health_routes_need_no_token() {
    let harness = Harness::start().await;
    let request = |path: &str| {
        Request::builder()
            .uri(path.to_string())
            .body(Body::empty())
            .expect("a request")
    };
    assert_eq!(harness.send(request("/healthz")).await.0, StatusCode::OK);
    assert_eq!(harness.send(request("/readyz")).await.0, StatusCode::OK);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_mutating_call_is_audited_with_the_route_pattern_and_a_redacted_body() {
    let harness = Harness::start().await;
    let _collector = Collector::start(&harness.state.bus, always_done()).await;
    let (status, _) = harness
        .post(
            "/v1/telegram/login/code",
            Some(json!({ "code": "1 2 3 4 5" })),
        )
        .await;
    assert!(
        status.is_success() || status == StatusCode::BAD_GATEWAY,
        "{status}"
    );
    let rows = harness.audit_rows().await;
    assert_eq!(rows.len(), 1);
    let (actor, channel, action, params, _result) = &rows[0];
    assert_eq!((actor.as_str(), channel.as_str()), ("tg:1", "bot"));
    assert_eq!(action, "POST /v1/telegram/login/code");
    assert_eq!(params["body"]["code"], "<redacted>");
    assert!(!params.to_string().contains("12345") && !params.to_string().contains("1 2 3 4 5"));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn reads_are_not_audited_and_the_audit_route_writes_one_record() {
    let harness = Harness::start().await;
    harness.get("/v1/jobs").await;
    assert!(harness.audit_rows().await.is_empty());
    let (status, _) = harness
        .post("/v1/audit", Some(json!({ "action": "stranger_ignored", "params": { "id": 5, "token": "x" }, "result": "ignored" })))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let rows = harness.audit_rows().await;
    assert_eq!(rows.len(), 1, "no second record from the generic layer");
    assert_eq!(rows[0].2, "stranger_ignored");
    assert_eq!(rows[0].3["token"], "<redacted>");
    let (status, _) = harness
        .post("/v1/audit", Some(json!({ "action": "", "result": "x" })))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_second_password_is_accepted_only_from_the_cli() {
    let harness = Harness::start().await;
    let collector = Collector::start(
        &harness.state.bus,
        Box::new(|_, _| server_common::ctl::CollectorReply::Login {
            step: "signed_in".into(),
            problem: None,
            wait_seconds: None,
        }),
    )
    .await;
    let body = json!({ "password": "correct horse" });
    for channel in [Some("bot"), Some("mcp"), None] {
        let (status, response) = harness
            .call(
                Method::POST,
                "/v1/telegram/login/password",
                "tg:1",
                channel,
                Some(body.clone()),
            )
            .await;
        assert_eq!(
            (status, response["code"].as_str()),
            (StatusCode::FORBIDDEN, Some("forbidden")),
            "{channel:?}"
        );
    }
    assert!(collector.requests("login_password").is_empty());
    let (status, response) = harness
        .call(
            Method::POST,
            "/v1/telegram/login/password",
            "cli",
            Some("cli"),
            Some(body),
        )
        .await;
    assert_eq!(
        (status, response["step"].as_str()),
        (StatusCode::OK, Some("signed_in"))
    );
    assert_eq!(
        collector.requests("login_password")[0].password.as_deref(),
        Some("correct horse")
    );
    let rows = harness.audit_rows().await;
    assert!(
        rows.iter()
            .all(|row| !row.3.to_string().contains("correct horse"))
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_login_code_loses_its_separators_and_must_be_four_to_eight_digits() {
    let harness = Harness::start().await;
    let collector = Collector::start(
        &harness.state.bus,
        Box::new(|_, _| server_common::ctl::CollectorReply::Login {
            step: "password_needed".into(),
            problem: None,
            wait_seconds: None,
        }),
    )
    .await;
    let (status, body) = harness
        .post(
            "/v1/telegram/login/code",
            Some(json!({ "code": "1 2-3.4 5" })),
        )
        .await;
    assert_eq!(
        (status, body["step"].as_str()),
        (StatusCode::OK, Some("password_needed"))
    );
    assert_eq!(
        collector.requests("login_code")[0].code.as_deref(),
        Some("12345")
    );
    for bad in ["123", "123456789", "abcde", ""] {
        let (status, _) = harness
            .post("/v1/telegram/login/code", Some(json!({ "code": bad })))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad:?}");
    }
    assert_eq!(collector.requests("login_code").len(), 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_phone_number_is_checked_and_normalised() {
    let harness = Harness::start().await;
    let collector = Collector::start(
        &harness.state.bus,
        Box::new(|_, _| server_common::ctl::CollectorReply::Login {
            step: "code_sent".into(),
            problem: None,
            wait_seconds: None,
        }),
    )
    .await;
    let (status, _) = harness
        .post(
            "/v1/telegram/login/start",
            Some(json!({ "phone": "+598 (99) 123-456" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        collector.requests("login_start")[0].phone.as_deref(),
        Some("+59899123456")
    );
    for bad in ["12", "phone", "+1234567890123456789"] {
        let (status, _) = harness
            .post("/v1/telegram/login/start", Some(json!({ "phone": bad })))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn dangerous_actions_refuse_without_confirm_and_never_reach_the_collector() {
    let harness = Harness::start().await;
    let collector = Collector::start(&harness.state.bus, always_done()).await;
    let attempts = [
        (Method::DELETE, "/v1/chats/%40anything", None),
        (
            Method::POST,
            "/v1/collector/trim",
            Some(json!({ "percent": 10 })),
        ),
        (Method::POST, "/v1/telegram/logout", None),
        (Method::POST, "/v1/services/bot/restart", None),
        (
            Method::PUT,
            "/v1/digests/mode",
            Some(json!({ "mode": "auto" })),
        ),
        (
            Method::PATCH,
            "/v1/settings",
            Some(json!({ "digest_mode": "auto" })),
        ),
    ];
    for (method, path, body) in attempts {
        let (status, response) = harness
            .call(method.clone(), path, "tg:1", Some("bot"), body)
            .await;
        assert_eq!(status, StatusCode::CONFLICT, "{method} {path}");
        assert_eq!(response["code"], "confirmation_required", "{method} {path}");
    }
    assert_eq!(collector.total(), 0);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn confirmed_dangerous_actions_go_through_and_trim_keeps_its_bounds() {
    let harness = Harness::start().await;
    let collector = Collector::start(
        &harness.state.bus,
        Box::new(|command, _| match command {
            "trim" => server_common::ctl::CollectorReply::Trimmed {
                parts_deleted: 2,
                records_trimmed: 10,
                freed_bytes: 99,
            },
            _ => server_common::ctl::CollectorReply::Done,
        }),
    )
    .await;
    let (status, body) = harness
        .post(
            "/v1/collector/trim",
            Some(json!({ "percent": 10, "confirm": true })),
        )
        .await;
    assert_eq!(
        (
            status,
            body["outcome"].as_str(),
            body["freed_bytes"].as_u64()
        ),
        (StatusCode::OK, Some("trimmed"), Some(99))
    );
    assert_eq!(collector.requests("trim")[0].percent, Some(10));
    for percent in [0, 96] {
        let (status, _) = harness
            .post(
                "/v1/collector/trim",
                Some(json!({ "percent": percent, "confirm": true })),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{percent}");
    }
    let (status, _) = harness.post("/v1/telegram/logout?confirm=true", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(collector.requests("logout").len(), 1);
    let (status, _) = harness
        .post("/v1/telegram/logout", Some(json!({ "confirm": true })))
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_silent_collector_is_a_503_with_its_own_code() {
    let harness = Harness::start().await;
    for path in [
        "/v1/collector/pause",
        "/v1/collector/resume",
        "/v1/telegram/dialogs",
    ] {
        let (status, body) = if path.ends_with("dialogs") {
            harness.get(path).await
        } else {
            harness.post(path, None).await
        };
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{path}");
        assert_eq!(body["code"], "collector_unavailable");
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_collector_refusal_reaches_the_caller_with_its_meaning() {
    let harness = Harness::start().await;
    let _collector = Collector::start(
        &harness.state.bus,
        Box::new(|_, _| server_common::ctl::CollectorReply::Error {
            code: "need_login".into(),
            message: "sign in first".into(),
        }),
    )
    .await;
    let (status, body) = harness.post("/v1/collector/pause", None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["message"]
            .as_str()
            .expect("a message")
            .contains("need_login")
    );
}
