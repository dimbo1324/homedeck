//! The index against a changing archive.

mod support;

use std::fs;

use homedeck_chats::Record;
use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::trim::Trimmer;
use homedeck_chats::writer::FixedClock;
use homedeck_core::CancellationToken;
use homedeck_knowledge::KnowledgeError;
use homedeck_knowledge::index::{
    BATCH_RECORDS, IndexBuilder, IndexReader, IndexWriter, SearchRequest, check_trigram,
};
use support::{Archive, BANKS, NOW, WINE, at, delete, edit, message, pass};

fn three_months() -> Archive {
    let archive = Archive::new();
    archive.append_messages(&[
        message(BANKS, 1, "2026-09-01T10:00:00Z", "september deposit"),
        message(BANKS, 2, "2026-09-02T10:00:00Z", "september transfer"),
        message(BANKS, 3, "2026-10-01T10:00:00Z", "october deposit"),
        message(BANKS, 4, "2026-11-01T10:00:00Z", "november deposit"),
    ]);
    archive.index();
    archive
}

#[test]
fn a_new_part_is_indexed_from_the_start() {
    let archive = three_months();
    assert_eq!(archive.found("deposit"), [4, 3, 1]);
    let status = archive.reader().status().expect("a status");
    assert!(status.ready);
    assert_eq!((status.indexed, status.total), (4, 4));
    assert_eq!(status.updated_at, Some(at(NOW)));
}

#[test]
fn an_appended_part_is_read_from_its_watermark() {
    let archive = three_months();
    archive.append_messages(&[message(BANKS, 5, "2026-11-02T10:00:00Z", "new deposit")]);
    // Same length, other text, beyond the checked windows it would go unseen; inside them it
    // shows that the earlier lines were compared and not read again.
    let steps = archive.index();
    assert_eq!(steps.len(), 2, "one batch and the end of the pass");
    assert_eq!(archive.found("deposit"), [5, 4, 3, 1]);
    assert_eq!(archive.index().len(), 1, "nothing left to do");
}

#[test]
fn a_rewritten_part_triggers_reconciliation_of_the_chat() {
    let archive = three_months();
    archive.append(BANKS, &[delete(BANKS, &[3], "2026-11-05T10:00:00Z")]);
    archive.index();
    assert_eq!(archive.found("deposit"), [4, 1]);

    archive
        .writer(BANKS, 1_000_000)
        .merge_month(
            &archive.state(BANKS),
            "2026-09",
            &[message(BANKS, 0, "2026-09-01T09:00:00Z", "oldest deposit")],
        )
        .expect("merged");
    archive.index();
    assert_eq!(archive.found("deposit"), [4, 1, 0], "the deletion holds");
    assert_eq!(archive.reader().status().expect("a status").indexed, 4);

    let part = archive.folder(BANKS).join("2026-10_001.jsonl");
    let rewritten = fs::read_to_string(&part)
        .expect("read")
        .replace("october deposit", "october payment");
    fs::write(&part, rewritten).expect("write");
    archive.index();
    assert_eq!(archive.found("october is:deleted"), [3]);
    assert_eq!(archive.found("\"october payment\" is:deleted"), [3]);
}

#[test]
fn a_trimmed_part_removes_messages_below_the_oldest_kept() {
    let archive = three_months();
    let root = archive.root();
    let lock = ArchiveLock::acquire(&root).expect("free");
    Trimmer::new(&lock, FixedClock(at(NOW)))
        .trim_percent(50, None)
        .expect("trimmed");
    archive.index();
    assert_eq!(archive.found("deposit"), [4, 3]);
    assert_eq!(archive.reader().status().expect("a status").indexed, 2);
}

#[test]
fn a_deleted_chat_folder_leaves_the_index_and_a_missing_archive_does_not() {
    let archive = three_months();
    archive.append_messages(&[message(WINE, 1, "2026-11-01T10:00:00Z", "wine deposit")]);
    archive.index();
    assert_eq!(archive.reader().chats().expect("chats").len(), 2);
    fs::remove_dir_all(archive.folder(WINE)).expect("removed");
    archive.index();
    assert!(archive.found("wine").is_empty());
    assert_eq!(archive.reader().chats().expect("chats").len(), 1);

    let away = archive.root().with_file_name("unplugged");
    fs::rename(archive.root(), &away).expect("renamed");
    let steps = archive.index();
    assert_eq!(steps.last().expect("a step").postponed, 1);
    assert_eq!(archive.found("deposit"), [4, 3, 1]);
}

#[test]
fn a_renamed_chat_is_found_by_its_new_name() {
    let archive = three_months();
    let mut state = archive.state(BANKS);
    state.title = "Money Talk".to_string();
    homedeck_chats::state::save_state(&archive.folder(BANKS), &state).expect("saved");
    archive.index();
    assert_eq!(archive.found("october chat:\"money talk\""), [3]);
}

#[test]
fn a_chat_with_a_commit_journal_is_skipped_until_the_next_pass() {
    let archive = three_months();
    archive.append_messages(&[message(BANKS, 5, "2026-11-02T10:00:00Z", "new deposit")]);
    let journal = archive.folder(BANKS).join(".2026-11.commit.json");
    fs::write(&journal, b"{}").expect("write");
    let steps = archive.index();
    assert_eq!(steps.last().expect("a step").postponed, 1);
    assert_eq!(archive.found("deposit"), [4, 3, 1]);
    fs::remove_file(&journal).expect("removed");
    archive.index();
    assert_eq!(archive.found("deposit"), [5, 4, 3, 1]);
}

#[test]
fn an_edit_before_its_message_waits_in_pending() {
    let archive = Archive::new();
    // An edit is stored in the month of the edit, and a month may arrive before an older one.
    archive.append(
        BANKS,
        &[
            edit(BANKS, 1, "2026-10-05T10:00:00Z", "second wording"),
            edit(BANKS, 1, "2026-10-06T10:00:00Z", "third wording"),
            delete(BANKS, &[2], "2026-10-07T10:00:00Z"),
        ],
    );
    archive.index();
    assert!(archive.found("wording").is_empty());
    archive
        .writer(BANKS, 1_000_000)
        .write_month(
            &archive.state(BANKS),
            "2026-09",
            &[
                message(BANKS, 1, "2026-09-01T10:00:00Z", "first wording"),
                message(BANKS, 2, "2026-09-02T10:00:00Z", "gone wording"),
            ],
        )
        .expect("written");
    archive.index();
    let page = archive.page("wording");
    assert_eq!(page.hits.len(), 1);
    assert_eq!(page.hits[0].text, "third wording");
    assert!(page.hits[0].edited);
    assert_eq!(archive.found("wording is:deleted"), [2]);
}

#[test]
fn an_older_edit_never_replaces_a_newer_one() {
    let archive = three_months();
    archive.append(
        BANKS,
        &[edit(BANKS, 4, "2026-11-10T10:00:00Z", "newest wording")],
    );
    archive.index();
    archive.append(
        BANKS,
        &[edit(BANKS, 4, "2026-11-09T10:00:00Z", "older wording")],
    );
    archive.index();
    assert_eq!(archive.page("wording").hits[0].text, "newest wording");
    assert!(archive.found("november").is_empty());
}

#[test]
fn a_delete_marks_the_message_deleted() {
    let archive = three_months();
    archive.append(BANKS, &[delete(BANKS, &[4, 99], "2026-11-05T10:00:00Z")]);
    archive.index();
    assert_eq!(archive.found("deposit"), [3, 1]);
    let page = archive.page("deposit is:deleted");
    assert_eq!(page.hits.len(), 1);
    assert!(page.hits[0].deleted);
    assert_eq!(page.hits[0].text, "november deposit");
    assert_eq!(archive.reader().status().expect("a status").indexed, 3);
}

#[test]
fn a_half_written_last_line_is_not_indexed_yet() {
    let archive = three_months();
    archive.append_messages(&[message(BANKS, 5, "2026-11-02T10:00:00Z", "new deposit")]);
    let part = archive.folder(BANKS).join("2026-11_001.jsonl");
    let whole = fs::read(&part).expect("read");
    fs::write(&part, &whole[..whole.len() - 20]).expect("write");
    archive.index();
    assert_eq!(archive.found("deposit"), [4, 3, 1]);
    fs::write(&part, &whole).expect("write");
    archive.index();
    assert_eq!(archive.found("deposit"), [5, 4, 3, 1]);
}

#[test]
fn a_schema_mismatch_rebuilds_the_index() {
    let archive = three_months();
    let path = archive.index_path();
    let conn = rusqlite::Connection::open(&path).expect("opened");
    conn.pragma_update(None, "user_version", 99)
        .expect("updated");
    drop(conn);
    assert!(matches!(
        IndexReader::open(&path),
        Err(KnowledgeError::NoIndex)
    ));
    archive.index();
    assert_eq!(archive.found("deposit"), [4, 3, 1]);

    fs::write(&path, b"this is not a database at all").expect("write");
    archive.index();
    assert_eq!(archive.found("deposit"), [4, 3, 1]);
}

#[test]
fn an_index_of_another_archive_is_rebuilt() {
    let archive = three_months();
    let other = Archive::new();
    other.append_messages(&[message(WINE, 1, "2026-11-01T10:00:00Z", "wine deposit")]);
    let mut writer = IndexWriter::open(&archive.index_path(), &other.root()).expect("opened");
    pass(&mut writer, &other.root());
    drop(writer);
    assert_eq!(archive.found("deposit"), [1]);
    assert_eq!(archive.reader().chats().expect("chats").len(), 1);
}

#[test]
fn each_step_is_one_transaction_of_at_most_2000_records() {
    let archive = Archive::new();
    let many: Vec<_> = (1..=4500)
        .map(|id| message(BANKS, id, "2026-11-01T10:00:00Z", "deposit"))
        .collect();
    archive.append_messages(&many);
    let steps = archive.index();
    let counts: Vec<u64> = steps.iter().map(|step| step.indexed).collect();
    assert_eq!(counts, [2000, 4000, 4500, 4500]);
    assert_eq!(BATCH_RECORDS, 2000);
    assert!(steps[..3].iter().all(|step| step.more && !step.ready));
    assert!(steps[3].ready && !steps[3].more);
}

#[test]
fn cancellation_stops_between_steps() {
    let archive = Archive::new();
    let many: Vec<_> = (1..=4500)
        .map(|id| message(BANKS, id, "2026-11-01T10:00:00Z", "deposit"))
        .collect();
    archive.append_messages(&many);
    let root = archive.root();
    let mut writer = IndexWriter::open(&archive.index_path(), &root).expect("opened");
    let cancel = CancellationToken::new();
    let finished = IndexBuilder::new(&mut writer, &root)
        .run_pass(at(NOW), &cancel, |_| cancel.cancel())
        .expect("stopped");
    assert!(!finished);
    let status = archive.reader().status().expect("a status");
    assert_eq!(status.indexed, 2000, "the finished step is kept");
    assert!(!status.ready);

    let steps = pass(&mut writer, &root);
    assert_eq!(steps.last().expect("a step").indexed, 4500);
    assert_eq!(steps[0].indexed, 4000, "it goes on from where it stopped");
}

#[test]
fn an_interrupted_reconcile_is_finished_by_the_next_pass() {
    let archive = Archive::new();
    let many: Vec<_> = (1..=4500)
        .map(|id| message(BANKS, id, "2026-11-01T10:00:00Z", "deposit"))
        .collect();
    archive.append_messages(&many);
    archive.index();
    let part = archive.folder(BANKS).join("2026-11_001.jsonl");
    let text = fs::read_to_string(&part).expect("read");
    let without_first: String = text
        .lines()
        .skip(1)
        .map(|line| format!("{line}\n"))
        .collect();
    fs::write(&part, without_first).expect("write");

    let root = archive.root();
    let mut writer = IndexWriter::open(&archive.index_path(), &root).expect("opened");
    let cancel = CancellationToken::new();
    let mut steps = 0;
    IndexBuilder::new(&mut writer, &root)
        .run_pass(at(NOW), &cancel, |_| {
            steps += 1;
            if steps == 2 {
                cancel.cancel();
            }
        })
        .expect("stopped");
    pass(&mut writer, &root);
    let page = archive.page("deposit");
    assert_eq!(page.total, 4499);
    assert_eq!(archive.reader().status().expect("a status").indexed, 4499);
}

#[test]
fn a_second_writer_is_told_that_the_index_is_busy() {
    let archive = three_months();
    let _first = IndexWriter::open(&archive.index_path(), &archive.root()).expect("opened");
    assert!(matches!(
        IndexWriter::open(&archive.index_path(), &archive.root()),
        Err(KnowledgeError::Busy)
    ));
    assert_eq!(archive.found("deposit"), [4, 3, 1], "reading goes on");
}

#[test]
fn a_missing_index_is_an_error_of_its_own() {
    let archive = Archive::new();
    let error = IndexReader::open(&archive.index_path()).expect_err("none yet");
    assert!(matches!(error, KnowledgeError::NoIndex));
    assert!(check_trigram().is_ok());
}

#[test]
fn a_line_that_is_no_record_is_passed_over() {
    let archive = three_months();
    let part = archive.folder(BANKS).join("2026-11_001.jsonl");
    let mut bytes = fs::read(&part).expect("read");
    bytes.extend_from_slice(b"not json\n\n{\"v\":9,\"kind\":\"poll\"}\n");
    fs::write(&part, &bytes).expect("write");
    archive.append(
        BANKS,
        &[Record::Message(message(
            BANKS,
            6,
            "2026-11-03T10:00:00Z",
            "later deposit",
        ))],
    );
    archive.index();
    let page = archive
        .try_search(&SearchRequest::new("deposit"))
        .expect("searched");
    assert_eq!(page.hits[0].msg_id, 6);
}
