use homedeck_chats::library::ChatEntry;
use homedeck_chats::refs::display_ref;
use server_common::ctl::LibraryEntryWire;

use super::pair;

fn entry(reference: &str) -> ChatEntry {
    ChatEntry {
        reference: reference.into(),
        name: None,
        enabled: true,
    }
}

fn report(reference: &str, status: &str, chat_id: Option<i64>) -> LibraryEntryWire {
    LibraryEntryWire {
        reference: reference.into(),
        status: status.into(),
        chat_id,
    }
}

#[test]
fn an_entry_is_matched_to_the_report_with_its_display_reference() {
    let entries = [entry("@uy_bancos"), entry("@cedula")];
    let wire = [
        report("@cedula", "found", Some(2)),
        report("@uy_bancos", "found", Some(1)),
    ];
    let pairs = pair(&entries, &wire);
    assert_eq!(pairs.len(), 2);
    let of = |reference: &str| {
        pairs
            .iter()
            .find(|(e, _)| e.reference == reference)
            .map(|(_, w)| w.chat_id)
    };
    assert_eq!(of("@uy_bancos"), Some(Some(1)));
    assert_eq!(of("@cedula"), Some(Some(2)));
}

#[test]
fn an_entry_the_collector_did_not_report_stays_unpaired() {
    let entries = [entry("@a"), entry("@b")];
    let wire = [report("@a", "found", Some(1))];
    let pairs = pair(&entries, &wire);
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].0.reference, "@a");
}

#[test]
fn a_report_with_no_entry_is_ignored() {
    let (entries, reports) = ([entry("@a")], [report("@ghost", "found", Some(9))]);
    let pairs = pair(&entries, &reports);
    assert!(pairs.is_empty());
}

#[test]
fn invitations_are_matched_by_their_shortened_display_and_the_hash_never_appears() {
    let first = "https://t.me/+AAAAAAAAAAAAAAAAAAA1";
    let second = "https://t.me/+AAAAAAAAAAAAAAAAAAA2";
    assert_eq!(
        display_ref(first, false),
        display_ref(second, false),
        "the display hides the tail"
    );
    let shown = display_ref(first, false);
    assert!(!shown.contains("AAAAAAAAAAAAAAAAAAA1"));
    let entries = [entry(first), entry(second)];
    let wire = [
        report(&shown, "found", Some(10)),
        report(&shown, "need_to_join", None),
    ];
    let pairs = pair(&entries, &wire);
    assert_eq!(pairs.len(), 2);
    assert_eq!(pairs[0].0.reference, first);
    assert_eq!(pairs[0].1.chat_id, Some(10));
    assert_eq!(pairs[1].0.reference, second);
    assert_eq!(pairs[1].1.status, "need_to_join");
}

#[test]
fn more_entries_than_reports_in_one_group_pair_in_order() {
    let first = "https://t.me/+BBBBBBBBBBBBBBBBBBB1";
    let second = "https://t.me/+BBBBBBBBBBBBBBBBBBB2";
    let shown = display_ref(first, false);
    let (entries, reports) = (
        [entry(first), entry(second)],
        [report(&shown, "found", Some(5))],
    );
    let pairs = pair(&entries, &reports);
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].0.reference, first);
}

#[test]
fn an_empty_library_pairs_nothing() {
    assert!(pair(&[], &[report("@a", "found", None)]).is_empty());
    assert!(pair(&[entry("@a")], &[]).is_empty());
}
