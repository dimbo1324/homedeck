use std::fmt::Write as _;

pub(super) struct Front<'a> {
    pub(super) kind: &'a str,
    pub(super) id: i64,
    pub(super) date: &'a str,
    pub(super) sources: &'a [String],
    pub(super) model: Option<&'a str>,
    pub(super) rating: Option<&'a str>,
    pub(super) private: bool,
}

pub(super) fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if other.is_control() => out.push_str(&unicode_escape(other)),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn unicode_escape(character: char) -> String {
    format!("\\u{:04X}", u32::from(character))
}

pub(super) fn render(front: &Front<'_>, body: &str) -> String {
    let mut out = String::from("---\n");
    let _ = writeln!(out, "type: {}", quote(front.kind));
    let _ = writeln!(out, "id: {}", front.id);
    let _ = writeln!(out, "date: {}", quote(front.date));
    if front.sources.is_empty() {
        out.push_str("sources: []\n");
    } else {
        out.push_str("sources:\n");
        for source in front.sources {
            let _ = writeln!(out, "  - {}", quote(source));
        }
    }
    if let Some(model) = front.model {
        let _ = writeln!(out, "model: {}", quote(model));
    }
    if let Some(rating) = front.rating {
        let _ = writeln!(out, "rating: {}", quote(rating));
    }
    if front.private {
        out.push_str("private: true\n");
    }
    out.push_str("---\n\n");
    out.push_str(body.trim_end());
    out.push('\n');
    out
}

/// Only ASCII letters, digits, `-` and `_` survive: a name safe on every file system.
pub(super) fn safe_part(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "_".to_string()
    } else {
        cleaned
    }
}

pub(super) fn file_name(date: &str, kind: Option<&str>, id: i64) -> String {
    match kind {
        Some(kind) => format!("{}_{}_{id}.md", safe_part(date), safe_part(kind)),
        None => format!("{}_{id}.md", safe_part(date)),
    }
}

pub(super) fn link_text(title: &str) -> String {
    title
        .replace('\\', "\\\\")
        .replace('[', "\\[")
        .replace(']', "\\]")
        .replace('\n', " ")
}

pub(super) fn link_target(link: &str) -> String {
    link.replace(' ', "%20").replace(')', "%29")
}
