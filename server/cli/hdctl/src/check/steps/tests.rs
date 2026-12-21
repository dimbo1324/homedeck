use homedeck_chats::time::UtcSeconds;
use pretty_assertions::assert_eq;
use serde_json::json;
use server_common::api::{AskResponse, SearchPage};
use server_common::selfcheck::CHAT_ID;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{
    Env, ModelKey, cleanup, explain, index, judge_answer, matching_hit, model_unavailable,
};
use super::{ask, prepare, reach, search, write};
use crate::check::chat::PROBES;
use crate::check::fixtures::{
    ask_answer, chat_list, empty_list, hit, mount_json, purged, quick, search_answer, status,
};
use crate::check::outcome::Outcome;
use crate::error::CliError;
use crate::testkit::client;

struct World {
    api: MockServer,
    agent: MockServer,
    archive: tempfile::TempDir,
}

impl World {
    async fn new() -> Self {
        Self {
            api: MockServer::start().await,
            agent: MockServer::start().await,
            archive: tempfile::tempdir().expect("an archive"),
        }
    }

    fn env<'a>(
        &'a self,
        client: &'a crate::client::Client,
        key: ModelKey,
        agent_on: bool,
    ) -> Env<'a> {
        Env {
            client,
            archive: self.archive.path(),
            agent_on,
            key,
            timing: quick(),
            now: UtcSeconds::parse("2026-12-21T20:00:00Z").expect("a date"),
        }
    }
}

fn passed(outcome: &Outcome) -> &str {
    match outcome {
        Outcome::Passed(text) => text,
        other => panic!("expected a pass, got {other:?}"),
    }
}

fn skipped(outcome: &Outcome) -> &str {
    match outcome {
        Outcome::Skipped(text) => text,
        other => panic!("expected a skip, got {other:?}"),
    }
}

fn failure(outcome: &Outcome) -> (&str, &str) {
    match outcome {
        Outcome::Failed { what, fix } => (what, fix),
        other => panic!("expected a failure, got {other:?}"),
    }
}

fn answer(citations: &[(i64, i64)]) -> AskResponse {
    serde_json::from_value(ask_answer(citations)).expect("an answer")
}

fn page(hits: &[serde_json::Value]) -> SearchPage {
    serde_json::from_value(search_answer(hits)["result"].clone()).expect("a page")
}

#[test]
fn each_kind_of_error_says_what_to_do() {
    let (what, fix) = explain(&CliError::Unauthorized("no".to_string()));
    assert!(what.contains("refuses the token") && fix.contains("internal_token"));
    let (what, fix) = explain(&CliError::Transport {
        target: "the agent".to_string(),
        reason: "the connection was refused or failed".to_string(),
    });
    assert!(what.contains("the agent cannot be reached") && fix.contains("docker compose ps"));
    let (what, fix) = explain(&CliError::Api {
        code: "http_404".to_string(),
        message: "the server refused the request".to_string(),
    });
    assert!(what.contains("http_404") && fix.contains("older than this hdctl"));
    let (what, fix) = explain(&CliError::Api {
        code: "internal".to_string(),
        message: "boom".to_string(),
    });
    assert_eq!(what, "internal: boom");
    assert!(fix.contains("logs"));
    let (what, _) = explain(&CliError::other("cannot write"));
    assert_eq!(what, "cannot write");
}

#[test]
fn a_hit_counts_only_from_the_invented_chat_and_only_the_expected_message() {
    let russian = &PROBES[0];
    assert_eq!(matching_hit(&page(&[hit(CHAT_ID, 1)]), russian), Some(1));
    assert_eq!(
        matching_hit(&page(&[hit(CHAT_ID, 3), hit(CHAT_ID, 8)]), russian),
        Some(8)
    );
    assert_eq!(matching_hit(&page(&[hit(CHAT_ID, 3)]), russian), None);
    assert_eq!(matching_hit(&page(&[hit(-1001, 1)]), russian), None);
    assert_eq!(matching_hit(&page(&[]), russian), None);
}

#[test]
fn an_answer_passes_with_citations_of_the_chat_and_fails_without_or_with_strangers() {
    let detail = judge_answer(&answer(&[(CHAT_ID, 6), (CHAT_ID, 1)])).expect("a pass");
    assert!(detail.contains("2 citations") && detail.contains("gemini-2.5-flash"));
    let (what, _) = judge_answer(&answer(&[])).expect_err("no citation");
    assert!(what.contains("without citing"));
    let (what, _) = judge_answer(&answer(&[(CHAT_ID, 6), (-1001, 6)])).expect_err("a stranger");
    assert!(what.contains("1 citations point at something other"));
    let (what, _) = judge_answer(&answer(&[(CHAT_ID, 99)])).expect_err("no such message");
    assert!(what.contains("other than the invented chat"));
}

#[test]
fn an_empty_answer_fails_even_with_citations() {
    let mut empty = answer(&[(CHAT_ID, 6)]);
    empty.answer_md = "  ".to_string();
    let (what, _) = judge_answer(&empty).expect_err("empty");
    assert!(what.contains("nothing"));
}

#[test]
fn only_a_gateway_failure_counts_as_a_missing_model() {
    let gateway = CliError::Api {
        code: "upstream".to_string(),
        message: "model gateway: LiteLLM answered 429 Too Many Requests for alias smart"
            .to_string(),
    };
    assert!(
        model_unavailable(&gateway)
            .expect("a skip")
            .contains("hdctl doctor --models")
    );
    for error in [
        CliError::Api {
            code: "upstream".to_string(),
            message: "the answer took longer than 90 s".to_string(),
        },
        CliError::Api {
            code: "upstream".to_string(),
            message: "the embedding service is unavailable".to_string(),
        },
        CliError::Api {
            code: "internal".to_string(),
            message: "model gateway: x".to_string(),
        },
        CliError::Unauthorized("no".to_string()),
    ] {
        assert!(model_unavailable(&error).is_none(), "{error:?}");
    }
}

#[tokio::test]
async fn reaching_the_system_reads_the_status() {
    let world = World::new().await;
    mount_json(&world.api, "GET", "/v1/status", status("up", 0)).await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = reach(&world.env(&client, ModelKey::Present, true)).await;
    assert!(passed(&outcome).contains("2 services"));
}

#[tokio::test]
async fn a_refused_token_stops_at_the_first_step_with_the_token_fix() {
    let world = World::new().await;
    Mock::given(method("GET"))
        .and(path("/v1/status"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({
            "code": "unauthorized", "message": "bad token"
        })))
        .mount(&world.api)
        .await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = reach(&world.env(&client, ModelKey::Present, true)).await;
    let (what, fix) = failure(&outcome);
    assert!(what.contains("refuses the token") && fix.contains("internal_token"));
}

#[tokio::test]
async fn preparing_clears_a_leftover_folder_and_the_index() {
    let world = World::new().await;
    mount_json(&world.api, "POST", "/v1/selfcheck/purge", purged(9)).await;
    crate::check::chat::write(world.archive.path(), UtcSeconds(1_000)).expect("a leftover");
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = prepare(&world.env(&client, ModelKey::Present, true)).await;
    assert!(passed(&outcome).contains("9 rows"));
    assert!(
        !world
            .archive
            .path()
            .join(server_common::selfcheck::folder_name())
            .exists()
    );
}

#[tokio::test]
async fn preparing_a_clean_system_says_nothing_was_left() {
    let world = World::new().await;
    mount_json(&world.api, "POST", "/v1/selfcheck/purge", purged(0)).await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = prepare(&world.env(&client, ModelKey::Present, true)).await;
    assert!(passed(&outcome).contains("nothing was left"));
}

#[tokio::test]
async fn an_older_control_api_without_the_purge_is_named() {
    let world = World::new().await;
    Mock::given(method("POST"))
        .and(path("/v1/selfcheck/purge"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&world.api)
        .await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = prepare(&world.env(&client, ModelKey::Present, true)).await;
    let (_, fix) = failure(&outcome);
    assert!(fix.contains("docker compose up -d --build control-api"));
}

#[tokio::test]
async fn writing_puts_the_chat_into_the_archive_folder() {
    let world = World::new().await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = write(&world.env(&client, ModelKey::Present, true));
    assert!(passed(&outcome).contains("8 messages in 2 parts"));
    assert!(
        world
            .archive
            .path()
            .join(server_common::selfcheck::folder_name())
            .is_dir()
    );
}

#[tokio::test]
async fn an_archive_folder_that_is_not_there_fails_with_where_to_run_it() {
    let world = World::new().await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let mut env = world.env(&client, ModelKey::Present, true);
    let missing = world.archive.path().join("missing");
    env.archive = &missing;
    let outcome = write(&env);
    let (what, fix) = failure(&outcome);
    assert!(what.contains("could not be written") && fix.contains("on the host"));
}

#[tokio::test]
async fn the_index_wait_passes_once_every_message_is_there() {
    let world = World::new().await;
    Mock::given(method("GET"))
        .and(path("/v1/chats"))
        .respond_with(ResponseTemplate::new(200).set_body_json(empty_list()))
        .up_to_n_times(1)
        .mount(&world.api)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/chats"))
        .respond_with(ResponseTemplate::new(200).set_body_json(chat_list(3, false)))
        .up_to_n_times(1)
        .mount(&world.api)
        .await;
    mount_json(&world.api, "GET", "/v1/chats", chat_list(8, false)).await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = index(&world.env(&client, ModelKey::Present, true)).await;
    assert!(passed(&outcome).contains("all 8 messages are indexed"));
}

#[tokio::test]
async fn an_indexer_that_is_down_is_named_when_the_wait_runs_out() {
    let world = World::new().await;
    mount_json(&world.api, "GET", "/v1/chats", empty_list()).await;
    mount_json(&world.api, "GET", "/v1/status", status("down", 0)).await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = index(&world.env(&client, ModelKey::Present, true)).await;
    let (what, fix) = failure(&outcome);
    assert!(
        what.contains("the indexer is down") && what.contains("did not appear"),
        "{what}"
    );
    assert!(fix.contains("docker compose ps indexer"));
}

#[tokio::test]
async fn a_slow_indexer_that_is_up_reports_how_far_it_got() {
    let world = World::new().await;
    mount_json(&world.api, "GET", "/v1/chats", chat_list(5, false)).await;
    mount_json(&world.api, "GET", "/v1/status", status("up", 0)).await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = index(&world.env(&client, ModelKey::Present, true)).await;
    let (what, fix) = failure(&outcome);
    assert!(what.contains("5 of 8 messages were indexed"), "{what}");
    assert!(fix.contains("--wait 300"));
}

#[tokio::test]
async fn a_chat_marked_local_only_is_a_failure_of_its_own() {
    let world = World::new().await;
    mount_json(&world.api, "GET", "/v1/chats", chat_list(8, true)).await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = index(&world.env(&client, ModelKey::Present, true)).await;
    assert!(failure(&outcome).0.contains("local_only"));
}

#[tokio::test]
async fn a_search_passes_when_the_expected_message_comes_back() {
    let world = World::new().await;
    mount_json(
        &world.agent,
        "POST",
        "/v1/tools/search_messages",
        search_answer(&[hit(CHAT_ID, 4)]),
    )
    .await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = search(&world.env(&client, ModelKey::Present, true), &PROBES[1]).await;
    assert!(passed(&outcome).contains("message 4 found"));
}

#[tokio::test]
async fn a_search_that_never_finds_it_names_the_language_and_the_logs() {
    let world = World::new().await;
    mount_json(
        &world.agent,
        "POST",
        "/v1/tools/search_messages",
        search_answer(&[hit(CHAT_ID, 3)]),
    )
    .await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = search(&world.env(&client, ModelKey::Present, true), &PROBES[0]).await;
    let (what, fix) = failure(&outcome);
    assert!(
        what.contains("1 of the chat's messages, not the one expected"),
        "{what}"
    );
    assert!(fix.contains("Russian") && fix.contains("logs --tail 50 indexer agent"));
}

#[tokio::test]
async fn without_the_ai_profile_the_search_and_the_question_are_skipped_untouched() {
    let world = World::new().await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let env = world.env(&client, ModelKey::Present, false);
    assert!(skipped(&search(&env, &PROBES[2]).await).contains("ai profile"));
    assert!(skipped(&ask(&env).await).contains("ai profile"));
    assert!(
        world
            .agent
            .received_requests()
            .await
            .expect("recorded")
            .is_empty()
    );
}

#[tokio::test]
async fn a_missing_model_key_skips_the_question_without_calling_the_agent() {
    let world = World::new().await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = ask(&world.env(&client, ModelKey::Absent, true)).await;
    assert!(skipped(&outcome).contains("no model provider key"));
    assert!(
        world
            .agent
            .received_requests()
            .await
            .expect("recorded")
            .is_empty()
    );
}

#[tokio::test]
async fn the_question_passes_with_a_citation_of_the_chat() {
    let world = World::new().await;
    mount_json(&world.agent, "POST", "/v1/ask", ask_answer(&[(CHAT_ID, 6)])).await;
    let client = client(&world.api.uri(), &world.agent.uri());
    for key in [ModelKey::Present, ModelKey::Unknown] {
        let outcome = ask(&world.env(&client, key, true)).await;
        assert!(passed(&outcome).contains("1 citations"), "{key:?}");
    }
}

#[tokio::test]
async fn a_gateway_that_refuses_skips_the_question_with_its_reason() {
    let world = World::new().await;
    Mock::given(method("POST"))
        .and(path("/v1/ask"))
        .respond_with(ResponseTemplate::new(503).set_body_json(json!({
            "code": "upstream",
            "message": "model gateway: LiteLLM answered 401 Unauthorized for alias smart"
        })))
        .mount(&world.agent)
        .await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = ask(&world.env(&client, ModelKey::Unknown, true)).await;
    let reason = skipped(&outcome);
    assert!(
        reason.contains("model gateway did not answer") && reason.contains("401"),
        "{reason}"
    );
}

#[tokio::test]
async fn an_answer_without_a_citation_is_a_failure_not_a_skip() {
    let world = World::new().await;
    mount_json(&world.agent, "POST", "/v1/ask", ask_answer(&[])).await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = ask(&world.env(&client, ModelKey::Present, true)).await;
    assert!(failure(&outcome).0.contains("without citing"));
}

#[tokio::test]
async fn an_agent_that_cannot_be_reached_is_a_failure() {
    let world = World::new().await;
    let client = client(&world.api.uri(), "http://127.0.0.1:1");
    let outcome = ask(&world.env(&client, ModelKey::Present, true)).await;
    assert!(failure(&outcome).0.contains("cannot be reached"));
}

#[tokio::test]
async fn cleaning_up_removes_the_folder_purges_twice_and_checks_the_library() {
    let world = World::new().await;
    crate::check::chat::write(world.archive.path(), UtcSeconds(1_000)).expect("a chat");
    Mock::given(method("POST"))
        .and(path("/v1/selfcheck/purge"))
        .respond_with(ResponseTemplate::new(200).set_body_json(purged(8)))
        .up_to_n_times(1)
        .mount(&world.api)
        .await;
    mount_json(&world.api, "POST", "/v1/selfcheck/purge", purged(0)).await;
    mount_json(&world.api, "GET", "/v1/status", status("up", 0)).await;
    mount_json(&world.api, "GET", "/v1/chats", empty_list()).await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = cleanup(&world.env(&client, ModelKey::Present, true)).await;
    assert!(passed(&outcome).contains("8 rows are gone"), "{outcome:?}");
    assert!(
        !world
            .archive
            .path()
            .join(server_common::selfcheck::folder_name())
            .exists()
    );
    let purges = world
        .api
        .received_requests()
        .await
        .expect("recorded")
        .iter()
        .filter(|request| request.url.path() == "/v1/selfcheck/purge")
        .count();
    assert_eq!(purges, 2);
}

#[tokio::test]
async fn rows_that_keep_coming_back_are_a_failure_with_the_rerun_fix() {
    let world = World::new().await;
    mount_json(&world.api, "POST", "/v1/selfcheck/purge", purged(3)).await;
    mount_json(&world.api, "GET", "/v1/status", status("up", 0)).await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = cleanup(&world.env(&client, ModelKey::Present, true)).await;
    let (what, fix) = failure(&outcome);
    assert!(what.contains("kept appearing"), "{what}");
    assert!(fix.contains("run hdctl check again"));
}

#[tokio::test]
async fn a_chat_still_listed_after_the_purge_is_a_failure() {
    let world = World::new().await;
    mount_json(&world.api, "POST", "/v1/selfcheck/purge", purged(0)).await;
    mount_json(&world.api, "GET", "/v1/status", status("up", 0)).await;
    mount_json(&world.api, "GET", "/v1/chats", chat_list(8, false)).await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = cleanup(&world.env(&client, ModelKey::Present, true)).await;
    assert!(failure(&outcome).0.contains("still shows in the library"));
}

#[tokio::test]
async fn busy_queues_are_said_and_do_not_stop_the_cleanup() {
    let world = World::new().await;
    mount_json(&world.api, "POST", "/v1/selfcheck/purge", purged(0)).await;
    mount_json(&world.api, "GET", "/v1/status", status("up", 5)).await;
    mount_json(&world.api, "GET", "/v1/chats", empty_list()).await;
    let client = client(&world.api.uri(), &world.agent.uri());
    let outcome = cleanup(&world.env(&client, ModelKey::Present, true)).await;
    assert!(passed(&outcome).contains("still busy"), "{outcome:?}");
}
