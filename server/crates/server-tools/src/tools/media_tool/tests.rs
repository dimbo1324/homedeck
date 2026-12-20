use super::*;

#[test]
fn a_short_text_is_one_page() {
    assert_eq!(page_of("hello", 0, 100), ("hello".to_string(), None, 5));
}

#[test]
fn a_long_text_comes_in_pages_with_the_next_offset() {
    let text = "абвгд".repeat(10);
    let (first, next, total) = page_of(&text, 0, 20);
    assert_eq!(first.chars().count(), 20);
    assert_eq!((next, total), (Some(20), 50));
    let (last, next, _) = page_of(&text, 40, 20);
    assert_eq!(last.chars().count(), 10);
    assert_eq!(next, None);
}

#[test]
fn an_offset_past_the_end_is_an_empty_last_page() {
    assert_eq!(page_of("abc", 10, 5), (String::new(), None, 3));
}
