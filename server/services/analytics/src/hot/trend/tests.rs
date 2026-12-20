use super::*;

#[test]
fn a_term_series_has_the_current_period_first_and_zeros_for_gaps() {
    let series = term_series(
        vec![("банк".to_string(), 0, 10), ("банк".to_string(), 2, 4)],
        3,
    );
    assert_eq!(series["банк"], vec![10.0, 0.0, 4.0, 0.0]);
}

#[test]
fn buckets_outside_the_history_are_dropped() {
    let series = term_series(
        vec![
            ("банк".to_string(), 4, 9),
            ("банк".to_string(), -1, 9),
            ("виза".to_string(), 3, 1),
        ],
        3,
    );
    assert!(!series.contains_key("банк"));
    assert_eq!(series["виза"], vec![0.0, 0.0, 0.0, 1.0]);
}

#[test]
fn a_term_far_above_its_norm_gives_a_positive_trend() {
    let series = term_series(
        vec![
            ("банк".to_string(), 0, 50),
            ("банк".to_string(), 1, 5),
            ("банк".to_string(), 2, 6),
            ("банк".to_string(), 3, 4),
        ],
        3,
    );
    assert!(strongest_z(&series) > 5.0);
}

#[test]
fn a_term_at_its_norm_has_no_trend_and_a_falling_one_is_not_negative() {
    let steady = term_series(
        vec![
            ("a".to_string(), 0, 5),
            ("a".to_string(), 1, 5),
            ("a".to_string(), 2, 5),
        ],
        2,
    );
    assert!(strongest_z(&steady).abs() < 1e-9);
    let falling = term_series(
        vec![
            ("a".to_string(), 0, 1),
            ("a".to_string(), 1, 50),
            ("a".to_string(), 2, 50),
        ],
        2,
    );
    assert_eq!(strongest_z(&falling), 0.0);
}

#[test]
fn the_strongest_term_decides() {
    let mut series = HashMap::new();
    series.insert("flat".to_string(), vec![5.0, 5.0, 5.0]);
    series.insert("hot".to_string(), vec![40.0, 2.0, 2.0]);
    assert!(strongest_z(&series) > 5.0);
}

#[test]
fn no_terms_and_a_term_without_any_history_mean_no_trend() {
    assert_eq!(strongest_z(&HashMap::new()), 0.0);
    let series = term_series(vec![("новое".to_string(), 0, 9)], 0);
    assert_eq!(strongest_z(&series), 0.0);
}

#[test]
fn a_cluster_history_is_nearest_period_first_with_zero_for_silent_periods() {
    assert_eq!(
        cluster_history(vec![(0, 3), (2, 7)], 4),
        vec![3.0, 0.0, 7.0, 0.0]
    );
}

#[test]
fn an_empty_history_is_all_zeros_and_stray_buckets_are_dropped() {
    assert_eq!(cluster_history(vec![], 3), vec![0.0, 0.0, 0.0]);
    assert_eq!(
        cluster_history(vec![(3, 9), (-2, 9)], 3),
        vec![0.0, 0.0, 0.0]
    );
}

#[test]
fn a_brand_new_cluster_trends_by_its_own_size() {
    let z = z_score(8.0, &cluster_history(vec![], 8));
    assert!((z - 8.0).abs() < 1e-9);
}
