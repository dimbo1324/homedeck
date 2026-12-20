//! The limits of a tool's answer (spec F-AG-4): no string longer than the per-result limit,
//! and a total budget in tokens, estimated as characters / 4. An answer over the budget loses
//! the tail of its longest list first, then the tails of its longest strings, and says so.

use serde_json::{Map, Value, json};
use server_common::config::{AgentConfig, SearchConfig};

use crate::privacy::clip;
use crate::registry::ToolOutcome;

const CHARS_PER_TOKEN: usize = 4;
const MIN_STRING_CHARS: usize = 40;
const NOTE: &str =
    "the output was cut to fit the size limit; narrow the question or page with `offset`";

pub(crate) fn finalize(outcome: &mut ToolOutcome, search: &SearchConfig, agent: &AgentConfig) {
    let clamped = clamp_strings(&mut outcome.value, search.max_chars_per_result);
    let budget = agent
        .tool_output_token_budget
        .saturating_mul(CHARS_PER_TOKEN);
    let fitted = fit(&mut outcome.value, budget);
    if clamped || fitted {
        outcome.truncated = true;
    }
    if outcome.truncated
        && let Value::Object(map) = &mut outcome.value
    {
        map.insert("truncated".to_string(), Value::Bool(true));
        map.entry("note").or_insert_with(|| json!(NOTE));
    }
    let shown = serde_json::to_string(&outcome.value).unwrap_or_default();
    outcome
        .sources
        .retain(|source| shown.contains(&source.marker()));
    let mut chats: Vec<i64> = outcome
        .sources
        .iter()
        .map(|source| source.chat_id)
        .collect();
    chats.append(&mut outcome.chats);
    chats.sort_unstable();
    chats.dedup();
    outcome.chats = chats;
}

fn clamp_strings(value: &mut Value, max_chars: usize) -> bool {
    match value {
        Value::String(text) => {
            if text.chars().count() > max_chars {
                *text = clip(text, max_chars).0;
                true
            } else {
                false
            }
        }
        Value::Array(items) => items.iter_mut().fold(false, |changed, item| {
            clamp_strings(item, max_chars) | changed
        }),
        Value::Object(map) => map.values_mut().fold(false, |changed, item| {
            clamp_strings(item, max_chars) | changed
        }),
        _ => false,
    }
}

fn size(value: &Value) -> usize {
    serde_json::to_string(value).map_or(usize::MAX, |text| text.chars().count())
}

fn fit(value: &mut Value, max_chars: usize) -> bool {
    if size(value) <= max_chars {
        return false;
    }
    drop_tail_items(value, max_chars);
    shrink_strings(value, max_chars);
    if size(value) > max_chars {
        *value = json!({ "error": "output_too_large", "message": NOTE });
    }
    true
}

fn drop_tail_items(value: &mut Value, max_chars: usize) {
    loop {
        let total = size(value);
        if total <= max_chars {
            return;
        }
        let Value::Object(map) = value else { return };
        let Some(key) = largest_array(map) else {
            return;
        };
        let Some(Value::Array(items)) = map.get_mut(&key) else {
            return;
        };
        let average = (size(&Value::Array(items.clone())) / items.len()).max(1);
        let surplus = ((total - max_chars) / average).max(1);
        let keep = items.len().saturating_sub(surplus).max(1);
        items.truncate(keep);
    }
}

fn largest_array(map: &Map<String, Value>) -> Option<String> {
    map.iter()
        .filter_map(|(key, value)| match value {
            Value::Array(items) if items.len() > 1 => Some((key, size(value))),
            _ => None,
        })
        .max_by_key(|(_, bytes)| *bytes)
        .map(|(key, _)| key.clone())
}

fn longest_string(value: &Value) -> usize {
    match value {
        Value::String(text) => text.chars().count(),
        Value::Array(items) => items.iter().map(longest_string).max().unwrap_or(0),
        Value::Object(map) => map.values().map(longest_string).max().unwrap_or(0),
        _ => 0,
    }
}

fn shrink_strings(value: &mut Value, max_chars: usize) {
    let mut limit = longest_string(value);
    while size(value) > max_chars && limit > MIN_STRING_CHARS {
        limit /= 2;
        clamp_strings(value, limit);
    }
}

#[cfg(test)]
mod tests;
