use std::path::Path;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use homedeck_ai::profile::{DEMO_PROFILE_ID, presets};
use homedeck_chats::archive_settings::{self, ArchiveSettings};
use homedeck_chats::{UtcSeconds, demo};
use homedeck_core::CancellationToken;
use homedeck_knowledge::index::{IndexBuilder, IndexWriter};

use super::run::{check_request, finished_of, spawn_answer};
use super::*;
use crate::dto::{AssistantEventKind, AssistantEventPayload, AssistantFinishedEvent};
use crate::error::{CommandError, code};
use crate::state::RunRegistry;

const PATIENCE: Duration = Duration::from_secs(60);

fn places(dir: &Path) -> Places {
    Places {
        settings_dir: dir.join("settings"),
        data_dir: dir.join("data"),
        desktop: Some(dir.join("desktop")),
    }
}

fn demo_places() -> (tempfile::TempDir, Places) {
    let dir = tempfile::tempdir().expect("tempdir");
    let places = places(dir.path());
    let now = UtcSeconds(homedeck_core::time::unix_timestamp_now());
    demo::write_demo_archive(&archive_settings::demo_root(&places.data_dir), now).expect("demo");
    archive_settings::save(
        &places.settings_dir,
        &ArchiveSettings {
            archive_root: None,
            use_demo: true,
        },
    )
    .expect("settings");
    let active = places.active().expect("active");
    let mut writer = IndexWriter::open(&active.index, &active.archive.root).expect("writer");
    IndexBuilder::new(&mut writer, &active.archive.root)
        .run_pass(now, &CancellationToken::new(), |_| {})
        .expect("indexed");
    (dir, places)
}

type Events = Arc<Mutex<Vec<AssistantEventPayload>>>;

fn ask(
    places: &Places,
    enabled: bool,
    question: &str,
    conversation: Option<String>,
) -> (Events, AssistantFinishedEvent) {
    let request = check_request(question, conversation, None).expect("a valid question");
    let events: Events = Arc::default();
    let sink = Arc::clone(&events);
    let (done, finished) = channel();
    let runs = Arc::new(RunRegistry::default());
    let activity = Arc::new(AssistantActivity::default());
    let run_id = spawn_answer(
        Arc::clone(&runs),
        Arc::clone(&activity),
        places.clone(),
        enabled,
        request,
        move |event| sink.lock().unwrap().push(event),
        move |event| done.send(event).expect("the receiver is alive"),
    )
    .expect("started");
    let event = finished.recv_timeout(PATIENCE).expect("one finished event");
    assert_eq!(event.run_id, run_id);
    assert!(finished.try_recv().is_err(), "one finished event only");
    assert!(!runs.is_running(&run_id));
    assert!(!activity.is_busy());
    (events, event)
}

#[test]
fn assistant_send_emits_deltas_tools_and_one_finished_event() {
    let (_dir, places) = demo_places();
    let (events, finished) = ask(
        &places,
        false,
        "Who is bringing a stove in the last 30 days?",
        None,
    );
    assert!(finished.ok, "{:?}", finished.error);
    let given = finished.answer.expect("an answer");
    assert!(given.text.contains("[c:-1001999000001:"), "{}", given.text);
    assert!(given.citations.iter().all(|c| c.verified));
    let events = events.lock().unwrap();
    assert!(matches!(
        events.first().map(|e| &e.event),
        Some(AssistantEventKind::Started { .. })
    ));
    let kinds: Vec<&str> = events
        .iter()
        .map(|e| match &e.event {
            AssistantEventKind::Started { .. } => "started",
            AssistantEventKind::Delta { .. } => "delta",
            AssistantEventKind::ToolStarted { .. } => "tool_started",
            AssistantEventKind::Tool { .. } => "tool",
            AssistantEventKind::PeriodRequired => "period",
            AssistantEventKind::NoTools => "no_tools",
        })
        .collect();
    let first_tool = kinds
        .iter()
        .position(|k| *k == "tool")
        .expect("a tool step");
    let last_delta = kinds
        .iter()
        .rposition(|k| *k == "delta")
        .expect("streamed text");
    assert!(first_tool < last_delta, "{kinds:?}");
    let streamed: String = events
        .iter()
        .filter_map(|e| match &e.event {
            AssistantEventKind::Delta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        streamed.ends_with(given.text.trim_end().split('\n').next_back().unwrap_or(""))
            || !streamed.is_empty()
    );
}

#[test]
fn a_cloud_profile_is_refused_while_the_switch_is_off_and_nothing_is_stored() {
    let (_dir, places) = demo_places();
    data::select_profile(&places, "groq").unwrap();
    let (_events, finished) = ask(&places, false, "bank in the last 7 days", None);
    assert!(!finished.ok);
    assert_eq!(finished.error_code, Some(code::AI_DISABLED));
    assert!(data::conversations(&places, None).unwrap().is_empty());
}

#[test]
fn a_stored_conversation_reads_back_with_its_steps_and_checked_sources() {
    let (_dir, places) = demo_places();
    let (_, first) = ask(&places, false, "trail report", None);
    let id = first.answer.expect("answer").conversation_id;
    let (_, second) = ask(
        &places,
        false,
        "trail report last 30 days",
        Some(id.clone()),
    );
    assert!(second.ok);
    let view = data::conversation(&places, &id).unwrap();
    assert_eq!(view.turns.len(), 4);
    assert!(view.turns[1].period_required);
    let answer = &view.turns[3];
    assert_eq!(answer.steps.len(), 1);
    assert!(answer.steps[0].hits > 0);
    assert!(!answer.citations.is_empty() && answer.citations.iter().all(|c| c.verified));
    assert_eq!(view.title, "trail report");
    assert_eq!(
        data::conversations(&places, Some("trail")).unwrap().len(),
        1
    );
    assert!(!data::entries(&places, &id).unwrap().is_empty());
}

#[test]
fn deleting_a_conversation_removes_its_sent_log_and_a_bad_id_touches_nothing() {
    let (_dir, places) = demo_places();
    let (_, finished) = ask(&places, false, "trail in the last 7 days", None);
    let id = finished.answer.expect("answer").conversation_id;
    assert!(places.data_dir.join("assistant/sent").join(&id).is_dir());
    data::delete(&places, &id).unwrap();
    assert!(!places.data_dir.join("assistant/sent").join(&id).exists());
    assert!(data::conversations(&places, None).unwrap().is_empty());
    for bad in ["../../settings", "..", "", "a/b", "ZZZZZZZZ"] {
        for result in [
            data::delete(&places, bad).err(),
            data::entries(&places, bad).err(),
            data::conversation(&places, bad).err(),
            data::rename(&places, bad, "x").err(),
        ] {
            assert_eq!(
                result.expect("refused").code,
                Some(code::ASSISTANT_NO_CONVERSATION),
                "{bad}"
            );
        }
    }
}

#[test]
fn every_command_rejects_bad_arguments_before_starting_work() {
    let dir = tempfile::tempdir().unwrap();
    let places = places(dir.path());
    let invalid = |error: CommandError| assert_eq!(error.code, Some(code::ASSISTANT_INVALID));
    invalid(check_request("   ", None, None).unwrap_err());
    invalid(check_request(&"x".repeat(8001), None, None).unwrap_err());
    invalid(check_request("q", None, Some("x".repeat(101))).unwrap_err());
    assert_eq!(
        check_request("q", Some("../x".to_string()), None)
            .unwrap_err()
            .code,
        Some(code::ASSISTANT_NO_CONVERSATION)
    );
    assert_eq!(
        check_request(" q ", None, Some("  ".to_string()))
            .unwrap()
            .pinned_period,
        None
    );
    invalid(data::set_key(&places, "claude", "").unwrap_err());
    invalid(data::set_key(&places, "claude", "line\nbreak").unwrap_err());
    invalid(data::set_key(&places, "claude", &"k".repeat(4097)).unwrap_err());
    invalid(data::set_key(&places, DEMO_PROFILE_ID, "key").unwrap_err());
    assert_eq!(
        data::set_key(&places, "nope", "key").unwrap_err().code,
        Some(code::ASSISTANT_NO_PROFILE)
    );
    invalid(data::delete_profile(&places, DEMO_PROFILE_ID).unwrap_err());
    invalid(data::rename(&places, "0123456789abcdef", &"t".repeat(121)).unwrap_err());
    assert!(!places.settings_dir.join("assistant.json").exists());
}

#[test]
fn profiles_can_be_added_chosen_and_removed_but_the_demo_stays() {
    let dir = tempfile::tempdir().unwrap();
    let places = places(dir.path());
    let mut mine = presets().into_iter().find(|p| p.id == "ollama").unwrap();
    mine.id = "mine".to_string();
    mine.model = "llama".to_string();
    let saved = data::save_profile(&places, mine.clone()).unwrap();
    assert!(saved.profile("mine").is_some());
    assert_eq!(
        data::select_profile(&places, "mine")
            .unwrap()
            .active_profile,
        "mine"
    );
    let status = data::status(&places, false, false).unwrap();
    assert!(
        !status
            .profiles
            .iter()
            .find(|p| p.profile.id == "mine")
            .unwrap()
            .cloud
    );
    assert!(
        status
            .profiles
            .iter()
            .find(|p| p.profile.id == "claude")
            .unwrap()
            .cloud
    );
    let after = data::delete_profile(&places, "mine").unwrap();
    assert!(after.profile("mine").is_none());
    assert_eq!(after.active_profile, DEMO_PROFILE_ID);
    mine.base_url = "http://api.example.org/v1".to_string();
    assert_eq!(
        data::save_profile(&places, mine).unwrap_err().code,
        Some(code::ASSISTANT_BAD_PROFILE)
    );
}

#[test]
fn the_status_never_carries_a_key() {
    let dir = tempfile::tempdir().unwrap();
    let status = data::status(&places(dir.path()), true, false).unwrap();
    let text = serde_json::to_string(&status).unwrap();
    assert!(!text.contains("sk-") && !text.contains("\"key\""));
    assert!(status.enabled);
}

#[test]
fn models_are_not_asked_for_while_the_switch_is_off() {
    let dir = tempfile::tempdir().unwrap();
    let places = places(dir.path());
    let cancel = CancellationToken::new();
    let refused = data::list_models(&places, false, "groq", &cancel).unwrap_err();
    assert_eq!(refused.code, Some(code::AI_DISABLED));
    let claude = data::list_models(&places, false, "claude", &cancel).unwrap();
    assert!(claude.contains(&"claude-sonnet-5-5".to_string()));
    assert_eq!(
        data::list_models(&places, false, "demo", &cancel).unwrap(),
        ["demo"]
    );
}

#[test]
fn one_answer_at_a_time() {
    let activity = AssistantActivity::default();
    assert!(activity.begin("run-1"));
    assert!(!activity.begin("run-2"));
    activity.end("run-2");
    assert!(activity.is_busy());
    activity.end("run-1");
    assert!(activity.begin("run-3"));
}

#[test]
fn a_panic_in_the_answer_becomes_a_finished_event_with_an_error() {
    let panicked =
        std::panic::catch_unwind(|| -> Result<homedeck_assistant::Answer, _> { panic!("boom") });
    let finished = finished_of("run-1", panicked);
    assert!(!finished.ok);
    assert_eq!(finished.error_code, Some(code::STOPPED_UNEXPECTEDLY));
}

#[test]
fn provider_failures_have_codes_the_interface_words() {
    use homedeck_ai::AiError as A;
    let of = |error: homedeck_assistant::AssistantError| CommandError::from(error).code;
    let provider = |error| homedeck_assistant::AssistantError::Provider(error);
    assert_eq!(
        of(provider(A::Status {
            provider: "p".into(),
            status: 401
        })),
        Some(code::ASSISTANT_KEY_REJECTED)
    );
    assert_eq!(
        of(provider(A::RateLimited {
            provider: "p".into(),
            retry_after_secs: 5
        })),
        Some(code::ASSISTANT_RATE_LIMITED)
    );
    assert_eq!(
        of(provider(A::Transport {
            provider: "p".into(),
            kind: "could not connect".into()
        })),
        Some(code::ASSISTANT_UNREACHABLE)
    );
    assert_eq!(
        of(homedeck_assistant::AssistantError::Disabled),
        Some(code::AI_DISABLED)
    );
    assert_eq!(
        of(homedeck_assistant::AssistantError::ConversationTooLong),
        Some(code::ASSISTANT_TOO_LONG)
    );
}
