use jiff::Timestamp;
use serde_json::json;

use super::{bytes, clip, duration, opt, opt_time, pretty_json, table, time, yes_no};

#[test]
fn a_table_aligns_columns_and_rules_the_header() {
    let rows = vec![
        vec!["a".to_string(), "long value".to_string()],
        vec!["bbb".to_string(), "x".to_string()],
    ];
    let text = table(&["name", "value"], &rows);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "name  value");
    assert_eq!(lines[1], "----  ----------");
    assert_eq!(lines[2], "a     long value");
    assert_eq!(lines[3], "bbb   x");
}

#[test]
fn a_table_pads_by_characters_not_bytes() {
    let rows = vec![vec!["чат".to_string(), "1".to_string()]];
    let lines: Vec<String> = table(&["name", "n"], &rows)
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(lines[2], "чат   1");
}

#[test]
fn an_empty_table_is_just_its_header() {
    let text = table(&["a", "b"], &[]);
    assert_eq!(text.lines().count(), 2);
}

#[test]
fn a_row_with_extra_cells_does_not_panic() {
    let rows = vec![vec!["1".to_string(), "2".to_string(), "3".to_string()]];
    assert!(table(&["a", "b"], &rows).contains('1'));
}

#[test]
fn times_carry_their_zone_offset() {
    let text = time(
        "2026-12-20T13:00:00Z"
            .parse::<Timestamp>()
            .expect("an instant"),
    );
    let bytes = text.as_bytes();
    assert_eq!(text.len(), 26, "{text}");
    assert_eq!(bytes[4], b'-');
    assert_eq!(bytes[10], b' ');
    assert!(bytes[20] == b'+' || bytes[20] == b'-', "{text}");
    assert_eq!(bytes[23], b':');
}

#[test]
fn a_missing_time_is_a_dash() {
    assert_eq!(opt_time(None), "-");
    assert_ne!(opt_time(Some(Timestamp::UNIX_EPOCH)), "-");
}

#[test]
fn clip_flattens_control_characters_and_marks_the_cut() {
    assert_eq!(clip("a\nb\tc", 10), "a b c");
    assert_eq!(clip("abcdefghij", 5), "abcd…");
    assert_eq!(clip("abc", 3), "abc");
    assert_eq!(clip("", 3), "");
}

#[test]
fn options_and_flags_read_plainly() {
    assert_eq!(opt(&Some("x".into())), "x");
    assert_eq!(opt(&None), "-");
    assert_eq!(yes_no(true), "yes");
    assert_eq!(yes_no(false), "no");
}

#[test]
fn durations_scale_from_minutes_to_days() {
    assert_eq!(duration(0), "0 min");
    assert_eq!(duration(59 * 60), "59 min");
    assert_eq!(duration(3 * 3600 + 5 * 60), "3 h 5 min");
    assert_eq!(duration(2 * 86_400 + 4 * 3600), "2 d 4 h");
    assert_eq!(duration(-5), "0 min");
}

#[test]
fn byte_counts_use_binary_units() {
    assert_eq!(bytes(0), "0 B");
    assert_eq!(bytes(1023), "1023 B");
    assert_eq!(bytes(1024), "1.0 KiB");
    assert_eq!(bytes(5 * 1024 * 1024), "5.0 MiB");
    assert_eq!(bytes(3 * 1024 * 1024 * 1024 * 1024), "3.0 TiB");
    assert!(bytes(u64::MAX).ends_with("TiB"));
}

#[test]
fn json_is_pretty_printed() {
    let text = pretty_json(&json!({ "a": 1 })).expect("json");
    assert!(text.contains("\n  \"a\": 1"));
}
