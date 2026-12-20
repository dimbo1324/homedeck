use super::*;

#[test]
fn only_a_vector_of_the_stored_size_is_accepted() {
    assert!(to_half(&vec![0.5; DIM]).is_ok());
    for wrong in [0, 1, DIM - 1, DIM + 1] {
        let error = to_half(&vec![0.5; wrong]).unwrap_err();
        assert!(
            matches!(&error, crate::DbError::Invalid(text) if text.contains(&wrong.to_string())),
            "{error}"
        );
    }
}

#[test]
fn a_vector_survives_the_trip_through_half_precision() {
    let original: Vec<f32> = (0..DIM).map(|i| (i % 8) as f32 * 0.25).collect();
    let back = from_half(&to_half(&original).unwrap());
    assert_eq!(back, original);
}

#[test]
fn cosine_of_equal_orthogonal_and_opposite_vectors() {
    assert!((cosine(&[1.0, 2.0], &[1.0, 2.0]) - 1.0).abs() < 1e-6);
    assert!(cosine(&[1.0, 0.0], &[0.0, 1.0]).abs() < 1e-6);
    assert!((cosine(&[1.0, 0.0], &[-1.0, 0.0]) + 1.0).abs() < 1e-6);
}

#[test]
fn cosine_ignores_length_and_a_zero_vector_is_zero() {
    assert!((cosine(&[1.0, 1.0], &[5.0, 5.0]) - 1.0).abs() < 1e-6);
    assert_eq!(cosine(&[0.0, 0.0], &[1.0, 1.0]), 0.0);
    assert_eq!(cosine(&[1.0, 1.0], &[0.0, 0.0]), 0.0);
}
