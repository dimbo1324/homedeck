//! A digest as text: Markdown for the copy in `exports/digests/` and the owner's preview,
//! Telegram HTML parts for the channel (≤ 4096 characters each, split between items), and
//! Telegraph nodes for the full version of a long digest (spec §6.11.8).
//!
//! Rendering is deterministic from the stored items, so removing an item or editing a text
//! re-renders without calling a model.

use serde_json::{Value, json};

use crate::api::DigestItemView;

pub const TELEGRAM_LIMIT: usize = 4096;
/// The rubrics in their order (spec §6.11.5). Items with another rubric follow them.
pub const RUBRICS: [&str; 4] = ["Главное", "Банки и деньги", "Документы", "Ваши чаты"];

/// The items that are shown: not removed, grouped by rubric in [`RUBRICS`] order, then by
/// their number.
pub fn visible_items(items: &[DigestItemView]) -> Vec<&DigestItemView> {
    let mut visible: Vec<&DigestItemView> = items.iter().filter(|item| !item.removed).collect();
    visible.sort_by_key(|item| (rubric_rank(&item.rubric), item.no));
    visible
}

fn rubric_rank(rubric: &str) -> usize {
    RUBRICS
        .iter()
        .position(|r| *r == rubric)
        .unwrap_or(RUBRICS.len())
}

pub fn markdown(title: &str, period_label: &str, items: &[DigestItemView]) -> String {
    let mut out = format!("# {title}\n\n_{period_label}_\n");
    let mut current_rubric: Option<&str> = None;
    for item in visible_items(items) {
        if current_rubric != Some(item.rubric.as_str()) {
            out.push_str(&format!("\n## {}\n", item.rubric));
            current_rubric = Some(item.rubric.as_str());
        }
        out.push_str(&format!(
            "\n**{}. {}**\n\n{}\n",
            item.no, item.title, item.body
        ));
        for link in &item.links {
            out.push_str(&format!("- {link}\n"));
        }
    }
    out
}

/// The digest as Bot API HTML (`parse_mode = HTML`), split into parts of at most
/// [`TELEGRAM_LIMIT`] characters. An item is never split unless it alone exceeds the limit.
pub fn telegram_html_parts(
    title: &str,
    period_label: &str,
    items: &[DigestItemView],
) -> Vec<String> {
    let header = format!(
        "<b>{}</b>\n<i>{}</i>\n",
        escape(title),
        escape(period_label)
    );
    let mut blocks: Vec<String> = Vec::new();
    let mut current_rubric: Option<&str> = None;
    for item in visible_items(items) {
        let mut block = String::new();
        if current_rubric != Some(item.rubric.as_str()) {
            block.push_str(&format!("\n<b>{}</b>\n", escape(&item.rubric)));
            current_rubric = Some(item.rubric.as_str());
        }
        block.push_str(&format!(
            "\n<b>{}. {}</b>\n{}\n",
            item.no,
            escape(&item.title),
            escape(&item.body)
        ));
        let links: Vec<String> = item
            .links
            .iter()
            .enumerate()
            .map(|(index, link)| format!("<a href=\"{}\">[{}]</a>", escape_attr(link), index + 1))
            .collect();
        if !links.is_empty() {
            block.push_str(&links.join(" "));
            block.push('\n');
        }
        blocks.push(block);
    }

    let mut parts = Vec::new();
    let mut current = header;
    for block in blocks {
        if char_len(&current) + char_len(&block) > TELEGRAM_LIMIT && !current.trim().is_empty() {
            parts.push(current.trim_end().to_string());
            current = String::new();
        }
        if char_len(&block) > TELEGRAM_LIMIT {
            for chunk in split_chars(&block, TELEGRAM_LIMIT) {
                parts.push(chunk);
            }
            continue;
        }
        current.push_str(&block);
    }
    if !current.trim().is_empty() {
        parts.push(current.trim_end().to_string());
    }
    parts
}

/// Telegraph's node format for `createPage` (`content`): an array of nodes.
pub fn telegraph_nodes(period_label: &str, items: &[DigestItemView]) -> Value {
    let mut nodes =
        vec![json!({ "tag": "p", "children": [{ "tag": "em", "children": [period_label] }] })];
    let mut current_rubric: Option<&str> = None;
    for item in visible_items(items) {
        if current_rubric != Some(item.rubric.as_str()) {
            nodes.push(json!({ "tag": "h3", "children": [item.rubric] }));
            current_rubric = Some(item.rubric.as_str());
        }
        nodes.push(json!({ "tag": "h4", "children": [format!("{}. {}", item.no, item.title)] }));
        nodes.push(json!({ "tag": "p", "children": [item.body] }));
        if !item.links.is_empty() {
            let children: Vec<Value> = item
                .links
                .iter()
                .enumerate()
                .map(|(index, link)| json!({ "tag": "a", "attrs": { "href": link }, "children": [format!("[{}] ", index + 1)] }))
                .collect();
            nodes.push(json!({ "tag": "p", "children": children }));
        }
    }
    Value::Array(nodes)
}

/// Whether the digest needs a Telegraph page: more than one Telegram part.
pub fn needs_telegraph(parts: &[String]) -> bool {
    parts.len() > 1
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_attr(text: &str) -> String {
    escape(text).replace('"', "&quot;")
}

fn char_len(text: &str) -> usize {
    text.chars().count()
}

/// Splits on line boundaries where possible, never inside a tag-free character run longer
/// than the limit (which is then cut hard).
fn split_chars(text: &str, limit: usize) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    for line in text.split_inclusive('\n') {
        if char_len(&current) + char_len(line) > limit && !current.is_empty() {
            parts.push(std::mem::take(&mut current));
        }
        if char_len(line) > limit {
            let chars: Vec<char> = line.chars().collect();
            for chunk in chars.chunks(limit) {
                parts.push(chunk.iter().collect());
            }
        } else {
            current.push_str(line);
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

#[cfg(test)]
mod tests;
