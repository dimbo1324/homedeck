use homedeck_chats::UtcSeconds;
use homedeck_chats::integrity::{CheckIssue, Severity};
use homedeck_telegram::{
    BackfillKind, BackfillView, ChatStatus, DialogInfo, DialogKind, DiskView, LibraryResolution,
    LoginReply, LoginStep, RunState, TelegramError,
};

use super::*;

fn chat() -> ChatStatus {
    ChatStatus {
        chat_id: -1001234567890,
        title: "Example group".to_string(),
        phase: "live".to_string(),
        last_id: 4823,
        records: 1200,
        newest_date: Some(UtcSeconds(1_767_225_600)),
        oldest_date: Some(UtcSeconds(1_700_000_000)),
        paused: true,
        error: Some("flood_wait".to_string()),
        last_contact_at: Some(UtcSeconds(1_767_225_700)),
        last_recheck_at: None,
        backfill: BackfillView {
            kind: BackfillKind::DiskStopped,
            progress: Some(0.5),
            month: Some("2026-11".to_string()),
            retry_at: None,
            detail: None,
        },
        possible_loss_since: Some(UtcSeconds(1_767_000_000)),
    }
}

fn status() -> ServiceStatus {
    ServiceStatus {
        state: RunState::Running,
        chats: vec![chat()],
        disk: Some(DiskView {
            free_bytes: 10,
            low_bytes: 20,
            high_bytes: 30,
        }),
        flood_waits: vec![(-1001, 90), (-1002, 5)],
        warnings: vec!["cloud_synced".to_string()],
        library: vec![LibraryResolution {
            reference: "@example".to_string(),
            status: "found",
            chat_id: Some(-1001),
        }],
        library_synced: true,
    }
}

#[test]
fn a_status_converts_every_field() {
    let wire = status_from(&status());
    assert_eq!(wire.run_state, "running");
    assert!(wire.library_synced);
    assert_eq!(wire.warnings, ["cloud_synced"]);
    let disk = wire.disk.unwrap();
    assert_eq!(
        (disk.free_bytes, disk.low_bytes, disk.high_bytes),
        (10, 20, 30)
    );
    assert_eq!(wire.flood_waits.len(), 2);
    assert_eq!(
        (wire.flood_waits[0].chat_id, wire.flood_waits[0].seconds),
        (-1001, 90)
    );
    assert_eq!(wire.library[0].reference, "@example");
    assert_eq!(wire.library[0].status, "found");
    assert_eq!(wire.library[0].chat_id, Some(-1001));
    let chat = &wire.chats[0];
    assert_eq!(chat.chat_id, -1001234567890);
    assert_eq!(chat.title, "Example group");
    assert_eq!(chat.phase, "live");
    assert_eq!((chat.last_id, chat.records), (4823, 1200));
    assert_eq!(chat.newest_date, Timestamp::from_second(1_767_225_600).ok());
    assert_eq!(chat.oldest_date, Timestamp::from_second(1_700_000_000).ok());
    assert_eq!(
        chat.last_contact_at,
        Timestamp::from_second(1_767_225_700).ok()
    );
    assert_eq!(chat.last_recheck_at, None);
    assert_eq!(
        chat.possible_loss_since,
        Timestamp::from_second(1_767_000_000).ok()
    );
    assert!(chat.paused);
    assert_eq!(chat.error.as_deref(), Some("flood_wait"));
    assert_eq!(chat.backfill_kind, "disk_stopped");
    assert_eq!(chat.backfill_progress, Some(0.5));
}

#[test]
fn every_run_state_keeps_its_word() {
    for (state, word) in [
        (RunState::NotConfigured, "not_configured"),
        (RunState::NeedLogin, "need_login"),
        (RunState::Starting, "starting"),
        (RunState::Paused, "paused"),
        (RunState::Stopping, "stopping"),
        (RunState::Stopped, "stopped"),
        (RunState::Error, "error"),
    ] {
        assert_eq!(status_from(&ServiceStatus::empty(state)).run_state, word);
    }
}

#[test]
fn an_empty_status_converts_to_an_empty_one() {
    let wire = status_from(&ServiceStatus::empty(RunState::NeedLogin));
    assert!(wire.chats.is_empty() && wire.disk.is_none() && wire.library.is_empty());
    assert!(!wire.library_synced);
}

#[test]
fn a_moment_outside_the_timestamp_range_is_dropped_not_fatal() {
    assert!(stamp(i64::MAX).is_none());
    assert_eq!(stamp(0), Some(Timestamp::UNIX_EPOCH));
}

#[test]
fn error_replies_are_clipped() {
    let CollectorReply::Error { code, message } = error_reply("x", "a".repeat(1000)) else {
        panic!("not an error");
    };
    assert_eq!(code, "x");
    assert_eq!(message.chars().count(), 300);
}

#[test]
fn a_telegram_error_keeps_its_code_and_its_text() {
    let CollectorReply::Error { code, message } = telegram_error(&TelegramError::NotRunning) else {
        panic!("not an error");
    };
    assert_eq!(code, "not_running");
    assert_eq!(message, "the service is not running");
}

#[test]
fn simple_replies_map_one_to_one() {
    assert!(matches!(
        reply_from(&CommandReply::Done),
        CollectorReply::Done
    ));
    assert!(matches!(
        reply_from(&CommandReply::Chats(3)),
        CollectorReply::Chats { count: 3 }
    ));
    let trimmed = reply_from(&CommandReply::Trimmed(TrimSummary {
        parts_deleted: 2,
        records_trimmed: 99,
        freed_bytes: 4096,
    }));
    assert!(matches!(
        trimmed,
        CollectorReply::Trimmed {
            parts_deleted: 2,
            records_trimmed: 99,
            freed_bytes: 4096
        }
    ));
}

#[test]
fn a_login_reply_carries_the_step_and_the_problem_word_only() {
    let reply = reply_from(&CommandReply::Login(LoginReply {
        step: LoginStep::NeedPassword,
        problem: Some("wrong_code"),
        wait_seconds: Some(30),
    }));
    let CollectorReply::Login {
        step,
        problem,
        wait_seconds,
    } = reply
    else {
        panic!("not a login reply");
    };
    assert_eq!(step, "password_needed");
    assert_eq!(problem.as_deref(), Some("wrong_code"));
    assert_eq!(wait_seconds, Some(30));
    let ok = reply_from(&CommandReply::Login(LoginReply {
        step: LoginStep::Authorized,
        problem: None,
        wait_seconds: None,
    }));
    assert!(matches!(ok, CollectorReply::Login { problem: None, .. }));
}

#[test]
fn every_login_step_is_a_word_the_front_ends_know() {
    let word = |step| match reply_from(&CommandReply::Login(LoginReply {
        step,
        problem: None,
        wait_seconds: None,
    })) {
        CollectorReply::Login { step, .. } => step,
        _ => panic!("not a login reply"),
    };
    assert_eq!(word(LoginStep::NeedPhone), "failed");
    assert_eq!(word(LoginStep::NeedCode), "code_sent");
    assert_eq!(word(LoginStep::NeedPassword), "password_needed");
    assert_eq!(word(LoginStep::Authorized), "signed_in");
}

#[test]
fn a_repaired_issue_says_so() {
    let issue = CheckIssue {
        chat_id: Some(-100),
        folder: "x_-100".to_string(),
        severity: Severity::Info,
        message: "repaired: a torn last line".to_string(),
    };
    let CollectorReply::Checked { issues } = reply_from(&CommandReply::Checked(vec![issue])) else {
        panic!("not a check reply");
    };
    assert!(issues[0].repaired);
    assert_eq!(issues[0].detail, "repaired: a torn last line");
}

#[test]
fn check_issues_map_severity_and_clip_the_detail() {
    let issue = CheckIssue {
        chat_id: Some(-100),
        folder: "x_-100".to_string(),
        severity: Severity::Warning,
        message: "m".repeat(1000),
    };
    let CollectorReply::Checked { issues } = reply_from(&CommandReply::Checked(vec![issue])) else {
        panic!("not a check reply");
    };
    assert_eq!(issues[0].kind, "warning");
    assert_eq!(issues[0].chat_id, Some(-100));
    assert_eq!(issues[0].detail.chars().count(), 300);
    assert!(!issues[0].repaired);
    assert!(issues[0].part.is_none());
}

#[test]
fn dialogs_the_account_cannot_collect_are_not_offered() {
    let mut left = DialogInfo::new(-1, "Left", DialogKind::Supergroup);
    left.left = true;
    let mut dead = DialogInfo::new(-2, "Dead", DialogKind::BasicGroup);
    dead.deactivated = true;
    let mut moved = DialogInfo::new(-3, "Moved", DialogKind::BasicGroup);
    moved.migrated_to = Some(-1003);
    let mut fine = DialogInfo::new(-1004, "Fine", DialogKind::Channel);
    fine.username = Some("fine".to_string());
    let user = DialogInfo::new(5, "Somebody", DialogKind::Private);
    let bot = DialogInfo::new(6, "Robot", DialogKind::Bot);
    let reply = reply_from(&CommandReply::Dialogs(vec![
        left, dead, moved, fine, user, bot,
    ]));
    let CollectorReply::Dialogs { dialogs } = reply else {
        panic!("not a dialog list");
    };
    let kinds: Vec<(&str, i64)> = dialogs
        .iter()
        .map(|d| (d.kind.as_str(), d.chat_id))
        .collect();
    assert_eq!(kinds, [("channel", -1004), ("user", 5), ("bot", 6)]);
    assert_eq!(dialogs[0].username.as_deref(), Some("fine"));
    assert!(dialogs.iter().all(|d| d.members.is_none()));
}

#[test]
fn every_dialog_kind_has_a_word() {
    for (kind, word) in [
        (DialogKind::BasicGroup, "group"),
        (DialogKind::Supergroup, "supergroup"),
        (DialogKind::Channel, "channel"),
        (DialogKind::Private, "user"),
        (DialogKind::Bot, "bot"),
        (DialogKind::Other, "other"),
    ] {
        assert_eq!(dialog_kind(kind), word);
    }
}
