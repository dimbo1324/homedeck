use super::*;

#[test]
fn the_defaults_are_what_is_kept_today() {
    let defaults = RetentionConfig::default();
    assert_eq!(defaults.link_pages_days, 30);
    assert_eq!(defaults.backups, None);
    assert_eq!(defaults.log_archives, None);
    for forever in [
        defaults.transcripts_days,
        defaults.figures_days,
        defaults.reports_days,
        defaults.spending_days,
    ] {
        assert_eq!(RetentionConfig::days(forever), None);
    }
    assert!(defaults.validate().is_ok());
}

#[test]
fn a_zero_or_oversized_value_is_refused_where_it_cannot_mean_anything() {
    let with = |change: fn(&mut RetentionConfig)| {
        let mut config = RetentionConfig::default();
        change(&mut config);
        config.validate()
    };
    assert!(with(|c| c.backups = Some(0)).is_err());
    assert!(with(|c| c.backups = Some(1)).is_ok());
    assert!(with(|c| c.log_archives = Some(0)).is_ok());
    assert!(with(|c| c.link_pages_days = 0).is_err());
    assert!(with(|c| c.transcripts_days = MAX_DAYS + 1).is_err());
    assert!(with(|c| c.spending_days = 90).is_ok());
}

#[test]
fn days_is_none_for_zero_and_the_value_otherwise() {
    assert_eq!(RetentionConfig::days(0), None);
    assert_eq!(RetentionConfig::days(7), Some(7));
}
