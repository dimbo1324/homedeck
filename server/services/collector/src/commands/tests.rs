use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use server_common::env::ServiceEnv;
use tokio::sync::mpsc;

use super::*;

fn request(json: &str) -> CollectorRequest {
    parse_request(json.as_bytes()).unwrap()
}

fn error_code(reply: &CollectorReply) -> &str {
    match reply {
        CollectorReply::Error { code, .. } => code,
        other => panic!("not an error: {other:?}"),
    }
}

#[test]
fn an_empty_or_blank_body_is_the_default_request() {
    for body in ["", "  \n"] {
        let parsed = parse_request(body.as_bytes()).unwrap();
        assert!(parsed.chat_id.is_none() && !parsed.repair);
    }
}

#[test]
fn a_missing_actor_is_tolerated() {
    assert_eq!(request("{}").actor, "unknown");
    assert_eq!(request(r#"{"actor":"tg:1"}"#).actor, "tg:1");
}

#[test]
fn a_body_that_is_not_a_request_is_refused() {
    for body in [
        "nope",
        "[1]",
        "\"x\"",
        "{\"chat_id\":\"x\"}",
        "{\"percent\":999}",
    ] {
        let reply = parse_request(body.as_bytes()).unwrap_err();
        assert_eq!(error_code(&reply), "bad_request", "{body}");
    }
}

#[test]
fn a_code_keeps_only_its_digits() {
    assert_eq!(digits_only("1 2 3-4.5"), "12345");
    assert_eq!(digits_only("  "), "");
    assert_eq!(digits_only("٣4"), "4", "only ASCII digits");
}

#[test]
fn the_actor_is_reduced_to_a_safe_short_label() {
    let req = request(&format!(
        r#"{{"actor":"tg:12 3\n{{evil}}{}"}}"#,
        "x".repeat(200)
    ));
    let label = actor_of(&req);
    assert!(label.starts_with("tg:123evil"));
    assert_eq!(label.chars().count(), MAX_ACTOR_CHARS);
    assert!(
        label
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-'))
    );
}

#[test]
fn pause_resume_recheck_backfill_and_check_take_their_arguments() {
    assert!(matches!(
        build("pause", request(r#"{"chat_id":-5}"#)),
        Ok(ServiceCommand::Pause { chat: Some(-5) })
    ));
    assert!(matches!(
        build("resume", request("{}")),
        Ok(ServiceCommand::Resume { chat: None })
    ));
    assert!(matches!(
        build("recheck", request(r#"{"chat_id":7,"days":3}"#)),
        Ok(ServiceCommand::Recheck {
            chat: Some(7),
            days: Some(3)
        })
    ));
    assert!(matches!(
        build("backfill_deeper", request("{}")),
        Ok(ServiceCommand::BackfillDeeper { chat: None })
    ));
    assert!(matches!(
        build("check", request(r#"{"repair":true}"#)),
        Ok(ServiceCommand::Check { repair: true })
    ));
    assert!(matches!(
        build("check", request("{}")),
        Ok(ServiceCommand::Check { repair: false })
    ));
    assert!(matches!(
        build("reload_library", request("{}")),
        Ok(ServiceCommand::ReloadLibrary)
    ));
    assert!(matches!(
        build("logout", request("{}")),
        Ok(ServiceCommand::Logout)
    ));
    assert!(matches!(
        build("list_dialogs", request("{}")),
        Ok(ServiceCommand::ListDialogs)
    ));
}

#[test]
fn a_refetch_needs_a_chat() {
    assert!(matches!(
        build("refetch", request(r#"{"chat_id":9}"#)),
        Ok(ServiceCommand::Refetch { chat: 9 })
    ));
    assert_eq!(
        error_code(&build("refetch", request("{}")).unwrap_err()),
        "bad_request"
    );
}

#[test]
fn a_trim_needs_a_percent_between_one_and_a_hundred() {
    assert!(matches!(
        build("trim", request(r#"{"percent":100,"chat_id":4}"#)),
        Ok(ServiceCommand::Trim {
            percent: 100,
            chat: Some(4)
        })
    ));
    assert!(matches!(
        build("trim", request(r#"{"percent":1}"#)),
        Ok(ServiceCommand::Trim {
            percent: 1,
            chat: None
        })
    ));
    for body in ["{}", r#"{"percent":0}"#, r#"{"percent":101}"#] {
        assert_eq!(
            error_code(&build("trim", request(body)).unwrap_err()),
            "bad_request",
            "{body}"
        );
    }
}

#[test]
fn a_login_start_needs_a_phone_of_sane_length() {
    let ok = build("login_start", request(r#"{"phone":"  +598 99 123 456 "}"#));
    assert!(matches!(ok, Ok(ServiceCommand::LoginStart { phone }) if phone == "+598 99 123 456"));
    let long = format!(r#"{{"phone":"{}"}}"#, "9".repeat(MAX_PHONE_CHARS + 1));
    for body in ["{}", r#"{"phone":""}"#, r#"{"phone":"   "}"#, long.as_str()] {
        assert_eq!(
            error_code(&build("login_start", request(body)).unwrap_err()),
            "bad_request"
        );
    }
}

#[test]
fn a_login_code_is_stripped_of_separators_and_checked() {
    let ok = build("login_code", request(r#"{"code":"1 2-3 4 5"}"#));
    assert!(matches!(ok, Ok(ServiceCommand::LoginCode { code }) if code == "12345"));
    let too_long = format!(r#"{{"code":"{}"}}"#, "1".repeat(MAX_CODE_DIGITS + 1));
    for body in [
        "{}",
        r#"{"code":"abc"}"#,
        r#"{"code":""}"#,
        too_long.as_str(),
    ] {
        assert_eq!(
            error_code(&build("login_code", request(body)).unwrap_err()),
            "bad_request"
        );
    }
}

#[test]
fn a_login_password_must_not_be_empty() {
    assert!(matches!(
        build("login_password", request(r#"{"password":"hunter2"}"#)),
        Ok(ServiceCommand::LoginPassword { .. })
    ));
    for body in ["{}", r#"{"password":""}"#] {
        assert_eq!(
            error_code(&build("login_password", request(body)).unwrap_err()),
            "bad_request"
        );
    }
}

#[test]
fn an_unknown_command_is_named_as_such() {
    assert_eq!(
        error_code(&build("explode", request("{}")).unwrap_err()),
        "unknown_command"
    );
}

#[test]
fn a_built_command_never_shows_a_phone_a_code_or_a_password_when_formatted() {
    let phone = build("login_start", request(r#"{"phone":"+59899123456"}"#)).unwrap();
    let code = build("login_code", request(r#"{"code":"98765"}"#)).unwrap();
    let password = build(
        "login_password",
        request(r#"{"password":"hunter2-password"}"#),
    )
    .unwrap();
    let shown = format!("{phone:?} {code:?} {password:?}");
    for secret in ["59899123456", "98765", "hunter2"] {
        assert!(!shown.contains(secret), "{secret}");
    }
}

#[test]
fn bad_argument_replies_never_echo_the_value() {
    let reply = build("login_code", request(r#"{"code":"secret-letters"}"#)).unwrap_err();
    assert!(!format!("{reply:?}").contains("secret-letters"));
    let reply = build("trim", request(r#"{"percent":0}"#)).unwrap_err();
    assert!(format!("{reply:?}").contains("percent"));
}

fn dispatcher() -> Dispatcher {
    let env = ServiceEnv::from_env("collector").unwrap();
    let cache = Arc::new(StatusCache::new());
    let (events, _receiver) = mpsc::unbounded_channel();
    Dispatcher {
        host: Arc::new(Host::new(env, Arc::clone(&cache), events)),
        cache,
    }
}

#[tokio::test]
async fn status_answers_from_the_cache_even_when_nothing_runs() {
    let reply = dispatcher().dispatch("status", b"").await;
    let CollectorReply::Status { status } = reply else {
        panic!("not a status");
    };
    assert_eq!(status.run_state, "starting");
}

#[tokio::test]
async fn a_command_while_the_facade_is_down_says_so_and_a_bad_one_is_refused_first() {
    let dispatcher = dispatcher();
    let reply = dispatcher.dispatch("pause", b"{}").await;
    assert_eq!(error_code(&reply), "not_running");
    let reply = dispatcher.dispatch("refetch", b"{}").await;
    assert_eq!(error_code(&reply), "bad_request");
    let reply = dispatcher.dispatch("pause", b"garbage").await;
    assert_eq!(error_code(&reply), "bad_request");
    let reply = dispatcher.dispatch("nonsense", b"{}").await;
    assert_eq!(error_code(&reply), "unknown_command");
}

#[derive(Default)]
struct Captured(Mutex<Vec<u8>>);

impl server_common::logging::Sink for Captured {
    fn line(&self, line: &[u8]) {
        self.0.lock().unwrap().extend_from_slice(line);
    }
}

#[tokio::test]
async fn running_login_commands_logs_the_command_and_never_the_secrets() {
    use tracing_subscriber::layer::SubscriberExt;

    let captured = Arc::new(Captured::default());
    let layer = server_common::logging::JsonLayer::new(
        "collector",
        captured.clone(),
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    );
    let subscriber = tracing_subscriber::registry().with(layer);
    let _guard = tracing::subscriber::set_default(subscriber);
    let dispatcher = dispatcher();
    for (command, body) in [
        ("login_start", r#"{"phone":"+59899123456","actor":"tg:1"}"#),
        ("login_code", r#"{"code":"9 8 7 6 5","actor":"tg:1"}"#),
        (
            "login_password",
            r#"{"password":"hunter2-password","actor":"cli"}"#,
        ),
    ] {
        let reply = dispatcher.dispatch(command, body.as_bytes()).await;
        assert_eq!(error_code(&reply), "not_running");
        assert!(!format!("{reply:?}").contains("hunter2"));
    }
    let logged = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(
        logged.contains("collector.command")
            && logged.contains("login_start")
            && logged.contains("tg:1")
    );
    assert!(logged.contains("\"outcome\":\"failed\""));
    for secret in ["59899123456", "98765", "9 8 7 6 5", "hunter2"] {
        assert!(!logged.contains(secret), "{secret}");
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_command_server_answers_over_nats() {
    use testcontainers::runners::AsyncRunner;
    use testcontainers_modules::nats::Nats;

    let container = Nats::default().start().await.unwrap();
    let port = container.get_host_port_ipv4(4222).await.unwrap();
    let mut env = ServiceEnv::from_env("collector").unwrap();
    env.nats.url = format!("nats://127.0.0.1:{port}");
    let bus = Bus::connect(&env.nats, "collector-test").await.unwrap();
    let cache = Arc::new(StatusCache::new());
    let (events, _receiver) = mpsc::unbounded_channel();
    let host = Arc::new(Host::new(env, Arc::clone(&cache), events));
    let server = Arc::new(CommandServer::new(bus.clone(), host, cache));
    let cancel = CancellationToken::new();
    let task = tokio::spawn(Arc::clone(&server).run(cancel.clone()));
    tokio::time::sleep(Duration::from_millis(300)).await;

    let reply: CollectorReply = bus
        .request(
            &subjects::ctl_collector("status"),
            &CollectorRequest::default(),
            Duration::from_secs(5),
        )
        .await
        .unwrap();
    assert!(matches!(reply, CollectorReply::Status { .. }));
    let reply: CollectorReply = bus
        .request(
            &subjects::ctl_collector("pause"),
            &CollectorRequest::default(),
            Duration::from_secs(5),
        )
        .await
        .unwrap();
    assert_eq!(error_code(&reply), "not_running");

    cancel.cancel();
    assert!(task.await.unwrap().is_ok());
}

fn dispatcher_over(archive: &Path) -> Dispatcher {
    let mut env = ServiceEnv::from_env("collector").unwrap();
    env.paths.archive = archive.to_path_buf();
    let cache = Arc::new(StatusCache::new());
    let (events, _receiver) = mpsc::unbounded_channel();
    Dispatcher {
        host: Arc::new(Host::new(env, Arc::clone(&cache), events)),
        cache,
    }
}

#[tokio::test]
async fn wiping_the_archive_removes_the_chat_folders_and_keeps_the_root() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("chat_1");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("state.json"), "{}").unwrap();
    let reply = dispatcher_over(dir.path())
        .dispatch(commands::WIPE_ARCHIVE, br#"{"actor":"cli"}"#)
        .await;
    let CollectorReply::Wiped {
        chats,
        files,
        bytes,
    } = reply
    else {
        panic!("not a wipe: {reply:?}");
    };
    assert_eq!((chats, files, bytes), (1, 1, 2));
    assert!(dir.path().is_dir());
    assert!(!folder.exists());
}

#[tokio::test]
async fn wiping_an_archive_that_is_not_there_is_an_empty_wipe() {
    let dir = tempfile::tempdir().unwrap();
    let reply = dispatcher_over(&dir.path().join("none"))
        .dispatch(commands::WIPE_ARCHIVE, b"{}")
        .await;
    assert!(matches!(
        reply,
        CollectorReply::Wiped {
            chats: 0,
            files: 0,
            bytes: 0
        }
    ));
}
