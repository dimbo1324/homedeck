use knowledge_core::simhash;

use super::*;

const LONG: &str = "Сегодня в банке открыли счёт нерезиденту без вида на жительство, нужен только паспорт и адрес проживания в Уругвае";
const OTHER: &str = "Продаётся велосипед горный почти новый, использовался один сезон, цена договорная, самовывоз из центра города";

#[test]
fn no_text_means_no_keys() {
    assert_eq!(
        keys_for(None),
        Keys {
            text_hash: None,
            simhash: None
        }
    );
    assert_eq!(
        keys_for(Some("   ")),
        Keys {
            text_hash: None,
            simhash: None
        }
    );
}

#[test]
fn the_same_text_has_the_same_keys() {
    assert_eq!(keys_for(Some(LONG)), keys_for(Some(LONG)));
    assert!(keys_for(Some(LONG)).text_hash.is_some());
    assert!(keys_for(Some(LONG)).simhash.is_some());
}

#[test]
fn a_changed_number_keeps_the_exact_hash() {
    let a = keys_for(Some(
        "Курс обмена сегодня 41.5 песо за доллар, обменник на проспекте открыт до восьми вечера",
    ));
    let b = keys_for(Some(
        "Курс обмена сегодня 42.1 песо за доллар, обменник на проспекте открыт до восьми вечера",
    ));
    assert_eq!(a.text_hash, b.text_hash);
}

#[test]
fn an_edited_repost_is_closer_than_an_unrelated_text() {
    let original = keys_for(Some(LONG)).simhash.unwrap();
    let edited = keys_for(Some(&format!("{LONG}, пишите в личные сообщения")))
        .simhash
        .unwrap();
    let unrelated = keys_for(Some(OTHER)).simhash.unwrap();
    assert!(simhash::hamming(original, edited) < simhash::hamming(original, unrelated));
}

#[test]
fn the_band_arguments_are_the_four_bands_of_the_fingerprint() {
    let (bands, values) = band_arguments(0x0123_4567_89ab_cdef);
    assert_eq!(bands, vec![0, 1, 2, 3]);
    assert_eq!(values, simhash::bands(0x0123_4567_89ab_cdef).to_vec());
}

fn membership(exact: bool, hash: Option<i64>, fingerprint: Option<i64>) -> Membership {
    Membership {
        exact,
        cluster_hash: hash,
        cluster_simhash: fingerprint,
    }
}

#[test]
fn an_exact_member_stays_while_the_hash_is_the_clusters() {
    let keys = Keys {
        text_hash: Some(5),
        simhash: None,
    };
    assert!(still_valid(&membership(true, Some(5), None), &keys));
    assert!(!still_valid(&membership(true, Some(6), None), &keys));
    assert!(!still_valid(
        &membership(true, Some(5), None),
        &Keys {
            text_hash: None,
            simhash: None
        }
    ));
}

#[test]
fn a_near_member_stays_within_three_bits_of_the_clusters_fingerprint() {
    let keys = Keys {
        text_hash: None,
        simhash: Some(0b0111),
    };
    assert!(still_valid(&membership(false, None, Some(0)), &keys));
    let far = Keys {
        text_hash: None,
        simhash: Some(0b1111),
    };
    assert!(!still_valid(&membership(false, None, Some(0)), &far));
    assert!(!still_valid(&membership(false, None, None), &keys));
}
