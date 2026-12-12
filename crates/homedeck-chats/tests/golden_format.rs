//! Records, `state.json` and names on disk against what ChatImport itself wrote and read.

mod support;

use std::fs;
use std::path::PathBuf;

use homedeck_chats::layout::{
    chat_folder_name, find_chat_folder, iter_chat_folders, list_parts, parse_part_name,
    part_file_name, part_key,
};
use homedeck_chats::record::read::{decode_line, record_from_value};
use homedeck_chats::record::write::json_line_bytes;
use homedeck_chats::state::{load_state, parse_state, state_bytes};
use homedeck_chats::textnorm::slugify;
use homedeck_chats::{Record, UtcSeconds};
use serde_json::Value;
use support::{case, fixtures_dir, index, rows};

/// Lines ChatImport never wrote but would read: a compact date, an escaped lone surrogate, 3000
/// levels of nesting. Refusing them is safe: the line stays in
/// its part as opaque bytes and no rewrite loses it.
const REFUSED_HERE: [&str; 3] = [
    "decode_date_basic_format",
    "decode_lone_surrogate_escape",
    "decode_deeply_nested_value",
];

fn file(set: &str, role: &Value) -> Vec<u8> {
    let path = fixtures_dir()
        .join(set)
        .join(role.as_str().expect("a path"));
    fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn json(set: &str, role: &Value) -> Value {
    serde_json::from_slice(&file(set, role)).expect("JSON")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn every_record_is_written_byte_for_byte_like_chatimport() {
    let set = index("records");
    let mut checked = 0;
    for case in set["cases"].as_array().expect("cases") {
        let python_only = case["params"]["python_only"].as_bool() == Some(true);
        if case["operation"] != "encode" || python_only {
            continue;
        }
        let id = case["id"].as_str().expect("an id");
        let record = record_from_value(&json("records", &case["input"]["record"])).expect(id);
        assert_eq!(
            text(&json_line_bytes(&record)),
            text(&file("records", &case["expected"]["line"])),
            "{id}"
        );
        checked += 1;
    }
    assert_eq!(
        checked, 55,
        "56 cases, one of them with raw, which is never written here"
    );
}

#[test]
fn every_line_is_read_like_chatimport_reads_it() {
    let set = index("records");
    let mut checked = 0;
    for case in set["cases"].as_array().expect("cases") {
        if case["operation"] != "decode" {
            continue;
        }
        checked += 1;
        let id = case["id"].as_str().expect("an id");
        let found = decode_line(&file("records", &case["input"]["line"]));
        if REFUSED_HERE.contains(&id) {
            assert_eq!(found, None, "{id}");
            continue;
        }
        let expected = json("records", &case["expected"]["record"]);
        assert_eq!(found, record_from_value(&expected), "{id}");
        assert_eq!(found.is_none(), expected.is_null(), "{id}");
        if let (Some(record), Some(line)) = (&found, case["expected"].get("reencoded_line"))
            && !text(&file("records", line)).contains("\"raw\":")
        {
            assert_eq!(
                text(&json_line_bytes(record)),
                text(&file("records", line)),
                "{id}"
            );
        }
    }
    assert_eq!(checked, 46);
}

#[test]
fn the_record_month_follows_the_event_date_rule() {
    for row in rows(&index("records"), "event_rules") {
        let record: Record = record_from_value(&row["input"]).expect("a record");
        let expected = &row["expected"];
        assert_eq!(record.event_date().month_key(), expected["month"], "{row}");
        assert_eq!(record.sort_id(), expected["sort_id"], "{row}");
    }
}

#[test]
fn every_state_is_written_and_read_like_chatimport_does() {
    let set = index("state");
    let mut checked = 0;
    for case in set["cases"].as_array().expect("cases") {
        let id = case["id"].as_str().expect("an id");
        checked += 1;
        if case["operation"] == "encode" {
            let state = parse_state(&file("state", &case["input"]["state"])).expect(id);
            assert_eq!(
                text(&state_bytes(&state)),
                text(&file("state", &case["expected"]["state_json"])),
                "{id}"
            );
            continue;
        }
        let folder = fixtures_dir()
            .join("state")
            .join(case["input"]["folder"].as_str().expect("a path"));
        let found = load_state(&folder).expect(id);
        let expected = case["expected"]["state"]
            .as_str()
            .and_then(|path| parse_state(&file("state", &Value::from(path))));
        assert_eq!(found, expected, "{id}");
    }
    assert_eq!(checked, 37);
}

fn names(paths: Vec<PathBuf>) -> Vec<String> {
    paths
        .iter()
        .map(|path| {
            path.file_name()
                .expect("a name")
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
fn every_name_on_disk_is_built_and_read_like_chatimport_does() {
    let set = index("layout");
    for row in rows(&set, "chat_folder_name") {
        let input = &row["input"];
        let slug = slugify(input["name"].as_str().expect("a name"));
        let id = input["chat_id"].as_i64().expect("an id");
        assert_eq!(chat_folder_name(&slug, id), row["expected"], "{row}");
    }
    for row in rows(&set, "part_names") {
        let month = row["input"]["month"].as_str().expect("a month");
        let part = row["input"]["part"].as_u64().expect("a number") as u16;
        assert_eq!(part_file_name(month, part), row["expected"]["file_name"]);
        assert_eq!(part_key(month, part), row["expected"]["key"]);
    }
    for row in rows(&set, "month_key") {
        let moment = UtcSeconds::parse(row["input"].as_str().expect("a date")).expect("valid");
        assert_eq!(moment.month_key(), row["expected"], "{row}");
    }
}

#[test]
fn part_names_000_and_month_13_are_rejected() {
    assert_eq!(parse_part_name("2026-11_000.jsonl"), None);
    assert_eq!(parse_part_name("2026-13_001.jsonl"), None);
    for row in rows(&index("layout"), "parse_part_name") {
        let found = parse_part_name(row["input"].as_str().expect("a name"));
        let expected = row["expected"].as_array().map(|pair| {
            (
                pair[0].as_str().expect("a month"),
                pair[1].as_u64().expect("a number") as u16,
            )
        });
        assert_eq!(found, expected, "{row}");
    }
}

#[test]
fn folders_and_parts_are_found_like_chatimport_finds_them() {
    let set = index("layout");
    let root = |id: &str, key: &str| {
        let path = case(&set, id)["input"][key].as_str().expect("a path");
        fixtures_dir().join("layout").join(path)
    };
    let expected = |id: &str| -> Vec<String> {
        serde_json::from_value(case(&set, id)["expected"]["names"].clone()).expect("names")
    };
    let found = iter_chat_folders(&root("iter_chat_folders", "root")).expect("listed");
    assert_eq!(names(found), expected("iter_chat_folders"));
    let found = list_parts(&root("list_parts", "folder")).expect("listed");
    assert_eq!(names(found), expected("list_parts"));
    for row in rows(&set, "find_chat_folder") {
        let id = row["chat_id"].as_i64().expect("an id");
        let found = find_chat_folder(&root("find_chat_folder", "root"), id).expect("searched");
        let name = found.map(|path| names(vec![path]).remove(0));
        assert_eq!(name.as_deref(), row["expected"].as_str(), "{row}");
    }
}
