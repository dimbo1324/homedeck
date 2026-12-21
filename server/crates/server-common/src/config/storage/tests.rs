use super::*;

fn config(warn: f64, critical: f64) -> StorageConfig {
    StorageConfig {
        warn_free_percent: warn,
        critical_free_percent: critical,
    }
}

#[test]
fn the_defaults_are_ten_and_five_percent_and_valid() {
    let defaults = StorageConfig::default();
    assert_eq!(defaults.warn_free_percent, 10.0);
    assert_eq!(defaults.critical_free_percent, 5.0);
    assert!(defaults.validate().is_ok());
}

#[test]
fn critical_must_be_below_warn_and_both_inside_the_range() {
    assert!(config(10.0, 5.0).validate().is_ok());
    assert!(config(50.0, 0.5).validate().is_ok());
    assert!(config(5.0, 5.0).validate().is_err());
    assert!(config(5.0, 10.0).validate().is_err());
    assert!(config(10.0, 0.0).validate().is_err());
    assert!(config(10.0, -1.0).validate().is_err());
    assert!(config(51.0, 5.0).validate().is_err());
    assert!(config(f64::NAN, 5.0).validate().is_err());
}

#[test]
fn a_partial_section_keeps_the_other_default() {
    let parsed: StorageConfig = toml::from_str("warn_free_percent = 15").unwrap();
    assert_eq!(parsed.warn_free_percent, 15.0);
    assert_eq!(parsed.critical_free_percent, 5.0);
}
