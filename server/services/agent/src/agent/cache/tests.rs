use jiff::tz::TimeZone;
use knowledge_core::period::Period;

use super::*;

fn zone() -> TimeZone {
    TimeZone::get("America/Montevideo").unwrap()
}

fn period(from: &str, to: &str) -> Period {
    Period {
        from: from.parse().unwrap(),
        to: to.parse().unwrap(),
        label: "p".to_string(),
    }
}

#[test]
fn the_key_is_a_stable_sha256() {
    let scope = CacheScope::new(Some(&[1, 2]), None, &zone());
    assert_eq!(scope.key(), scope.key());
    assert_eq!(scope.key().len(), 64);
}

#[test]
fn the_order_and_repeats_of_the_chats_do_not_matter() {
    let a = CacheScope::new(Some(&[3, 1, 2, 1]), None, &zone());
    let b = CacheScope::new(Some(&[1, 2, 3]), None, &zone());
    assert_eq!(a.key(), b.key());
}

#[test]
fn another_scope_is_another_key() {
    let all = CacheScope::new(None, None, &zone()).key();
    assert_ne!(all, CacheScope::new(Some(&[1]), None, &zone()).key());
    assert_ne!(
        CacheScope::new(Some(&[1]), None, &zone()).key(),
        CacheScope::new(Some(&[2]), None, &zone()).key()
    );
    let week = period("2026-12-13T03:00:00Z", "2026-12-20T03:00:00Z");
    assert_ne!(all, CacheScope::new(None, Some(&week), &zone()).key());
}

#[test]
fn a_period_counts_to_the_local_day_not_to_the_minute() {
    let a = period("2026-12-13T09:00:00Z", "2026-12-20T15:00:00Z");
    let b = period("2026-12-13T21:30:00Z", "2026-12-20T18:45:00Z");
    assert_eq!(
        CacheScope::new(None, Some(&a), &zone()).key(),
        CacheScope::new(None, Some(&b), &zone()).key()
    );
    let next_day = period("2026-12-14T09:00:00Z", "2026-12-20T15:00:00Z");
    assert_ne!(
        CacheScope::new(None, Some(&a), &zone()).key(),
        CacheScope::new(None, Some(&next_day), &zone()).key()
    );
}

#[test]
fn a_watermark_changes_with_the_counter_or_the_newest_date() {
    let base = Watermark {
        messages: 10,
        last_at: Some("2026-12-20T10:00:00Z".to_string()),
    };
    assert_eq!(base, base.clone());
    assert_ne!(
        base,
        Watermark {
            messages: 11,
            ..base.clone()
        }
    );
    assert_ne!(
        base,
        Watermark {
            last_at: None,
            ..base.clone()
        }
    );
}
