use jiff::Timestamp;
use pretty_assertions::assert_eq;
use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;

fn at() -> Timestamp {
    "2026-12-20T23:59:59Z".parse().expect("an instant")
}

fn line(fields: Value) -> Vec<u8> {
    fields.to_string().into_bytes()
}

fn finished(process: &str, outcome: &str, elapsed_ms: u64) -> Value {
    json!({
        "msg": "finished",
        "process": process,
        "outcome": outcome,
        "elapsed_ms": elapsed_ms,
    })
}

fn sums_of(durations: &[u64]) -> Sums {
    let mut sums = Sums::default();
    for duration in durations {
        let value = i64::try_from(*duration).expect("small");
        sums.count += 1;
        sums.total_ms += value;
        sums.max_ms = sums.max_ms.max(value);
        sums.buckets[bucket_of(*duration)] += 1;
    }
    sums
}

#[test]
fn a_finished_line_becomes_one_key_and_its_sums() {
    let text = line(json!({
        "msg": "finished",
        "process": "tools.call",
        "outcome": "ok",
        "elapsed_ms": 120,
        "tool": "search_messages",
        "rows": 3,
        "bytes": 10,
        "chars": 7,
        "events": 2,
        "prompt_tokens": 5,
        "completion_tokens": 6,
    }));
    let (key, sums) = parse("agent", at(), &text).expect("a finished line");
    assert_eq!(
        key,
        Key {
            day: "2026-12-20".into(),
            service: "agent".into(),
            process: "tools.call".into(),
            label: "tool=search_messages".into(),
            outcome: "ok".into(),
        }
    );
    let mut buckets = [0_i64; BUCKETS];
    buckets[4] = 1;
    assert_eq!(
        sums,
        Sums {
            count: 1,
            total_ms: 120,
            max_ms: 120,
            buckets,
            tokens_in: 5,
            tokens_out: 6,
            events: 2,
            bytes: 10,
            chars: 7,
            row_count: 3,
        }
    );
}

#[test]
fn the_day_is_the_utc_day_of_the_instant_whatever_its_offset() {
    let text = line(finished("control.job", "ok", 5));
    for (instant, day) in [
        ("2026-12-20T23:59:59Z", "2026-12-20"),
        ("2026-12-21T00:00:00Z", "2026-12-21"),
        ("2026-12-21T01:00:00+03:00", "2026-12-20"),
        ("2026-12-20T22:00:00-03:00", "2026-12-21"),
    ] {
        let moment: Timestamp = instant.parse().expect("an instant");
        let (key, _) = parse("control-api", moment, &text).expect("a finished line");
        assert_eq!(key.day, day, "{instant}");
    }
}

#[test]
fn durations_fall_into_the_first_bucket_that_holds_them() {
    for (elapsed, bucket) in [
        (0, 0),
        (10, 0),
        (11, 1),
        (25, 1),
        (26, 2),
        (100, 3),
        (101, 4),
        (900_000, 13),
        (900_001, 14),
        (3_600_000, 14),
        (3_600_001, 15),
        (u64::MAX, 15),
    ] {
        assert_eq!(bucket_of(elapsed), bucket, "{elapsed}");
    }
    assert_eq!(BUCKETS, BUCKET_BOUNDS_MS.len() + 1);
    assert!(BUCKET_BOUNDS_MS.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn lines_that_are_not_a_finished_process_are_not_counted() {
    let valid = finished("tools.call", "ok", 5);
    let mut other_message = valid.clone();
    other_message["msg"] = json!("started");
    let mut no_process = valid.clone();
    no_process
        .as_object_mut()
        .expect("an object")
        .remove("process");
    let mut no_outcome = valid.clone();
    no_outcome
        .as_object_mut()
        .expect("an object")
        .remove("outcome");
    let mut odd_outcome = valid.clone();
    odd_outcome["outcome"] = json!("exploded");
    let mut spaced_process = valid.clone();
    spaced_process["process"] = json!("tools call");
    let mut long_process = valid.clone();
    long_process["process"] = json!("p".repeat(65));
    let mut empty_process = valid.clone();
    empty_process["process"] = json!("");
    let mut numeric_msg = valid.clone();
    numeric_msg["msg"] = json!(7);
    let mut mentions_it = json!({ "msg": "started", "process": "x.y", "outcome": "ok" });
    mentions_it["note"] = json!("finished");
    for (name, value) in [
        ("another message", other_message),
        ("no process", no_process),
        ("no outcome", no_outcome),
        ("an unknown outcome", odd_outcome),
        ("a process with a space", spaced_process),
        ("a long process", long_process),
        ("an empty process", empty_process),
        ("a number as the message", numeric_msg),
        ("finished only in another field", mentions_it),
    ] {
        assert!(parse("agent", at(), &line(value)).is_none(), "{name}");
    }
    for (name, raw) in [
        ("empty", &b""[..]),
        ("plain text", &b"finished"[..]),
        ("not an object", &b"[\"finished\"]"[..]),
        ("broken json", &b"{\"msg\":\"finished\""[..]),
        ("leading space", &b" {\"msg\":\"finished\"}"[..]),
        ("a json string", &b"\"finished\""[..]),
    ] {
        assert!(parse("agent", at(), raw).is_none(), "{name}");
    }
}

#[test]
fn a_service_that_is_not_a_plain_name_is_refused() {
    let text = line(finished("tools.call", "ok", 5));
    let long = "s".repeat(65);
    for service in ["", "agent service", "a/b", long.as_str()] {
        assert!(parse(service, at(), &text).is_none(), "{service}");
    }
    assert!(parse("homedeck-agent_2.x", at(), &text).is_some());
}

#[test]
fn every_outcome_the_logs_use_is_accepted() {
    for outcome in OUTCOMES {
        let text = line(finished("tools.call", outcome, 5));
        let (key, _) = parse("agent", at(), &text).expect(outcome);
        assert_eq!(key.outcome, outcome);
    }
}

#[test]
fn a_duration_that_is_a_float_is_cut_and_anything_else_counts_as_zero() {
    for (value, expected) in [
        (json!(12.7), 12_i64),
        (json!(0.4), 0),
        (json!(-5.0), 0),
        (json!("slow"), 0),
        (json!(null), 0),
        (json!(-3), 0),
    ] {
        let mut fields = finished("tools.call", "ok", 0);
        fields["elapsed_ms"] = value.clone();
        let (_, sums) = parse("agent", at(), &line(fields)).expect("a finished line");
        assert_eq!(sums.total_ms, expected, "{value}");
        assert_eq!(sums.max_ms, expected, "{value}");
    }
    let mut missing = finished("tools.call", "ok", 0);
    missing
        .as_object_mut()
        .expect("an object")
        .remove("elapsed_ms");
    let (_, sums) = parse("agent", at(), &line(missing)).expect("a finished line");
    assert_eq!(sums.total_ms, 0);
    assert_eq!(sums.buckets[0], 1);
}

#[test]
fn counts_that_are_not_whole_numbers_are_zero_and_huge_ones_do_not_wrap() {
    let mut fields = finished("llm.chat", "ok", 5);
    fields["prompt_tokens"] = json!(-4);
    fields["completion_tokens"] = json!("many");
    fields["rows"] = json!(1.5);
    fields["bytes"] = json!(u64::MAX);
    let (_, sums) = parse("llm", at(), &line(fields)).expect("a finished line");
    assert_eq!(sums.tokens_in, 0);
    assert_eq!(sums.tokens_out, 0);
    assert_eq!(sums.row_count, 0);
    assert_eq!(sums.bytes, i64::MAX);
}

#[test]
fn only_the_named_fields_of_a_process_reach_its_label() {
    let mut fields = finished("llm.chat", "ok", 5);
    fields["alias"] = json!("smart-cloud");
    fields["model"] = json!("gemini/flash:free");
    fields["tool"] = json!("not_for_this_process");
    let (key, _) = parse("llm", at(), &line(fields)).expect("a finished line");
    assert_eq!(key.label, "alias=smart-cloud model=gemini/flash:free");

    let mut command = finished("bot.command", "ok", 5);
    command["kind"] = json!("button");
    command["name"] = json!("menu");
    command["preset"] = json!("week_report");
    let (key, _) = parse("bot", at(), &line(command)).expect("a finished line");
    assert_eq!(key.label, "kind=button name=menu preset=week_report");

    let mut partial = finished("bot.command", "ok", 5);
    partial["name"] = json!("report");
    let (key, _) = parse("bot", at(), &line(partial)).expect("a finished line");
    assert_eq!(key.label, "name=report");

    let mut unlabelled = finished("collect.part", "ok", 5);
    unlabelled["tool"] = json!("search_messages");
    unlabelled["alias"] = json!("smart-cloud");
    let (key, _) = parse("collector", at(), &line(unlabelled)).expect("a finished line");
    assert_eq!(key.label, "");
}

#[test]
fn every_labelled_process_names_fields_that_are_words_of_the_code() {
    let names: Vec<&str> = LABELLED.iter().map(|(name, _)| *name).collect();
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), names.len(), "a process listed twice");
    for (process, fields) in LABELLED {
        assert!(valid_name(process), "{process}");
        for (field, key) in *fields {
            assert!(valid_name(field), "{field}");
            assert!(valid_name(key), "{key}");
            assert!(
                !matches!(
                    *field,
                    "text" | "message" | "title" | "username" | "phone" | "error"
                ),
                "{process} would keep a free-text field: {field}"
            );
        }
    }
}

#[test]
fn a_label_value_is_a_short_ascii_word_and_anything_else_becomes_an_underscore() {
    for (value, expected) in [
        ("search_messages", Some("search_messages")),
        ("a b", Some("a_b")),
        ("привет", Some("______")),
        ("x,y;z", Some("x_y_z")),
        ("path/{id}:1.2-3", Some("path/{id}:1.2-3")),
        ("", None),
    ] {
        assert_eq!(clean_value(value).as_deref(), expected, "{value}");
    }
    let long = clean_value(&"a".repeat(100)).expect("a value");
    assert_eq!(long.len(), LABEL_VALUE_MAX);
}

#[test]
fn a_field_of_another_type_or_an_empty_one_leaves_no_label() {
    let mut fields = finished("tools.call", "ok", 5);
    fields["tool"] = json!(42);
    let (key, _) = parse("agent", at(), &line(fields)).expect("a finished line");
    assert_eq!(key.label, "");
    let mut empty = finished("tools.call", "ok", 5);
    empty["tool"] = json!("");
    let (key, _) = parse("agent", at(), &line(empty)).expect("a finished line");
    assert_eq!(key.label, "");
}

#[test]
fn the_kind_of_an_error_is_added_for_failed_and_retried_runs_only() {
    for (outcome, kept) in [
        ("failed", true),
        ("retry", true),
        ("ok", false),
        ("skipped", false),
        ("unfinished", false),
    ] {
        let mut fields = finished("tools.call", outcome, 5);
        fields["tool"] = json!("search_messages");
        fields["error"] = json!("LiteLLM answered 502 for alias smart-cloud");
        let (key, _) = parse("agent", at(), &line(fields)).expect("a finished line");
        let expected = if kept {
            "tool=search_messages error=litellm_answered_#_for_alias"
        } else {
            "tool=search_messages"
        };
        assert_eq!(key.label, expected, "{outcome}");
    }
}

#[test]
fn an_error_keeps_its_kind_and_never_what_follows_the_first_colon() {
    for (text, expected) in [
        (
            "LiteLLM answered 502 for alias smart-cloud",
            Some("litellm_answered_#_for_alias"),
        ),
        ("timeout: waited 30s for chat 777", Some("timeout")),
        (
            "connection refused (os error 111)",
            Some("connection_refused"),
        ),
        ("http 404 not found at /v1/x", Some("http_#_not_found_at")),
        ("abc123def a1b22c", Some("abc#def_a#b#c")),
        ("first line\nsecond line", Some("first_line")),
        ("  spaced   out  ", Some("spaced_out")),
        ("", None),
        ("   ", None),
        (": only a tail", None),
        ("(nothing before)", None),
        ("Привет мир", None),
    ] {
        assert_eq!(error_kind(text).as_deref(), expected, "{text:?}");
    }
}

#[test]
fn an_error_kind_is_cut_to_five_words_and_forty_eight_characters() {
    let kind = error_kind("a b c d e f g h").expect("a kind");
    assert_eq!(kind, "a_b_c_d_e");
    let wide = vec!["x".repeat(40); 5].join(" ");
    let kind = error_kind(&wide).expect("a kind");
    assert_eq!(kind.chars().count(), ERROR_KIND_MAX);
    assert!(!kind.contains(' '));
    let word = error_kind(&"y".repeat(60)).expect("a kind");
    assert_eq!(word.chars().count(), ERROR_WORD_MAX);
}

#[test]
fn a_value_found_by_key_is_never_taken_from_a_longer_key() {
    let label = "tool=search error=timeout alias=smart-cloud";
    assert_eq!(label_value(label, "tool"), Some("search"));
    assert_eq!(label_value(label, "error"), Some("timeout"));
    assert_eq!(label_value(label, "alias"), Some("smart-cloud"));
    assert_eq!(label_value(label, "to"), None);
    assert_eq!(label_value(label, "missing"), None);
    assert_eq!(label_value("toolbox=1", "tool"), None);
    assert_eq!(label_value("", "tool"), None);
    assert_eq!(label_value("tool=", "tool"), Some(""));
}

#[test]
fn no_text_of_a_line_survives_into_the_key_or_the_sums() {
    let mut fields = finished("collect.part", "failed", 5);
    for field in [
        "text", "message", "title", "username", "phone", "name", "hash", "path", "chat",
    ] {
        fields[field] = json!("SECRET-invented-words");
    }
    fields["error"] = json!("SECRET text: SECRET-invented-words");
    fields["service"] = json!("SECRET-service");
    let (key, sums) = parse("collector", at(), &line(fields)).expect("a finished line");
    let shown = format!("{key:?} {sums:?}");
    assert!(
        !shown.contains("SECRET-invented") && !shown.contains("SECRET-service"),
        "{shown}"
    );
    assert_eq!(key.service, "collector");
    assert_eq!(key.label, "error=secret_text");
}

#[test]
fn a_book_adds_lines_of_one_key_and_keeps_other_days_and_outcomes_apart() {
    let mut book = FigureBook::default();
    assert!(book.is_empty());
    assert_eq!(book.runs(), 0);
    let ok = line(finished("tools.call", "ok", 20));
    let slow = line(finished("tools.call", "ok", 700));
    let failed = line(finished("tools.call", "failed", 5));
    assert!(book.add_line("agent", at(), &ok));
    assert!(book.add_line("agent", at(), &slow));
    assert!(book.add_line("agent", at(), &failed));
    let next_day: Timestamp = "2026-12-21T00:00:01Z".parse().expect("an instant");
    assert!(book.add_line("agent", next_day, &ok));
    assert!(book.add_line("other", at(), &ok));
    assert!(!book.add_line("agent", at(), b"not a line"));
    assert!(!book.add_line("agent", at(), &line(json!({ "msg": "started" }))));
    assert!(!book.is_empty());
    assert_eq!(book.len(), 4);
    assert_eq!(book.runs(), 5);
    let merged = book
        .entries()
        .find(|(key, _)| key.day == "2026-12-20" && key.service == "agent" && key.outcome == "ok")
        .map(|(_, sums)| sums.clone())
        .expect("the merged entry");
    assert_eq!(merged.count, 2);
    assert_eq!(merged.total_ms, 720);
    assert_eq!(merged.max_ms, 700);
    assert_eq!(merged.buckets[bucket_of(20)], 1);
    assert_eq!(merged.buckets[bucket_of(700)], 1);
}

#[test]
fn adding_sums_adds_everything_and_keeps_the_slowest() {
    let mut first = sums_of(&[10, 300]);
    first.tokens_in = 4;
    first.bytes = 9;
    let mut second = sums_of(&[5_000]);
    second.tokens_in = 6;
    second.bytes = 1;
    second.row_count = 2;
    first.add(&second);
    assert_eq!(first.count, 3);
    assert_eq!(first.total_ms, 5_310);
    assert_eq!(first.max_ms, 5_000);
    assert_eq!(first.tokens_in, 10);
    assert_eq!(first.bytes, 10);
    assert_eq!(first.row_count, 2);
    assert_eq!(first.buckets.iter().sum::<i64>(), 3);
}

#[test]
fn adding_sums_saturates_instead_of_wrapping() {
    let mut big = Sums {
        count: i64::MAX,
        total_ms: i64::MAX,
        ..Sums::default()
    };
    big.buckets[0] = i64::MAX;
    let one = sums_of(&[1]);
    big.add(&one);
    assert_eq!(big.count, i64::MAX);
    assert_eq!(big.total_ms, i64::MAX);
    assert_eq!(big.buckets[0], i64::MAX);
}

#[test]
fn percentiles_come_from_the_buckets_and_never_pass_the_slowest_run() {
    let mut durations = vec![5_u64; 90];
    durations.extend([700; 10]);
    let sums = sums_of(&durations);
    assert_eq!(sums.percentile_ms(0.5), 10);
    assert_eq!(sums.percentile_ms(0.95), 700);
    assert_eq!(sums.percentile_ms(1.0), 700);
    assert_eq!(sums.percentile_ms(0.0), 10);
    assert_eq!(sums.percentile_ms(7.0), 700);
    assert_eq!(sums.percentile_ms(-1.0), 10);

    let single = sums_of(&[120]);
    assert_eq!(single.percentile_ms(0.5), 120);
    assert_eq!(single.percentile_ms(0.95), 120);

    let beyond = sums_of(&[5_000_000, 20]);
    assert_eq!(beyond.percentile_ms(1.0), 5_000_000);
    assert_eq!(beyond.percentile_ms(0.5), 25);
}

#[test]
fn percentiles_of_nothing_are_zero_and_so_is_the_mean() {
    let empty = Sums::default();
    for p in [0.0, 0.5, 0.95, 1.0] {
        assert_eq!(empty.percentile_ms(p), 0);
    }
    assert_eq!(empty.mean_ms(), 0);
    assert_eq!(sums_of(&[100, 200, 300]).mean_ms(), 200);
    assert_eq!(sums_of(&[1, 2]).mean_ms(), 1);
}

#[test]
fn buckets_that_add_up_give_the_percentile_of_all_the_runs() {
    let early = sums_of(&[10, 20, 30]);
    let late = sums_of(&[2_000, 40_000]);
    let mut together = early.clone();
    together.add(&late);
    assert_eq!(together, sums_of(&[10, 20, 30, 2_000, 40_000]));
    assert_eq!(together.percentile_ms(1.0), 40_000);
}

proptest! {
    #[test]
    fn an_estimate_is_never_below_the_true_quantile_and_never_above_the_slowest(
        durations in proptest::collection::vec(0u64..5_000_000, 1..200),
        p in 0.0f64..=1.0,
    ) {
        let sums = sums_of(&durations);
        let estimate = sums.percentile_ms(p);
        let mut sorted = durations.clone();
        sorted.sort_unstable();
        let rank = (((p * sorted.len() as f64).ceil() as usize).max(1)).min(sorted.len());
        prop_assert!(estimate >= sorted[rank - 1], "{estimate} < {}", sorted[rank - 1]);
        prop_assert!(estimate <= *sorted.last().expect("a value"));
    }

    #[test]
    fn percentiles_never_fall_as_the_rank_rises(
        durations in proptest::collection::vec(0u64..5_000_000, 1..100),
        low in 0.0f64..=1.0,
        high in 0.0f64..=1.0,
    ) {
        let (low, high) = if low <= high { (low, high) } else { (high, low) };
        let sums = sums_of(&durations);
        prop_assert!(sums.percentile_ms(low) <= sums.percentile_ms(high));
        prop_assert_eq!(
            sums.percentile_ms(1.0),
            *durations.iter().max().expect("a value")
        );
    }

    #[test]
    fn adding_two_halves_equals_counting_the_whole(
        left in proptest::collection::vec(0u64..5_000_000, 0..60),
        right in proptest::collection::vec(0u64..5_000_000, 0..60),
    ) {
        let mut both = sums_of(&left);
        both.add(&sums_of(&right));
        let all: Vec<u64> = left.iter().chain(right.iter()).copied().collect();
        prop_assert_eq!(both, sums_of(&all));
    }

    #[test]
    fn a_duration_lands_in_a_bucket_that_holds_it_and_not_the_one_before(elapsed in any::<u64>()) {
        let bucket = bucket_of(elapsed);
        prop_assert!(bucket < BUCKETS);
        if let Some(bound) = BUCKET_BOUNDS_MS.get(bucket) {
            prop_assert!(elapsed <= *bound);
        }
        if bucket > 0 {
            prop_assert!(elapsed > BUCKET_BOUNDS_MS[bucket - 1]);
        }
    }

    #[test]
    fn no_byte_sequence_makes_the_parser_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
        let _ = parse("agent", at(), &bytes);
    }

    #[test]
    fn a_free_text_field_never_reaches_the_key(words in "[a-z]{6,20}", error in "[ -~]{0,60}") {
        let mut fields = finished("collect.part", "failed", 5);
        fields["text"] = json!(format!("SECRET-{words}"));
        fields["title"] = json!(format!("SECRET-{words}"));
        fields["error"] = json!(error);
        let (key, _) = parse("collector", at(), &line(fields)).expect("a finished line");
        prop_assert!(!format!("{key:?}").contains("SECRET"));
        prop_assert!(!key.label.contains("SECRET"));
    }

    #[test]
    fn a_label_value_is_short_and_made_of_safe_characters(value in any::<String>()) {
        if let Some(cleaned) = clean_value(&value) {
            prop_assert!(cleaned.chars().count() <= LABEL_VALUE_MAX);
            prop_assert!(cleaned.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':' | '/' | '{' | '}')
            }));
        } else {
            prop_assert!(value.is_empty());
        }
    }

    #[test]
    fn an_error_kind_is_a_short_lowercase_token_without_digits_or_spaces(text in any::<String>()) {
        if let Some(kind) = error_kind(&text) {
            prop_assert!(!kind.is_empty());
            prop_assert!(kind.chars().count() <= ERROR_KIND_MAX);
            prop_assert!(kind.chars().all(|c| {
                c.is_ascii_lowercase() || matches!(c, '#' | '-' | '.' | '/' | '_')
            }), "{kind}");
        }
    }
}
