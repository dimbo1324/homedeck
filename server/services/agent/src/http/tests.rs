use axum::http::HeaderMap;

use super::*;

fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        map.insert(*name, value.parse().unwrap());
    }
    map
}

#[test]
fn the_actor_is_taken_from_the_header_or_defaults() {
    assert_eq!(
        header_value(&headers(&[("x-actor", "tg:42")]), HEADER_ACTOR, "api"),
        "tg:42"
    );
    assert_eq!(header_value(&headers(&[]), HEADER_ACTOR, "api"), "api");
    assert_eq!(
        header_value(&headers(&[("x-actor", "   ")]), HEADER_ACTOR, "api"),
        "api"
    );
}

#[test]
fn an_actor_is_printable_ascii_and_short() {
    let long = "a".repeat(200);
    assert_eq!(
        header_value(&headers(&[("x-actor", &long)]), HEADER_ACTOR, "api").len(),
        MAX_ACTOR_CHARS
    );
    assert_eq!(
        header_value(&headers(&[("x-actor", "a b\tc")]), HEADER_ACTOR, "api"),
        "abc"
    );
}

#[test]
fn the_channel_has_its_own_header() {
    assert_eq!(
        header_value(&headers(&[("x-channel", "bot")]), HEADER_CHANNEL, "api"),
        "bot"
    );
}

mod routes {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use serde_json::{Value, json};
    use server_common::SecretString;
    use tokio_util::sync::CancellationToken;
    use tower::ServiceExt;

    use super::super::*;
    use crate::test_support::{World, start};

    const TOKEN: &str = "internal-test-token";

    fn app(world: &World) -> Router {
        let state = ApiState {
            agent: Agent::new(
                world.env.clone(),
                world.registry.clone(),
                CancellationToken::new(),
                true,
            ),
            env: world.env.clone(),
            registry: world.registry.clone(),
            aliases: Arc::new(Mutex::new(Aliases::default())),
        };
        router(state, Bearer::new(SecretString::new(TOKEN)))
    }

    async fn send(
        router: Router,
        method: &str,
        uri: &str,
        token: Option<&str>,
        actor: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        if let Some(actor) = actor {
            request = request.header("x-actor", actor);
        }
        let body = match body {
            Some(value) => {
                request = request.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        let response = router.oneshot(request.body(body).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1_000_000).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn every_route_needs_the_internal_token() {
        let world = start().await;
        for (method, uri, payload) in [
            ("GET", "/v1/tools", None),
            (
                "POST",
                "/v1/tools/resolve_period",
                Some(json!({ "args": { "text": "week" } })),
            ),
            ("POST", "/v1/ask", Some(json!({ "question": "hola" }))),
            (
                "POST",
                "/v1/answers/1/rating",
                Some(json!({ "rating": "up" })),
            ),
        ] {
            let (status, refusal) =
                send(app(&world), method, uri, None, None, payload.clone()).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
            assert_eq!(refusal["code"], "unauthorized");
            let (status, _) = send(
                app(&world),
                method,
                uri,
                Some("wrong"),
                None,
                payload.clone(),
            )
            .await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        }
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn the_tool_list_is_the_registry() {
        let world = start().await;
        let (status, body) = send(app(&world), "GET", "/v1/tools", Some(TOKEN), None, None).await;
        assert_eq!(status, StatusCode::OK);
        let listed: Vec<&str> = body
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        let expected: Vec<String> = world
            .registry
            .specs()
            .into_iter()
            .map(|spec| spec.name)
            .collect();
        assert_eq!(listed, expected);
        assert_eq!(listed.len(), 13);
        assert!(body[0]["input_schema"].is_object());
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn a_tool_is_called_by_name_with_its_arguments() {
        let world = start().await;
        let (status, body) = send(
            app(&world),
            "POST",
            "/v1/tools/resolve_period",
            Some(TOKEN),
            None,
            Some(json!({ "args": { "text": "last week" } })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["tool"], "resolve_period");
        assert_eq!(body["truncated"], false);
        assert!(body["result"]["from"].is_string());
        assert!(body["took_ms"].is_u64());
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn tool_failures_have_the_matching_status_and_code() {
        let world = start().await;
        let (status, body) = send(
            app(&world),
            "POST",
            "/v1/tools/publish_digest",
            Some(TOKEN),
            None,
            Some(json!({ "args": {} })),
        )
        .await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::NOT_FOUND, Some("not_found"))
        );
        let (status, body) = send(
            app(&world),
            "POST",
            "/v1/tools/search_messages",
            Some(TOKEN),
            None,
            Some(json!({ "args": { "limit": "many" } })),
        )
        .await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some("bad_request"))
        );
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn the_actor_header_is_what_the_audit_log_records() {
        let world = start().await;
        let (status, _) = send(
            app(&world),
            "POST",
            "/v1/tools/draft_digest",
            Some(TOKEN),
            Some("tg:42"),
            Some(json!({ "args": { "target": "@canal" } })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (actor,): (String,) =
            sqlx::query_as("SELECT actor FROM audit_log WHERE action = 'digest.draft'")
                .fetch_one(&world.pool)
                .await
                .unwrap();
        assert_eq!(actor, "tg:42");
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn an_empty_question_is_a_bad_request() {
        let world = start().await;
        let (status, body) = send(
            app(&world),
            "POST",
            "/v1/ask",
            Some(TOKEN),
            None,
            Some(json!({ "question": "  " })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], "bad_request");
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn an_answer_is_rated_changed_and_withdrawn_through_its_route() {
        let world = start().await;
        sqlx::query("INSERT INTO agent_conversations (id, actor) VALUES ('c-http', 'test')")
            .execute(&world.pool)
            .await
            .unwrap();
        let (answer,): (i64,) = sqlx::query_as(
            "INSERT INTO agent_turns (conversation_id, n, role, content, alias)
             VALUES ('c-http', 1, 'assistant', 'a', 'smart') RETURNING id",
        )
        .fetch_one(&world.pool)
        .await
        .unwrap();
        let uri = format!("/v1/answers/{answer}/rating");
        for (sent, expected) in [
            ("up", json!("up")),
            ("down", json!("down")),
            ("down", Value::Null),
            ("up", json!("up")),
            ("none", Value::Null),
        ] {
            let (status, body) = send(
                app(&world),
                "POST",
                &uri,
                Some(TOKEN),
                Some("tg:42"),
                Some(json!({ "rating": sent })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{sent}");
            assert_eq!(body["answer_id"], answer);
            assert_eq!(body["rating"], expected, "{sent}");
        }
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn rating_something_that_is_not_an_answer_or_in_a_wrong_form_is_refused() {
        let world = start().await;
        let (status, body) = send(
            app(&world),
            "POST",
            "/v1/answers/987654/rating",
            Some(TOKEN),
            None,
            Some(json!({ "rating": "up" })),
        )
        .await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::NOT_FOUND, Some("not_found"))
        );
        let (status, _) = send(
            app(&world),
            "POST",
            "/v1/answers/1/rating",
            Some(TOKEN),
            None,
            Some(json!({ "rating": "meh" })),
        )
        .await;
        assert!(status.is_client_error());
        let (status, _) = send(
            app(&world),
            "POST",
            "/v1/answers/not-a-number/rating",
            Some(TOKEN),
            None,
            Some(json!({ "rating": "up" })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    #[ignore = "needs Docker"]
    async fn the_health_routes_stay_open_beside_the_api() {
        let world = start().await;
        let app = server_common::health::router(vec![]).merge(app(&world));
        let (status, _) = send(app, "GET", "/healthz", None, None, None).await;
        assert_eq!(status, StatusCode::OK);
    }
}
