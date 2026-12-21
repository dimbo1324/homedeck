use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pretty_assertions::assert_eq;

use super::*;

fn server_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

/// The tables with a column that names a chat, from the migrations' own text.
fn tables_naming_a_chat() -> BTreeSet<String> {
    let migrations = server_dir().join("crates/server-db/migrations");
    let mut found = BTreeSet::new();
    for entry in std::fs::read_dir(migrations).expect("the migrations") {
        let path = entry.expect("an entry").path();
        if path.extension().is_none_or(|extension| extension != "sql") {
            continue;
        }
        let text = std::fs::read_to_string(path).expect("a migration");
        let mut current: Option<String> = None;
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("CREATE TABLE ")
                && rest.ends_with('(')
            {
                current = Some(rest.trim_end_matches('(').trim().to_string());
                continue;
            }
            if line.starts_with(')') {
                current = None;
                continue;
            }
            let first = line.split_whitespace().next().unwrap_or_default();
            if matches!(first, "chat_id" | "first_chat_id" | "internal_chat_id")
                && let Some(table) = &current
            {
                found.insert(table.clone());
            }
        }
    }
    found
}

#[test]
fn the_reader_finds_the_tables_that_name_a_chat() {
    let tables = tables_naming_a_chat();
    for expected in [
        "messages",
        "chats",
        "embeddings",
        "chat_daily",
        "dup_clusters",
    ] {
        assert!(tables.contains(expected), "{expected}: {tables:?}");
    }
}

#[test]
fn every_table_that_names_a_chat_is_purged_or_deliberately_left() {
    let purged: BTreeSet<String> = STATEMENTS
        .iter()
        .map(|statement| statement.table.to_string())
        .collect();
    let left_on_purpose: BTreeSet<String> = ["library_entries".to_string()].into();
    let undecided: Vec<String> = tables_naming_a_chat()
        .into_iter()
        .filter(|table| !purged.contains(table) && !left_on_purpose.contains(table))
        .collect();
    assert!(
        undecided.is_empty(),
        "tables of a chat that the self-check purge does not know: {undecided:?}"
    );
}

#[test]
fn every_purged_table_exists() {
    let mut created = tables_naming_a_chat();
    created.extend(
        ["answer_cache", "agent_conversations", "links"]
            .iter()
            .map(|table| (*table).to_string()),
    );
    for statement in STATEMENTS {
        assert!(created.contains(statement.table), "{}", statement.table);
    }
}

#[test]
fn no_statement_is_unbounded_and_none_names_the_id_itself() {
    for statement in STATEMENTS {
        assert!(statement.sql.contains("WHERE"), "{}", statement.table);
        assert!(statement.sql.contains("$1"), "{}", statement.table);
        assert!(
            statement.sql.starts_with("DELETE FROM "),
            "{}",
            statement.table
        );
        assert!(!statement.sql.contains("$2"), "{}", statement.table);
        assert!(
            !statement.sql.contains(&CHAT_ID.to_string()),
            "the id comes from the constant, as a bind"
        );
    }
}

#[test]
fn a_statement_uses_the_id_as_a_number_or_as_text_never_both() {
    for statement in STATEMENTS {
        let text_uses = statement.sql.matches("$1::text").count();
        let all_uses = statement.sql.matches("$1").count();
        match statement.bind {
            Bind::ChatIdText => assert_eq!(text_uses, all_uses, "{}", statement.table),
            Bind::ChatId => assert_eq!(text_uses, 0, "{}", statement.table),
        }
    }
}

#[test]
fn each_table_is_purged_by_one_statement_and_the_chat_row_goes_last() {
    let names: Vec<&str> = STATEMENTS.iter().map(|statement| statement.table).collect();
    let unique: BTreeSet<&str> = names.iter().copied().collect();
    assert_eq!(unique.len(), names.len());
    assert_eq!(names.last().copied(), Some("chats"));
    let position = |table: &str| {
        names
            .iter()
            .position(|name| *name == table)
            .expect("a table")
    };
    assert!(position("dup_members") < position("dup_clusters"));
    assert!(position("links") < position("message_links"));
}

fn agent_and_tool_sources() -> Vec<(PathBuf, String)> {
    let server = server_dir();
    let mut sources = Vec::new();
    rust_sources(&server.join("services/agent/src"), &mut sources);
    rust_sources(&server.join("crates/server-tools/src"), &mut sources);
    assert!(sources.len() > 10, "the walk found {} files", sources.len());
    sources
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).expect("a source");
            let flat = text
                .to_ascii_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            (path, flat)
        })
        .collect()
}

#[test]
fn neither_the_agent_nor_the_tools_can_reach_the_purge() {
    for (path, text) in agent_and_tool_sources() {
        assert!(
            !text.contains("selfcheck"),
            "{} mentions the self-check purge",
            path.display()
        );
    }
}

#[test]
fn neither_the_agent_nor_the_tools_can_reach_a_cleanup() {
    let owned_by_the_agent = ["answer_cache", "agent_conversations"];
    let mut forbidden: Vec<String> = [
        "/v1/cleanup",
        "cleanup/prepare",
        "cleanup/run",
        "truncate table",
        "drop table messages",
    ]
    .iter()
    .map(|needle| (*needle).to_string())
    .collect();
    for statement in STATEMENTS {
        if !owned_by_the_agent.contains(&statement.table) {
            forbidden.push(format!("delete from {}", statement.table));
        }
    }
    for (path, text) in agent_and_tool_sources() {
        if path.components().any(|part| part.as_os_str() == "tests")
            || path.to_string_lossy().ends_with("tests.rs")
        {
            continue;
        }
        assert!(
            !text.contains("cleanup"),
            "{} mentions a cleanup",
            path.display()
        );
        for needle in &forbidden {
            assert!(
                !text.contains(needle.as_str()),
                "{} reaches a cleanup through {needle:?}",
                path.display()
            );
        }
    }
}

#[test]
fn the_cleanup_routes_are_the_control_apis_alone() {
    let routes =
        std::fs::read_to_string(server_dir().join("services/control-api/src/routes/mod.rs"))
            .expect("the routes");
    assert!(routes.contains("\"/v1/cleanup/run\""));
    for service in ["services/agent/src", "crates/server-tools/src"] {
        let mut sources = Vec::new();
        rust_sources(&server_dir().join(service), &mut sources);
        for path in sources {
            let text = std::fs::read_to_string(&path).expect("a source");
            assert!(
                !text.contains("/v1/cleanup") && !text.contains("/v1/selfcheck"),
                "{} calls a cleanup route",
                path.display()
            );
        }
    }
}

#[test]
fn the_route_carries_no_id_and_is_registered_once() {
    let routes =
        std::fs::read_to_string(server_dir().join("services/control-api/src/routes/mod.rs"))
            .expect("the routes");
    let registered: Vec<&str> = routes
        .lines()
        .filter(|line| line.contains("selfcheck"))
        .filter(|line| line.contains(".route("))
        .collect();
    assert_eq!(registered.len(), 1, "{registered:?}");
    assert!(registered[0].contains("\"/v1/selfcheck/purge\""));
    assert!(!registered[0].contains('{'), "no path parameter");
}

#[test]
fn only_the_owners_doors_are_open() {
    for (actor, channel, open) in [
        ("cli", "cli", true),
        ("tg:1", "bot", true),
        ("mcp", "mcp", false),
        ("system", "scheduler", false),
        ("tg:1", "api", false),
    ] {
        let caller = Caller {
            actor: actor.to_string(),
            channel: channel.to_string(),
        };
        assert_eq!(require_owner(&caller).is_ok(), open, "{actor} {channel}");
    }
}
