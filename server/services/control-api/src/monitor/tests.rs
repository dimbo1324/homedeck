use std::collections::HashSet;

use server_common::subjects;

use super::{EXPECTED_SERVICES, valid_service};

#[test]
fn service_names_are_short_plain_words() {
    for good in ["linker", "control-api", "enricher_2", "A1"] {
        assert!(valid_service(good), "{good}");
    }
    for bad in [
        "",
        "has space",
        "a.b",
        "x/y",
        "evt.heartbeat.bot",
        "ünï",
        &"a".repeat(65),
    ] {
        assert!(!valid_service(bad), "{bad}");
    }
}

#[test]
fn every_expected_service_has_a_heartbeat_subject_of_its_own() {
    let subjects: HashSet<String> = EXPECTED_SERVICES
        .iter()
        .map(|name| subjects::heartbeat(name))
        .collect();
    assert_eq!(subjects.len(), EXPECTED_SERVICES.len());
    assert!(EXPECTED_SERVICES.iter().all(|name| valid_service(name)));
}
