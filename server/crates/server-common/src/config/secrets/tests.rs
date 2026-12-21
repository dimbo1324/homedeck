use super::*;

fn with(warn_days: u32, expires: &[(&str, &str)]) -> SecretsConfig {
    SecretsConfig {
        warn_days,
        expires: expires
            .iter()
            .map(|(name, date)| ((*name).to_string(), (*date).to_string()))
            .collect(),
    }
}

#[test]
fn the_defaults_are_valid_and_expire_nothing() {
    let defaults = SecretsConfig::default();
    assert_eq!(defaults.warn_days, 14);
    assert!(defaults.expires.is_empty());
    assert!(defaults.validate().is_ok());
    assert!(defaults.expiries().is_empty());
}

#[test]
fn a_known_name_with_a_real_date_is_accepted_and_read() {
    let config = with(30, &[("bot_token", "2027-03-01")]);
    assert!(config.validate().is_ok());
    let dates = config.expiries();
    assert_eq!(dates["bot_token"].to_string(), "2027-03-01");
}

#[test]
fn an_unknown_name_a_bad_date_or_a_bad_window_is_refused() {
    assert!(
        with(14, &[("pg_password", "2027-03-01")])
            .validate()
            .is_err()
    );
    assert!(
        with(14, &[("bot_token", "next spring")])
            .validate()
            .is_err()
    );
    assert!(with(14, &[("bot_token", "2027-02-30")]).validate().is_err());
    assert!(with(0, &[]).validate().is_err());
    assert!(with(366, &[]).validate().is_err());
}
