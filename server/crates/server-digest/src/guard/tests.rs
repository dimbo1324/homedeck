use std::collections::HashSet;

use super::*;

#[test]
fn mentions_are_removed() {
    assert_eq!(scrub("Пишите @some_user_1 в личку"), "Пишите в личку");
}

#[test]
fn a_phone_number_is_removed_in_its_usual_shapes() {
    assert_eq!(scrub("Звоните +598 99 123 456 сегодня"), "Звоните сегодня");
    assert_eq!(scrub("тел 099123456 доступен"), "тел доступен");
    assert_eq!(scrub("номер 099 123 456"), "номер");
}

#[test]
fn dates_prices_and_percentages_stay() {
    assert_eq!(
        scrub("С 2026-12-20 комиссия 12.5%"),
        "С 2026-12-20 комиссия 12.5%"
    );
    assert_eq!(scrub("цена 1 000 000 песо"), "цена 1 000 000 песо");
}

#[test]
fn whitespace_is_collapsed() {
    assert_eq!(scrub("  один   два \n три "), "один два три");
}

#[test]
fn clipping_marks_the_cut() {
    assert_eq!(clip("короткий", 20), "короткий");
    assert_eq!(clip("абвгдеёжз", 4), "абвг…");
}

#[test]
fn a_text_has_a_gram_for_every_run_of_eight_words() {
    assert_eq!(grams("один два три четыре пять шесть семь").len(), 0);
    assert_eq!(grams("один два три четыре пять шесть семь восемь").len(), 1);
    assert_eq!(
        grams("один два три четыре пять шесть семь восемь девять").len(),
        2
    );
}

#[test]
fn an_eight_word_run_is_a_copy_whatever_the_case_or_punctuation() {
    let private = grams("Нужно срочно сдать документы на вид на жительство до конца месяца");
    assert!(copies_from(
        "Говорят: нужно СРОЧНО сдать документы, на вид на жительство — иначе беда",
        &private
    ));
}

#[test]
fn a_seven_word_run_is_not_a_copy() {
    let private = grams("Нужно срочно сдать документы на вид на жительство до конца месяца");
    assert!(!copies_from(
        "срочно сдать документы на вид на жительство",
        &private
    ));
}

#[test]
fn nothing_is_a_copy_of_nothing() {
    assert!(!copies_from(
        "любой текст из восьми слов и даже больше чем восемь",
        &HashSet::new()
    ));
}
