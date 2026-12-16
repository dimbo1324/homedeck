//! The Telegram archive's tools for an outside agent (guide §13.2): the very `KnowledgeToolBox`
//! the built-in assistant uses, under MCP names, with the same privacy pipeline. They only
//! read. `save_note_draft` is not offered: an outside agent has no screen on which a person
//! would confirm the draft.
//!
//! Pseudonyms (`u1`, `u2`, …) stay the same for the whole MCP session, as they do within one
//! conversation of the assistant, so an agent can follow who said what across calls.

use std::sync::{Mutex, MutexGuard, PoisonError};

use homedeck_ai::tools::{Aliases, ToolBox, ToolContext};
use homedeck_assistant::AssistantSettings;
use homedeck_core::AppPaths;
use homedeck_knowledge::tools::{KnowledgeToolBox, specs};
use serde_json::{Value, json};

use super::tools::ToolOutcome;
use crate::cli::ArchiveArgs;
use crate::commands::knowledge::{locate, updated_reader};

/// MCP names and the toolbox tools they stand for, in the order `tools/list` gives them.
const TOOLS: [(&str, &str); 7] = [
    ("telegram_list_sources", specs::LIST_SOURCES),
    ("telegram_resolve_period", specs::RESOLVE_PERIOD),
    ("telegram_search", specs::SEARCH_MESSAGES),
    ("telegram_context", specs::GET_CONTEXT),
    ("telegram_thread", specs::GET_THREAD),
    ("telegram_stats", specs::MESSAGE_STATS),
    ("knowledge_search_notes", "search_notes"),
];

/// What one MCP session keeps between calls: the toolbox over the active archive's index,
/// brought up to date on the first call, and the pseudonyms handed out so far.
struct Session {
    toolbox: KnowledgeToolBox,
    settings: AssistantSettings,
    aliases: Aliases,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn session() -> MutexGuard<'static, Option<Session>> {
    SESSION.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The toolbox tool an MCP name stands for.
pub(super) fn toolbox_name(mcp_name: &str) -> Option<&'static str> {
    TOOLS
        .iter()
        .find(|(name, _)| *name == mcp_name)
        .map(|(_, tool)| *tool)
}

/// The catalogue entries, from the toolbox's own specifications, renamed.
pub(super) fn catalogue() -> Vec<Value> {
    let specs = KnowledgeToolBox::new("").specs();
    TOOLS
        .iter()
        .filter_map(|(mcp_name, tool)| {
            let spec = specs.iter().find(|spec| spec.name == *tool)?;
            Some(json!({
                "name": mcp_name,
                "description": format!(
                    "Telegram archive, read only: {} Senders appear as pseudonyms, secrets \
                     are masked, and every message carries a citation marker [c:chat:msg].",
                    spec.description
                ),
                "inputSchema": spec.input_schema,
                "annotations": {"readOnlyHint": true, "openWorldHint": false}
            }))
        })
        .collect()
}

fn open_session() -> Result<Session, String> {
    let paths = AppPaths::resolve().map_err(|error| error.to_string())?;
    let settings = homedeck_assistant::settings::load(paths.settings_dir())
        .map_err(|error| error.to_string())?;
    let location = locate(&ArchiveArgs { archive: None }).map_err(|error| error.to_string())?;
    drop(updated_reader(&location).map_err(|error| error.to_string())?);
    Ok(Session {
        toolbox: KnowledgeToolBox::new(&location.index),
        settings,
        aliases: Aliases::default(),
    })
}

/// Runs one Telegram tool. A failure is a tool result the model can read, never a protocol
/// error (see [`super::tools`]).
pub(super) fn call(tool: &str, arguments: &Value) -> ToolOutcome {
    let mut slot = session();
    if slot.is_none() {
        match open_session() {
            Ok(opened) => *slot = Some(opened),
            Err(error) => {
                return ToolOutcome::error(format!("the Telegram archive cannot be read: {error}"));
            }
        }
    }
    let Some(state) = slot.as_mut() else {
        return ToolOutcome::error("the Telegram archive cannot be read");
    };
    let mut context: ToolContext = state.settings.tool_context(
        homedeck_core::time::unix_timestamp_now(),
        None,
        std::mem::take(&mut state.aliases),
    );
    let output = state.toolbox.call(tool, arguments, &mut context);
    state.aliases = context.aliases;
    ToolOutcome {
        text: output.text,
        structured: output.structured,
        is_error: output.is_error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_offered_tool_reads_only_and_drafts_are_never_offered() {
        let catalogue = catalogue();
        assert!(catalogue.len() >= 6);
        for tool in &catalogue {
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
            let name = tool["name"].as_str().unwrap_or_default();
            assert!(toolbox_name(name).is_some(), "{name}");
        }
        assert!(
            !catalogue
                .iter()
                .any(|tool| tool["name"].as_str().unwrap_or_default().contains("draft"))
        );
    }

    #[test]
    fn the_mcp_names_are_those_of_the_guide() {
        assert_eq!(
            toolbox_name("telegram_search"),
            Some(specs::SEARCH_MESSAGES)
        );
        assert_eq!(toolbox_name("telegram_context"), Some(specs::GET_CONTEXT));
        assert_eq!(toolbox_name("homedeck_scan"), None);
    }
}
