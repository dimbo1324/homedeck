use super::*;

#[test]
fn nothing_is_added_when_nothing_was_left_out() {
    assert_eq!(with_left_out("ответ".to_string(), 0), "ответ");
}

#[test]
fn the_sentence_says_how_many_private_chats_were_left_out() {
    let text = with_left_out("ответ".to_string(), 3);
    assert!(text.starts_with("ответ\n\n"));
    assert!(text.contains("оставлено без внимания: 3"));
}

#[test]
fn only_private_chats_leave_nothing_to_read() {
    let only_private = Reach {
        public: vec![],
        private_left_out: 2,
    };
    assert!(only_private.nothing_to_read());
    let empty_archive = Reach {
        public: vec![],
        private_left_out: 0,
    };
    assert!(!empty_archive.nothing_to_read());
    let mixed = Reach {
        public: vec![1],
        private_left_out: 2,
    };
    assert!(!mixed.nothing_to_read());
}
