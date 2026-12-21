use pretty_assertions::assert_eq;
use proptest::prelude::*;

use super::*;

#[test]
fn bytes_are_written_with_a_russian_unit_and_a_decimal_comma() {
    for (bytes, expected) in [
        (0_u64, "0 Б"),
        (1, "1 Б"),
        (1023, "1023 Б"),
        (1024, "1,0 КБ"),
        (1536, "1,5 КБ"),
        (1024 * 1024, "1,0 МБ"),
        (10 * 1024 * 1024, "10,0 МБ"),
        (5 * 1024 * 1024 * 1024, "5,0 ГБ"),
        (3 * 1024 * 1024 * 1024 * 1024, "3,0 ТБ"),
    ] {
        assert_eq!(bytes_ru(bytes), expected, "{bytes}");
    }
}

#[test]
fn the_largest_value_stays_in_terabytes() {
    let text = bytes_ru(u64::MAX);
    assert!(text.ends_with(" ТБ"), "{text}");
    assert!(text.starts_with("16777216,0"), "{text}");
}

#[test]
fn a_percent_has_one_decimal_and_a_comma() {
    for (value, expected) in [
        (0.0, "0,0 %"),
        (5.0, "5,0 %"),
        (12.34, "12,3 %"),
        (9.96, "10,0 %"),
        (100.0, "100,0 %"),
    ] {
        assert_eq!(percent_ru(value), expected, "{value}");
    }
}

proptest! {
    #[test]
    fn a_size_always_reads_as_a_number_and_a_unit(bytes in any::<u64>()) {
        let text = bytes_ru(bytes);
        prop_assert!(!text.contains('.'), "{text}");
        let (number, unit) = text.split_once(' ').expect("a number and a unit");
        prop_assert!(UNITS.contains(&unit), "{text}");
        prop_assert!(number.chars().all(|c| c.is_ascii_digit() || c == ','), "{text}");
    }

    #[test]
    fn a_bigger_size_never_reads_as_a_smaller_unit(a in any::<u64>(), b in any::<u64>()) {
        let (small, large) = if a <= b { (a, b) } else { (b, a) };
        let rank = |bytes: u64| {
            let text = bytes_ru(bytes);
            let unit = text.split_once(' ').expect("a unit").1.to_string();
            UNITS.iter().position(|candidate| *candidate == unit).expect("a known unit")
        };
        prop_assert!(rank(small) <= rank(large));
    }
}
