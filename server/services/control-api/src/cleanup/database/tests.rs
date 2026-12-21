use std::collections::BTreeSet;
use std::path::PathBuf;

use pretty_assertions::assert_eq;

use super::*;

fn migrations_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/server-db/migrations")
}

/// The ordinary tables the migrations create; a partition (`PARTITION OF`) is not one.
fn created_tables() -> BTreeSet<String> {
    let mut tables = BTreeSet::new();
    for entry in std::fs::read_dir(migrations_dir()).expect("the migrations folder") {
        let path = entry.expect("an entry").path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("sql") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("a migration");
        for line in text.lines() {
            let line = line.trim();
            let upper = line.to_ascii_uppercase();
            if !upper.starts_with("CREATE TABLE ") || upper.contains("PARTITION OF") {
                continue;
            }
            let rest = line["CREATE TABLE ".len()..].trim_start();
            let rest = rest
                .strip_prefix("IF NOT EXISTS ")
                .unwrap_or(rest)
                .trim_start();
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '"'))
                .collect();
            let name = name.trim_matches('"');
            tables.insert(name.strip_prefix("public.").unwrap_or(name).to_string());
        }
    }
    tables
}

fn listed() -> BTreeSet<String> {
    DATA_TABLES
        .iter()
        .chain(KEPT_TABLES)
        .map(|table| (*table).to_string())
        .collect()
}

#[test]
fn the_migrations_create_tables_and_the_reader_finds_them() {
    let created = created_tables();
    assert!(created.contains("messages"));
    assert!(created.contains("audit_log"));
    assert!(!created.contains("messages_default"));
}

#[test]
fn every_table_of_the_schema_is_either_emptied_or_kept() {
    let unlisted: Vec<String> = created_tables().difference(&listed()).cloned().collect();
    assert!(
        unlisted.is_empty(),
        "tables in neither DATA_TABLES nor KEPT_TABLES: {unlisted:?}"
    );
}

#[test]
fn every_listed_table_exists_in_the_schema() {
    let mut created = created_tables();
    created.insert("_sqlx_migrations".to_string());
    let missing: Vec<String> = listed().difference(&created).cloned().collect();
    assert!(missing.is_empty(), "listed but never created: {missing:?}");
}

#[test]
fn no_table_is_both_emptied_and_kept_or_listed_twice() {
    let data: BTreeSet<&str> = DATA_TABLES.iter().copied().collect();
    let kept: BTreeSet<&str> = KEPT_TABLES.iter().copied().collect();
    assert_eq!(data.len(), DATA_TABLES.len());
    assert_eq!(kept.len(), KEPT_TABLES.len());
    assert!(data.is_disjoint(&kept));
}

#[test]
fn what_the_owner_configured_and_the_audit_trail_are_never_emptied() {
    for table in [
        "_sqlx_migrations",
        "audit_log",
        "settings",
        "schedules",
        "chats",
        "library_entries",
    ] {
        assert!(KEPT_TABLES.contains(&table), "{table}");
        assert!(!DATA_TABLES.contains(&table), "{table}");
    }
}

#[test]
fn the_truncate_names_every_data_table_and_no_kept_one() {
    let sql = truncate_sql();
    let named: BTreeSet<&str> = sql
        .trim_start_matches("TRUNCATE TABLE ")
        .trim_end_matches(" RESTART IDENTITY")
        .split(", ")
        .collect();
    let data: BTreeSet<&str> = DATA_TABLES.iter().copied().collect();
    assert_eq!(named, data);
}

#[test]
fn a_foreign_key_never_leaves_the_emptied_set() {
    let mut referenced_from_kept = Vec::new();
    for entry in std::fs::read_dir(migrations_dir()).expect("the migrations folder") {
        let path = entry.expect("an entry").path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let mut current = String::new();
        for line in text.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("CREATE TABLE ") {
                current = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
            }
            if let Some(position) = trimmed.find("REFERENCES ") {
                let target: String = trimmed[position + "REFERENCES ".len()..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if DATA_TABLES.contains(&target.as_str()) && KEPT_TABLES.contains(&current.as_str())
                {
                    referenced_from_kept.push(format!("{current} -> {target}"));
                }
            }
        }
    }
    assert!(
        referenced_from_kept.is_empty(),
        "TRUNCATE would need CASCADE: {referenced_from_kept:?}"
    );
}

#[test]
fn only_streams_that_carry_data_are_purged() {
    let names: Vec<&str> = DATA_STREAMS.iter().map(|spec| spec.name).collect();
    assert_eq!(names, vec!["MSG", "MEDIA", "LINK", "ENRICH", "DIGEST"]);
    assert!(!names.contains(&"ALERT"));
    assert!(!names.contains(&"JOBS"));
}
