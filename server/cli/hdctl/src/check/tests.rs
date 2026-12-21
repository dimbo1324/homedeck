use std::path::Path;

use homedeck_chats::time::UtcSeconds;
use pretty_assertions::assert_eq;
use serde_json::json;
use server_common::selfcheck::{CHAT_ID, folder_name};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::outcome::{Outcome, Step, Verdict, verdict};
use super::steps::{Env, ModelKey};
use super::{agent_profile_is_on, execute, model_key};
use crate::check::fixtures::{
    ask_answer, chat_list, empty_list, hit, mount_json, purged, quick, search_answer, status,
};
use crate::layout::{Layout, Mode, Vars};
use crate::testkit::client;

const TITLES: [&str; 9] = [
    "Reach the system",
    "Clear the last run",
    "Write the invented chat",
    "Wait for the index",
    "Search in Russian",
    "Search in Spanish",
    "Search in English",
    "Ask the agent",
    "Clean up",
];

struct Stack {
    api: MockServer,
    agent: MockServer,
    archive: tempfile::TempDir,
}

impl Stack {
    async fn healthy() -> Self {
        let stack = Self {
            api: MockServer::start().await,
            agent: MockServer::start().await,
            archive: tempfile::tempdir().expect("an archive"),
        };
        mount_json(&stack.api, "GET", "/v1/status", status("up", 0)).await;
        once(&stack.api, "POST", "/v1/selfcheck/purge", purged(0)).await;
        once(&stack.api, "POST", "/v1/selfcheck/purge", purged(5)).await;
        mount_json(&stack.api, "POST", "/v1/selfcheck/purge", purged(0)).await;
        once(&stack.api, "GET", "/v1/chats", chat_list(8, false)).await;
        mount_json(&stack.api, "GET", "/v1/chats", empty_list()).await;
        for (query, id) in [("комиссия", 1), ("cédula", 4), ("monthly fee", 6)] {
            Mock::given(method("POST"))
                .and(path("/v1/tools/search_messages"))
                .and(wiremock::matchers::body_string_contains(query))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(search_answer(&[hit(CHAT_ID, id)])),
                )
                .mount(&stack.agent)
                .await;
        }
        mount_json(&stack.agent, "POST", "/v1/ask", ask_answer(&[(CHAT_ID, 6)])).await;
        stack
    }

    async fn run(&self, key: ModelKey) -> Vec<Step> {
        let client = client(&self.api.uri(), &self.agent.uri());
        let env = Env {
            client: &client,
            archive: self.archive.path(),
            agent_on: true,
            key,
            timing: quick(),
            now: UtcSeconds::parse("2026-12-21T20:00:00Z").expect("a date"),
        };
        execute(&env).await
    }

    fn folder_exists(&self) -> bool {
        self.archive.path().join(folder_name()).exists()
    }

    async fn purges(&self) -> usize {
        self.api
            .received_requests()
            .await
            .expect("recorded")
            .iter()
            .filter(|request| request.url.path() == "/v1/selfcheck/purge")
            .count()
    }
}

async fn once(server: &MockServer, verb: &str, route: &str, body: serde_json::Value) {
    Mock::given(method(verb))
        .and(path(route))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .up_to_n_times(1)
        .mount(server)
        .await;
}

fn titles(steps: &[Step]) -> Vec<&str> {
    steps.iter().map(|step| step.title.as_str()).collect()
}

fn outcome<'a>(steps: &'a [Step], title: &str) -> &'a Outcome {
    &steps
        .iter()
        .find(|step| step.title == title)
        .expect("a step")
        .outcome
}

#[tokio::test]
async fn a_healthy_stack_passes_every_step_and_leaves_nothing() {
    let stack = Stack::healthy().await;
    let steps = stack.run(ModelKey::Present).await;
    assert_eq!(titles(&steps), TITLES);
    for step in &steps {
        assert!(matches!(step.outcome, Outcome::Passed(_)), "{step:?}");
    }
    assert_eq!(
        verdict(&steps),
        Verdict::AllWorks {
            skipped: Vec::new()
        }
    );
    assert!(!stack.folder_exists());
    assert_eq!(stack.purges().await, 3, "one to clear, two to clean up");
}

#[tokio::test]
async fn a_missing_model_key_skips_only_the_question() {
    let stack = Stack::healthy().await;
    let steps = stack.run(ModelKey::Absent).await;
    assert!(matches!(
        outcome(&steps, "Ask the agent"),
        Outcome::Skipped(_)
    ));
    assert!(matches!(outcome(&steps, "Clean up"), Outcome::Passed(_)));
    let Verdict::AllWorks { skipped } = verdict(&steps) else {
        panic!("a missing key must not break the check");
    };
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].0, "Ask the agent");
    assert!(
        stack
            .agent
            .received_requests()
            .await
            .expect("recorded")
            .iter()
            .all(|request| request.url.path() != "/v1/ask")
    );
}

#[tokio::test]
async fn a_dead_indexer_breaks_at_the_index_and_the_chat_is_still_removed() {
    let stack = Stack {
        api: MockServer::start().await,
        agent: MockServer::start().await,
        archive: tempfile::tempdir().expect("an archive"),
    };
    mount_json(&stack.api, "GET", "/v1/status", status("down", 0)).await;
    mount_json(&stack.api, "POST", "/v1/selfcheck/purge", purged(0)).await;
    mount_json(&stack.api, "GET", "/v1/chats", empty_list()).await;
    let steps = stack.run(ModelKey::Present).await;
    assert!(matches!(
        outcome(&steps, "Write the invented chat"),
        Outcome::Passed(_)
    ));
    assert!(matches!(
        outcome(&steps, "Wait for the index"),
        Outcome::Failed { .. }
    ));
    for later in [
        "Search in Russian",
        "Search in Spanish",
        "Search in English",
        "Ask the agent",
    ] {
        assert!(
            matches!(outcome(&steps, later), Outcome::NotRun(_)),
            "{later}"
        );
    }
    assert!(matches!(outcome(&steps, "Clean up"), Outcome::Passed(_)));
    let Verdict::Broke { step, what, fix } = verdict(&steps) else {
        panic!("the check must say it broke");
    };
    assert_eq!(step, "Wait for the index");
    assert!(what.contains("the indexer is down"), "{what}");
    assert!(fix.contains("docker compose"));
    assert!(
        !stack.folder_exists(),
        "the written chat is removed also after a failure"
    );
    assert!(stack.purges().await >= 3);
}

#[tokio::test]
async fn a_search_that_fails_still_cleans_up() {
    let stack = Stack::healthy().await;
    stack.agent.reset().await;
    mount_json(
        &stack.agent,
        "POST",
        "/v1/tools/search_messages",
        search_answer(&[]),
    )
    .await;
    let steps = stack.run(ModelKey::Present).await;
    assert!(matches!(
        outcome(&steps, "Search in Russian"),
        Outcome::Failed { .. }
    ));
    assert!(matches!(
        outcome(&steps, "Search in Spanish"),
        Outcome::NotRun(_)
    ));
    assert!(matches!(outcome(&steps, "Clean up"), Outcome::Passed(_)));
    assert!(!stack.folder_exists());
}

#[tokio::test]
async fn a_stack_that_cannot_be_reached_writes_nothing_and_has_nothing_to_clean() {
    let archive = tempfile::tempdir().expect("an archive");
    let client = client("http://127.0.0.1:1", "http://127.0.0.1:1");
    let env = Env {
        client: &client,
        archive: archive.path(),
        agent_on: true,
        key: ModelKey::Present,
        timing: quick(),
        now: UtcSeconds::parse("2026-12-21T20:00:00Z").expect("a date"),
    };
    let steps = execute(&env).await;
    assert_eq!(titles(&steps), TITLES);
    assert!(matches!(steps[0].outcome, Outcome::Failed { .. }));
    for step in &steps[1..] {
        assert!(matches!(step.outcome, Outcome::NotRun(_)), "{step:?}");
    }
    assert_eq!(
        std::fs::read_dir(archive.path()).expect("a folder").count(),
        0
    );
    let Verdict::Broke { step, fix, .. } = verdict(&steps) else {
        panic!("the check must say it broke");
    };
    assert_eq!(step, "Reach the system");
    assert!(fix.contains("docker compose ps"));
}

#[tokio::test]
async fn a_failed_write_is_the_break_and_cleanup_still_looks_at_the_folder() {
    let stack = Stack::healthy().await;
    stack.api.reset().await;
    mount_json(&stack.api, "GET", "/v1/status", status("up", 0)).await;
    mount_json(&stack.api, "POST", "/v1/selfcheck/purge", purged(0)).await;
    mount_json(&stack.api, "GET", "/v1/chats", empty_list()).await;
    let client = client(&stack.api.uri(), &stack.agent.uri());
    let missing = stack.archive.path().join("missing");
    let env = Env {
        client: &client,
        archive: &missing,
        agent_on: true,
        key: ModelKey::Present,
        timing: quick(),
        now: UtcSeconds::parse("2026-12-21T20:00:00Z").expect("a date"),
    };
    let steps = execute(&env).await;
    assert!(matches!(
        outcome(&steps, "Write the invented chat"),
        Outcome::Failed { .. }
    ));
    assert!(matches!(
        outcome(&steps, "Wait for the index"),
        Outcome::NotRun(_)
    ));
    assert!(matches!(outcome(&steps, "Clean up"), Outcome::Passed(_)));
}

fn layout(vars: &[(&str, &str)]) -> Layout {
    let vars: Vars = vars
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    Layout::resolve(Mode::Host, vars, None, Path::new("."))
}

#[test]
fn the_agent_is_on_unless_the_profiles_are_known_and_leave_ai_out() {
    assert!(agent_profile_is_on(&layout(&[])));
    assert!(agent_profile_is_on(&layout(&[(
        "COMPOSE_PROFILES",
        "core, ai"
    )])));
    assert!(!agent_profile_is_on(&layout(&[(
        "COMPOSE_PROFILES",
        "core"
    )])));
}

#[test]
fn the_model_key_is_found_in_any_of_the_four_provider_files() {
    let secrets = tempfile::tempdir().expect("a folder");
    let folder = secrets.path().display().to_string();
    let with_secrets = || layout(&[("HOMEDECK_SECRETS", folder.as_str())]);
    assert_eq!(model_key(&layout(&[])), ModelKey::Unknown);
    assert_eq!(model_key(&with_secrets()), ModelKey::Absent);
    std::fs::write(secrets.path().join("groq_api_key.txt"), "  \n").expect("an empty key");
    assert_eq!(model_key(&with_secrets()), ModelKey::Absent);
    std::fs::write(secrets.path().join("groq_api_key.txt"), "a-key\n").expect("a key");
    assert_eq!(model_key(&with_secrets()), ModelKey::Present);
}

#[tokio::test]
async fn the_json_of_a_run_names_every_step() {
    let stack = Stack::healthy().await;
    let steps = stack.run(ModelKey::Present).await;
    let text = super::outcome::json("2026-12-21T20:00:00Z".parse().expect("a time"), &steps)
        .expect("json");
    let value: serde_json::Value = serde_json::from_str(&text).expect("valid");
    assert_eq!(value["ok"], json!(true));
    assert_eq!(
        value["steps"].as_array().expect("steps").len(),
        TITLES.len()
    );
}
