use homedeck_ai::chat::{Block, ChatRequest, Role};
use homedeck_ai::error::AiError;
use homedeck_ai::profile::{ProviderProfile, ToolSupport, presets};
use homedeck_ai::tools::{SourceRef, ToolOutput};
use homedeck_core::CancellationToken;
use serde_json::json;

use super::fakes::{FakeProvider, FakeToolBox, Step, call, calls, hits, text};
use super::{BUDGET_NOTE, ROUND_NOTE};
use crate::agent::{Answer, Environment, Event, Question, answer};
use crate::error::AssistantError;
use crate::settings::AssistantSettings;
use crate::store::sent_log::SentLog;
use crate::store::{ConversationStore, TurnRole, TurnStatus};

const KEY: &str = "sk-fixture-key-not-real";
const NOW: i64 = 1_797_009_000;

struct Fixture {
    _dir: tempfile::TempDir,
    store: ConversationStore,
    sent: SentLog,
    settings: AssistantSettings,
    profile: ProviderProfile,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let profile = presets().into_iter().find(|p| p.id == "claude").unwrap();
    Fixture {
        store: ConversationStore::open_in_memory().unwrap(),
        sent: SentLog::new(dir.path().join("sent")),
        settings: AssistantSettings::default(),
        profile,
        _dir: dir,
    }
}

struct Opts<'a> {
    conversation: Option<&'a str>,
    key: Option<&'a str>,
    enabled: bool,
    cancel: Option<&'a CancellationToken>,
    pinned: Option<&'a str>,
}

impl Default for Opts<'_> {
    fn default() -> Self {
        Self {
            conversation: None,
            key: Some(KEY),
            enabled: true,
            cancel: None,
            pinned: None,
        }
    }
}

struct Outcome {
    result: Result<Answer, AssistantError>,
    events: Vec<Event>,
}

impl Fixture {
    fn ask_with(
        &self,
        provider: &FakeProvider,
        toolbox: &FakeToolBox,
        text: &str,
        opts: Opts<'_>,
    ) -> Outcome {
        let fallback = CancellationToken::new();
        let cancel = opts.cancel.unwrap_or(&fallback);
        let env = Environment {
            provider,
            toolbox,
            store: &self.store,
            sent_log: &self.sent,
            settings: &self.settings,
            profile: &self.profile,
            enabled: opts.enabled,
            key: opts.key,
        };
        let mut events = Vec::new();
        let result = answer(
            &env,
            &Question {
                conversation: opts.conversation,
                text,
                pinned_period: opts.pinned,
                now_unix: NOW,
            },
            cancel,
            &mut |event| events.push(event),
        );
        Outcome { result, events }
    }

    fn ask(&self, provider: &FakeProvider, toolbox: &FakeToolBox, text: &str) -> Outcome {
        self.ask_with(provider, toolbox, text, Opts::default())
    }
}

fn search(query: &str) -> serde_json::Value {
    json!({ "query": query, "period": "7d" })
}

fn tool_result(request: &ChatRequest) -> (String, bool) {
    let last = request.messages.last().unwrap();
    assert_eq!(last.role, Role::User);
    match &last.blocks[0] {
        Block::ToolResult {
            content, is_error, ..
        } => (content.clone(), *is_error),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_question_that_needs_no_tools_returns_the_text() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![text("Hello there.")]);
    let toolbox = FakeToolBox::finding();
    let outcome = fx.ask(&provider, &toolbox, "Hi?");
    let answer = outcome.result.unwrap();
    assert_eq!(answer.text, "Hello there.");
    assert_eq!(provider.calls(), 1);
    assert_eq!(toolbox.call_count(), 0);
    assert!(
        outcome
            .events
            .contains(&Event::Delta("Hello there.".to_string()))
    );
    assert!(matches!(outcome.events[0], Event::Started { .. }));
    assert_eq!((answer.input_tokens, answer.output_tokens), (10, 5));
    let turns = fx.store.turns(&answer.conversation_id).unwrap();
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[1].role, TurnRole::Assistant);
}

#[test]
fn a_tool_call_is_executed_and_its_result_sent_back() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![
        call("c1", "search_messages", search("bank")),
        text("They discuss fees [c:-100:1]."),
    ]);
    let toolbox = FakeToolBox::finding();
    let answer = fx
        .ask(&provider, &toolbox, "Banks last week?")
        .result
        .unwrap();
    assert_eq!(provider.calls(), 2);
    assert_eq!(toolbox.call_count(), 1);
    let (content, is_error) = tool_result(&provider.request(1));
    assert!(!is_error && content.contains("[c:-100:1]"));
    assert_eq!(answer.steps.len(), 1);
    assert_eq!(answer.steps[0].hits, 2);
    assert!(answer.citations[0].verified);
    assert!(!provider.request(0).tools.is_empty());
}

#[test]
fn invalid_arguments_return_a_tool_error_and_the_model_can_retry() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![
        call(
            "c1",
            "search_messages",
            json!({ "query": "bank", "limit": 999 }),
        ),
        call("c2", "search_messages", search("bank")),
        text("Done."),
    ]);
    let toolbox = FakeToolBox::finding();
    fx.ask(&provider, &toolbox, "q").result.unwrap();
    let (content, is_error) = tool_result(&provider.request(1));
    assert!(
        is_error && content.contains("above the maximum"),
        "{content}"
    );
    assert_eq!(toolbox.call_count(), 1);
}

#[test]
fn arguments_that_were_not_json_are_a_tool_error() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![
        call("c1", "search_messages", json!("{oops")),
        text("Sorry."),
    ]);
    let toolbox = FakeToolBox::finding();
    fx.ask(&provider, &toolbox, "q").result.unwrap();
    let (content, is_error) = tool_result(&provider.request(1));
    assert!(is_error && content.contains("not JSON"));
    assert_eq!(toolbox.call_count(), 0);
}

#[test]
fn an_unknown_tool_name_returns_a_tool_error() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![call("c1", "delete_all", json!({})), text("No.")]);
    let toolbox = FakeToolBox::finding();
    fx.ask(&provider, &toolbox, "q").result.unwrap();
    let (content, is_error) = tool_result(&provider.request(1));
    assert!(is_error && content.contains("unknown tool") && content.contains("search_messages"));
    assert_eq!(toolbox.call_count(), 0);
}

#[test]
fn identical_calls_in_one_conversation_reuse_the_result() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![
        call("c1", "search_messages", search("bank")),
        call("c2", "search_messages", search("bank")),
        text("Done."),
    ]);
    let toolbox = FakeToolBox::finding();
    fx.ask(&provider, &toolbox, "q").result.unwrap();
    assert_eq!(toolbox.call_count(), 1);
    assert!(
        tool_result(&provider.request(2))
            .0
            .contains("same call was made before")
    );
}

#[test]
fn calls_beyond_the_per_round_limit_are_answered_with_an_error() {
    let mut fx = fixture();
    fx.settings.limits.max_calls_per_round = 1;
    let provider = FakeProvider::with(vec![
        calls(&[
            ("a", "search_messages", search("one")),
            ("b", "search_messages", search("two")),
        ]),
        text("Done."),
    ]);
    let toolbox = FakeToolBox::finding();
    fx.ask(&provider, &toolbox, "q").result.unwrap();
    assert_eq!(toolbox.call_count(), 1);
    let request = provider.request(1);
    let results = &request.messages.last().unwrap().blocks;
    assert!(
        matches!(&results[1], Block::ToolResult { is_error: true, content, .. } if content.contains("skipped"))
    );
}

#[test]
fn the_loop_stops_after_the_round_limit() {
    let mut fx = fixture();
    fx.settings.limits.max_rounds = 2;
    let provider = FakeProvider::with(vec![
        call("c1", "search_messages", search("a")),
        call("c2", "search_messages", search("b")),
        text("Here is what I have."),
    ]);
    let toolbox = FakeToolBox::finding();
    let answer = fx.ask(&provider, &toolbox, "q").result.unwrap();
    assert_eq!(provider.calls(), 3);
    assert!(provider.request(2).tools.is_empty());
    let last = provider.request(2).messages.last().unwrap().clone();
    assert!(last.text().contains(ROUND_NOTE));
    assert_eq!(answer.text, "Here is what I have.");
}

#[test]
fn a_model_that_keeps_calling_tools_is_still_stopped() {
    let mut fx = fixture();
    fx.settings.limits.max_rounds = 1;
    let provider = FakeProvider::with(vec![
        call("c1", "search_messages", search("a")),
        call("c2", "search_messages", search("b")),
    ]);
    let toolbox = FakeToolBox::finding();
    let answer = fx.ask(&provider, &toolbox, "q").result.unwrap();
    assert_eq!(provider.calls(), 2);
    assert_eq!(answer.text, "");
    let turns = fx.store.turns(&answer.conversation_id).unwrap();
    assert!(
        turns
            .last()
            .unwrap()
            .blocks
            .iter()
            .all(|b| matches!(b, Block::Text { .. }))
    );
}

#[test]
fn the_budget_cuts_tool_output_and_says_so() {
    let mut fx = fixture();
    fx.profile.context_tokens = 20_000;
    fx.profile.max_output_tokens = 500;
    let provider = FakeProvider::with(vec![
        calls(&[
            ("a", "search_messages", search("one")),
            ("b", "search_messages", search("two")),
            ("c", "search_messages", search("three")),
        ]),
        text("Partial answer."),
    ]);
    let toolbox = FakeToolBox::answering(|_, _| ToolOutput {
        text: "a long line of results\n".repeat(5000),
        structured: None,
        is_error: false,
        citations: Vec::new(),
    });
    fx.ask(&provider, &toolbox, "q").result.unwrap();
    let second = provider.request(1);
    assert!(second.tools.is_empty());
    let results = &second.messages.last().unwrap().blocks;
    assert!(
        matches!(&results[0], Block::ToolResult { content, .. } if content.contains("[output cut"))
    );
    assert!(matches!(results.last().unwrap(), Block::Text { text } if text == BUDGET_NOTE));
}

fn long_history(fx: &Fixture, exchanges: usize) -> String {
    let id = fx.store.create("old", "claude", "m", NOW - 1000).unwrap();
    for n in 0..exchanges {
        for (role, word) in [
            (TurnRole::User, "question"),
            (TurnRole::Assistant, "answer"),
        ] {
            let body = format!("{word} {n} {}", "padding words ".repeat(150));
            fx.store
                .append_turn(
                    &id,
                    role,
                    &[Block::text(body)],
                    TurnStatus::Ok,
                    (None, None),
                    NOW - 900,
                )
                .unwrap();
        }
    }
    id
}

fn small_window(fx: &mut Fixture) {
    fx.profile.context_tokens = 6000;
    fx.profile.max_output_tokens = 300;
}

#[test]
fn history_is_compacted_when_it_does_not_fit() {
    let mut fx = fixture();
    small_window(&mut fx);
    let id = long_history(&fx, 8);
    let provider = FakeProvider::with(vec![text("Ok.")]);
    let toolbox = FakeToolBox::finding();
    fx.ask_with(
        &provider,
        &toolbox,
        "new question",
        Opts {
            conversation: Some(&id),
            ..Opts::default()
        },
    )
    .result
    .unwrap();
    let sent = provider.request(0).messages;
    assert!(sent.len() < 17, "{}", sent.len());
    assert!(sent[0].text().starts_with("question 0"));
    assert_eq!(sent.last().unwrap().text(), "new question");
}

#[test]
fn a_context_too_long_answer_is_retried_once_after_stronger_compaction() {
    let mut fx = fixture();
    fx.profile.context_tokens = 12_000;
    fx.profile.max_output_tokens = 300;
    let id = long_history(&fx, 6);
    let provider = FakeProvider::with(vec![
        Step::Fail(AiError::ContextTooLong {
            provider: "p".to_string(),
        }),
        text("Ok."),
    ]);
    let toolbox = FakeToolBox::finding();
    let outcome = fx.ask_with(
        &provider,
        &toolbox,
        "q",
        Opts {
            conversation: Some(&id),
            ..Opts::default()
        },
    );
    assert_eq!(outcome.result.unwrap().text, "Ok.");
    assert_eq!(provider.calls(), 2);
    assert!(provider.request(1).messages.len() < provider.request(0).messages.len());

    let provider = FakeProvider::with(vec![
        Step::Fail(AiError::ContextTooLong {
            provider: "p".to_string(),
        }),
        Step::Fail(AiError::ContextTooLong {
            provider: "p".to_string(),
        }),
    ]);
    let outcome = fx.ask_with(
        &provider,
        &toolbox,
        "q",
        Opts {
            conversation: Some(&id),
            ..Opts::default()
        },
    );
    assert!(matches!(
        outcome.result,
        Err(AssistantError::ConversationTooLong)
    ));
    assert_eq!(provider.calls(), 2);
}

#[test]
fn a_history_that_cannot_fit_is_reported_before_any_request() {
    let mut fx = fixture();
    fx.profile.context_tokens = 1000;
    fx.profile.max_output_tokens = 100;
    let id = long_history(&fx, 2);
    let provider = FakeProvider::with(vec![]);
    let toolbox = FakeToolBox::finding();
    let outcome = fx.ask_with(
        &provider,
        &toolbox,
        "q",
        Opts {
            conversation: Some(&id),
            ..Opts::default()
        },
    );
    assert!(matches!(
        outcome.result,
        Err(AssistantError::ConversationTooLong)
    ));
    assert_eq!(provider.calls(), 0);
}

#[test]
fn cancellation_mid_answer_saves_a_cancelled_turn_with_the_text_so_far() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![Step::StreamThenCancel("Half an ans".to_string())]);
    let toolbox = FakeToolBox::finding();
    let answer = fx
        .ask_with(&provider, &toolbox, "q", Opts::default())
        .result
        .unwrap();
    assert!(answer.cancelled);
    assert_eq!(answer.text, "Half an ans");
    let turns = fx.store.turns(&answer.conversation_id).unwrap();
    assert_eq!(turns.last().unwrap().status, TurnStatus::Cancelled);
}

#[test]
fn cancellation_between_rounds_stops_before_the_next_request() {
    let fx = fixture();
    let cancel = CancellationToken::new();
    let token = cancel.clone();
    let toolbox = FakeToolBox::answering(move |_, _| {
        token.cancel();
        hits(-100, &[1])
    });
    let provider = FakeProvider::with(vec![call("c1", "search_messages", search("a"))]);
    let answer = fx
        .ask_with(
            &provider,
            &toolbox,
            "q",
            Opts {
                cancel: Some(&cancel),
                ..Opts::default()
            },
        )
        .result
        .unwrap();
    assert!(answer.cancelled);
    assert_eq!(provider.calls(), 1);
    let again = fx.store.turns(&answer.conversation_id).unwrap();
    assert_eq!(again.last().unwrap().role, TurnRole::Tool);
}

#[test]
fn a_stopped_conversation_can_go_on_with_a_valid_history() {
    let fx = fixture();
    let cancel = CancellationToken::new();
    let token = cancel.clone();
    let toolbox = FakeToolBox::answering(move |_, _| {
        token.cancel();
        hits(-100, &[1])
    });
    let provider = FakeProvider::with(vec![call("c1", "search_messages", search("a"))]);
    let first = fx
        .ask_with(
            &provider,
            &toolbox,
            "q1",
            Opts {
                cancel: Some(&cancel),
                ..Opts::default()
            },
        )
        .result
        .unwrap();
    let provider = FakeProvider::with(vec![text("Fine.")]);
    fx.ask_with(
        &provider,
        &toolbox,
        "q2",
        Opts {
            conversation: Some(&first.conversation_id),
            ..Opts::default()
        },
    )
    .result
    .unwrap();
    let roles: Vec<Role> = provider
        .request(0)
        .messages
        .iter()
        .map(|m| m.role)
        .collect();
    assert!(roles.windows(2).all(|pair| pair[0] != pair[1]), "{roles:?}");
}

#[test]
fn period_required_is_flagged_for_the_interface() {
    let fx = fixture();
    let toolbox = FakeToolBox::answering(|_, _| {
        ToolOutput::error("period_required: say which period to search.")
    });
    let provider = FakeProvider::with(vec![
        call("c1", "search_messages", json!({ "query": "bank" })),
        text("Which period?"),
    ]);
    let outcome = fx.ask(&provider, &toolbox, "q");
    let answer = outcome.result.unwrap();
    assert!(answer.period_required);
    assert!(outcome.events.contains(&Event::PeriodRequired));
}

#[test]
fn a_pinned_period_reaches_every_tool_call() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![
        call("c1", "search_messages", search("a")),
        text("Done."),
    ]);
    let toolbox = FakeToolBox::finding();
    fx.ask_with(
        &provider,
        &toolbox,
        "q",
        Opts {
            pinned: Some("30d"),
            ..Opts::default()
        },
    )
    .result
    .unwrap();
    assert_eq!(*toolbox.contexts.lock().unwrap(), [Some("30d".to_string())]);
}

#[test]
fn citations_returned_by_tools_are_verified_and_others_are_not() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![
        call("c1", "search_messages", search("a")),
        text("Real [c:-100:1], invented [c:-100:99], real again [c:-100:1]."),
        text("Earlier source [c:-100:2], still invented [c:-100:99]."),
    ]);
    let toolbox = FakeToolBox::finding();
    let first = fx.ask(&provider, &toolbox, "q1").result.unwrap();
    let marks: Vec<(i64, bool)> = first
        .citations
        .iter()
        .map(|c| (c.source.msg_id, c.verified))
        .collect();
    assert_eq!(marks, [(1, true), (99, false)]);
    let turn = fx
        .store
        .turns(&first.conversation_id)
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(fx.store.citations(turn.id).unwrap().len(), 2);

    let second = fx
        .ask_with(
            &provider,
            &toolbox,
            "q2",
            Opts {
                conversation: Some(&first.conversation_id),
                ..Opts::default()
            },
        )
        .result
        .unwrap();
    let marks: Vec<(i64, bool)> = second
        .citations
        .iter()
        .map(|c| (c.source.msg_id, c.verified))
        .collect();
    assert_eq!(marks, [(2, true), (99, false)]);
    assert_eq!(toolbox.call_count(), 1);
    assert!(
        fx.store
            .returned_sources(&first.conversation_id)
            .unwrap()
            .contains(&SourceRef {
                chat_id: -100,
                msg_id: 2
            })
    );
}

#[test]
fn the_sent_log_contains_the_exact_body_without_the_key() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![
        call("c1", "search_messages", search("a")),
        text("Done."),
    ]);
    let toolbox = FakeToolBox::finding();
    let answer = fx.ask(&provider, &toolbox, "q").result.unwrap();
    let entries = fx.sent.entries(&answer.conversation_id).unwrap();
    assert_eq!(entries.len(), provider.calls());
    for (index, entry) in entries.iter().enumerate() {
        assert_eq!(entry.request, provider.request(index));
        assert!(!serde_json::to_string(entry).unwrap().contains(KEY));
    }
    assert_eq!(
        *provider.keys.lock().unwrap(),
        vec![Some(KEY.to_string()); 2]
    );
}

#[test]
fn the_sent_log_can_be_switched_off() {
    let mut fx = fixture();
    fx.settings.sent_log.enabled = false;
    let provider = FakeProvider::with(vec![text("Hi.")]);
    let answer = fx
        .ask(&provider, &FakeToolBox::finding(), "q")
        .result
        .unwrap();
    assert!(fx.sent.entries(&answer.conversation_id).unwrap().is_empty());
}

#[test]
fn a_disabled_integration_never_calls_the_provider() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![text("never")]);
    let toolbox = FakeToolBox::finding();
    let outcome = fx.ask_with(
        &provider,
        &toolbox,
        "q",
        Opts {
            enabled: false,
            ..Opts::default()
        },
    );
    assert!(matches!(outcome.result, Err(AssistantError::Disabled)));
    assert_eq!(provider.calls(), 0);
    assert!(fx.store.list(None, 10).unwrap().is_empty());
}

#[test]
fn the_demo_profile_needs_neither_the_switch_nor_a_key() {
    let mut fx = fixture();
    fx.profile = presets().into_iter().find(|p| p.id == "demo").unwrap();
    let provider = FakeProvider::with(vec![text("Hi.")]);
    let outcome = fx.ask_with(
        &provider,
        &FakeToolBox::finding(),
        "q",
        Opts {
            key: None,
            enabled: false,
            ..Opts::default()
        },
    );
    assert_eq!(outcome.result.unwrap().text, "Hi.");
}

#[test]
fn a_missing_key_fails_before_any_request() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![text("never")]);
    let toolbox = FakeToolBox::finding();
    for key in [None, Some("")] {
        let outcome = fx.ask_with(
            &provider,
            &toolbox,
            "q",
            Opts {
                key,
                ..Opts::default()
            },
        );
        assert!(matches!(outcome.result, Err(AssistantError::NoKey { .. })));
    }
    assert_eq!(provider.calls(), 0);
}

#[test]
fn a_local_profile_without_a_key_is_allowed() {
    let mut fx = fixture();
    fx.profile = presets().into_iter().find(|p| p.id == "ollama").unwrap();
    let provider = FakeProvider::with(vec![text("Hi.")]);
    let outcome = fx.ask_with(
        &provider,
        &FakeToolBox::finding(),
        "q",
        Opts {
            key: None,
            ..Opts::default()
        },
    );
    assert!(outcome.result.is_ok());
}

#[test]
fn no_tools_mode_searches_first_and_embeds_material() {
    let mut fx = fixture();
    fx.profile.supports_tools = ToolSupport::No;
    let toolbox = FakeToolBox::answering(|name, arguments| match name {
        "resolve_period" if arguments["text"] == "last week" => ToolOutput {
            text: "period: A – B".to_string(),
            structured: None,
            is_error: false,
            citations: Vec::new(),
        },
        "resolve_period" => ToolOutput::error("not a period"),
        _ => hits(-100, &[1]),
    });
    let provider = FakeProvider::with(vec![text("From the material [c:-100:1].")]);
    let answer = fx
        .ask(&provider, &toolbox, "What about banks last week?")
        .result
        .unwrap();
    let request = provider.request(0);
    assert!(request.tools.is_empty());
    let sent = request.messages.last().unwrap().text();
    assert!(sent.contains("Materials from the archive") && sent.contains("[c:-100:1]"));
    let searched = toolbox
        .calls
        .lock()
        .unwrap()
        .iter()
        .find(|(n, _)| n == "search_messages")
        .cloned()
        .unwrap();
    assert_eq!(
        searched.1,
        json!({ "query": "banks", "period": "last week" })
    );
    assert!(answer.citations[0].verified);
    assert!(answer.events_free());
    let turns = fx.store.turns(&answer.conversation_id).unwrap();
    assert_eq!(
        turns[0].blocks,
        vec![Block::text("What about banks last week?")]
    );
}

impl Answer {
    fn events_free(&self) -> bool {
        self.steps.len() == 1 && self.steps[0].name == "search_messages"
    }
}

#[test]
fn no_tools_mode_asks_for_a_period_when_there_is_none() {
    let mut fx = fixture();
    fx.profile.supports_tools = ToolSupport::No;
    let toolbox = FakeToolBox::answering(|name, _| match name {
        "resolve_period" => ToolOutput::error("not a period"),
        _ => ToolOutput::error("period_required: say which period"),
    });
    let provider = FakeProvider::with(vec![text("Which period?")]);
    let answer = fx
        .ask(&provider, &toolbox, "What about banks?")
        .result
        .unwrap();
    assert!(answer.period_required);
    assert!(
        provider
            .request(0)
            .messages
            .last()
            .unwrap()
            .text()
            .contains("Ask the user which period")
    );
}

#[test]
fn a_model_that_refuses_tools_is_switched_to_no_tools_mode_for_the_answer() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![
        Step::Fail(AiError::ToolsUnsupported {
            provider: "p".to_string(),
        }),
        text("Without tools."),
    ]);
    let toolbox = FakeToolBox::finding();
    let outcome = fx.ask(&provider, &toolbox, "banks 7d");
    let answer = outcome.result.unwrap();
    assert!(answer.tools_unsupported);
    assert!(outcome.events.contains(&Event::NoToolsMode));
    assert!(provider.request(1).tools.is_empty());
    assert!(!provider.request(0).tools.is_empty());
}

#[test]
fn the_conversation_title_is_made_locally() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![text("Ok.")]);
    let answer = fx
        .ask(
            &provider,
            &FakeToolBox::finding(),
            "What changed with the banks in Uruguay over the last week?",
        )
        .result
        .unwrap();
    assert_eq!(provider.calls(), 1);
    let info = fx.store.get(&answer.conversation_id).unwrap();
    assert_eq!(info.title, "What changed with the banks in Uruguay over…");
    let provider = FakeProvider::with(vec![text("Ok.")]);
    let short = fx
        .ask(&provider, &FakeToolBox::finding(), "Rent?")
        .result
        .unwrap();
    assert_eq!(fx.store.get(&short.conversation_id).unwrap().title, "Rent?");
}

#[test]
fn deleting_a_conversation_removes_its_sent_log() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![text("Ok.")]);
    let answer = fx
        .ask(&provider, &FakeToolBox::finding(), "q")
        .result
        .unwrap();
    assert!(!fx.sent.entries(&answer.conversation_id).unwrap().is_empty());
    fx.store.delete(&answer.conversation_id).unwrap();
    fx.sent
        .remove_conversation(&answer.conversation_id)
        .unwrap();
    assert!(fx.sent.entries(&answer.conversation_id).unwrap().is_empty());
}

#[test]
fn a_provider_error_keeps_the_question_and_returns_the_error() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![Step::Fail(AiError::Status {
        provider: "p".to_string(),
        status: 401,
    })]);
    let outcome = fx.ask(&provider, &FakeToolBox::finding(), "q");
    assert!(matches!(
        outcome.result,
        Err(AssistantError::Provider(AiError::Status {
            status: 401,
            ..
        }))
    ));
    let list = fx.store.list(None, 10).unwrap();
    assert_eq!(fx.store.turns(&list[0].id).unwrap().len(), 1);
}

#[test]
fn an_empty_or_huge_question_is_refused_before_anything_is_stored() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![]);
    let toolbox = FakeToolBox::finding();
    for question in ["   ".to_string(), "x".repeat(9000)] {
        assert!(matches!(
            fx.ask(&provider, &toolbox, &question).result,
            Err(AssistantError::Invalid(_))
        ));
    }
    assert!(fx.store.list(None, 10).unwrap().is_empty());
}

#[test]
fn an_unknown_conversation_is_an_error() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![]);
    let outcome = fx.ask_with(
        &provider,
        &FakeToolBox::finding(),
        "q",
        Opts {
            conversation: Some("deadbeefdeadbeef"),
            ..Opts::default()
        },
    );
    assert!(matches!(
        outcome.result,
        Err(AssistantError::NoConversation(_))
    ));
}

#[test]
fn the_request_names_the_aliases_never_the_senders() {
    let fx = fixture();
    let provider = FakeProvider::with(vec![
        call("c1", "search_messages", search("a")),
        text("Done."),
    ]);
    let toolbox = FakeToolBox::finding();
    let answer = fx.ask(&provider, &toolbox, "q").result.unwrap();
    let aliases = fx.store.aliases(&answer.conversation_id).unwrap();
    assert_eq!(aliases.pairs().collect::<Vec<_>>(), [(500, 1)]);
}
