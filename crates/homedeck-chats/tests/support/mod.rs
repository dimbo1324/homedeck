#![allow(dead_code)]

//! Loading of the golden sets recorded from ChatImport (`tests/golden/chatimport/fixtures`).

use std::fs;
use std::path::PathBuf;

use serde_json::Value;

pub(crate) fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/chatimport/fixtures")
}

pub(crate) fn index(set: &str) -> Value {
    let path = fixtures_dir().join(set).join("index.json");
    let bytes = fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_slice(&bytes).expect("an index is JSON")
}

pub(crate) fn case<'a>(index: &'a Value, id: &str) -> &'a Value {
    index["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .find(|case| case["id"] == id)
        .unwrap_or_else(|| panic!("no case {id}"))
}

pub(crate) fn rows<'a>(index: &'a Value, id: &str) -> &'a Vec<Value> {
    case(index, id)["rows"].as_array().expect("rows")
}
