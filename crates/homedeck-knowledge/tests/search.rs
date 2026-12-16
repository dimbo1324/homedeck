//! What a query finds.

mod support;

use homedeck_chats::{MessageRecord, Record};
use homedeck_knowledge::KnowledgeError;
use homedeck_knowledge::index::{SHORT_SCAN_ROWS, SearchRequest, Sort, TOTAL_CAP};
use support::{Archive, BANKS, WINE, at, delete, edit, message, photo};

fn archive() -> Archive {
    let archive = Archive::new();
    let base = |id, day: &str, text: &str| message(BANKS, id, &format!("{day}T15:00:00Z"), text);
    archive.append_messages(&[
        base(
            1,
            "2026-10-20",
            "Which bank opens an account? BROU or Ita\u{fa}",
        ),
        MessageRecord {
            reply_to_msg_id: Some(1),
            ..base(2, "2026-10-21", "Santander, see https://example.com/fees")
        },
        MessageRecord {
            media: Some(photo()),
            forwarded: true,
            ..base(3, "2026-11-30", "Bank queue photo")
        },
        // Russian: "the account" with and without the dots of yo, and a short i.
        base(
            4,
            "2026-12-01",
            "\u{421}\u{447}\u{451}\u{442} \u{432} \u{431}\u{430}\u{43d}\u{43a}\u{435}",
        ),
        base(
            5,
            "2026-12-08",
            "\u{43c}\u{43e}\u{439} \u{441}\u{447}\u{435}\u{442}",
        ),
        MessageRecord {
            service: Some("join".to_string()),
            ..base(6, "2026-12-09", "")
        },
        message(
            WINE,
            1,
            "2026-12-10T15:00:00Z",
            "The bank of the river, good wine",
        ),
        MessageRecord {
            sender_id: None,
            ..message(WINE, 2, "2026-12-11T15:00:00Z", "red wine 100% \"dry\" a_b")
        },
    ]);
    archive.append(
        BANKS,
        &[
            edit(
                BANKS,
                3,
                "2026-12-01T15:00:00Z",
                "Bank queue photo, updated",
            ),
            delete(BANKS, &[2], "2026-12-02T15:00:00Z"),
        ],
    );
    archive.index();
    archive
}

#[test]
fn minus_words_exclude_matches() {
    let archive = archive();
    assert_eq!(archive.page("bank").total, 3);
    assert_eq!(archive.found("bank -wine"), [3, 1]);
    assert_eq!(archive.found("bank -\"good wine\" -queue"), [1]);
    let without: Vec<i64> = archive.found("-bank chat:banks");
    assert_eq!(without, [5, 4], "works with no positive word");
    assert_eq!(
        archive.page("wine -from:501").hits[0].msg_id,
        2,
        "no sender is not 501"
    );
}

#[test]
fn or_combines_alternatives() {
    let archive = archive();
    assert_eq!(archive.found("brou OR queue"), [3, 1]);
    assert_eq!(archive.found("bank (queue | river)"), [1, 3]);
    assert_eq!(archive.found("brou OR has:photo"), [3, 1]);
}

#[test]
fn every_filter_answers_for_itself() {
    let archive = archive();
    for (query, expected) in [
        ("chat:banks_uy bank", vec![3, 1]),
        ("chat:@BANKS_UY bank", vec![3, 1]),
        ("chat:t.me/banks_uy bank", vec![3, 1]),
        ("chat:\"banks of uruguay\" bank", vec![3, 1]),
        ("chat:-1001000000001 bank", vec![3, 1]),
        ("chat:banks_-1001000000001 bank", vec![3, 1]),
        ("has:photo", vec![3]),
        ("has:media", vec![3]),
        ("has:voice", vec![]),
        ("has:link is:deleted", vec![2]),
        ("is:reply is:deleted", vec![2]),
        ("is:forward", vec![3]),
        ("is:edited", vec![3]),
        ("is:service", vec![6]),
        ("is:thread-start", vec![1]),
        ("from:501 chat:banks", vec![4, 1]),
        ("len:>30 chat:banks", vec![1]),
        ("len:<=8", vec![5]),
        ("on:2026-11-30", vec![3]),
        ("since:2026-12-08 chat:banks", vec![5]),
        ("until:2026-11-01", vec![1]),
        ("since:2026-11-01 until:2026-12-01", vec![3]),
        ("period:7d chat:banks", vec![5]),
        ("period:\"last week\"", vec![4, 3]),
        ("bank -period:2026-12", vec![3, 1]),
    ] {
        assert_eq!(archive.found(query), expected, "{query}");
    }
}

#[test]
fn a_wrong_filter_value_names_its_place() {
    let archive = archive();
    for (query, part, position) in [
        ("bank chat:nobody", "no chat", 6),
        ("has:gold", "has: knows", 1),
        ("is:good", "is: knows", 1),
        ("period:someday", "not understood", 1),
        ("len:many", "len:>200", 1),
        ("from:ana", "numeric id", 1),
        ("topic:banks", "no topics yet", 1),
        ("lang:ru", "not available yet", 1),
    ] {
        let error = archive
            .try_search(&SearchRequest::new(query))
            .expect_err(query);
        let KnowledgeError::Query(error) = error else {
            panic!("{query}: {error}");
        };
        assert!(error.message.contains(part), "{query}: {error}");
        assert_eq!(error.position, Some(position), "{query}");
    }
}

#[test]
fn user_text_never_becomes_fts_syntax() {
    let archive = archive();
    let long = "x".repeat(10_000);
    for text in [
        "\"",
        "\"\"",
        "a OR",
        "NEAR(a b)",
        "NEAR(bank river)",
        "a*",
        "ban*",
        "^a",
        "^bank",
        "(",
        ")",
        "folded:x",
        "folded:bank",
        "text:bank",
        "-",
        "--",
        "",
        " ",
        &long,
        "\0",
        "bank\0",
        "' OR 1=1",
        "bank' --",
        "{bank}",
        "bank AND river",
        "NOT bank",
        "bank + river",
        "a\"b\"c",
        "\\",
        "%",
        "_",
    ] {
        match archive.try_search(&SearchRequest::new(text)) {
            Ok(_) | Err(KnowledgeError::Query(_)) => {}
            Err(error) => panic!("{text:?}: {error}"),
        }
    }
    assert!(archive.found("ban*").is_empty(), "a star is a star");
    assert!(archive.found("bank AND river").is_empty(), "AND is a word");
    assert_eq!(archive.found("100%"), [2]);
    assert_eq!(archive.found("a_b"), [2]);
    assert!(archive.found("axb").is_empty());
}

#[test]
fn filters_are_bound_parameters_not_concatenated() {
    let archive = archive();
    for value in ["1 OR 1=1", "' OR '1'='1", "1); DROP TABLE messages; --"] {
        for name in ["chat", "from", "has", "is", "len", "since"] {
            let query = format!("{name}:\"{value}\"");
            assert!(
                matches!(
                    archive.try_search(&SearchRequest::new(&query)),
                    Err(KnowledgeError::Query(_))
                ),
                "{query}"
            );
        }
    }
    assert_eq!(archive.page("bank").total, 3);
}

#[test]
fn yo_matches_ye() {
    let archive = archive();
    assert_eq!(archive.found("\u{441}\u{447}\u{435}\u{442}"), [5, 4]);
    assert_eq!(archive.found("\u{421}\u{427}\u{401}\u{422}"), [5, 4]);
}

#[test]
fn an_accented_latin_letter_matches_the_plain_one() {
    let archive = archive();
    assert_eq!(archive.found("itau"), [1]);
    assert_eq!(archive.found("ITA\u{da}"), [1]);
}

#[test]
fn short_i_stays_distinct_from_i() {
    let archive = archive();
    assert_eq!(archive.found("\u{43c}\u{43e}\u{439}"), [5]);
    assert!(archive.found("\u{43c}\u{43e}\u{438}").is_empty());
}

#[test]
fn the_request_narrows_the_query_from_outside_its_text() {
    let archive = archive();
    let request = SearchRequest {
        chat: Some("Banks of Uruguay"),
        period: Some("2026-10-01..2026-11-30"),
        sort: Sort::Oldest,
        ..SearchRequest::new("bank OR wine")
    };
    let page = archive.try_search(&request).expect("searched");
    let ids: Vec<i64> = page.hits.iter().map(|hit| hit.msg_id).collect();
    assert_eq!(ids, [1, 3]);
    assert_eq!(
        page.periods,
        ["2026-10-01 00:00:00 \u{2013} 2026-12-01 00:00:00 (UTC-03:00)"]
    );
    let filters_only = SearchRequest {
        period: Some("2026-10"),
        ..SearchRequest::new("")
    };
    assert_eq!(
        archive.try_search(&filters_only).expect("searched").total,
        1
    );
    assert!(archive.try_search(&SearchRequest::new("")).is_err());
}

#[test]
fn a_hit_says_where_it_is_and_never_who_wrote_it() {
    let archive = archive();
    let hit = archive.page("queue").hits.remove(0);
    assert_eq!(hit.chat_title, "Banks of Uruguay");
    assert_eq!(hit.link.as_deref(), Some("https://t.me/banks_uy/3"));
    assert_eq!(hit.media_type.as_deref(), Some("photo"));
    assert!(!format!("{hit:?}").contains("Ana"));
    let private = archive.page("river").hits.remove(0);
    assert_eq!(private.link.as_deref(), Some("https://t.me/c/1000000002/1"));
    let file = std::fs::read(archive.index_path()).expect("read");
    let name = b"Ana Example";
    assert!(!file.windows(name.len()).any(|window| window == name));
}

#[test]
fn the_context_shows_the_neighbours_of_a_message() {
    let archive = archive();
    let reader = archive.reader();
    let context = reader
        .context("banks_uy", 3, 2, 10)
        .expect("read")
        .expect("known");
    let ids: Vec<i64> = context.messages.iter().map(|m| m.msg_id).collect();
    assert_eq!(ids, [1, 2, 3, 4, 5], "no service message");
    assert!(context.messages[1].deleted);
    assert!(context.messages[2].is_target);
    assert!(
        reader
            .context("banks_uy", 999, 2, 2)
            .expect("read")
            .is_none()
    );
    assert!(matches!(
        reader.context("nobody", 1, 0, 0),
        Err(KnowledgeError::Query(_))
    ));
}

/// More messages than the bounds that decide how a query is answered.
fn large() -> Archive {
    let archive = Archive::new();
    let count = i64::try_from(SHORT_SCAN_ROWS).expect("fits") + 2000;
    let start = at("2026-11-01T00:00:00Z").0;
    let records: Vec<Record> = (1..=count)
        .map(|id| {
            let text = match id {
                1 => "zq rarest needle",
                _ if id % 2 == 0 => "common words here",
                _ => "other text",
            };
            let mut record = message(BANKS, id, "2026-11-01T00:00:00Z", text);
            record.date = homedeck_chats::UtcSeconds(start + id);
            Record::Message(record)
        })
        .collect();
    archive.append(BANKS, &records);
    archive.index();
    archive
}

#[test]
fn a_large_archive_is_answered_completely_and_honestly() {
    let archive = large();

    let common = archive.page("common");
    assert_eq!((common.total, common.total_is_exact), (TOTAL_CAP, false));
    assert_eq!(common.hits[0].msg_id, 22_000);
    assert_eq!(common.searched_only_newest, None);

    let rare = archive.page("needle");
    assert_eq!((rare.total, rare.total_is_exact), (1, true));

    let request = SearchRequest {
        sort: Sort::Relevance,
        limit: 3,
        ..SearchRequest::new("rarest OR other")
    };
    let best = archive.try_search(&request).expect("searched");
    assert_eq!(best.hits[0].msg_id, 1);

    let mut seen = Vec::new();
    for offset in [0, 2, 4] {
        let request = SearchRequest {
            limit: 2,
            offset,
            ..SearchRequest::new("common -needle")
        };
        let page = archive.try_search(&request).expect("searched");
        seen.extend(page.hits.iter().map(|hit| hit.msg_id));
    }
    assert_eq!(seen, [22_000, 21_998, 21_996, 21_994, 21_992, 21_990]);
}

#[test]
fn a_query_shorter_than_three_characters_scans_a_bounded_window_and_says_so() {
    let archive = large();
    let page = archive.page("zq");
    assert_eq!(page.searched_only_newest, Some(SHORT_SCAN_ROWS));
    assert_eq!(page.total, 0, "message 1 is older than the window");

    // Within a narrow period everything is looked at, so the same text is found.
    let page = archive.page("zq until:\"2026-11-02\"");
    assert_eq!(page.searched_only_newest, Some(SHORT_SCAN_ROWS));
    let request = SearchRequest {
        period: Some("2026-10-31"),
        ..SearchRequest::new("zq")
    };
    let page = archive.try_search(&request).expect("searched");
    assert_eq!(page.searched_only_newest, None);
    assert_eq!(
        page.total, 1,
        "00:00:01 UTC is the evening before in Montevideo"
    );

    let page = archive.page("zq needle");
    assert_eq!(page.searched_only_newest, None, "the long word finds it");
    assert_eq!(page.total, 1);
}
