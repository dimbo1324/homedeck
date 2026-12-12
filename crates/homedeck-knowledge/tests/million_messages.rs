//! A million invented messages. Heavy, so `#[ignore]`: run by the weekly job, or with
//! `cargo test -p homedeck-knowledge --release --test million_messages -- --ignored --nocapture`.

mod support;

use std::time::{Duration, Instant};

use homedeck_chats::{Record, UtcSeconds};
use homedeck_knowledge::index::{IndexWriter, SearchRequest, Sort};
use support::{Archive, BANKS, WINE, at, message, pass};

const MESSAGES: i64 = 1_000_000;
const WORDS: [&str; 24] = [
    "bank",
    "account",
    "transfer",
    "wine",
    "residence",
    "permit",
    "river",
    "market",
    "price",
    "street",
    "office",
    "letter",
    "window",
    "summer",
    "coffee",
    "ticket",
    "garden",
    "doctor",
    "school",
    "bridge",
    "kitchen",
    "battery",
    "holiday",
    "weather",
];

/// Deterministic, so two runs measure the same archive.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % sides
    }
}

fn build() -> Archive {
    let archive = Archive::new();
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    let start = at("2024-12-12T00:00:00Z").0;
    for chat_id in [BANKS, WINE] {
        let mut state = archive.state(chat_id);
        let writer = archive.writer(chat_id, 20_000_000);
        for block in 0..(MESSAGES / 2 / 10_000) {
            let records: Vec<Record> = (0..10_000)
                .map(|step| {
                    let id = block * 10_000 + step + 1;
                    let mut text = String::new();
                    for _ in 0..4 + dice.roll(16) {
                        text.push_str(WORDS[dice.roll(WORDS.len() as u64) as usize]);
                        text.push(' ');
                    }
                    if dice.roll(5_000) == 0 {
                        text.push_str("needle");
                    }
                    let mut record = message(chat_id, id, "2026-01-01T00:00:00Z", &text);
                    record.date = UtcSeconds(start + id * 126);
                    Record::Message(record)
                })
                .collect();
            state = writer.append(&state, &records).expect("appended");
        }
    }
    archive
}

#[test]
#[ignore = "heavy: a million messages"]
fn a_million_messages_are_indexed_and_searched_in_bounded_time() {
    let archive = build();
    let begun = Instant::now();
    archive.index();
    let indexing = begun.elapsed();
    let size = std::fs::metadata(archive.index_path())
        .expect("the index")
        .len();
    eprintln!(
        "indexed {MESSAGES} messages in {indexing:.1?}, {} MB",
        size / 1_000_000
    );

    let queries = [
        ("needle", None, Sort::Newest),
        ("bank", None, Sort::Newest),
        ("bank", None, Sort::Oldest),
        ("bank account transfer", None, Sort::Newest),
        ("\"residence permit\"", None, Sort::Newest),
        ("bank -wine -river", None, Sort::Newest),
        ("needle OR battery", None, Sort::Newest),
        ("coffee chat:banks", None, Sort::Newest),
        ("bank", Some("7d"), Sort::Newest),
        ("bank", Some("2026-03"), Sort::Newest),
        ("needle", Some("2025"), Sort::Oldest),
        ("needle", None, Sort::Relevance),
        ("ba", None, Sort::Newest),
        ("from:501 bank", None, Sort::Newest),
    ];
    let mut times: Vec<(Duration, &str)> = Vec::new();
    for (text, period, sort) in queries {
        for offset in [0, 20, 200] {
            let request = SearchRequest {
                period,
                sort,
                offset,
                ..SearchRequest::new(text)
            };
            let begun = Instant::now();
            let page = archive.try_search(&request).expect("searched");
            let time = begun.elapsed();
            if offset == 0 {
                eprintln!("{time:>9.1?}  {text} {period:?} {sort:?}: {}", page.total);
                assert!(page.total > 0, "{text}");
            }
            times.push((time, text));
        }
    }
    times.sort();
    let p95 = times[times.len() * 95 / 100];
    eprintln!("p95 {p95:.1?}, slowest {:.1?}", times[times.len() - 1]);

    archive.append_messages(&[message(BANKS, MESSAGES, "2026-12-11T12:00:00Z", "one more")]);
    let mut writer = IndexWriter::open(&archive.index_path(), &archive.root()).expect("opened");
    let begun = Instant::now();
    pass(&mut writer, &archive.root());
    let pass_time = begun.elapsed();
    eprintln!("a pass with one new message: {pass_time:.1?}");

    assert!(indexing < Duration::from_secs(15 * 60), "{indexing:?}");
    assert!(p95.0 < Duration::from_millis(300), "{p95:?}");
    assert!(pass_time < Duration::from_secs(5), "{pass_time:?}");
}
