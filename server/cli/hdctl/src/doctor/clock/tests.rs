use jiff::Timestamp;
use jiff::fmt::rfc2822::DateTimePrinter;
use pretty_assertions::assert_eq;
use server_common::config::ServerConfig;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{ClockFacts, OwnerZone, SkewFact, gather_skew, gather_zones, judge, skew_seconds};
use crate::doctor::finding::Status;
use crate::doctor::setup::ConfigFact;
use crate::layout::Mode;

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(seconds).expect("a timestamp")
}

fn http_date(seconds: i64) -> String {
    DateTimePrinter::new()
        .timestamp_to_rfc9110_string(&at(seconds))
        .expect("a date")
}

fn facts(skew: SkewFact, system: Option<&str>, owner: OwnerZone) -> ClockFacts {
    ClockFacts {
        skew,
        system_zone: system.map(str::to_string),
        owner_zone: owner,
    }
}

#[test]
fn the_date_header_is_compared_with_the_middle_of_the_request() {
    let sent = at(1_000_000);
    let received = at(1_000_002);
    assert_eq!(skew_seconds(&http_date(1_000_001), sent, received), Some(0));
    assert_eq!(
        skew_seconds(&http_date(1_000_061), sent, received),
        Some(60)
    );
    assert_eq!(skew_seconds(&http_date(999_941), sent, received), Some(-60));
}

#[test]
fn a_date_that_is_not_a_date_gives_no_skew() {
    assert_eq!(skew_seconds("yesterday", at(0), at(1)), None);
    assert_eq!(skew_seconds("", at(0), at(1)), None);
}

#[test]
fn the_http_date_of_rfc_9110_is_read() {
    let sent = at(784_111_777);
    assert_eq!(
        skew_seconds("Sun, 06 Nov 1994 08:49:37 GMT", sent, sent),
        Some(0)
    );
}

#[test]
fn the_skew_thresholds_are_five_and_thirty_seconds() {
    for (skew_s, status) in [
        (0, Status::Ok),
        (-4, Status::Ok),
        (4, Status::Ok),
        (5, Status::Warning),
        (-29, Status::Warning),
        (30, Status::Problem),
        (-3600, Status::Problem),
    ] {
        let findings = judge(&facts(
            SkewFact::Measured {
                skew_s,
                round_trip_ms: 3,
            },
            None,
            OwnerZone::Valid("America/Montevideo".to_string()),
        ));
        assert_eq!(findings[0].status, status, "{skew_s}");
        assert_eq!(findings[0].fix.is_some(), status != Status::Ok);
    }
}

#[test]
fn the_direction_of_the_skew_is_said() {
    let ahead = judge(&facts(
        SkewFact::Measured {
            skew_s: 40,
            round_trip_ms: 1,
        },
        None,
        OwnerZone::NotChecked("x".to_string()),
    ));
    assert!(ahead[0].detail.contains("40 s ahead of"));
    let behind = judge(&facts(
        SkewFact::Measured {
            skew_s: -40,
            round_trip_ms: 1,
        },
        None,
        OwnerZone::NotChecked("x".to_string()),
    ));
    assert!(behind[0].detail.contains("40 s behind"));
}

#[test]
fn an_unmeasured_clock_is_not_checked() {
    let findings = judge(&facts(
        SkewFact::NotChecked("in a container".to_string()),
        None,
        OwnerZone::NotChecked("no config".to_string()),
    ));
    assert_eq!(findings[0].status, Status::NotChecked);
    assert_eq!(findings[1].status, Status::NotChecked);
}

#[test]
fn an_unknown_zone_name_is_a_problem_and_a_known_one_is_fine_beside_another_machine_zone() {
    let invalid = judge(&facts(
        SkewFact::NotChecked("x".to_string()),
        Some("Europe/Madrid"),
        OwnerZone::Invalid("Mars/Olympus".to_string()),
    ));
    assert_eq!(invalid[1].status, Status::Problem);
    assert!(invalid[1].fix.is_some());
    let valid = judge(&facts(
        SkewFact::NotChecked("x".to_string()),
        Some("Europe/Madrid"),
        OwnerZone::Valid("America/Montevideo".to_string()),
    ));
    assert_eq!(valid[1].status, Status::Ok);
    assert!(valid[1].detail.contains("America/Montevideo"));
    assert!(valid[1].detail.contains("Europe/Madrid"));
}

#[test]
fn the_zone_of_the_default_configuration_is_known_to_the_program() {
    let (_, owner) = gather_zones(&ConfigFact::Loaded(Box::<ServerConfig>::default()));
    assert!(matches!(owner, OwnerZone::Valid(_)), "{owner:?}");
}

#[test]
fn a_zone_that_does_not_exist_is_invalid() {
    let mut config = ServerConfig::default();
    config.owner.timezone = "Mars/Olympus".to_string();
    let (_, owner) = gather_zones(&ConfigFact::Loaded(Box::new(config)));
    assert_eq!(owner, OwnerZone::Invalid("Mars/Olympus".to_string()));
}

#[test]
fn a_configuration_that_did_not_load_leaves_the_zone_unchecked() {
    for fact in [
        ConfigFact::Missing("x".to_string()),
        ConfigFact::Failed("y".to_string()),
        ConfigFact::NotChecked("z".to_string()),
    ] {
        let (_, owner) = gather_zones(&fact);
        assert!(matches!(owner, OwnerZone::NotChecked(_)));
    }
}

#[tokio::test]
async fn a_container_does_not_measure_the_skew() {
    let skew = gather_skew(Mode::Container, "http://127.0.0.1:1").await;
    assert!(matches!(skew, SkewFact::NotChecked(_)));
}

#[tokio::test]
async fn the_skew_is_read_from_the_date_of_a_live_answer() {
    let server = MockServer::start().await;
    let ahead = Timestamp::now().as_second() + 120;
    Mock::given(method("GET"))
        .and(path("/healthz"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Date", http_date(ahead).as_str())
                .set_body_string("ok"),
        )
        .mount(&server)
        .await;
    match gather_skew(Mode::Host, &server.uri()).await {
        SkewFact::Measured { skew_s, .. } => {
            assert!((118..=122).contains(&skew_s), "{skew_s}");
        }
        other => panic!("expected a measurement, got {other:?}"),
    }
}

#[tokio::test]
async fn a_server_that_does_not_answer_leaves_the_skew_unchecked() {
    let skew = gather_skew(Mode::Host, "http://127.0.0.1:1").await;
    assert!(matches!(skew, SkewFact::NotChecked(_)));
}
