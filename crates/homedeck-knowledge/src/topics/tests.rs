use super::*;

const SAMPLE: &str = r#"# My topics, edited by hand.

[[topic]]
id = "banks"
title = "Banks"
include = ["банк", "счёт", "Itaú"]   # the words that matter
phrases = ["открыть счёт"]
exclude = ["вино"]
chats = []                  # empty = every chat
min_len = 15

# Papers.
[[topic]]
id = "documents"
title = "Documents and residency"
include = ["ВНЖ", "cédula"]
"#;

fn settings_with(text: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("dir");
    let path = topics_path(dir.path());
    std::fs::create_dir_all(path.parent().expect("parent")).expect("created");
    std::fs::write(path, text).expect("written");
    dir
}

#[test]
fn the_guides_file_is_read() {
    let dir = settings_with(SAMPLE);
    let set = TopicSet::load(dir.path()).expect("loaded");
    let ids: Vec<&str> = set.defs().iter().map(|def| def.id.as_str()).collect();
    assert_eq!(ids, ["banks", "documents"]);
    let banks = &set.defs()[0];
    assert_eq!(banks.include, ["банк", "счёт", "Itaú"]);
    assert_eq!((banks.min_len, banks.chats.len()), (15, 0));
    assert_eq!(set.defs()[1].min_len, 0);
}

#[test]
fn a_missing_file_is_no_topics_and_a_changed_file_changes_the_hash() {
    let empty = tempfile::tempdir().expect("dir");
    let none = TopicSet::load(empty.path()).expect("loaded");
    assert!(none.is_empty());
    let one = TopicSet::load(settings_with(SAMPLE).path()).expect("loaded");
    let other =
        TopicSet::load(settings_with(&SAMPLE.replace("вино", "vino")).path()).expect("loaded");
    let hashes = [
        none.content_hash(),
        one.content_hash(),
        other.content_hash(),
    ];
    assert!(hashes[0] != hashes[1] && hashes[1] != hashes[2]);
}

#[test]
fn a_broken_file_names_what_is_wrong() {
    for (text, part) in [
        ("[[topic]]\nid = \"a b\"\n", "letters, digits"),
        (
            "[[topic]]\nid = \"a\"\n[[topic]]\nid = \"a\"\n",
            "two topics",
        ),
        ("[[topic]]\ninclude = [\n", "not valid"),
        ("topic = 3\n", "[[topic]]"),
    ] {
        let dir = settings_with(text);
        let error = TopicSet::load(dir.path()).expect_err(text).to_string();
        assert!(error.contains(part), "{text}: {error}");
    }
}

#[test]
fn matching_uses_the_search_key_for_words_phrases_and_exclusions() {
    let dir = settings_with(SAMPLE);
    let set = TopicSet::load(dir.path()).expect("loaded");
    let judge = |text: &str| -> Vec<String> {
        let key = search_key(text);
        set.matching(None, &key, text.chars().count())
            .map(str::to_string)
            .collect()
    };
    assert_eq!(judge("ITAÚ работает до пяти вечера"), ["banks"]);
    assert_eq!(judge("Как открыть  СЧЁТ в банке"), ["banks"]);
    assert_eq!(judge("банк и вино на столе вместе"), Vec::<String>::new());
    assert_eq!(judge("банк"), Vec::<String>::new(), "shorter than min_len");
    assert_eq!(judge("Мне нужна CEDULA"), ["documents"]);
    assert_eq!(
        judge("ничего нужного здесь нет совсем"),
        Vec::<String>::new()
    );
}

#[test]
fn editing_keeps_comments_blank_lines_and_order() {
    let dir = settings_with(SAMPLE);
    let mut file = TopicsFile::open(dir.path()).expect("opened");
    let mut banks = file.defs().expect("defs").remove(0);
    banks.include.push("Prex".to_string());
    banks.exclude.clear();
    banks.min_len = 20;
    file.upsert(&banks).expect("changed");
    file.upsert(&TopicDef {
        id: "travel".to_string(),
        title: "Travel".to_string(),
        include: vec!["flight".to_string()],
        ..TopicDef::default()
    })
    .expect("added");
    file.save().expect("saved");

    let text = std::fs::read_to_string(topics_path(dir.path())).expect("read");
    for kept in [
        "# My topics, edited by hand.",
        "# the words that matter",
        "# empty = every chat",
        "# Papers.",
    ] {
        assert!(text.contains(kept), "{kept} lost from:\n{text}");
    }
    let set = TopicSet::load(dir.path()).expect("loaded");
    let ids: Vec<&str> = set.defs().iter().map(|def| def.id.as_str()).collect();
    assert_eq!(ids, ["banks", "documents", "travel"]);
    assert_eq!(set.defs()[0].include, ["банк", "счёт", "Itaú", "Prex"]);
    assert!(set.defs()[0].exclude.is_empty());
    assert_eq!(set.defs()[0].min_len, 20);
    assert_eq!(set.defs()[2].include, ["flight"]);
}

#[test]
fn a_topic_can_be_removed_and_a_missing_file_created() {
    let dir = settings_with(SAMPLE);
    let mut file = TopicsFile::open(dir.path()).expect("opened");
    assert!(file.remove("banks").expect("removed"));
    assert!(!file.remove("banks").expect("removed"));
    file.save().expect("saved");
    let ids: Vec<String> = TopicSet::load(dir.path())
        .expect("loaded")
        .defs()
        .iter()
        .map(|def| def.id.clone())
        .collect();
    assert_eq!(ids, ["documents"]);

    let fresh = tempfile::tempdir().expect("dir");
    let mut file = TopicsFile::open(fresh.path()).expect("opened");
    file.upsert(&TopicDef {
        id: "a".to_string(),
        title: "A".to_string(),
        include: vec!["word".to_string()],
        ..TopicDef::default()
    })
    .expect("added");
    file.save().expect("saved");
    assert_eq!(
        TopicSet::load(fresh.path()).expect("loaded").defs().len(),
        1
    );
    assert!(file.upsert(&TopicDef::default()).is_err(), "an empty id");
}
