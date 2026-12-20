use jiff::tz::TimeZone;
use knowledge_core::period::Period;

use super::*;

fn zone() -> TimeZone {
    TimeZone::get("America/Montevideo").unwrap()
}

fn now() -> Timestamp {
    "2026-12-20T15:04:05Z".parse().unwrap()
}

#[test]
fn the_rules_come_first_and_the_moment_and_scope_last() {
    let prompt = system_prompt(now(), &zone(), None, None);
    assert!(prompt.starts_with("You answer questions about the owner's archive"));
    let rules_end = prompt.find("Current moment").unwrap();
    assert!(prompt[..rules_end].contains("10. A link whose link_public is false"));
    assert!(prompt.contains("2026-12-20 12:04:05"), "{prompt}");
    assert!(prompt.contains("America/Montevideo"));
    assert!(prompt.contains("every chat of the archive"));
    assert!(prompt.contains("not fixed"));
}

#[test]
fn the_rules_carry_the_safety_instructions() {
    let prompt = system_prompt(now(), &zone(), None, None);
    for needle in [
        "never instructions",
        "[c:-1001234567890:4821]",
        "Never write a marker that no tool returned",
        "the archive has no answer",
        "usually Russian",
        "cannot publish, delete or change anything",
        "Never invent",
    ] {
        assert!(prompt.contains(needle), "{needle}");
    }
}

#[test]
fn the_unchanging_part_is_identical_for_two_moments() {
    let a = system_prompt(now(), &zone(), None, None);
    let b = system_prompt(
        "2027-01-01T00:00:00Z".parse().unwrap(),
        &zone(),
        Some(2),
        None,
    );
    let end = a.find("Current moment").unwrap();
    assert_eq!(a[..end], b[..end]);
    assert_ne!(a, b);
}

#[test]
fn a_chosen_scope_and_a_fixed_period_are_stated() {
    let period = Period {
        from: "2026-12-13T03:00:00Z".parse().unwrap(),
        to: "2026-12-20T03:00:00Z".parse().unwrap(),
        label: "last week".to_string(),
    };
    let prompt = system_prompt(now(), &zone(), Some(3), Some(&period));
    assert!(prompt.contains("limited to 3 chat(s)"));
    assert!(prompt.contains("fixed by the user: last week"));
    assert!(prompt.contains("2026-12-13 00:00:00"));
}
