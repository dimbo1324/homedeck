use std::collections::BTreeSet;

use serde_json::json;
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer};

use super::*;
use crate::test_support::{World, start, text_answer, tool_answer};

const LINK_ARGS: &str = "https://x.example/a";

async fn script(server: &MockServer, answers: Vec<wiremock::ResponseTemplate>) {
    for answer in answers {
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(answer)
            .up_to_n_times(1)
            .mount(server)
            .await;
    }
}

async fn run_loop(
    world: &World,
    tool_scope: Option<Vec<i64>>,
    alias_scope: Scope,
    max_rounds: u32,
) -> Result<RunOutput, AgentError> {
    run_loop_on(world, true, tool_scope, alias_scope, max_rounds).await
}

async fn run_loop_on(
    world: &World,
    local_model: bool,
    tool_scope: Option<Vec<i64>>,
    alias_scope: Scope,
    max_rounds: u32,
) -> Result<RunOutput, AgentError> {
    let ctx = world.ctx().with_scope(tool_scope);
    let cancel = CancellationToken::new();
    run(RunInput {
        ctx: &ctx,
        registry: &world.registry,
        cancel: &cancel,
        system: "system".to_string(),
        history: vec![],
        question: "question".to_string(),
        scope: alias_scope,
        max_rounds,
        local_model,
    })
    .await
}

#[test]
fn an_error_result_names_its_code_and_message() {
    let content: serde_json::Value =
        serde_json::from_str(&error_content("bad_request", "nope")).unwrap();
    assert_eq!(
        content,
        json!({ "error": "bad_request", "message": "nope" })
    );
}

#[test]
fn absorbing_a_result_records_what_the_model_may_cite_and_the_chats_it_touched() {
    let mut seen = Seen {
        returned: Default::default(),
        infos: Default::default(),
        chats: BTreeSet::new(),
    };
    let source = SourceInfo {
        chat_id: 1,
        msg_id: 2,
        chat_title: "t".to_string(),
        date: "2026-12-20T10:00:00Z".parse().unwrap(),
        link: None,
        snippet: "s".to_string(),
    };
    let outcome = ToolOutcome::new(json!({}))
        .with_sources(vec![source])
        .with_chats(vec![9]);
    seen.absorb(&outcome);
    assert!(seen.returned.contains(&(1, 2)));
    assert!(seen.infos.contains_key(&(1, 2)));
    assert_eq!(seen.chats.iter().copied().collect::<Vec<_>>(), [9]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_cloud_answer_stays_on_the_cloud_alias_when_no_chat_is_private() {
    let world = start().await;
    script(
        &world.llm,
        vec![
            tool_answer("c1", "resolve_period", json!({ "text": "week" })),
            text_answer("done"),
        ],
    )
    .await;
    let output = run_loop(&world, Some(vec![1]), Scope::Chats(vec![1]), 5)
        .await
        .unwrap();
    assert_eq!(output.answer, "done");
    assert_eq!(output.tool_calls, 1);
    assert_eq!(output.alias, ModelAlias::Smart);
    assert_eq!(world.models_asked().await, ["smart", "smart"]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_private_chat_in_the_scope_runs_locally_from_the_start() {
    let world = start().await;
    script(&world.llm, vec![text_answer("done")]).await;
    let output = run_loop(&world, Some(vec![3]), Scope::Chats(vec![3]), 5)
        .await
        .unwrap();
    assert_eq!(output.alias, ModelAlias::SmartLocal);
    assert_eq!(world.models_asked().await, ["smart-local"]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn without_a_local_model_a_private_chat_in_the_scope_reaches_no_model() {
    let world = start().await;
    script(&world.llm, vec![text_answer("done")]).await;
    let result = run_loop_on(&world, false, Some(vec![3]), Scope::Chats(vec![3]), 5).await;
    assert!(matches!(result, Err(AgentError::Internal(_))));
    assert!(world.models_asked().await.is_empty());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn without_a_local_model_the_public_chats_alone_run_on_the_cloud_alias() {
    let world = start().await;
    script(&world.llm, vec![text_answer("done")]).await;
    let output = run_loop_on(&world, false, Some(vec![1]), Scope::Chats(vec![1]), 5)
        .await
        .unwrap();
    assert_eq!(output.alias, ModelAlias::Smart);
    assert_eq!(world.models_asked().await, ["smart"]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_unscoped_question_runs_locally_because_some_chat_is_private() {
    let world = start().await;
    script(&world.llm, vec![text_answer("done")]).await;
    let output = run_loop(&world, None, Scope::AllChats, 5).await.unwrap();
    assert_eq!(output.alias, ModelAlias::SmartLocal);
    assert_eq!(world.models_asked().await, ["smart-local"]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_result_that_reveals_a_private_chat_moves_the_rest_to_the_local_alias_for_good() {
    let world = start().await;
    script(
        &world.llm,
        vec![
            tool_answer("c1", "get_link_content", json!({ "url": LINK_ARGS })),
            tool_answer("c2", "resolve_period", json!({ "text": "week" })),
            text_answer("done"),
        ],
    )
    .await;
    let output = run_loop(&world, Some(vec![1]), Scope::Chats(vec![1]), 5)
        .await
        .unwrap();
    assert_eq!(output.alias, ModelAlias::SmartLocal);
    assert_eq!(output.tool_calls, 2);
    assert_eq!(
        world.models_asked().await,
        ["smart", "smart-local", "smart-local"]
    );

    let requests = world.requests().await;
    let second = requests[1]["messages"].as_array().unwrap();
    assert_eq!(second.last().unwrap()["role"], "tool");
    assert!(
        second.last().unwrap()["content"]
            .as_str()
            .unwrap()
            .contains("Resumen ya hecho")
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_tool_that_fails_tells_the_model_and_the_loop_goes_on() {
    let world = start().await;
    script(
        &world.llm,
        vec![
            tool_answer("c1", "no_such_tool", json!({})),
            text_answer("recovered"),
        ],
    )
    .await;
    let output = run_loop(&world, Some(vec![1]), Scope::Chats(vec![1]), 5)
        .await
        .unwrap();
    assert_eq!(output.answer, "recovered");
    let requests = world.requests().await;
    let tool_message = requests[1]["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(tool_message["role"], "tool");
    assert_eq!(tool_message["tool_call_id"], "c1");
    assert!(
        tool_message["content"]
            .as_str()
            .unwrap()
            .contains("not_found")
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn when_the_rounds_run_out_the_model_is_asked_once_more_without_tools() {
    let world = start().await;
    script(
        &world.llm,
        vec![
            tool_answer("c1", "resolve_period", json!({ "text": "week" })),
            text_answer("final"),
        ],
    )
    .await;
    let output = run_loop(&world, Some(vec![1]), Scope::Chats(vec![1]), 1)
        .await
        .unwrap();
    assert_eq!(output.answer, "final");
    let requests = world.requests().await;
    assert_eq!(requests.len(), 2);
    assert!(requests[0].get("tools").is_some());
    assert!(requests[1].get("tools").is_none());
    let last = requests[1]["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert!(
        last["content"]
            .as_str()
            .unwrap()
            .contains("No more tool calls")
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_empty_answer_is_an_upstream_error() {
    let world = start().await;
    script(&world.llm, vec![text_answer("   ")]).await;
    let error = run_loop(&world, Some(vec![1]), Scope::Chats(vec![1]), 3)
        .await
        .map(|_| ())
        .unwrap_err();
    assert!(matches!(error, AgentError::Upstream(_)));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_cancelled_run_stops_before_calling_the_model() {
    let world = start().await;
    let ctx = world.ctx().with_scope(Some(vec![1]));
    let cancel = CancellationToken::new();
    cancel.cancel();
    let error = run(RunInput {
        ctx: &ctx,
        registry: &world.registry,
        cancel: &cancel,
        system: String::new(),
        history: vec![],
        question: "q".to_string(),
        scope: Scope::Chats(vec![1]),
        max_rounds: 3,
        local_model: true,
    })
    .await
    .map(|_| ())
    .unwrap_err();
    assert!(matches!(error, AgentError::ShuttingDown));
    assert!(world.models_asked().await.is_empty());
}
