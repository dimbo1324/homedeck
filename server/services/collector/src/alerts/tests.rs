use homedeck_telegram::{DiskView, Level, ServiceEvent};

use super::*;

fn notice(chat_id: Option<i64>, title: &'static str, message: &str) -> ServiceEvent {
    ServiceEvent::Notification {
        level: Level::Warning,
        chat_id,
        title,
        message: message.to_string(),
    }
}

fn candidate(code: &'static str, chat_id: Option<i64>, cooldown: Duration) -> Candidate {
    Candidate {
        level: AlertLevel::Warning,
        code,
        chat_id,
        message: String::new(),
        cooldown,
    }
}

#[test]
fn a_flood_wait_alerts_only_above_ten_minutes() {
    let at = |seconds: u32| {
        classify(&notice(
            Some(-100),
            "flood_wait",
            &format!("Telegram asked to wait {seconds} s; this chat sleeps"),
        ))
    };
    assert!(at(0).is_none());
    assert!(at(90).is_none());
    assert!(
        at(600).is_none(),
        "ten minutes exactly is not longer than ten minutes"
    );
    let alert = at(601).unwrap();
    assert_eq!(alert.code, "flood_wait");
    assert_eq!(alert.chat_id, Some(-100));
    assert_eq!(alert.level, AlertLevel::Warning);
    assert!(alert.message.contains("chat -100"));
    assert!(alert.message.contains("10 min") || alert.message.contains("min"));
    assert!(at(86_400).is_some());
}

#[test]
fn a_flood_wait_whose_length_cannot_be_read_does_not_alert() {
    assert!(classify(&notice(None, "flood_wait", "something else")).is_none());
    assert!(classify(&notice(None, "flood_wait", "Telegram asked to wait soon")).is_none());
}

#[test]
fn the_wait_is_read_from_the_leading_digits() {
    assert_eq!(wait_seconds("Telegram asked to wait 90 s"), Some(90));
    assert_eq!(wait_seconds("Telegram asked to wait 7"), Some(7));
    assert_eq!(wait_seconds("Telegram asked to wait x"), None);
    assert_eq!(wait_seconds("asked to wait 90 s"), None);
    assert_eq!(wait_seconds("Telegram asked to wait 99999999999 s"), None);
}

#[test]
fn account_wide_limits_and_lost_access_alert() {
    let peer = classify(&notice(None, "peer_flood", "x")).unwrap();
    assert_eq!((peer.code, peer.chat_id), ("flood_wait", None));
    let access = classify(&notice(Some(-7), "no_access", "x")).unwrap();
    assert_eq!((access.code, access.chat_id), ("no_access", Some(-7)));
    assert!(access.message.contains("chat -7"));
    assert_eq!(access.cooldown, Duration::from_secs(6 * 3600));
}

#[test]
fn disk_and_session_notices_map_to_their_codes_and_levels() {
    let stopped = classify(&notice(None, "disk_backfill_stopped", "")).unwrap();
    assert_eq!(
        (stopped.code, stopped.level),
        ("disk_high", AlertLevel::Warning)
    );
    let full = classify(&notice(None, "disk_exhausted", "")).unwrap();
    assert_eq!((full.code, full.level), ("disk_high", AlertLevel::Critical));
    let revoked = classify(&notice(None, "session_revoked", "")).unwrap();
    assert_eq!(
        (revoked.code, revoked.level),
        ("login", AlertLevel::Critical)
    );
}

#[test]
fn history_deleted_for_want_of_space_is_a_warning_that_says_how_much_went() {
    let told = classify(&notice(None, "disk_freed", "freed 12 GB: deleted 5 parts")).unwrap();
    assert_eq!((told.code, told.level), ("disk_freed", AlertLevel::Warning));
    assert!(
        told.message.ends_with("freed 12 GB: deleted 5 parts"),
        "{}",
        told.message
    );
}

#[test]
fn routine_notices_and_logs_do_not_alert() {
    for title in ["trimmed", "anything_else"] {
        assert!(classify(&notice(None, title, "x")).is_none(), "{title}");
    }
    let log = ServiceEvent::Log {
        level: Level::Error,
        component: "worker",
        chat_id: None,
        message: "boom".to_string(),
    };
    assert!(classify(&log).is_none());
}

#[test]
fn login_events_alert_on_problems_and_on_the_ends_of_a_login() {
    let problem = |step, problem| classify(&ServiceEvent::Login { step, problem });
    let wrong = problem(LoginStep::NeedCode, Some("wrong_code")).unwrap();
    assert_eq!(wrong.code, "login");
    assert!(wrong.message.contains("wrong_code"));
    assert_eq!(wrong.level, AlertLevel::Warning);
    assert_eq!(
        problem(LoginStep::Authorized, None).unwrap().level,
        AlertLevel::Info
    );
    assert_eq!(
        problem(LoginStep::NeedPhone, None).unwrap().level,
        AlertLevel::Warning
    );
    assert!(problem(LoginStep::NeedCode, None).is_none());
    assert!(problem(LoginStep::NeedPassword, None).is_none());
}

#[test]
fn a_cooldown_holds_per_code_and_per_chat() {
    let cooldowns = Cooldowns::default();
    let start = Instant::now();
    let hour = Duration::from_secs(3600);
    let a = candidate("no_access", Some(1), hour);
    assert!(cooldowns.allow(&a, start));
    assert!(!cooldowns.allow(&a, start + Duration::from_secs(10)));
    assert!(
        cooldowns.allow(
            &candidate("no_access", Some(2), hour),
            start + Duration::from_secs(10)
        ),
        "another chat has its own cooldown"
    );
    assert!(
        cooldowns.allow(
            &candidate("disk_high", Some(1), hour),
            start + Duration::from_secs(10)
        ),
        "another code has its own cooldown"
    );
    assert!(cooldowns.allow(&a, start + hour), "the cooldown ends");
}

#[test]
fn the_cooldown_of_the_candidate_decides_not_the_first_one_seen() {
    let cooldowns = Cooldowns::default();
    let start = Instant::now();
    let short = candidate("login", None, Duration::from_secs(60));
    assert!(cooldowns.allow(&short, start));
    assert!(!cooldowns.allow(&short, start + Duration::from_secs(59)));
    assert!(cooldowns.allow(&short, start + Duration::from_secs(61)));
}

#[test]
fn the_memory_of_sent_alerts_is_bounded() {
    let cooldowns = Cooldowns::default();
    let start = Instant::now();
    for chat in 0..(MAX_REMEMBERED as i64 + 10) {
        assert!(cooldowns.allow(
            &candidate("no_access", Some(chat), Duration::from_secs(1)),
            start
        ));
    }
    let later = start + COOLDOWN_NO_ACCESS + Duration::from_secs(1);
    assert!(cooldowns.allow(
        &candidate("no_access", Some(-1), Duration::from_secs(1)),
        later
    ));
    let remembered = cooldowns.sent.lock().unwrap().len();
    assert!(
        remembered <= 2,
        "old entries were pruned, {remembered} left"
    );
}

fn status(state: RunState, disk: Option<(u64, u64)>) -> ServiceStatus {
    let mut status = ServiceStatus::empty(state);
    status.disk = disk.map(|(free, low)| DiskView {
        free_bytes: free,
        low_bytes: low,
        high_bytes: low + 10,
    });
    status
}

#[test]
fn needing_a_login_alerts_once_per_entry_into_the_state() {
    let mut watch = StatusWatch::default();
    let first = watch.observe(&status(RunState::NeedLogin, None));
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].code, "login");
    assert!(watch.observe(&status(RunState::NeedLogin, None)).is_empty());
    assert!(watch.observe(&status(RunState::Running, None)).is_empty());
    assert_eq!(watch.observe(&status(RunState::NeedLogin, None)).len(), 1);
}

#[test]
fn a_disk_below_the_low_watermark_alerts_every_time_and_the_cooldown_throttles() {
    let mut watch = StatusWatch::default();
    assert!(
        watch
            .observe(&status(RunState::Running, Some((100, 50))))
            .is_empty()
    );
    assert!(
        watch
            .observe(&status(RunState::Running, Some((50, 50))))
            .is_empty()
    );
    let low = watch.observe(&status(RunState::Running, Some((49, 50))));
    assert_eq!(low.len(), 1);
    assert_eq!(
        (low[0].code, low[0].level),
        ("disk_high", AlertLevel::Warning)
    );
    assert_eq!(
        watch
            .observe(&status(RunState::Running, Some((1, 50))))
            .len(),
        1
    );
}

#[test]
fn no_alert_text_carries_a_phone_a_code_or_a_password() {
    let secrets = [
        "+598 99 123 456",
        "59899123456",
        "12345",
        "hunter2-password",
    ];
    let events = [
        ServiceEvent::Login {
            step: LoginStep::NeedCode,
            problem: Some("wrong_code"),
        },
        ServiceEvent::Login {
            step: LoginStep::NeedPassword,
            problem: Some("wrong_password"),
        },
        ServiceEvent::Login {
            step: LoginStep::NeedPhone,
            problem: Some("bad_phone"),
        },
        notice(Some(-100), "no_access", "x"),
        notice(None, "session_revoked", "x"),
    ];
    for event in &events {
        let alert = classify(event).unwrap();
        for secret in secrets {
            assert!(!alert.message.contains(secret));
        }
    }
}
