use pretty_assertions::assert_eq;
use proptest::prelude::*;
use serde_json::json;

use super::*;

const NOW: i64 = 1_800_000_000;
const HOUR: i64 = 3600;

fn config() -> StorageConfig {
    StorageConfig::default()
}

fn memory(level: Level, seconds_ago: i64) -> Memory {
    Memory {
        level,
        at: NOW - seconds_ago,
        free_percent: 0.0,
    }
}

fn apply(
    decision: Decision,
    remembered: Option<Memory>,
    free_percent: f64,
    now_s: i64,
) -> Option<Memory> {
    match decision {
        Decision::Silent => remembered,
        Decision::Clear => None,
        Decision::Remember(level) => Some(Memory {
            level,
            at: remembered.map_or(now_s, |last| last.at),
            free_percent,
        }),
        Decision::Raise(level) => Some(Memory {
            level,
            at: now_s,
            free_percent,
        }),
    }
}

#[test]
fn the_defaults_are_ten_and_five_percent() {
    assert_eq!(config().warn_free_percent, 10.0);
    assert_eq!(config().critical_free_percent, 5.0);
    assert_eq!(HYSTERESIS_POINTS, 2.0);
    assert_eq!(REPEAT_AFTER_S, 86_400);
}

#[test]
fn a_level_is_found_by_the_free_percent_and_a_threshold_itself_is_still_fine() {
    for (free, expected) in [
        (100.0, None),
        (10.0, None),
        (9.99, Some(Level::Warning)),
        (5.0, Some(Level::Warning)),
        (4.99, Some(Level::Critical)),
        (0.0, Some(Level::Critical)),
    ] {
        assert_eq!(level_of(&config(), free), expected, "{free}");
    }
}

#[test]
fn the_thresholds_are_the_configured_ones() {
    let custom = StorageConfig {
        warn_free_percent: 20.0,
        critical_free_percent: 8.0,
    };
    assert_eq!(level_of(&custom, 15.0), Some(Level::Warning));
    assert_eq!(level_of(&custom, 7.9), Some(Level::Critical));
    assert_eq!(level_of(&custom, 20.0), None);
    assert_eq!(
        decide(&custom, 15.0, None, NOW),
        Decision::Raise(Level::Warning)
    );
    let last = memory(Level::Warning, 60);
    assert_eq!(decide(&custom, 21.9, Some(&last), NOW), Decision::Silent);
    assert_eq!(decide(&custom, 22.0, Some(&last), NOW), Decision::Clear);
}

#[test]
fn a_volume_never_spoken_of_is_raised_at_the_level_it_has_reached() {
    for (free, expected) in [
        (80.0, Decision::Silent),
        (10.0, Decision::Silent),
        (9.0, Decision::Raise(Level::Warning)),
        (5.0, Decision::Raise(Level::Warning)),
        (4.0, Decision::Raise(Level::Critical)),
        (0.0, Decision::Raise(Level::Critical)),
    ] {
        assert_eq!(decide(&config(), free, None, NOW), expected, "{free}");
    }
}

#[test]
fn a_warned_volume_is_forgotten_only_two_points_above_the_warning_threshold() {
    for level in [Level::Warning, Level::Critical] {
        let last = memory(level, 60);
        for (free, expected) in [
            (10.0, Decision::Silent),
            (11.9, Decision::Silent),
            (12.0, Decision::Clear),
            (60.0, Decision::Clear),
        ] {
            assert_eq!(
                decide(&config(), free, Some(&last), NOW),
                expected,
                "{level:?} at {free}"
            );
        }
    }
    let warned = memory(Level::Warning, 60);
    assert_eq!(decide(&config(), 9.0, Some(&warned), NOW), Decision::Silent);
}

#[test]
fn a_fall_from_warning_to_critical_is_said_at_once() {
    let last = memory(Level::Warning, 60);
    assert_eq!(
        decide(&config(), 4.0, Some(&last), NOW),
        Decision::Raise(Level::Critical)
    );
}

#[test]
fn the_same_level_is_not_repeated_until_a_day_has_passed() {
    for level in [Level::Warning, Level::Critical] {
        let free = if level == Level::Warning { 8.0 } else { 2.0 };
        let recent = memory(level, 23 * HOUR + 3599);
        assert_eq!(
            decide(&config(), free, Some(&recent), NOW),
            Decision::Silent
        );
        let due = memory(level, 24 * HOUR);
        assert_eq!(
            decide(&config(), free, Some(&due), NOW),
            Decision::Raise(level)
        );
    }
}

#[test]
fn a_critical_volume_that_improves_is_remembered_as_warning_without_a_word() {
    let last = memory(Level::Critical, HOUR);
    assert_eq!(decide(&config(), 6.9, Some(&last), NOW), Decision::Silent);
    assert_eq!(decide(&config(), 5.0, Some(&last), NOW), Decision::Silent);
    assert_eq!(
        decide(&config(), 7.0, Some(&last), NOW),
        Decision::Remember(Level::Warning)
    );
    assert_eq!(
        decide(&config(), 9.9, Some(&last), NOW),
        Decision::Remember(Level::Warning)
    );
}

#[test]
fn after_an_improvement_a_new_fall_to_critical_is_a_new_alert() {
    let raised = memory(Level::Critical, HOUR);
    let remembered = apply(
        decide(&config(), 8.0, Some(&raised), NOW),
        Some(raised),
        8.0,
        NOW,
    )
    .expect("remembered");
    assert_eq!(remembered.level, Level::Warning);
    assert_eq!(remembered.at, raised.at);
    assert_eq!(
        decide(&config(), 3.0, Some(&remembered), NOW + 600),
        Decision::Raise(Level::Critical)
    );
}

#[test]
fn a_day_after_a_remembered_improvement_the_warning_is_said_again() {
    let raised = memory(Level::Critical, 25 * HOUR);
    assert_eq!(
        decide(&config(), 8.0, Some(&raised), NOW),
        Decision::Raise(Level::Warning)
    );
}

#[test]
fn a_clock_that_went_back_does_not_repeat_the_alert() {
    let last = Memory {
        level: Level::Warning,
        at: NOW + 10 * HOUR,
        free_percent: 8.0,
    };
    assert_eq!(decide(&config(), 8.0, Some(&last), NOW), Decision::Silent);
    let extreme = Memory {
        at: i64::MAX,
        ..last
    };
    assert_eq!(
        decide(&config(), 8.0, Some(&extreme), i64::MIN),
        Decision::Silent
    );
}

#[test]
fn a_volume_that_stays_short_is_announced_once_a_day_and_not_every_ten_minutes() {
    let mut remembered: Option<Memory> = None;
    let mut raised = 0;
    for step in 0..=432_i64 {
        let now_s = NOW + step * 600;
        let decision = decide(&config(), 9.0, remembered.as_ref(), now_s);
        if matches!(decision, Decision::Raise(_)) {
            raised += 1;
        }
        remembered = apply(decision, remembered, 9.0, now_s);
    }
    assert_eq!(raised, 4);
}

#[test]
fn a_volume_flapping_around_the_threshold_is_announced_once() {
    let mut remembered: Option<Memory> = None;
    let mut raised = 0;
    for step in 0..60_i64 {
        let free = if step % 2 == 0 { 9.5 } else { 10.5 };
        let now_s = NOW + step * 600;
        let decision = decide(&config(), free, remembered.as_ref(), now_s);
        if matches!(decision, Decision::Raise(_)) {
            raised += 1;
        }
        remembered = apply(decision, remembered, free, now_s);
    }
    assert_eq!(raised, 1);
}

#[test]
fn a_volume_that_recovered_and_fell_again_is_a_new_alert() {
    let mut remembered: Option<Memory> = None;
    let mut raised = 0;
    for (step, free) in [9.0, 9.0, 15.0, 15.0, 9.0].into_iter().enumerate() {
        let now_s = NOW + step as i64 * 600;
        let decision = decide(&config(), free, remembered.as_ref(), now_s);
        if matches!(decision, Decision::Raise(_)) {
            raised += 1;
        }
        remembered = apply(decision, remembered, free, now_s);
    }
    assert_eq!(raised, 2);
}

#[test]
fn a_memory_survives_the_settings_table() {
    let last = Memory {
        level: Level::Critical,
        at: 1_800_000_000,
        free_percent: 3.5,
    };
    let stored = serde_json::to_value(last).expect("a value");
    assert_eq!(
        stored,
        json!({ "level": "critical", "at": 1_800_000_000, "free_percent": 3.5 })
    );
    let back: Memory = serde_json::from_value(stored).expect("a memory");
    assert_eq!(back, last);
    let warning: Level = serde_json::from_value(json!("warning")).expect("a level");
    assert_eq!(warning, Level::Warning);
}

proptest! {
    #[test]
    fn a_warned_volume_is_never_warned_again_within_a_day_except_by_a_fall_to_critical(
        free in 0.0f64..100.0,
        ago in 0i64..86_400,
    ) {
        let last = memory(Level::Warning, ago);
        match decide(&config(), free, Some(&last), NOW) {
            Decision::Raise(level) => prop_assert_eq!(level, Level::Critical),
            Decision::Remember(_) => prop_assert!(false, "a warning cannot be improved"),
            Decision::Silent | Decision::Clear => {}
        }
    }

    #[test]
    fn a_critical_volume_is_never_raised_within_a_day(
        free in 0.0f64..100.0,
        ago in 0i64..86_400,
    ) {
        let last = memory(Level::Critical, ago);
        prop_assert!(!matches!(decide(&config(), free, Some(&last), NOW), Decision::Raise(_)));
    }

    #[test]
    fn a_volume_never_spoken_of_is_raised_exactly_when_it_is_below_a_threshold(free in 0.0f64..100.0) {
        let decision = decide(&config(), free, None, NOW);
        match level_of(&config(), free) {
            Some(level) => prop_assert_eq!(decision, Decision::Raise(level)),
            None => prop_assert_eq!(decision, Decision::Silent),
        }
    }

    #[test]
    fn a_volume_is_forgotten_only_when_it_is_two_points_clear_of_the_warning_threshold(
        free in 0.0f64..100.0,
        critical in any::<bool>(),
        ago in 0i64..200_000,
    ) {
        let level = if critical { Level::Critical } else { Level::Warning };
        let last = memory(level, ago);
        if decide(&config(), free, Some(&last), NOW) == Decision::Clear {
            prop_assert!(free >= config().warn_free_percent + HYSTERESIS_POINTS);
        }
    }

    #[test]
    fn a_raise_is_always_at_the_level_the_volume_has_now(
        free in 0.0f64..100.0,
        was_critical in any::<bool>(),
        ago in 0i64..400_000,
    ) {
        let level = if was_critical { Level::Critical } else { Level::Warning };
        let last = memory(level, ago);
        if let Decision::Raise(raised) = decide(&config(), free, Some(&last), NOW) {
            prop_assert_eq!(Some(raised), level_of(&config(), free));
        }
    }
}
