//! Discussions, duplicates, statistics and topics over an invented archive.

mod support;

use std::collections::BTreeMap;

use homedeck_chats::{MessageRecord, Record};
use homedeck_core::CancellationToken;
use homedeck_knowledge::index::{IndexWriter, SearchOptions, SearchRequest, TopicRefresh};
use homedeck_knowledge::stats::{GroupBy, StatsRequest};
use homedeck_knowledge::topics::{TopicDef, TopicSet};
use support::{Archive, BANKS, THIRD, WINE, context, message, pass};

fn say(chat: i64, id: i64, sender: i64, date: &str, text: &str) -> MessageRecord {
    MessageRecord {
        sender_id: Some(sender),
        ..message(chat, id, date, text)
    }
}

fn reply(chat: i64, id: i64, to: i64, sender: i64, date: &str) -> MessageRecord {
    MessageRecord {
        reply_to_msg_id: Some(to),
        ..say(chat, id, sender, date, "an answer")
    }
}

fn in_topic(chat: i64, id: i64, topic: i64, sender: i64, date: &str) -> MessageRecord {
    MessageRecord {
        topic_id: Some(topic),
        ..say(chat, id, sender, date, "inside a topic")
    }
}

fn append(archive: &Archive, chat: i64, messages: Vec<MessageRecord>) {
    let records: Vec<Record> = messages.into_iter().map(Record::Message).collect();
    archive.append(chat, &records);
}

#[test]
fn replies_form_one_thread_rooted_at_the_earliest_message() {
    let archive = Archive::new();
    append(
        &archive,
        BANKS,
        vec![
            say(
                BANKS,
                10,
                1,
                "2026-12-01T10:00:00Z",
                "which bank opens an account",
            ),
            reply(BANKS, 11, 10, 2, "2026-12-02T10:00:00Z"),
            reply(BANKS, 12, 11, 3, "2026-12-03T10:00:00Z"),
            say(
                BANKS,
                20,
                2,
                "2026-12-04T10:00:00Z",
                "something else entirely",
            ),
            reply(BANKS, 21, 10, 3, "2026-12-05T10:00:00Z"),
            reply(BANKS, 22, 99, 1, "2026-12-06T10:00:00Z"),
        ],
    );
    archive.index();
    for id in [10, 11, 12, 21] {
        assert_eq!(archive.thread_of(BANKS, id), 10, "{id}");
    }
    assert_eq!(archive.thread_of(BANKS, 20), 20);
    assert_eq!(
        archive.thread_of(BANKS, 22),
        22,
        "a reply to a message the archive lacks stands alone"
    );
    let thread = archive
        .reader()
        .thread(&BANKS.to_string(), 12, 100, 0)
        .expect("read")
        .expect("known");
    let ids: Vec<i64> = thread.messages.iter().map(|m| m.msg_id).collect();
    assert_eq!(
        (thread.thread_id, thread.total, ids),
        (10, 4, vec![10, 11, 12, 21])
    );
    assert!(
        thread
            .messages
            .iter()
            .any(|m| m.msg_id == 12 && m.is_target)
    );
    assert_eq!(archive.found("is:thread-start"), [10]);
}

#[test]
fn a_reply_that_arrives_later_joins_the_thread_of_its_target() {
    let archive = Archive::new();
    append(
        &archive,
        BANKS,
        vec![say(
            BANKS,
            1,
            1,
            "2026-12-01T10:00:00Z",
            "a question about banks",
        )],
    );
    archive.index();
    assert_eq!(archive.found("is:thread-start"), Vec::<i64>::new());
    append(
        &archive,
        BANKS,
        vec![reply(BANKS, 2, 1, 2, "2026-12-02T10:00:00Z")],
    );
    archive.index();
    assert_eq!(archive.thread_of(BANKS, 2), 1);
    assert_eq!(archive.found("is:thread-start"), [1]);
}

#[test]
fn forum_topics_group_their_messages() {
    let archive = Archive::new();
    append(
        &archive,
        BANKS,
        vec![
            in_topic(BANKS, 101, 100, 1, "2026-12-01T10:00:00Z"),
            in_topic(BANKS, 110, 200, 2, "2026-12-02T10:00:00Z"),
            in_topic(BANKS, 105, 100, 3, "2026-12-03T10:00:00Z"),
            say(BANKS, 120, 2, "2026-12-04T10:00:00Z", "outside any topic"),
            in_topic(BANKS, 130, 100, 1, "2026-12-05T10:00:00Z"),
            in_topic(BANKS, 131, 200, 3, "2026-12-06T10:00:00Z"),
        ],
    );
    archive.index();
    let expected = [
        (101, 101),
        (105, 101),
        (130, 101),
        (110, 110),
        (131, 110),
        (120, 120),
    ];
    for (id, thread) in expected {
        assert_eq!(archive.thread_of(BANKS, id), thread, "{id}");
    }
    assert_eq!(archive.found("is:thread-start"), [110, 101]);
}

#[test]
fn consecutive_messages_of_one_sender_join_within_three_minutes() {
    let archive = Archive::new();
    append(
        &archive,
        BANKS,
        vec![
            say(
                BANKS,
                1,
                7,
                "2026-12-01T10:00:00Z",
                "first line of a long thought",
            ),
            say(BANKS, 2, 7, "2026-12-01T10:02:30Z", "second line"),
            say(
                BANKS,
                3,
                7,
                "2026-12-01T10:05:00Z",
                "third line, 150 seconds later",
            ),
            say(
                BANKS,
                4,
                7,
                "2026-12-01T10:09:00Z",
                "four minutes after the third",
            ),
            say(BANKS, 5, 8, "2026-12-01T10:09:30Z", "someone else"),
            say(
                BANKS,
                6,
                7,
                "2026-12-01T10:10:00Z",
                "the first sender again",
            ),
            say(BANKS, 7, 7, "2026-12-01T10:10:30Z", "and once more"),
        ],
    );
    archive.index();
    let threads: Vec<i64> = (1..=7).map(|id| archive.thread_of(BANKS, id)).collect();
    assert_eq!(threads, [1, 1, 1, 4, 5, 6, 6]);
}

#[test]
fn a_message_with_a_reply_or_a_topic_does_not_join_by_time() {
    let archive = Archive::new();
    append(
        &archive,
        BANKS,
        vec![
            say(
                BANKS,
                1,
                7,
                "2026-12-01T10:00:00Z",
                "a standalone message of mine",
            ),
            reply(BANKS, 2, 99, 7, "2026-12-01T10:00:30Z"),
            say(
                BANKS,
                3,
                7,
                "2026-12-01T10:01:00Z",
                "a follow-up of the reply",
            ),
            in_topic(BANKS, 4, 50, 7, "2026-12-01T10:01:30Z"),
        ],
    );
    archive.index();
    let threads: Vec<i64> = (1..=4).map(|id| archive.thread_of(BANKS, id)).collect();
    assert_eq!(threads, [1, 2, 2, 4]);
}

fn pseudo_random_chat(chat: i64) -> Vec<MessageRecord> {
    let mut seed = 12_345_u64;
    let mut next = move |bound: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % bound
    };
    let mut messages = Vec::new();
    for index in 1..=240_i64 {
        let id = index * 2;
        let seconds = index * 70;
        let date = format!(
            "2026-11-{:02}T{:02}:{:02}:{:02}Z",
            1 + seconds / 86_400,
            (seconds / 3600) % 24,
            (seconds / 60) % 60,
            seconds % 60
        );
        let mut record = say(
            chat,
            id,
            1 + next(3) as i64,
            &date,
            "a line of conversation",
        );
        match next(6) {
            0 if index > 1 => {
                record.reply_to_msg_id = Some(2 * (1 + next(index as u64 - 1) as i64))
            }
            1 => record.topic_id = Some(1000 + next(3) as i64),
            _ => {}
        }
        messages.push(record);
    }
    messages
}

#[test]
fn appending_in_order_gives_what_a_full_recompute_gives() {
    let messages = pseudo_random_chat(BANKS);

    let in_order = Archive::new();
    for chunk in messages.chunks(40) {
        append(&in_order, BANKS, chunk.to_vec());
        in_order.index();
    }

    let newest_first = Archive::new();
    for chunk in messages.chunks(40).rev() {
        append(&newest_first, BANKS, chunk.to_vec());
        newest_first.index();
    }

    let once = Archive::new();
    append(&once, BANKS, messages.clone());
    once.index();

    let expected: BTreeMap<_, _> = once.threads();
    assert_eq!(in_order.threads(), expected, "one attach per message");
    assert_eq!(newest_first.threads(), expected, "late history recomputes");
    assert!(
        expected
            .values()
            .filter_map(|t| *t)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            > 10,
        "the data has real threads in it"
    );
}

#[test]
fn a_reconciled_chat_recomputes_its_threads() {
    let archive = Archive::new();
    append(
        &archive,
        BANKS,
        vec![
            say(BANKS, 1, 1, "2026-09-01T10:00:00Z", "the first"),
            reply(BANKS, 2, 1, 2, "2026-09-02T10:00:00Z"),
        ],
    );
    archive.index();
    assert_eq!(archive.thread_of(BANKS, 2), 1);
    archive
        .writer(BANKS, 1_000_000)
        .write_month(
            &archive.state(BANKS),
            "2026-09",
            &[
                say(BANKS, 1, 1, "2026-09-01T10:00:00Z", "the first, reworded"),
                say(
                    BANKS,
                    2,
                    2,
                    "2026-09-02T10:00:00Z",
                    "not an answer any more",
                ),
            ],
        )
        .expect("written");
    archive.index();
    assert_eq!(archive.thread_of(BANKS, 2), 2);
}

fn ad(chat: i64, id: i64, date: &str, text: &str) -> MessageRecord {
    say(chat, id, 40 + id, date, text)
}

fn three_ads() -> Archive {
    let archive = Archive::new();
    append(
        &archive,
        BANKS,
        vec![
            ad(
                BANKS,
                5,
                "2026-12-03T10:00:00Z",
                "Selling a bicycle in good condition, call 099 123 456 https://a.example/x",
            ),
            ad(BANKS, 6, "2026-12-03T11:00:00Z", "thanks, see you tomorrow"),
        ],
    );
    append(
        &archive,
        WINE,
        vec![
            ad(
                WINE,
                7,
                "2026-12-02T10:00:00Z",
                "SELLING a bicycle in good condition, call 098 765 432 https://b.example/y",
            ),
            ad(WINE, 8, "2026-12-02T11:00:00Z", "thanks, see you tomorrow"),
        ],
    );
    append(
        &archive,
        THIRD,
        vec![
            ad(
                THIRD,
                9,
                "2026-12-04T10:00:00Z",
                "Selling a bicycle in good condition, call 091 000 111 www.c.example",
            ),
            ad(
                THIRD,
                10,
                "2026-12-04T11:00:00Z",
                "thanks, see you tomorrow",
            ),
            ad(
                THIRD,
                11,
                "2026-12-04T12:00:00Z",
                "Selling a motorbike in good condition, call 091 000 111",
            ),
        ],
    );
    archive.index();
    archive
}

#[test]
fn the_same_ad_in_three_chats_is_one_duplicate_group() {
    let archive = three_ads();
    let reader = archive.reader();
    let request = SearchRequest::new("bicycle");
    let all = reader.search(&request, &context()).expect("searched");
    assert_eq!(all.total, 3);
    assert!(all.hits.iter().all(|hit| hit.also_in_chats.is_none()));

    let options = SearchOptions {
        hide_duplicates: true,
    };
    let page = reader
        .search_with(&request, &options, &context())
        .expect("searched");
    assert_eq!(page.total, 1);
    let hit = &page.hits[0];
    assert_eq!(
        (hit.chat_id, hit.msg_id),
        (WINE, 7),
        "the earliest copy stays"
    );
    assert_eq!(hit.also_in_chats, Some(2));

    let motorbike = reader
        .search_with(&SearchRequest::new("motorbike"), &options, &context())
        .expect("searched");
    assert_eq!(motorbike.hits[0].also_in_chats, Some(0), "another text");

    let short = reader
        .search_with(&SearchRequest::new("thanks"), &options, &context())
        .expect("searched");
    assert_eq!(short.total, 3, "a short text has no fingerprint");
    assert!(short.hits.iter().all(|hit| hit.also_in_chats.is_none()));
}

#[test]
fn hiding_duplicates_works_with_other_filters_and_pages() {
    let archive = three_ads();
    let reader = archive.reader();
    let options = SearchOptions {
        hide_duplicates: true,
    };
    let mut request = SearchRequest::new("selling period:2026-12");
    request.limit = 1;
    request.offset = 1;
    let page = reader
        .search_with(&request, &options, &context())
        .expect("searched");
    assert_eq!(page.total, 2);
    assert_eq!(page.hits.len(), 1);
    assert_eq!((page.hits[0].chat_id, page.hits[0].msg_id), (WINE, 7));
    request.text = "selling chat:banks";
    let in_one_chat = reader
        .search_with(&request, &options, &context())
        .expect("searched");
    assert_eq!(
        in_one_chat.total, 1,
        "the copy in this chat is the one left"
    );
}

fn stats_archive() -> Archive {
    let archive = Archive::new();
    append(
        &archive,
        BANKS,
        vec![
            say(BANKS, 1, 1, "2026-12-07T02:00:00Z", "bank one"),
            say(BANKS, 2, 2, "2026-12-07T03:00:00Z", "bank two"),
            reply(BANKS, 3, 2, 3, "2026-12-07T15:00:00Z"),
            reply(BANKS, 4, 2, 1, "2026-12-08T15:00:00Z"),
            say(BANKS, 5, 2, "2026-12-14T15:00:00Z", "bank five"),
        ],
    );
    append(
        &archive,
        WINE,
        vec![
            say(WINE, 1, 1, "2026-12-08T15:00:00Z", "bank of the river"),
            say(WINE, 2, 2, "2026-12-09T15:00:00Z", "wine only"),
        ],
    );
    archive
}

fn bucket_list(page: &homedeck_knowledge::stats::StatsPage) -> Vec<(String, u64)> {
    page.buckets
        .iter()
        .map(|bucket| (bucket.label.clone(), bucket.count))
        .collect()
}

#[test]
fn stats_group_by_day_week_chat_and_topic() {
    let archive = stats_archive();
    let topics = TopicSet::new(
        vec![
            TopicDef {
                id: "banks".to_string(),
                title: "Banks".to_string(),
                include: vec!["bank".to_string()],
                ..TopicDef::default()
            },
            TopicDef {
                id: "wine".to_string(),
                title: "Wine".to_string(),
                include: vec!["wine".to_string()],
                ..TopicDef::default()
            },
        ],
        1,
    );
    let mut writer = IndexWriter::open(&archive.index_path(), &archive.root()).expect("opened");
    writer
        .set_topics(topics, &CancellationToken::new())
        .expect("topics");
    pass(&mut writer, &archive.root());
    drop(writer);
    let reader = archive.reader();
    let stats = |text: &str, group_by| {
        let mut request = StatsRequest::new(text);
        request.group_by = group_by;
        reader.stats(&request, &context()).expect("stats")
    };

    let pairs = |list: &[(&str, u64)]| -> Vec<(String, u64)> {
        list.iter().map(|(k, n)| (k.to_string(), *n)).collect()
    };

    let days = stats("period:2026-12", GroupBy::Day);
    assert_eq!(days.total, 7);
    assert_eq!(
        bucket_list(&days),
        pairs(&[
            ("2026-12-06", 1),
            ("2026-12-07", 2),
            ("2026-12-08", 2),
            ("2026-12-09", 1),
            ("2026-12-14", 1),
        ]),
        "midnight is the user's, not UTC's: 02:00Z is still the 6th in Montevideo"
    );

    let weeks = stats("bank period:2026-12", GroupBy::Week);
    assert_eq!(
        bucket_list(&weeks),
        pairs(&[("2026-11-30", 1), ("2026-12-07", 2), ("2026-12-14", 1)]),
        "a week starts on Monday"
    );

    let chats = stats("period:2026-12", GroupBy::Chat);
    assert_eq!(
        bucket_list(&chats),
        pairs(&[("Banks of Uruguay", 5), ("Wine Club", 2)])
    );

    let by_topic = stats("period:2026-12", GroupBy::Topic);
    assert_eq!(bucket_list(&by_topic), pairs(&[("Banks", 4), ("Wine", 1)]));
    assert_eq!(by_topic.buckets[0].key, "banks");

    let busiest = stats("period:2026-12", GroupBy::Thread);
    assert_eq!(busiest.threads.len(), 1);
    let thread = &busiest.threads[0];
    assert_eq!(
        (thread.chat_id, thread.thread_id, thread.messages),
        (BANKS, 2, 3)
    );

    let narrowed = stats("period:2026-12-08", GroupBy::Thread);
    assert!(
        narrowed.threads.is_empty(),
        "one message of a thread is not a discussion"
    );
}

fn topic(id: &str, include: &[&str]) -> TopicDef {
    TopicDef {
        id: id.to_string(),
        title: id.to_uppercase(),
        include: include.iter().map(|word| word.to_string()).collect(),
        ..TopicDef::default()
    }
}

fn topic_archive() -> Archive {
    let archive = Archive::new();
    append(
        &archive,
        BANKS,
        vec![
            say(
                BANKS,
                1,
                1,
                "2026-12-01T10:00:00Z",
                "The bank opened an account for me",
            ),
            say(BANKS, 2, 2, "2026-12-02T10:00:00Z", "A bank and a wine bar"),
            say(
                BANKS,
                3,
                3,
                "2026-12-03T10:00:00Z",
                "ITA\u{da} queue is long today",
            ),
            say(BANKS, 4, 1, "2026-12-04T10:00:00Z", "Itau"),
            say(
                BANKS,
                5,
                2,
                "2026-12-05T10:00:00Z",
                "how to open an account abroad",
            ),
            say(BANKS, 6, 3, "2026-12-06T10:00:00Z", "nothing about money"),
        ],
    );
    append(
        &archive,
        WINE,
        vec![say(
            WINE,
            1,
            1,
            "2026-12-07T10:00:00Z",
            "The bank of the river",
        )],
    );
    archive
}

fn banks() -> TopicDef {
    TopicDef {
        id: "banks".to_string(),
        title: "Banks".to_string(),
        include: vec!["bank".to_string(), "Ita\u{fa}".to_string()],
        phrases: vec!["open an account".to_string()],
        exclude: vec!["WINE".to_string()],
        min_len: 10,
        ..TopicDef::default()
    }
}

fn with_topics(archive: &Archive, defs: Vec<TopicDef>, hash: u64) -> TopicRefresh {
    let mut writer = IndexWriter::open(&archive.index_path(), &archive.root()).expect("opened");
    let outcome = writer
        .set_topics(TopicSet::new(defs, hash), &CancellationToken::new())
        .expect("topics");
    pass(&mut writer, &archive.root());
    outcome
}

#[test]
fn a_topic_matches_include_words_and_skips_exclude_words() {
    let archive = topic_archive();
    with_topics(&archive, vec![banks()], 1);
    assert_eq!(archive.found("topic:banks"), [1, 5, 3, 1]);
    assert_eq!(archive.found("topic:BANKS chat:wine"), [1]);
    assert_eq!(archive.found("topic:banks -river"), [5, 3, 1]);
    assert_eq!(archive.found("topic:banks account"), [5, 1]);
    let topics = archive.reader().topics().expect("topics");
    assert_eq!(
        (
            topics[0].id.as_str(),
            topics[0].title.as_str(),
            topics[0].messages
        ),
        ("banks", "Banks", 4)
    );
}

#[test]
fn a_topic_can_be_limited_to_chats() {
    let archive = topic_archive();
    let only_wine = TopicDef {
        chats: vec!["Wine Club".to_string()],
        ..banks()
    };
    with_topics(&archive, vec![only_wine], 1);
    assert_eq!(archive.found("topic:banks"), [1]);
    let wine_chat = archive.page("topic:banks").hits[0].chat_id;
    assert_eq!(wine_chat, WINE);
}

#[test]
fn an_unknown_topic_is_an_error_that_names_the_known_ones() {
    let archive = topic_archive();
    with_topics(&archive, vec![banks(), topic("money", &["money"])], 1);
    let error = archive
        .try_search(&SearchRequest::new("topic:cats"))
        .expect_err("unknown");
    let text = error.to_string();
    assert!(
        text.contains("banks, money") && text.contains("character 1"),
        "{text}"
    );
    assert_eq!(archive.found("topic:money"), [6]);
}

#[test]
fn topics_are_recomputed_when_the_file_changes() {
    let archive = topic_archive();
    assert_eq!(
        with_topics(&archive, vec![banks()], 1),
        TopicRefresh::Recomputed
    );
    assert_eq!(archive.found("topic:banks"), [1, 5, 3, 1]);

    assert_eq!(
        with_topics(&archive, vec![banks()], 1),
        TopicRefresh::Unchanged
    );

    let narrower = TopicDef {
        include: vec!["river".to_string()],
        phrases: Vec::new(),
        ..banks()
    };
    assert_eq!(
        with_topics(&archive, vec![narrower], 2),
        TopicRefresh::Recomputed
    );
    assert_eq!(archive.found("topic:banks"), [1]);

    assert_eq!(
        with_topics(&archive, Vec::new(), 3),
        TopicRefresh::Recomputed
    );
    assert!(archive.reader().topics().expect("topics").is_empty());
    assert!(archive.found("river").len() == 1);
}

#[test]
fn new_and_edited_messages_are_judged_by_the_current_topics() {
    let archive = topic_archive();
    with_topics(&archive, vec![banks()], 1);
    append(
        &archive,
        BANKS,
        vec![say(
            BANKS,
            7,
            1,
            "2026-12-08T10:00:00Z",
            "another bank has opened",
        )],
    );
    archive.append(
        BANKS,
        &[support::edit(
            BANKS,
            6,
            "2026-12-09T10:00:00Z",
            "a bank after all, edited",
        )],
    );
    with_topics(&archive, vec![banks()], 1);
    assert_eq!(
        archive.found("topic:banks"),
        [7, 1, 6, 5, 3, 1].map(|id| id)
    );
}

#[test]
fn text_changed_while_no_topics_were_given_makes_the_stored_hits_void() {
    let archive = topic_archive();
    with_topics(&archive, vec![banks()], 1);
    append(
        &archive,
        BANKS,
        vec![say(
            BANKS,
            7,
            1,
            "2026-12-08T10:00:00Z",
            "another bank has opened",
        )],
    );
    archive.index();
    assert!(!archive.found("another").is_empty());
    assert_eq!(
        with_topics(&archive, vec![banks()], 1),
        TopicRefresh::Recomputed
    );
    assert!(archive.found("topic:banks").contains(&7));
}

#[test]
fn a_topic_that_names_chats_is_judged_again_when_the_chats_change() {
    let archive = topic_archive();
    let only_wine = TopicDef {
        chats: vec!["Wine Club".to_string()],
        ..banks()
    };
    let refresh = |archive: &Archive| with_topics(archive, vec![only_wine.clone()], 1);
    assert_eq!(refresh(&archive), TopicRefresh::Recomputed);
    assert_eq!(
        refresh(&archive),
        TopicRefresh::Recomputed,
        "the chats were not there yet the first time"
    );
    assert_eq!(refresh(&archive), TopicRefresh::Unchanged);
}
