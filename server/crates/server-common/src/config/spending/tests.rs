use pretty_assertions::assert_eq;

use super::*;

fn paid(aliases: &[&str], daily: u64) -> SpendingConfig {
    SpendingConfig {
        paid_aliases: aliases.iter().map(|alias| (*alias).to_string()).collect(),
        daily_tokens: daily,
        ..SpendingConfig::default()
    }
}

#[test]
fn by_default_nothing_is_paid_and_nothing_is_limited() {
    let config = SpendingConfig::default();
    assert_eq!(config.limit_for("smart"), None);
    assert_eq!(config.limit_for("small"), None);
    config.validate().unwrap();
}

#[test]
fn a_free_alias_is_never_limited_even_with_a_daily_figure() {
    let config = paid(&["small"], 1000);
    assert_eq!(config.limit_for("smart"), None);
    assert_eq!(config.limit_for("small"), Some(1000));
}

#[test]
fn an_own_limit_beats_the_daily_figure() {
    let mut config = paid(&["smart", "small"], 1000);
    config.limits.insert("smart".into(), 50);
    assert_eq!(config.limit_for("smart"), Some(50));
    assert_eq!(config.limit_for("small"), Some(1000));
}

#[test]
fn a_limit_of_zero_means_no_limit() {
    let mut config = paid(&["smart"], 1000);
    config.limits.insert("smart".into(), 0);
    assert_eq!(config.limit_for("smart"), None);
    assert_eq!(paid(&["smart"], 0).limit_for("smart"), None);
}

#[test]
fn the_warning_is_the_share_of_the_limit() {
    let config = SpendingConfig::default();
    assert_eq!(config.warn_at(1000), 800);
    assert_eq!(config.warn_at(1), 0);
    let huge = config.warn_at(u64::MAX);
    assert!(huge > u64::MAX / 2 && huge < u64::MAX);
}

#[test]
fn the_day_zone_is_utc_the_owner_s_or_a_named_one() {
    let owner = TimeZone::get("America/Montevideo").unwrap();
    let mut config = SpendingConfig::default();
    assert_eq!(config.zone(&owner).iana_name(), Some("UTC"));
    config.day_zone = DAY_ZONE_OWNER.into();
    assert_eq!(config.zone(&owner).iana_name(), Some("America/Montevideo"));
    config.day_zone = "Europe/Berlin".into();
    assert_eq!(config.zone(&owner).iana_name(), Some("Europe/Berlin"));
}

#[test]
fn unusable_settings_are_refused_with_the_name_of_the_field() {
    let cases = [
        (paid(&["gpt"], 1), "not a model alias"),
        (paid(&["local-small"], 1), "local"),
        (
            SpendingConfig {
                warn_percent: 0,
                ..SpendingConfig::default()
            },
            "warn_percent",
        ),
        (
            SpendingConfig {
                warn_percent: 100,
                ..SpendingConfig::default()
            },
            "warn_percent",
        ),
        (
            SpendingConfig {
                exhausted_after_fallbacks: 0,
                ..SpendingConfig::default()
            },
            "exhausted_after_fallbacks",
        ),
        (
            SpendingConfig {
                day_zone: "Mars/Olympus".into(),
                ..SpendingConfig::default()
            },
            "day_zone",
        ),
    ];
    for (config, expected) in cases {
        let error = config.validate().unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn a_limit_on_an_alias_that_is_not_paid_is_refused() {
    let mut config = paid(&["smart"], 0);
    config.limits.insert("small".into(), 5);
    let error = config.validate().unwrap_err().to_string();
    assert!(error.contains("not in paid_aliases"), "{error}");
}
