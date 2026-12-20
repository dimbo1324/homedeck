use std::collections::HashSet;

use pretty_assertions::assert_eq;

use super::*;

fn returned(keys: &[(i64, i64)]) -> HashSet<(i64, i64)> {
    keys.iter().copied().collect()
}

#[test]
fn a_returned_message_becomes_a_numbered_citation() {
    let processed = process("Rates rose [c:-1001:5].", &returned(&[(-1001, 5)]));
    assert_eq!(processed.text, "Rates rose [1].");
    assert_eq!(processed.order, [(-1001, 5)]);
    assert!(processed.unverified.is_empty());
}

#[test]
fn numbers_follow_the_first_appearance_and_a_repeat_keeps_its_number() {
    let processed = process(
        "A [c:1:2] B [c:1:1] C [c:1:2] D [c:3:3]",
        &returned(&[(1, 1), (1, 2), (3, 3)]),
    );
    assert_eq!(processed.text, "A [1] B [2] C [1] D [3]");
    assert_eq!(processed.order, [(1, 2), (1, 1), (3, 3)]);
}

#[test]
fn a_marker_no_tool_returned_is_never_a_link() {
    let processed = process(
        "Made up [c:9:9] and [c:9:9] real [c:1:1]",
        &returned(&[(1, 1)]),
    );
    assert_eq!(processed.text, "Made up [?] and [?] real [1]");
    assert_eq!(processed.unverified, ["[c:9:9]"]);
    assert_eq!(processed.order, [(1, 1)]);
}

#[test]
fn a_message_returned_in_an_earlier_turn_still_counts() {
    let earlier_turn = returned(&[(5, 50)]);
    let processed = process("As said before [c:5:50]", &earlier_turn);
    assert_eq!(processed.text, "As said before [1]");
}

#[test]
fn text_without_markers_is_unchanged_and_other_brackets_are_left_alone() {
    let text = "No markers, just [1] and [see c:1:1] and [c:x:1]";
    let processed = process(text, &returned(&[(1, 1)]));
    assert_eq!(processed.text, text);
    assert!(processed.order.is_empty() && processed.unverified.is_empty());
}

#[test]
fn a_number_too_large_to_hold_is_unverified_not_a_panic() {
    let processed = process("[c:99999999999999999999999:1]", &returned(&[]));
    assert_eq!(processed.text, "[?]");
    assert_eq!(processed.unverified, ["[c:99999999999999999999999:1]"]);
}

#[test]
fn nothing_returned_means_everything_is_unverified() {
    let processed = process("[c:1:1] [c:1:2]", &returned(&[]));
    assert_eq!(processed.text, "[?] [?]");
    assert_eq!(processed.unverified.len(), 2);
}
