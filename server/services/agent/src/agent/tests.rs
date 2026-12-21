use pretty_assertions::assert_eq;
use serde_json::json;
use server_common::api::AskRequest;
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use super::*;
use crate::test_support::{World, start, text_answer, tool_answer};

fn agent(world: &World) -> Agent {
    agent_on(world, true)
}

fn agent_on(world: &World, local_model: bool) -> Agent {
    Agent::new(
        world.env.clone(),
        world.registry.clone(),
        CancellationToken::new(),
        local_model,
    )
}

fn question(text: &str) -> AskRequest {
    AskRequest {
        question: text.to_string(),
        period: None,
        chats: vec!["@uy_bancos".to_string()],
        tags: vec![],
        conversation_id: None,
        fresh: false,
    }
}

async fn script(world: &World, answers: Vec<ResponseTemplate>) {
    for answer in answers {
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(answer)
            .up_to_n_times(1)
            .mount(&world.llm)
            .await;
    }
}

#[test]
fn a_citation_without_details_still_holds_its_number() {
    let citation = citation(3, (1, 2), None);
    assert_eq!((citation.n, citation.chat_id, citation.msg_id), (3, 1, 2));
    assert_eq!(citation.chat_title, "1");
    assert_eq!(citation.link, None);
    assert_eq!(citation.snippet, "");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_request_that_is_not_a_question_is_refused_before_any_work() {
    let world = start().await;
    let agent = agent(&world);
    for text in ["", "   \n"] {
        assert!(matches!(
            agent.ask("test", question(text)).await,
            Err(AgentError::BadRequest(_))
        ));
    }
    let long = "я".repeat(MAX_QUESTION_CHARS + 1);
    assert!(matches!(
        agent.ask("test", question(&long)).await,
        Err(AgentError::BadRequest(_))
    ));
    let mut bad_period = question("hola");
    bad_period.period = Some("banana split".to_string());
    assert!(matches!(
        agent.ask("test", bad_period).await,
        Err(AgentError::BadRequest(_))
    ));
    let mut unknown = question("hola");
    unknown.conversation_id = Some("01NOSUCHCONVERSATION".to_string());
    assert!(matches!(
        agent.ask("test", unknown).await,
        Err(AgentError::NotFound(_))
    ));
    let mut nowhere = question("hola");
    nowhere.chats = vec!["@nowhere".to_string()];
    assert!(matches!(
        agent.ask("test", nowhere).await,
        Err(AgentError::NotFound(_))
    ));
    assert!(world.models_asked().await.is_empty());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn only_markers_a_tool_returned_become_citations_and_the_rest_are_reported() {
    let world = start().await;
    script(
        &world,
        vec![
            tool_answer("c1", "search_messages", json!({ "query": "tasa" })),
            text_answer("La tasa subió [c:1:1] y algo inventado [c:9:9]."),
        ],
    )
    .await;
    let response = agent(&world)
        .ask("tg:1", question("¿Qué pasó con la tasa?"))
        .await
        .unwrap();
    assert_eq!(
        response.answer_md,
        "La tasa subió [1] y algo inventado [?]."
    );
    assert_eq!(response.unverified_citations, ["[c:9:9]"]);
    assert_eq!(response.citations.len(), 1);
    let citation = &response.citations[0];
    assert_eq!((citation.n, citation.chat_id, citation.msg_id), (1, 1, 1));
    assert_eq!(citation.chat_title, "Bancos UY");
    assert_eq!(citation.link.as_deref(), Some("https://t.me/uy_bancos/1"));
    assert!(citation.snippet.contains("tasa"));
    assert_eq!(response.tool_calls, 1);
    assert!(!response.cached);
    assert_eq!(response.model, "test-model");
    assert_eq!(world.models_asked().await, ["smart", "smart"]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn every_answer_has_a_stored_id_that_says_how_it_came_about() {
    let world = start().await;
    script(
        &world,
        vec![
            tool_answer("c1", "search_messages", json!({ "query": "tasa" })),
            text_answer("La tasa subió [c:1:1]."),
        ],
    )
    .await;
    let agent = agent(&world);
    let first = agent
        .ask("tg:1", question("¿Qué pasó con la tasa?"))
        .await
        .unwrap();
    let second = agent
        .ask("tg:1", question("¿Qué pasó con la tasa?"))
        .await
        .unwrap();
    assert!(second.cached);
    assert_ne!(first.answer_id, second.answer_id);
    for (answer_id, alias, cached) in [
        (first.answer_id, Some("smart"), false),
        (second.answer_id, None, true),
    ] {
        let (role, stored_alias, stored_cached): (String, Option<String>, bool) =
            sqlx::query_as("SELECT role, alias, cached FROM agent_turns WHERE id = $1")
                .bind(answer_id)
                .fetch_one(&world.pool)
                .await
                .unwrap();
        assert_eq!(role, "assistant");
        assert_eq!(stored_alias.as_deref(), alias);
        assert_eq!(stored_cached, cached);
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_conversation_continues_with_its_history_and_remembers_what_tools_returned() {
    let world = start().await;
    script(
        &world,
        vec![
            tool_answer("c1", "search_messages", json!({ "query": "tasa" })),
            text_answer("La tasa subió [c:1:1]."),
            text_answer("Como dije antes [c:1:1]."),
        ],
    )
    .await;
    let agent = agent(&world);
    let first = agent
        .ask("tg:1", question("¿Qué pasó con la tasa?"))
        .await
        .unwrap();

    let mut follow_up = question("¿Y cuándo?");
    follow_up.conversation_id = Some(first.conversation_id.clone());
    follow_up.chats = vec![];
    let second = agent.ask("tg:1", follow_up).await.unwrap();
    assert_eq!(second.conversation_id, first.conversation_id);
    assert_eq!(second.answer_md, "Como dije antes [1].");
    assert_eq!(second.citations[0].chat_title, "Bancos UY");
    assert!(second.unverified_citations.is_empty());

    let requests = world.requests().await;
    let sent = requests.last().unwrap()["messages"]
        .as_array()
        .unwrap()
        .clone();
    let roles: Vec<&str> = sent.iter().map(|m| m["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["system", "user", "assistant", "user"]);
    assert_eq!(sent[1]["content"], "¿Qué pasó con la tasa?");
    assert_eq!(sent[2]["content"], "La tasa subió [c:1:1].");
    assert_eq!(sent[3]["content"], "¿Y cuándo?");
    assert_eq!(world.models_asked().await, ["smart", "smart", "smart"]);

    let (turns,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM agent_turns WHERE conversation_id = $1")
            .bind(&first.conversation_id)
            .fetch_one(&world.pool)
            .await
            .unwrap();
    assert_eq!(turns, 4);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_repeated_question_is_answered_from_the_cache_until_the_scope_gets_new_messages() {
    let world = start().await;
    script(
        &world,
        vec![
            tool_answer("c1", "search_messages", json!({ "query": "tasa" })),
            text_answer("La tasa subió [c:1:1]."),
        ],
    )
    .await;
    let agent = agent(&world);
    let first = agent
        .ask("tg:1", question("¿Qué pasó con la tasa?"))
        .await
        .unwrap();
    assert!(!first.cached);
    let asked_before = world.requests().await.len();

    let second = agent
        .ask("tg:1", question("¿Qué pasó con la tasa?"))
        .await
        .unwrap();
    assert!(second.cached);
    assert_eq!(second.tool_calls, 0);
    assert_eq!(second.answer_md, first.answer_md);
    assert_eq!(second.citations.len(), 1);
    assert_ne!(second.conversation_id, first.conversation_id);
    assert_eq!(
        world.requests().await.len(),
        asked_before,
        "no model call for a cached answer"
    );

    sqlx::query(
        "INSERT INTO messages (chat_id, msg_id, date, text, lang, tsv)
         VALUES (1, 2, now(), 'noticias nuevas', 'es', hd_message_tsv('es', 'noticias nuevas', NULL))",
    )
    .execute(&world.pool)
    .await
    .unwrap();
    script(&world, vec![text_answer("Sin cambios [c:1:1].")]).await;
    let third = agent
        .ask("tg:1", question("¿Qué pasó con la tasa?"))
        .await
        .unwrap();
    assert!(
        !third.cached,
        "a new message in the scope invalidates the cached answer"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn fresh_skips_the_cache_and_an_answer_with_an_unverified_marker_is_never_cached() {
    let world = start().await;
    script(
        &world,
        vec![
            tool_answer("c1", "search_messages", json!({ "query": "tasa" })),
            text_answer("Bien [c:1:1]."),
            text_answer("Otra vez [c:1:1]."),
            tool_answer("c2", "search_messages", json!({ "query": "tasa" })),
            text_answer("Mal [c:9:9]."),
        ],
    )
    .await;
    let agent = agent(&world);
    agent.ask("tg:1", question("pregunta uno")).await.unwrap();
    let mut fresh = question("pregunta uno");
    fresh.fresh = true;
    let again = agent.ask("tg:1", fresh).await.unwrap();
    assert!(!again.cached);

    let first = agent.ask("tg:1", question("pregunta dos")).await;
    assert!(first.is_ok());
    let (cached,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM answer_cache WHERE question = 'pregunta dos'")
            .fetch_one(&world.pool)
            .await
            .unwrap();
    assert_eq!(cached, 0);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn without_a_local_model_a_question_about_private_chats_only_is_not_sent_to_any_model() {
    let world = start().await;
    let mut request = question("¿Qué dice el chat privado?");
    request.chats = vec!["3".to_string()];
    let response = agent_on(&world, false).ask("tg:1", request).await.unwrap();
    assert_eq!(response.answer_md, reach::ONLY_PRIVATE);
    assert_eq!(response.tool_calls, 0);
    assert!(world.models_asked().await.is_empty());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn without_a_local_model_an_unscoped_question_is_answered_from_the_public_chats_and_says_so()
{
    let world = start().await;
    script(&world, vec![text_answer("La tasa subió.")]).await;
    let mut request = question("¿Qué pasó con la tasa?");
    request.chats = vec![];
    let response = agent_on(&world, false).ask("tg:1", request).await.unwrap();
    assert!(response.answer_md.starts_with("La tasa subió."));
    assert!(response.answer_md.contains("оставлено без внимания: 1"));
    assert_eq!(world.models_asked().await, ["smart"]);
}

#[test]
fn an_answer_made_with_the_private_chats_is_not_given_to_a_run_without_them() {
    let zone = jiff::tz::TimeZone::UTC;
    let with = CacheScope::new(None, None, &zone);
    let without = CacheScope::new(None, None, &zone).public_only(true);
    assert_ne!(with.key(), without.key());
    assert_eq!(
        with.key(),
        CacheScope::new(None, None, &zone).public_only(false).key()
    );
}
