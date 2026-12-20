use knowledge_core::hot::{Features, feature_vector};

use super::*;

fn sample(msgs: f64, authors: f64, liked: bool) -> Sample {
    Sample {
        x: feature_vector(&Features {
            msgs,
            authors,
            ..Features::default()
        }),
        liked,
    }
}

fn separable(per_class: usize) -> Vec<Sample> {
    let mut samples = Vec::new();
    for i in 0..per_class {
        let wobble = (i % 5) as f64;
        samples.push(sample(40.0 + wobble, 20.0 + wobble, true));
        samples.push(sample(2.0 + wobble / 5.0, 1.0, false));
    }
    samples
}

#[test]
fn separable_data_converges_to_non_negative_weights_with_the_configured_total() {
    let weights = fit(&separable(30), 9.0).expect("the fit converges");
    let all = [
        weights.msgs,
        weights.authors,
        weights.replies,
        weights.views,
        weights.forwards,
        weights.reactions,
        weights.spread,
        weights.trend,
        weights.relevance,
    ];
    assert!(all.iter().all(|w| *w >= 0.0 && w.is_finite()));
    assert!((all.iter().sum::<f64>() - 9.0).abs() < 1e-6);
    assert!(
        weights.msgs + weights.authors > 8.0,
        "the separating features carry the weight"
    );
}

#[test]
fn too_few_of_one_class_refuses_to_fit() {
    let mut samples = separable(30);
    samples.retain(|s| !s.liked);
    samples.extend(separable(4).into_iter().filter(|s| s.liked));
    assert!(fit(&samples, 9.0).is_none());
}

#[test]
fn a_non_positive_target_total_refuses_to_fit() {
    assert!(fit(&separable(30), 0.0).is_none());
}

#[test]
fn data_with_no_variation_gives_no_weights() {
    let samples: Vec<Sample> = (0..40).map(|i| sample(5.0, 2.0, i % 2 == 0)).collect();
    assert!(fit(&samples, 9.0).is_none());
}

#[test]
fn verdicts_below_the_minimum_are_not_enough() {
    assert_eq!(MIN_VERDICTS, 30);
}

#[test]
fn a_feedback_row_maps_to_the_features_of_the_item_with_that_number() {
    let features = serde_json::to_value(Features {
        msgs: 12.0,
        ..Features::default()
    })
    .unwrap();
    let row = FeedbackRow {
        item_no: 2,
        verdict: "up".to_string(),
        items: serde_json::json!([
            {"no": 1, "features": serde_json::to_value(Features::default()).unwrap()},
            {"no": 2, "features": features},
        ]),
    };
    let sample = sample_of(&row).unwrap();
    assert!(sample.liked);
    assert_eq!(sample.x[0], 12.0f64.ln_1p());
}

#[test]
fn a_feedback_row_without_stored_features_is_skipped() {
    let row = FeedbackRow {
        item_no: 1,
        verdict: "down".to_string(),
        items: serde_json::json!([{"no": 1}]),
    };
    assert!(sample_of(&row).is_none());
    let missing = FeedbackRow {
        item_no: 9,
        verdict: "up".to_string(),
        items: serde_json::json!([]),
    };
    assert!(sample_of(&missing).is_none());
}
