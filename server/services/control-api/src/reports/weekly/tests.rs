use pretty_assertions::assert_eq;
use proptest::prelude::*;

use super::*;

fn at(text: &str) -> Timestamp {
    text.parse().expect("an instant")
}

#[test]
fn the_ids_of_the_presets_are_read_in_file_order() {
    let text = r#"
[[preset]]
id = "week_report"
title = "A week"
prompt = "Write a report of the week."

[[preset]]
id = "topics"
title = "Topics"
prompt = "List the topics."
"#;
    assert_eq!(preset_ids(text), vec!["week_report", "topics"]);
}

#[test]
fn a_preset_without_a_text_id_is_left_out() {
    let text = r#"
[[preset]]
title = "No id"

[[preset]]
id = 7

[[preset]]
id = "kept"
"#;
    assert_eq!(preset_ids(text), vec!["kept"]);
}

#[test]
fn a_file_that_is_not_a_catalog_has_no_ids() {
    for text in [
        "",
        "not toml at all [[[",
        "title = \"x\"",
        "preset = \"nope\"",
        "[preset]\nid = \"a\"",
    ] {
        assert!(preset_ids(text).is_empty(), "{text}");
    }
}

#[test]
fn a_week_is_the_last_seven_utc_days_and_the_history_the_last_thirty_five() {
    let now = at("2026-12-21T08:00:00Z");
    assert_eq!(days_before(now, 0).expect("an instant"), now);
    assert_eq!(
        utc_day(days_before(now, WEEK_DAYS - 1).expect("an instant")),
        "2026-12-15"
    );
    assert_eq!(
        utc_day(days_before(now, HISTORY_DAYS - 1).expect("an instant")),
        "2026-11-17"
    );
    assert_eq!(
        days_before(now, WEEK_DAYS).expect("an instant"),
        at("2026-12-14T08:00:00Z")
    );
}

#[test]
fn the_windows_are_what_the_report_text_promises() {
    assert_eq!(WEEK_DAYS, 7);
    assert_eq!(HISTORY_DAYS, 35);
    assert_eq!(ENOUGH_HISTORY_DAYS, 10);
    assert_eq!(WEEKS_OF_MESSAGES, 5);
    assert_eq!(WEEK_SECONDS, 604_800);
}

proptest! {
    #[test]
    fn the_ids_of_a_generated_catalog_come_back_unchanged(
        ids in proptest::collection::vec("[a-z][a-z0-9_]{0,15}", 0..12),
    ) {
        let text: String = ids
            .iter()
            .map(|id| format!("[[preset]]\nid = \"{id}\"\ntitle = \"t\"\nprompt = \"p\"\n\n"))
            .collect();
        prop_assert_eq!(preset_ids(&text), ids);
    }

    #[test]
    fn going_back_by_days_never_lands_on_a_later_day(
        start in 1_600_000_000i64..1_900_000_000,
        days in 0i64..400,
    ) {
        let now = Timestamp::from_second(start).expect("an instant");
        let before = days_before(now, days).expect("an instant");
        prop_assert!(before <= now);
        prop_assert_eq!(now.as_second() - before.as_second(), days * 86_400);
        prop_assert!(utc_day(before) <= utc_day(now));
    }
}
