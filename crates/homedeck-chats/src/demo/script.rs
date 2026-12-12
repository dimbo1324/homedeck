//! The words of the demo chats, read from `phrases.txt`.

use std::sync::OnceLock;

const PHRASES: &str = include_str!("phrases.txt");

#[derive(Debug, Clone, Default)]
pub(super) struct Script {
    pub chat_id: i64,
    pub title: String,
    pub senders: Vec<String>,
    pub plain: Vec<String>,
    pub links: Vec<String>,
    pub replies: Vec<String>,
    pub edits: Vec<(String, String)>,
    pub captions: Vec<String>,
    pub deleted: Vec<String>,
}

/// `\u{e9}` written out as the letter; the file itself stays ASCII.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("\\u{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 3..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        match u32::from_str_radix(&after[..end], 16)
            .ok()
            .and_then(char::from_u32)
        {
            Some(letter) => out.push(letter),
            None => out.push_str(&rest[start..start + 4 + end]),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

pub(super) fn scripts() -> &'static [Script] {
    static PARSED: OnceLock<Vec<Script>> = OnceLock::new();
    PARSED.get_or_init(|| {
        let mut scripts: Vec<Script> = Vec::new();
        for line in PHRASES
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
        {
            if line == "[chat]" {
                scripts.push(Script::default());
                continue;
            }
            let (Some(script), Some((key, value))) = (scripts.last_mut(), line.split_once(' '))
            else {
                continue;
            };
            let value = unescape(value);
            match key {
                "id" => script.chat_id = value.parse().unwrap_or_default(),
                "title" => script.title = value,
                "senders" => script.senders = value.split('|').map(str::to_string).collect(),
                "m" => script.plain.push(value),
                "l" => script.links.push(value),
                "r" => script.replies.push(value),
                "c" => script.captions.push(value),
                "d" => script.deleted.push(value),
                "e" => {
                    if let Some((old, new)) = value.split_once(" => ") {
                        script.edits.push((old.to_string(), new.to_string()));
                    }
                }
                _ => {}
            }
        }
        scripts
    })
}
