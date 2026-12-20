use super::*;

#[test]
fn clear_sentences_are_told_apart() {
    assert_eq!(
        detect("Привет всем, сегодня очень хорошая погода в нашем городе"),
        Lang::Ru
    );
    assert_eq!(
        detect("Hola a todos, hoy hace muy buen tiempo en la ciudad donde vivimos"),
        Lang::Es
    );
    assert_eq!(
        detect("Hello everyone, the weather is really nice in the city today"),
        Lang::En
    );
}

#[test]
fn a_short_text_is_other() {
    assert_eq!(detect("ok"), Lang::Other);
    assert_eq!(detect("да, спасибо"), Lang::Other);
    assert_eq!(detect(""), Lang::Other);
}

#[test]
fn links_do_not_count_as_letters() {
    assert_eq!(
        detect("https://example.com/a-very-long-address-with-many-letters"),
        Lang::Other
    );
}

#[test]
fn codes_round_trip_and_unknown_codes_are_other() {
    for lang in [Lang::Ru, Lang::Es, Lang::En, Lang::Other] {
        assert_eq!(Lang::from_code(lang.code()), lang);
    }
    assert_eq!(Lang::from_code("de"), Lang::Other);
}

#[test]
fn every_language_names_its_text_search_configuration() {
    assert_eq!(Lang::Ru.ts_config(), "hd_russian");
    assert_eq!(Lang::Es.ts_config(), "hd_spanish");
    assert_eq!(Lang::En.ts_config(), "hd_english");
    assert_eq!(Lang::Other.ts_config(), "hd_simple");
}
