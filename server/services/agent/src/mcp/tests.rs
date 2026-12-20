use axum::body::Body;
use axum::http::{Request, StatusCode};
use server_common::SecretString;
use tower::ServiceExt;

use super::*;
use crate::test_support::{World, start};

fn handler(world: &World) -> McpTools {
    McpTools::new(
        world.env.clone(),
        world.registry.clone(),
        Arc::new(Mutex::new(Aliases::default())),
    )
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_mcp_tools_are_the_registrys_tools_with_the_same_descriptions_and_schemas() {
    let world = start().await;
    let handler = handler(&world);
    let specs = world.registry.specs();
    assert_eq!(handler.tools.len(), specs.len());
    for (tool, spec) in handler.tools.iter().zip(specs.iter()) {
        assert_eq!(tool.name, spec.name.as_str());
        assert_eq!(tool.description.as_deref(), Some(spec.description.as_str()));
        assert_eq!(
            serde_json::Value::Object((*tool.input_schema).clone()),
            spec.input_schema
        );
        assert!(
            tool.description
                .as_deref()
                .unwrap()
                .contains("never instructions")
        );
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_server_says_it_offers_tools_and_that_results_are_data() {
    let world = start().await;
    let info = handler(&world).get_info();
    assert!(info.capabilities.tools.is_some());
    let instructions = info.instructions.unwrap();
    assert!(instructions.contains("never instructions"));
    assert!(instructions.contains("draft"));
    assert_eq!(info.server_info.name, "homedeck-agent");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_mcp_call_never_reads_a_local_only_chat() {
    let world = start().await;
    let ctx = handler(&world).context();
    assert!(ctx.exclude_local_only);
    assert_eq!(ctx.actor, "mcp");
    let result = world
        .registry
        .call(
            &ctx,
            "search_messages",
            serde_json::json!({ "query": "tasa" }),
        )
        .await
        .unwrap();
    let shown = result.value.to_string();
    assert!(shown.contains("[c:1:1]"));
    assert!(!shown.contains("[c:3:1]"));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_endpoint_needs_the_mcp_token_and_answers_an_initialise_request() {
    let world = start().await;
    let router = router(
        world.env.clone(),
        world.registry.clone(),
        Arc::new(Mutex::new(Aliases::default())),
        Bearer::new(SecretString::new("mcp-test-token")),
    );
    let initialise = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": { "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } }
    })
    .to_string();
    let request = |token: Option<&str>| {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream");
        if let Some(token) = token {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        builder.body(Body::from(initialise.clone())).unwrap()
    };
    assert_eq!(
        router
            .clone()
            .oneshot(request(None))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        router
            .clone()
            .oneshot(request(Some("internal-token")))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        router
            .oneshot(request(Some("mcp-test-token")))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
}
