use super::*;

#[test]
fn an_unset_variable_gives_the_default() {
    let value: u64 = number("HOMEDECK_TEST_SURELY_UNSET_VARIABLE", 15).unwrap();
    assert_eq!(value, 15);
}

#[test]
fn the_defaults_are_sane() {
    let config = Config::from_env().unwrap();
    assert!(config.poll >= Duration::from_secs(1));
    assert!(config.sweep >= config.poll);
    assert!((10..=5000).contains(&config.batch_records));
    assert!(config.publish_concurrency >= 1);
}
