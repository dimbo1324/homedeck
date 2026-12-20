use std::collections::HashSet;

use super::classify;
use crate::monitor::EXPECTED_SERVICES;

#[test]
fn a_service_is_up_until_a_minute_late_until_three_and_down_after() {
    assert_eq!(classify(0), "up");
    assert_eq!(classify(59), "up");
    assert_eq!(classify(60), "late");
    assert_eq!(classify(180), "late");
    assert_eq!(classify(181), "down");
    assert_eq!(classify(86_400), "down");
}

#[test]
fn the_expected_services_are_unique_and_include_the_linker_and_this_api() {
    let unique: HashSet<&str> = EXPECTED_SERVICES.iter().copied().collect();
    assert_eq!(unique.len(), EXPECTED_SERVICES.len());
    assert!(unique.contains("linker"));
    assert!(unique.contains("control-api"));
    assert!(unique.contains("collector"));
}
