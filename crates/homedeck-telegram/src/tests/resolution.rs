use homedeck_chats::UtcSeconds;
use homedeck_chats::library::ChatEntry;
use homedeck_chats::state::ChatState;

use super::fakes::*;
use crate::gateway::{DialogInfo, DialogKind, InviteCheck};
use crate::resolution::{ResolveStatus, Resolver};

fn entry(reference: &str) -> ChatEntry {
    ChatEntry {
        reference: reference.to_string(),
        name: None,
        enabled: true,
    }
}

fn group(chat_id: i64, title: &str, kind: DialogKind) -> DialogInfo {
    DialogInfo::new(chat_id, title, kind)
}

#[test]
fn a_found_username_is_cached_and_not_resolved_again() {
    run(async {
        let h = harness(|_, _| {});
        let mut dialog = group(-1_001_111_111_111, "Open Group", DialogKind::Supergroup);
        dialog.username = Some("open_group".to_string());
        h.gateway.set_username("open_group", dialog);
        let mut resolver = Resolver::default();
        let now = UtcSeconds(now0());
        for _ in 0..3 {
            let answer = resolver
                .resolve(&*h.gateway, &entry("@open_group"), h.dir.path(), now)
                .await
                .expect("an answer");
            assert!(answer.found());
            assert_eq!(answer.chat_id, Some(-1_001_111_111_111));
        }
        assert_eq!(h.gateway.count("resolve_username"), 1);
    });
}

#[test]
fn a_username_known_from_an_archived_chat_costs_no_request() {
    run(async {
        let h = harness(|_, _| {});
        let folder = h.folder_of(-1_001_111_111_111, "Open Group");
        let mut state = ChatState::new(
            -1_001_111_111_111,
            "Open Group",
            Some("Open_Group"),
            UtcSeconds(now0()),
        );
        state.phase = "live".to_string();
        homedeck_chats::state::save_state(&folder, &state).expect("saved");
        let mut resolver = Resolver::default();
        let answer = resolver
            .resolve(
                &*h.gateway,
                &entry("@open_group"),
                h.dir.path(),
                UtcSeconds(now0()),
            )
            .await
            .expect("an answer");
        assert_eq!(answer.chat_id, Some(-1_001_111_111_111));
        assert_eq!(h.gateway.count("resolve_username"), 0);
    });
}

#[test]
fn need_to_join_is_retried_no_more_than_every_ten_minutes() {
    run(async {
        let h = harness(|_, _| {});
        h.gateway.set_invite(
            "AbCdEf123",
            InviteCheck::NotMember {
                title: Some("Private Club".to_string()),
            },
        );
        let mut resolver = Resolver::default();
        let invite = entry("https://t.me/+AbCdEf123");
        let ask = |at: i64| UtcSeconds(now0() + at);
        let first = resolver
            .resolve(&*h.gateway, &invite, h.dir.path(), ask(0))
            .await
            .expect("an answer");
        assert_eq!(first.status, ResolveStatus::NeedToJoin);
        resolver
            .resolve(&*h.gateway, &invite, h.dir.path(), ask(300))
            .await
            .expect("an answer");
        assert_eq!(
            h.gateway.count("check_invite"),
            1,
            "five minutes later it is not asked again"
        );
        resolver
            .resolve(&*h.gateway, &invite, h.dir.path(), ask(601))
            .await
            .expect("an answer");
        assert_eq!(h.gateway.count("check_invite"), 2);

        h.gateway.set_invite(
            "AbCdEf123",
            InviteCheck::Member(group(
                -1_002_222_222_222,
                "Private Club",
                DialogKind::Supergroup,
            )),
        );
        let joined = resolver
            .resolve(&*h.gateway, &invite, h.dir.path(), ask(1_300))
            .await
            .expect("an answer");
        assert!(joined.found(), "the person joined in Telegram's own app");
    });
}

#[test]
fn a_title_matching_two_dialogs_is_ambiguous() {
    run(async {
        let h = harness(|_, _| {});
        h.gateway.set_dialogs(vec![
            group(-1_001_000_000_001, "Book Club", DialogKind::Supergroup),
            group(-1_001_000_000_002, "Book Club", DialogKind::Channel),
            group(-1_001_000_000_003, "Chess", DialogKind::Supergroup),
        ]);
        let mut resolver = Resolver::default();
        let now = UtcSeconds(now0());
        let two = resolver
            .resolve(&*h.gateway, &entry("Book Club"), h.dir.path(), now)
            .await
            .expect("an answer");
        assert_eq!(two.status, ResolveStatus::Ambiguous);
        let one = resolver
            .resolve(&*h.gateway, &entry("Chess"), h.dir.path(), now)
            .await
            .expect("an answer");
        assert_eq!(one.chat_id, Some(-1_001_000_000_003));
        assert_eq!(
            h.gateway.count("list_dialogs"),
            1,
            "one list serves the whole pass"
        );
    });
}

#[test]
fn a_private_dialog_or_bot_is_not_a_chat() {
    run(async {
        let h = harness(|_, _| {});
        h.gateway.set_dialogs(vec![
            group(777_001, "Ana", DialogKind::Private),
            group(777_002, "HelperBot", DialogKind::Bot),
        ]);
        let mut resolver = Resolver::default();
        let now = UtcSeconds(now0());
        for reference in ["777001", "777002"] {
            let answer = resolver
                .resolve(&*h.gateway, &entry(reference), h.dir.path(), now)
                .await
                .expect("an answer");
            assert_eq!(answer.status, ResolveStatus::NotAChat, "{reference}");
        }
        let missing = resolver
            .resolve(&*h.gateway, &entry("123456789"), h.dir.path(), now)
            .await
            .expect("an answer");
        assert_eq!(missing.status, ResolveStatus::NotFound);
    });
}

#[test]
fn a_numeric_reference_finds_a_supergroup_by_its_bare_id() {
    run(async {
        let h = harness(|_, _| {});
        h.gateway.set_dialogs(vec![group(
            -1_001_234_567_890,
            "Alpha",
            DialogKind::Supergroup,
        )]);
        let mut resolver = Resolver::default();
        let now = UtcSeconds(now0());
        for reference in ["-1001234567890", "1234567890"] {
            let answer = resolver
                .resolve(&*h.gateway, &entry(reference), h.dir.path(), now)
                .await
                .expect("an answer");
            assert_eq!(answer.chat_id, Some(-1_001_234_567_890), "{reference}");
        }
    });
}
