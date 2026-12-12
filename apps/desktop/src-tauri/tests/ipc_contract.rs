//! The webview contract as the webview sees it: command names, JavaScript argument
//! spellings, rejection shapes and events, through Tauri's own IPC on its mock runtime.
//!
//! Only calls that neither write nor read the user's own settings, history or activity
//! log are made here.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use homedeck_core::config::Config;
use homedeck_desktop::commands::process::{ProcessControl, ResumePolicy};
use homedeck_desktop::commands::{
    autostart, disk, knowledge, process, single_file, system, telegram, transcribe,
};
use homedeck_desktop::state::AppState;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context};
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, Manager, WebviewWindow, WebviewWindowBuilder};

const PATIENCE: Duration = Duration::from_secs(30);
const LOCAL_ORIGIN: &str = if cfg!(any(windows, target_os = "android")) {
    "http://tauri.localhost"
} else {
    "tauri://localhost"
};

fn app() -> (App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let state = AppState {
        // No activity log: a refused action would otherwise be written to the real one.
        processes: std::sync::Arc::new(ProcessControl::new(ResumePolicy::of_host(), || None)),
        ..AppState::default()
    };
    let app = mock_builder()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            system::system_snapshot,
            system::list_processes,
            system::list_ports,
            system::open_local_port,
            process::process_action,
            process::kill_process_tree,
            process::process_is_running,
            process::managed_processes,
            autostart::list_autostart,
            autostart::set_autostart_enabled,
            disk::list_volumes,
            disk::start_disk_scan,
            disk::cancel_disk_scan,
            single_file::plan_single_file,
            single_file::copy_single_file,
            single_file::start_single_file_export,
            single_file::cancel_single_file_export,
            transcribe::run::cancel_transcribe_run,
            transcribe::run::start_transcription,
            transcribe::transcribe_plan,
            telegram::telegram_archive_status,
            telegram::telegram_set_archive,
            telegram::telegram_check,
            telegram::telegram_export_json,
            telegram::link::open_telegram_link,
            knowledge::knowledge_status,
            knowledge::knowledge_search,
            knowledge::knowledge_context,
            knowledge::knowledge_resolve_period,
            knowledge::knowledge_rebuild_index,
        ])
        .build(mock_context(tauri::test::noop_assets()))
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    (app, window)
}

fn invoke(window: &WebviewWindow<MockRuntime>, command: &str, args: Value) -> Result<Value, Value> {
    get_ipc_response(
        window,
        InvokeRequest {
            cmd: command.to_string(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: LOCAL_ORIGIN.parse().unwrap(),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .map(|body| body.deserialize::<Value>().unwrap())
}

fn ok(window: &WebviewWindow<MockRuntime>, command: &str, args: Value) -> Value {
    invoke(window, command, args).unwrap_or_else(|error| panic!("{command}: {error}"))
}

fn events(app: &App<MockRuntime>, name: &str) -> Receiver<Value> {
    let (sender, receiver) = channel();
    app.listen_any(name, move |event| {
        let _ = sender.send(serde_json::from_str(event.payload()).unwrap());
    });
    receiver
}

#[test]
fn the_read_commands_answer_under_their_contract_names() {
    let (_app, window) = app();

    let snapshot = ok(&window, "system_snapshot", json!({}));
    assert!(snapshot["processes"].is_array() && snapshot["ports"].is_array());
    assert!(snapshot["logical_cpus"].is_u64());
    let processes = ok(&window, "list_processes", json!({}));
    assert!(processes[0].get("cpu_percent").is_some());
    assert!(ok(&window, "list_ports", json!({})).is_array());
    assert_eq!(ok(&window, "managed_processes", json!({})), json!([]));
    assert!(ok(&window, "list_autostart", json!({})).is_array());
    assert!(ok(&window, "list_volumes", json!({}))[0]["mount_point"].is_string());
}

#[test]
fn process_commands_take_camel_case_identities_and_reject_with_a_code() {
    let (_app, window) = app();
    let own = std::process::id();
    let started = ok(&window, "list_processes", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .find(|process| process["pid"] == own)
        .and_then(|process| process["started_at_ms"].as_u64())
        .expect("this process is listed with its start time");

    let running = ok(
        &window,
        "process_is_running",
        json!({ "pid": own, "startedAtMs": started }),
    );
    assert_eq!(running, json!(true));

    // This process is homedeck's own here, so both are refused before anything happens.
    // Run as administrator, as on a hosted Windows runner, elevation is refused first.
    let elevated = homedeck_system::is_elevated();
    let own_refusal = if elevated { "elevated" } else { "protected" };
    for (command, args) in [
        (
            "process_action",
            json!({ "pid": own, "startedAtMs": started, "action": "suspend" }),
        ),
        (
            "kill_process_tree",
            json!({ "pid": own, "startedAtMs": started }),
        ),
    ] {
        let error = invoke(&window, command, args).unwrap_err();
        assert_eq!(error["code"], own_refusal, "{command}: {error}");
        assert!(error["message"].is_string());
        assert_eq!(error.as_object().unwrap().len(), 2);
    }
    let stale = invoke(
        &window,
        "process_action",
        json!({ "pid": own, "startedAtMs": started + 1, "action": "lower_priority" }),
    )
    .unwrap_err();
    let stale_refusal = if elevated {
        "elevated"
    } else {
        "identity_changed"
    };
    assert_eq!(stale["code"], stale_refusal, "{stale}");
}

#[test]
fn a_port_outside_the_range_is_rejected_with_a_message() {
    let (_app, window) = app();
    let error = invoke(&window, "open_local_port", json!({ "port": 0 })).unwrap_err();
    assert!(error["message"].as_str().unwrap().contains("port number"));
}

#[test]
fn a_disk_scan_returns_its_id_and_reports_through_events() {
    let (app, window) = app();
    let finished = events(&app, "disk:finished");
    let progress = events(&app, "disk:progress");
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("a.txt"), "abc").unwrap();

    let run_id = ok(&window, "start_disk_scan", json!({ "root": folder.path() }));

    let payload = finished.recv_timeout(PATIENCE).unwrap();
    assert_eq!(payload["run_id"], run_id);
    assert_eq!(payload["ok"], true);
    assert_eq!(payload["report"]["total_bytes"], 3);
    assert_eq!(progress.recv_timeout(PATIENCE).unwrap()["files_seen"], 1);
    ok(&window, "cancel_disk_scan", json!({ "runId": run_id }));
}

#[test]
fn the_single_file_commands_take_the_request_object() {
    let (_app, window) = app();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("main.rs"), "fn main() {}\n").unwrap();
    let request = json!({
        "projectRoot": project.path(),
        "config": Config::default(),
        "options": {
            "format": "md",
            "path_style": "relative",
            "safety_mode": "safe",
            "include_tree": false,
            "split_max_tokens": null,
            "scope": "all",
            "file_overrides": {}
        }
    });

    let plan = ok(&window, "plan_single_file", request.clone());
    assert_eq!(plan["files"][0]["relative_path"], "main.rs");
    assert_eq!(plan["parts"], 1);
    let copied = ok(&window, "copy_single_file", request.clone());
    assert!(copied["text"].as_str().unwrap().contains("fn main() {}"));
    assert_eq!(copied["bytes"], plan["total_bytes"]);

    // A refused destination shows the arguments arrived, without starting a run (which
    // would write the real activity log).
    let mut start = request;
    start["outputPath"] = json!("relative.md");
    let error = invoke(&window, "start_single_file_export", start).unwrap_err();
    assert!(
        error["message"].as_str().unwrap().contains("absolute"),
        "{error}"
    );
    ok(
        &window,
        "cancel_single_file_export",
        json!({ "runId": "run-unknown" }),
    );
}

#[test]
fn a_stale_autostart_reference_is_refused_with_a_code() {
    let (_app, window) = app();
    let refusal = invoke(
        &window,
        "set_autostart_enabled",
        json!({
            "entryRef": { "source": "registry_run", "scope": "user", "fingerprint": "no-such-entry" },
            "enabled": false,
        }),
    )
    .unwrap_err();
    let code = refusal["code"].as_str().unwrap();
    assert!(
        ["changed", "elevated", "unsupported"].contains(&code),
        "{refusal}"
    );
}

#[test]
fn a_transcription_run_is_cancelled_by_its_camel_case_run_id() {
    let (_app, window) = app();
    assert_eq!(
        ok(
            &window,
            "cancel_transcribe_run",
            json!({ "runId": "run-404" })
        ),
        Value::Null
    );
    assert!(invoke(&window, "cancel_transcribe_run", json!({})).is_err());
}

fn relative_destination_options() -> Value {
    let options = homedeck_transcribe::TranscribeOptions {
        inputs: vec![std::env::temp_dir().join("talk.mp3")],
        language: "ru".to_string(),
        destination: Some("relative".into()),
        ..Default::default()
    };
    serde_json::to_value(options).unwrap()
}

#[test]
fn a_transcription_with_a_relative_destination_is_refused_before_anything_starts() {
    let (_app, window) = app();
    for command in ["start_transcription", "transcribe_plan"] {
        let error = invoke(
            &window,
            command,
            json!({ "options": relative_destination_options() }),
        )
        .unwrap_err();
        assert_eq!(error["code"], "not_absolute", "{command}: {error}");
        assert!(error["message"].as_str().unwrap().contains("absolute"));
        assert_eq!(error.as_object().unwrap().len(), 2);
    }
}

#[test]
fn transcription_commands_reject_arguments_in_the_wrong_shape() {
    let (_app, window) = app();
    for command in ["start_transcription", "transcribe_plan"] {
        assert!(invoke(&window, command, json!({})).is_err(), "{command}");
        assert!(
            invoke(&window, command, json!({ "options": "nope" })).is_err(),
            "{command}"
        );
    }
}

fn manifest_file(relative: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn the_frontend_client_calls_only_registered_transcription_commands() {
    let client = manifest_file("../ui/src/api/client/transcribe.ts");
    let registered = manifest_file("src/lib.rs");
    let mut called = Vec::new();
    for part in client.split("call(\"").skip(1) {
        let name = part.split('"').next().unwrap();
        called.push(name.to_string());
        assert!(
            registered.contains(&format!("::{name},")),
            "{name} is called by the frontend but not registered"
        );
    }
    for expected in [
        "transcribe_load_settings",
        "transcribe_save_settings",
        "transcribe_status",
        "transcribe_discover",
        "transcribe_plan",
        "start_transcription",
        "cancel_transcribe_run",
        "start_model_comparison",
        "check_transcribe_updates",
        "start_transcribe_update",
        "rollback_transcribe_component",
        "add_local_transcribe_model",
        "remove_local_transcribe_model",
    ] {
        assert!(called.iter().any(|name| name == expected), "{expected}");
    }
}

#[test]
fn the_transcription_events_carry_the_names_the_frontend_listens_to() {
    let client = manifest_file("../ui/src/api/client/transcribe.ts");
    let names = [
        (transcribe::EVENT, "transcribe:event"),
        (transcribe::RESOURCES_EVENT, "transcribe:resources"),
        (transcribe::FINISHED_EVENT, "transcribe:finished"),
        (transcribe::COMPARE_EVENT, "transcribe:compare"),
        (
            transcribe::COMPARE_FINISHED_EVENT,
            "transcribe:compare-finished",
        ),
        (transcribe::UPDATE_EVENT, "transcribe:update"),
        (
            transcribe::UPDATE_FINISHED_EVENT,
            "transcribe:update-finished",
        ),
    ];
    for (constant, expected) in names {
        assert_eq!(constant, expected);
        assert!(client.contains(&format!("\"{expected}\"")), "{expected}");
    }
}

#[test]
fn a_transcription_run_reports_through_the_finished_event_with_its_run_id() {
    use homedeck_desktop::state::{RunRegistry, TranscribeActivity};
    use std::sync::Arc;

    let (sender, receiver) = channel();
    let runs = Arc::new(RunRegistry::default());
    let activity = Arc::new(TranscribeActivity::default());
    let destination = tempfile::tempdir().unwrap();
    let run_id = transcribe::spawn_transcription(
        runs,
        activity,
        homedeck_transcribe::TranscribeOptions {
            language: "ru".to_string(),
            destination: Some(destination.path().to_path_buf()),
            ..Default::default()
        },
        Default::default(),
        Duration::from_millis(50),
        |_| {},
        |_| {},
        move |event| sender.send(serde_json::to_value(event).unwrap()).unwrap(),
    )
    .unwrap();
    let payload = receiver.recv_timeout(PATIENCE).unwrap();
    assert_eq!(payload["run_id"], run_id);
    assert_eq!(payload["ok"], false);
    assert_eq!(payload["cancelled"], false);
    assert_eq!(payload["error_code"], "no_inputs");
    assert!(payload["error"].is_string());
    assert!(payload["result"].is_null());
}

#[test]
fn every_command_rejects_bad_arguments_before_starting_work() {
    let (app, window) = app();
    let refused = |command: &str, args: Value, code: &str| {
        let error = invoke(&window, command, args.clone()).unwrap_err();
        assert_eq!(error["code"], code, "{command} {args}: {error}");
        assert!(error["message"].is_string());
        assert_eq!(error.as_object().unwrap().len(), 2, "{error}");
    };
    let search = |query: &str, limit: u64, offset: u64| json!({ "query": query, "filters": {}, "sort": "newest", "limit": limit, "offset": offset });

    refused("knowledge_search", search("bank", 0, 0), "query_invalid");
    refused("knowledge_search", search("bank", 101, 0), "query_invalid");
    refused(
        "knowledge_search",
        search("bank", 10, 10_001),
        "query_invalid",
    );
    refused("knowledge_search", search("", 10, 0), "query_invalid");
    refused(
        "knowledge_search",
        search(&"a".repeat(2001), 10, 0),
        "query_invalid",
    );
    refused(
        "knowledge_search",
        search("a \"bank", 10, 0),
        "query_invalid",
    );
    refused(
        "knowledge_search",
        json!({ "query": "x", "filters": { "chat": "c".repeat(201) }, "sort": "newest", "limit": 5, "offset": 0 }),
        "query_invalid",
    );
    refused(
        "knowledge_context",
        json!({ "chatId": -1, "msgId": 1, "before": 101, "after": 0 }),
        "query_invalid",
    );
    refused(
        "knowledge_resolve_period",
        json!({ "text": "  " }),
        "period_unrecognized",
    );
    refused(
        "telegram_set_archive",
        json!({ "choice": { "kind": "path", "path": " " } }),
        "no_folder",
    );
    refused(
        "open_telegram_link",
        json!({ "url": "https://evil.com/a_user/1" }),
        "bad_telegram_link",
    );
    refused(
        "open_telegram_link",
        json!({ "url": "javascript:alert(1)" }),
        "bad_telegram_link",
    );

    let mistyped = invoke(&window, "knowledge_search", json!({ "query": "x" })).unwrap_err();
    assert!(
        mistyped.is_string(),
        "a missing argument is refused by the IPC layer: {mistyped}"
    );
    assert!(
        !app.state::<AppState>().knowledge.is_running(),
        "no indexer was started by a refused call"
    );
}

#[test]
fn the_search_event_carries_the_name_the_frontend_listens_to() {
    assert_eq!(knowledge::INDEX_EVENT, "knowledge:index");
    let client = manifest_file("../ui/src/api/client/knowledge.ts");
    assert!(client.contains("\"knowledge:index\""));
}
