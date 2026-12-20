use proptest::prelude::*;

use super::*;

const LONG: &str = "the central bank announced on monday that the benchmark interest rate would stay unchanged \
for the third consecutive meeting while inflation continues to slow down and the labour market \
remains tight according to the statement published after the board meeting in the capital";

#[test]
fn a_short_text_has_no_fingerprint() {
    assert_eq!(simhash64("too short to tell"), None);
    assert_eq!(simhash64(""), None);
}

#[test]
fn a_fingerprint_is_stable() {
    assert_eq!(simhash64(LONG), simhash64(LONG));
    assert!(simhash64(LONG).is_some());
}

#[test]
fn case_accents_digits_and_links_do_not_change_the_fingerprint() {
    let a = simhash64(&format!("{LONG} rate 4.5 percent https://a.example/x"));
    let b = simhash64(&format!(
        "{} rate 7.2 percent https://b.example/y",
        LONG.to_uppercase()
    ));
    assert_eq!(a, b);
}

#[test]
fn unrelated_texts_are_far_apart() {
    let other = "los vecinos del edificio acordaron en la reunion de ayer pintar la fachada y cambiar \
el ascensor durante el proximo verano si la administracion consigue el presupuesto necesario para todo";
    let (a, b) = (simhash64(LONG).unwrap(), simhash64(other).unwrap());
    assert!(hamming(a, b) > 8, "{}", hamming(a, b));
    assert!(!is_near_copy(a, b));
}

#[test]
fn hamming_counts_differing_bits() {
    assert_eq!(hamming(0, 0), 0);
    assert_eq!(hamming(0, -1), 64);
    assert_eq!(hamming(0b1010, 0b0110), 2);
}

#[test]
fn the_threshold_is_three_bits_inclusive() {
    assert!(is_near_copy(0, 0b111));
    assert!(!is_near_copy(0, 0b1111));
}

#[test]
fn bands_are_the_four_16_bit_slices_low_first() {
    let value = i64::from_ne_bytes(0x0004_0003_0002_0001u64.to_ne_bytes());
    assert_eq!(bands(value), [1, 2, 3, 4]);
    let all_ones = bands(-1);
    assert_eq!(all_ones, [0xffff; 4]);
}

proptest! {
    #[test]
    fn two_fingerprints_within_three_bits_share_a_band(
        a in any::<i64>(),
        flips in proptest::collection::vec(0u32..64, 0..=3),
    ) {
        let mut bits = u64::from_ne_bytes(a.to_ne_bytes());
        for flip in flips {
            bits ^= 1u64 << flip;
        }
        let b = i64::from_ne_bytes(bits.to_ne_bytes());
        prop_assert!(hamming(a, b) <= MAX_DISTANCE);
        let (band_a, band_b) = (bands(a), bands(b));
        prop_assert!(band_a.iter().zip(band_b.iter()).any(|(x, y)| x == y));
    }

    #[test]
    fn hamming_is_symmetric(a in any::<i64>(), b in any::<i64>()) {
        prop_assert_eq!(hamming(a, b), hamming(b, a));
        prop_assert_eq!(hamming(a, a), 0);
    }
}
