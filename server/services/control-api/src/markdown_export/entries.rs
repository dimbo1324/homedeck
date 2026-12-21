use std::fmt::Write as _;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Deserialize;
use serde_json::Value;
use server_common::api::{MorningReport, WeeklyReport};
use server_common::report_render::{self, Style};
use server_db::{PgPool, Result, from_db};
use sqlx::FromRow;

use super::front::{self, Front};
use super::sources::{self, ChatInfo};

pub(super) const DIGESTS: &str = "digests";
pub(super) const ANSWERS: &str = "answers";
pub(super) const REPORTS: &str = "reports";

pub(super) struct Entry {
    pub(super) folder: &'static str,
    pub(super) name: String,
    pub(super) content: String,
}

fn day(at: Timestamp, zone: &TimeZone) -> String {
    at.to_zoned(zone.clone()).strftime("%Y-%m-%d").to_string()
}

fn moment(at: Timestamp, zone: &TimeZone) -> String {
    at.to_zoned(zone.clone())
        .strftime("%Y-%m-%dT%H:%M:%S%:z")
        .to_string()
}

pub(super) async fn chats(pool: &PgPool) -> Result<Vec<ChatInfo>> {
    let rows: Vec<(i64, Option<String>, Option<String>, bool)> =
        sqlx::query_as("SELECT chat_id, title, username, local_only FROM chats")
            .fetch_all(pool)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(chat_id, title, username, local_only)| ChatInfo {
            chat_id,
            title,
            username,
            local_only,
        })
        .collect())
}

#[derive(FromRow)]
struct DigestRow {
    id: i64,
    created_at: jiff_sqlx::Timestamp,
    content_md: String,
    items: Value,
    model: Option<String>,
    up: i64,
    down: i64,
}

pub(super) async fn digests(
    pool: &PgPool,
    zone: &TimeZone,
    chats: &[ChatInfo],
) -> Result<Vec<Entry>> {
    let rows: Vec<DigestRow> = sqlx::query_as(
        "SELECT d.id, d.created_at, d.content_md, d.items, d.model,
                (SELECT count(*) FROM digest_feedback f WHERE f.digest_id = d.id AND f.verdict = 'up') AS up,
                (SELECT count(*) FROM digest_feedback f WHERE f.digest_id = d.id AND f.verdict = 'down') AS down
         FROM digests d
         WHERE d.status IN ('approved', 'published') AND d.content_md IS NOT NULL
         ORDER BY d.id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| digest_entry(row, zone, chats))
        .collect())
}

fn digest_rating(up: i64, down: i64) -> Option<&'static str> {
    match (up, down) {
        (0, 0) => None,
        (up, down) if up > down => Some("up"),
        (up, down) if down > up => Some("down"),
        _ => Some("mixed"),
    }
}

fn digest_entry(row: DigestRow, zone: &TimeZone, chats: &[ChatInfo]) -> Entry {
    let created = from_db(row.created_at);
    let sources = sources::of_digest_items(&row.items, chats);
    let date = moment(created, zone);
    let front = Front {
        kind: "digest",
        id: row.id,
        date: &date,
        sources: &sources.names,
        model: row.model.as_deref(),
        rating: digest_rating(row.up, row.down),
        private: sources.private,
    };
    Entry {
        folder: DIGESTS,
        name: front::file_name(&day(created, zone), None, row.id),
        content: front::render(&front, &row.content_md),
    }
}

#[derive(FromRow)]
struct AnswerRow {
    id: i64,
    at: jiff_sqlx::Timestamp,
    content: String,
    citations: Value,
    model: Option<String>,
    question: Option<String>,
}

#[derive(Deserialize)]
struct Cited {
    #[serde(default)]
    n: u32,
    #[serde(default)]
    chat_id: i64,
    #[serde(default)]
    chat_title: String,
    #[serde(default)]
    link: Option<String>,
}

pub(super) async fn answers(
    pool: &PgPool,
    zone: &TimeZone,
    chats: &[ChatInfo],
) -> Result<Vec<Entry>> {
    let rows: Vec<AnswerRow> = sqlx::query_as(
        "SELECT a.id, a.at, a.content, a.citations, a.model,
                (SELECT q.content FROM agent_turns q
                 WHERE q.conversation_id = a.conversation_id AND q.n < a.n AND q.role = 'user'
                 ORDER BY q.n DESC LIMIT 1) AS question
         FROM answer_ratings r JOIN agent_turns a ON a.id = r.answer_id
         WHERE r.rating = 1 AND a.role = 'assistant'
         ORDER BY a.id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| answer_entry(row, zone, chats))
        .collect())
}

fn answer_entry(row: AnswerRow, zone: &TimeZone, chats: &[ChatInfo]) -> Entry {
    let at = from_db(row.at);
    let cited: Vec<Cited> = serde_json::from_value(row.citations).unwrap_or_default();
    let sources = sources::of_chat_ids(cited.iter().map(|item| item.chat_id), chats);
    let date = moment(at, zone);
    let front = Front {
        kind: "answer",
        id: row.id,
        date: &date,
        sources: &sources.names,
        model: row.model.as_deref(),
        rating: Some("up"),
        private: sources.private,
    };
    let mut body = String::new();
    if let Some(question) = row.question.as_deref() {
        body.push_str("## Question\n\n");
        body.push_str(question.trim());
        body.push_str("\n\n## Answer\n\n");
    }
    body.push_str(row.content.trim());
    if !cited.is_empty() {
        body.push_str("\n\n## Sources\n\n");
        for item in &cited {
            let title = front::link_text(&item.chat_title);
            match item.link.as_deref().filter(|link| !link.is_empty()) {
                Some(link) => {
                    let _ = writeln!(body, "{}. [{title}]({})", item.n, front::link_target(link));
                }
                None => {
                    let _ = writeln!(body, "{}. {title}", item.n);
                }
            }
        }
    }
    Entry {
        folder: ANSWERS,
        name: front::file_name(&day(at, zone), None, row.id),
        content: front::render(&front, &body),
    }
}

pub(super) async fn reports(pool: &PgPool, zone: &TimeZone) -> Result<Vec<Entry>> {
    let rows: Vec<(i64, String, jiff_sqlx::Timestamp, Value)> =
        sqlx::query_as("SELECT id, kind, at, payload FROM system_reports ORDER BY id")
            .fetch_all(pool)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(id, kind, at, payload)| report_entry(id, &kind, from_db(at), &payload, zone))
        .collect())
}

/// The report as a person reads it. A payload this version cannot read (kept by another one)
/// is still exported, as the JSON it is.
pub(super) fn report_text(kind: &str, payload: &Value, zone: &TimeZone) -> String {
    let text = match kind {
        "morning" => MorningReport::deserialize(payload)
            .map(|report| report_render::morning(&report, zone, Style::Markdown)),
        "weekly" => WeeklyReport::deserialize(payload)
            .map(|report| report_render::weekly(&report, zone, Style::Markdown)),
        other => Err(serde::de::Error::custom(format!("unknown report {other}"))),
    };
    text.unwrap_or_else(|error| {
        tracing::warn!(kind, %error, "a kept report is exported as JSON");
        let json = serde_json::to_string_pretty(payload).unwrap_or_default();
        format!("# {kind} report\n\n```json\n{json}\n```")
    })
}

fn report_entry(id: i64, kind: &str, at: Timestamp, payload: &Value, zone: &TimeZone) -> Entry {
    let date = moment(at, zone);
    let label = format!("report-{kind}");
    let front = Front {
        kind: &label,
        id,
        date: &date,
        sources: &[],
        model: None,
        rating: None,
        private: false,
    };
    let body = report_text(kind, payload, zone);
    Entry {
        folder: REPORTS,
        name: front::file_name(&day(at, zone), Some(kind), id),
        content: front::render(&front, &body),
    }
}
