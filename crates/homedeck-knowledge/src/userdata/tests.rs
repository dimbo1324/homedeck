use rusqlite::Connection;
use serde_json::json;

use super::migrations::{self, MIGRATIONS};
use super::*;

const NOW: i64 = 1_800_000_000;
const DAY: i64 = 86_400;

fn data() -> UserData {
    UserData::open_in_memory(NOW).expect("opened")
}

fn note(title: &str, body: &str) -> NoteWrite {
    NoteWrite::new(title, body)
}

#[test]
fn user_data_migrates_from_an_empty_file_and_from_the_previous_version() {
    let dir = tempfile::tempdir().expect("dir");
    let path = user_data_path(dir.path());
    let fresh = UserData::open(&path, NOW).expect("created");
    assert_eq!(
        fresh.schema_version().expect("version"),
        MIGRATIONS.len() as i64
    );
    drop(fresh);

    let previous = dir.path().join("previous.sqlite");
    {
        let mut conn = Connection::open(&previous).expect("opened");
        migrations::migrate_to(&mut conn, 1, NOW - DAY).expect("migrated to 1");
        assert_eq!(migrations::current(&conn).expect("version"), 1);
        conn.execute(
            "INSERT INTO notes (id, title, body, origin, created_at, updated_at) \
             VALUES ('old', 'Deposit rules', 'a deposit needs the cedula', 'manual', 1, 1)",
            [],
        )
        .expect("inserted");
        conn.execute(
            "INSERT INTO note_sources (note_id, chat_id, msg_id) VALUES ('old', -100, 7)",
            [],
        )
        .expect("inserted");
    }
    let upgraded = UserData::open(&previous, NOW).expect("migrated");
    assert_eq!(
        upgraded.schema_version().expect("version"),
        MIGRATIONS.len() as i64
    );
    let kept = upgraded.note("old").expect("read").expect("kept");
    assert_eq!(
        kept.sources,
        [NoteSource {
            chat_id: -100,
            msg_id: 7
        }]
    );
    let indexed: i64 = upgraded
        .conn
        .query_row(
            "SELECT COUNT(*) FROM notes_fts WHERE notes_fts MATCH '\"cedula\"'",
            [],
            |row| row.get(0),
        )
        .expect("matched");
    assert_eq!(
        indexed, 1,
        "the old note went into the trigram table with it"
    );
    drop(upgraded);

    let again = UserData::open(&previous, NOW + 1).expect("reopened");
    let applied: i64 = again
        .conn
        .query_row("SELECT COUNT(*) FROM schema_version", [], |row| row.get(0))
        .expect("counted");
    assert_eq!(applied, MIGRATIONS.len() as i64, "nothing is applied twice");
}

#[test]
fn a_file_from_a_newer_homedeck_is_refused_and_left_alone() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("k.sqlite");
    drop(UserData::open(&path, NOW).expect("created"));
    {
        let conn = Connection::open(&path).expect("opened");
        conn.execute("INSERT INTO schema_version VALUES (99, 1)", [])
            .expect("inserted");
    }
    let error = UserData::open(&path, NOW).expect_err("too new");
    assert!(matches!(error, UserDataError::TooNew { found: 99, .. }));
    assert!(path.is_file());
}

#[test]
fn a_note_is_created_read_updated_and_listed() {
    let mut data = data();
    let write = NoteWrite {
        tags: vec!["banks".to_string(), "rules".to_string()],
        topic: Some("banks".to_string()),
        valid_from: Some(NOW - DAY),
        origin: NoteOrigin::Assistant,
        conversation_id: Some("c1".to_string()),
        sources: vec![
            NoteSource {
                chat_id: -1,
                msg_id: 5,
            },
            NoteSource {
                chat_id: -1,
                msg_id: 3,
            },
            NoteSource {
                chat_id: -1,
                msg_id: 5,
            },
        ],
        ..note(
            "  Bank X opens accounts  ",
            "Since October, no residence card needed",
        )
    };
    let created = data.create_note(&write, NOW).expect("created");
    assert_eq!(created.title, "Bank X opens accounts");
    assert_eq!((created.created_at, created.updated_at), (NOW, NOW));
    assert_eq!(created.tags, ["banks", "rules"]);
    assert_eq!(created.origin, NoteOrigin::Assistant);
    assert_eq!(
        created.sources,
        [
            NoteSource {
                chat_id: -1,
                msg_id: 3
            },
            NoteSource {
                chat_id: -1,
                msg_id: 5
            }
        ]
    );

    let changed = data
        .update_note(
            &created.id,
            &NoteWrite {
                sources: vec![NoteSource {
                    chat_id: -2,
                    msg_id: 9,
                }],
                ..note("Bank X, updated", "Still true")
            },
            NOW + 60,
        )
        .expect("updated");
    assert_eq!(
        (changed.id.as_str(), changed.created_at, changed.updated_at),
        (created.id.as_str(), NOW, NOW + 60)
    );
    assert_eq!(
        changed.origin,
        NoteOrigin::Assistant,
        "an update keeps who wrote it"
    );
    assert_eq!(
        changed.sources,
        [NoteSource {
            chat_id: -2,
            msg_id: 9
        }]
    );

    let other = data
        .create_note(&note("Another", "text"), NOW + 120)
        .expect("created");
    let listed: Vec<String> = data
        .notes(None, 10, 0)
        .expect("listed")
        .into_iter()
        .map(|n| n.id)
        .collect();
    assert_eq!(listed, [other.id.clone(), created.id.clone()]);
    assert_eq!(data.notes(None, 1, 1).expect("page").len(), 1);
    assert!(matches!(
        data.update_note("missing", &note("a", "b"), NOW),
        Err(UserDataError::NotFound)
    ));
}

#[test]
fn deleting_a_note_removes_its_sources() {
    let mut data = data();
    let write = NoteWrite {
        sources: vec![
            NoteSource {
                chat_id: 1,
                msg_id: 1,
            },
            NoteSource {
                chat_id: 1,
                msg_id: 2,
            },
        ],
        ..note("Title", "Body")
    };
    let kept = data.create_note(&write, NOW).expect("created");
    let gone = data.create_note(&write, NOW).expect("created");
    assert!(data.delete_note(&gone.id).expect("deleted"));
    assert!(!data.delete_note(&gone.id).expect("deleted"));
    let sources = |id: &str| -> i64 {
        data.conn
            .query_row(
                "SELECT COUNT(*) FROM note_sources WHERE note_id = ?1",
                [id],
                |row| row.get(0),
            )
            .expect("counted")
    };
    assert_eq!(sources(&gone.id), 0);
    assert_eq!(sources(&kept.id), 2);
    let indexed: i64 = data
        .conn
        .query_row(
            "SELECT COUNT(*) FROM notes_fts WHERE notes_fts MATCH '\"body\"'",
            [],
            |row| row.get(0),
        )
        .expect("matched");
    assert_eq!(indexed, 1, "the trigram table forgot it too");
}

#[test]
fn an_expired_note_is_marked_outdated() {
    let mut data = data();
    let make = |title: &str, to: Option<i64>| NoteWrite {
        valid_to: to,
        ..note(title, "About the bank queue")
    };
    data.create_note(&make("Open ended", None), NOW)
        .expect("created");
    data.create_note(&make("Still valid", Some(NOW + DAY)), NOW)
        .expect("created");
    data.create_note(&make("Expired", Some(NOW - 1)), NOW)
        .expect("created");
    data.create_note(&make("Ends right now", Some(NOW)), NOW)
        .expect("created");

    let mut search = NoteSearch::new("bank");
    let hits = data.search_notes(&search, NOW).expect("searched");
    let status: Vec<(&str, bool)> = hits
        .iter()
        .map(|hit| (hit.note.title.as_str(), hit.outdated))
        .collect();
    assert_eq!(hits.len(), 4);
    assert!(status.contains(&("Expired", true)));
    assert!(
        status.contains(&("Ends right now", false)),
        "valid_to < now, not <="
    );
    assert!(status.contains(&("Open ended", false)) && status.contains(&("Still valid", false)));

    search.include_outdated = false;
    let current = data.search_notes(&search, NOW).expect("searched");
    assert!(current.iter().all(|hit| !hit.outdated) && current.len() == 3);

    let later = data
        .search_notes(&NoteSearch::new("bank"), NOW + 2 * DAY)
        .expect("searched");
    assert_eq!(later.iter().filter(|hit| hit.outdated).count(), 4 - 1);
}

#[test]
fn search_folds_text_like_the_archive_does() {
    let mut data = data();
    data.create_note(
        &NoteWrite {
            tags: vec!["Papers".to_string()],
            ..note(
                "Residencia",
                "La c\u{e9}dula y el apostille, \u{421}\u{447}\u{451}\u{442}",
            )
        },
        NOW,
    )
    .expect("created");
    data.create_note(&note("Wine", "Tannat from Canelones"), NOW)
        .expect("created");
    let found = |query: &str| {
        data.search_notes(&NoteSearch::new(query), NOW)
            .expect("searched")
            .len()
    };
    assert_eq!(found("CEDULA apostille"), 1);
    assert_eq!(found("\u{441}\u{447}\u{435}\u{442}"), 1, "yo matches ye");
    assert_eq!(found("cedula tannat"), 0, "every word must be there");
    assert_eq!(found("ed"), 1, "short words are substrings too");
    assert_eq!(found(""), 2, "no words, every note");
    let tagged = NoteSearch {
        tags: &["papers".to_string()],
        ..NoteSearch::new("")
    };
    assert_eq!(data.search_notes(&tagged, NOW).expect("searched").len(), 1);
    let injected = found("\" OR 1=1 --");
    assert_eq!(injected, 0);
}

#[test]
fn a_note_that_breaks_a_limit_is_refused() {
    let mut data = data();
    let base = note("Title", "Body");
    let broken = [
        NoteWrite {
            title: " ".to_string(),
            ..base.clone()
        },
        NoteWrite {
            title: "t".repeat(MAX_TITLE_CHARS + 1),
            ..base.clone()
        },
        NoteWrite {
            body: String::new(),
            ..base.clone()
        },
        NoteWrite {
            body: "b".repeat(MAX_BODY_CHARS + 1),
            ..base.clone()
        },
        NoteWrite {
            tags: vec!["t".to_string(); MAX_TAGS + 1],
            ..base.clone()
        },
        NoteWrite {
            sources: (0..=MAX_SOURCES as i64)
                .map(|msg_id| NoteSource { chat_id: 1, msg_id })
                .collect(),
            ..base.clone()
        },
        NoteWrite {
            valid_from: Some(10),
            valid_to: Some(5),
            ..base.clone()
        },
    ];
    for write in &broken {
        assert!(
            matches!(data.create_note(write, NOW), Err(UserDataError::Invalid(_))),
            "{write:?}"
        );
    }
    assert!(data.notes(None, 10, 0).expect("listed").is_empty());
    let largest = NoteWrite {
        title: "t".repeat(MAX_TITLE_CHARS),
        body: "b".repeat(MAX_BODY_CHARS),
        ..base
    };
    data.create_note(&largest, NOW)
        .expect("the limits themselves are fine");
}

#[test]
fn saved_queries_are_created_changed_listed_and_deleted() {
    let mut data = data();
    let first = data
        .save_query(
            "Banks",
            "bank -wine",
            &json!({ "chat": "banks", "period": "7d" }),
            NOW,
        )
        .expect("saved");
    let second = data
        .save_query("Papers", "cedula", &json!({}), NOW + 1)
        .expect("saved");
    assert_eq!(first.filters["period"], "7d");
    let listed: Vec<String> = data
        .saved_queries()
        .expect("listed")
        .into_iter()
        .map(|q| q.title)
        .collect();
    assert_eq!(listed, ["Papers", "Banks"]);
    let changed = data
        .update_saved_query(&first.id, "Banks again", "bank", &json!({ "chat": "x" }))
        .expect("updated");
    assert_eq!(
        (changed.title.as_str(), changed.created_at),
        ("Banks again", NOW)
    );
    assert!(data.delete_saved_query(&second.id).expect("deleted"));
    assert!(data.saved_query(&second.id).expect("read").is_none());
    assert!(data.save_query("", "q", &json!({}), NOW).is_err());
    assert!(data.save_query("t", "q", &json!([1]), NOW).is_err());
    assert!(matches!(
        data.update_saved_query("missing", "t", "q", &json!({})),
        Err(UserDataError::NotFound)
    ));
}

#[test]
fn labels_are_set_replaced_listed_and_cleared() {
    let mut data = data();
    data.set_label(1, 10, Label::Useful, Some("banks"), NOW)
        .expect("set");
    data.set_label(1, 11, Label::Noise, Some("banks"), NOW + 1)
        .expect("set");
    data.set_label(2, 10, Label::Noise, None, NOW + 2)
        .expect("set");
    data.set_label(1, 10, Label::Noise, Some("banks"), NOW + 3)
        .expect("replaced");
    assert_eq!(
        data.label(1, 10).expect("read").expect("there").label,
        Label::Noise
    );
    assert_eq!(data.labels(None, None).expect("listed").len(), 3);
    assert_eq!(
        data.labels(Some(Label::Noise), Some("banks"))
            .expect("listed")
            .len(),
        2
    );
    assert_eq!(
        data.labels(Some(Label::Useful), None)
            .expect("listed")
            .len(),
        0
    );
    assert!(data.clear_label(1, 10).expect("cleared"));
    assert!(!data.clear_label(1, 10).expect("cleared"));
    assert!(data.label(1, 10).expect("read").is_none());
}

#[test]
fn what_is_written_survives_reopening_the_file() {
    let dir = tempfile::tempdir().expect("dir");
    let path = user_data_path(dir.path());
    let id = {
        let mut data = UserData::open(&path, NOW).expect("created");
        data.set_label(1, 1, Label::Useful, None, NOW).expect("set");
        data.create_note(&note("Kept", "Kept body"), NOW)
            .expect("created")
            .id
    };
    let data = UserData::open(&path, NOW + 1).expect("reopened");
    assert_eq!(data.note(&id).expect("read").expect("there").title, "Kept");
    assert!(data.label(1, 1).expect("read").is_some());
}
