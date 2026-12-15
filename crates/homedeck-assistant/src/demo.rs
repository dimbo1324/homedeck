//! The demo provider: it needs no key and no network, and it holds a whole conversation over the
//! archive by calling the same tools a real model would. It does not understand anything: it
//! searches for the question's significant words, reads the period out of a known phrase, and
//! lists the best matches with their citation markers. Honest about that in every answer.

use std::sync::OnceLock;

use homedeck_ai::chat::{
    Block, ChatMessage, ChatProvider, ChatRequest, ChatResponse, Delta, Role, StopReason, Usage,
};
use homedeck_ai::error::AiError;
use homedeck_core::CancellationToken;
use regex::Regex;
use serde_json::json;

use crate::no_tools::search_words;

pub const DEMO_MODEL: &str = "demo";
const MAX_BULLETS: usize = 5;

#[derive(Debug, Default, Clone, Copy)]
pub struct DemoProvider;

fn period_phrases() -> &'static Regex {
    static PHRASES: OnceLock<Regex> = OnceLock::new();
    // A constant pattern; the tests below compile and use it.
    PHRASES.get_or_init(|| {
        Regex::new(
            r"(?ix)
            \b(?:last|past)\s+\d+\s+(?:days?|hours?|weeks?)\b
          | \b(?:last|past|this)\s+(?:week|month|year)\b
          | \b(?:yesterday|today)\b
          | \b\d+[dhw]\b
          | \b\d{4}-\d{2}(?:-\d{2})?\b
          | (?:за\s+)?последн\w*\s+(?:\d+\s+)?(?:дн\w*|час\w*|недел\w*|месяц\w*)
          | за\s+(?:неделю|месяц|вчера|сегодня)
          | на\s+(?:этой|прошлой)\s+неделе
          | в\s+(?:этом|прошлом)\s+месяце
          | \b(?:вчера|сегодня)\b
          | (?:últimos\s+\d+\s+días|última\s+semana|semana\s+pasada|este\s+mes|\bayer\b|\bhoy\b)
        ",
        )
        .expect("a fixed pattern")
    })
}

fn last_question(messages: &[ChatMessage]) -> Option<&ChatMessage> {
    messages.iter().rev().find(|message| {
        message.role == Role::User
            && !message
                .blocks
                .iter()
                .any(|block| matches!(block, Block::ToolResult { .. }))
            && !message.text().is_empty()
    })
}

fn is_russian(text: &str) -> bool {
    text.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c))
}

struct Hit {
    marker: String,
    snippet: String,
}

fn hits_in(text: &str) -> Vec<Hit> {
    let lines: Vec<&str> = text.lines().collect();
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.starts_with("[c:"))
        .filter_map(|(index, line)| {
            let end = line.find(']')? + 1;
            Some(Hit {
                marker: line[..end].to_string(),
                snippet: lines.get(index + 1)?.trim().to_string(),
            })
        })
        .collect()
}

fn period_line(text: &str) -> Option<&str> {
    text.lines().find_map(|line| line.strip_prefix("period: "))
}

fn compose(evidence: &str, russian: bool) -> String {
    if evidence.contains("period_required") || evidence.contains("No period was given") {
        return if russian {
            "За какой период искать? Например: за последние 24 часа, за последние 7 дней или за последние 30 дней.".to_string()
        } else {
            "Which period should I search? For example: the last 24 hours, the last 7 days or the last 30 days.".to_string()
        };
    }
    let hits = hits_in(evidence);
    if hits.is_empty() {
        let reason = evidence.contains("could not be read")
            || evidence.contains("cannot be read")
            || evidence.contains("no search index");
        return match (russian, reason) {
            (true, true) => "Поиск сейчас недоступен: индекс архива не готов.".to_string(),
            (true, false) => "В архиве за этот период ничего не нашлось.".to_string(),
            (false, true) => {
                "The search is not available right now: the archive index is not ready.".to_string()
            }
            (false, false) => "I found nothing in the archive for that period.".to_string(),
        };
    }
    let mut text = if russian {
        "Вот что нашлось в архиве (демо-ассистент: показывает лучшие совпадения, ничего не пересказывая):\n\n".to_string()
    } else {
        "Here is what the archive holds (demo assistant: it lists the best matches and does not interpret them):\n\n".to_string()
    };
    for hit in hits.iter().take(MAX_BULLETS) {
        text.push_str(&format!("- {} {}\n", hit.snippet, hit.marker));
    }
    if let Some(period) = period_line(evidence) {
        text.push_str(&format!(
            "\n{}: {period}\n",
            if russian { "Период" } else { "Period" }
        ));
    }
    text
}

fn stream(
    text: &str,
    cancel: &CancellationToken,
    on_delta: &mut dyn FnMut(Delta<'_>),
) -> Result<(), AiError> {
    let mut piece = String::new();
    for (index, word) in text.split_inclusive(char::is_whitespace).enumerate() {
        piece.push_str(word);
        if (index + 1) % 3 == 0 {
            if cancel.is_cancelled() {
                return Err(AiError::Cancelled);
            }
            on_delta(Delta::Text(&piece));
            piece.clear();
        }
    }
    if !piece.is_empty() {
        on_delta(Delta::Text(&piece));
    }
    Ok(())
}

impl ChatProvider for DemoProvider {
    fn id(&self) -> &str {
        homedeck_ai::DEMO_PROFILE_ID
    }

    fn chat(
        &self,
        _key: Option<&str>,
        request: &ChatRequest,
        cancel: &CancellationToken,
        on_delta: &mut dyn FnMut(Delta<'_>),
    ) -> Result<ChatResponse, AiError> {
        if cancel.is_cancelled() {
            return Err(AiError::Cancelled);
        }
        let question = last_question(&request.messages);
        let question_text = question.map(ChatMessage::text).unwrap_or_default();
        let russian = is_russian(&question_text);
        let can_search = request
            .tools
            .iter()
            .any(|tool| tool.name == "search_messages");
        let after_tools = request.messages.last().is_some_and(|message| {
            message
                .blocks
                .iter()
                .any(|b| matches!(b, Block::ToolResult { .. }))
        });
        let size = serde_json::to_string(&request.messages).map_or(0, |text| text.len() as u64);
        let usage = |output: u64| Usage {
            input_tokens: Some(homedeck_tokens::estimate_tokens_fallback(size)),
            output_tokens: Some(output),
        };

        if can_search && !after_tools {
            let words: Vec<String> = question_text
                .split_whitespace()
                .map(|word| {
                    word.trim_matches(|c: char| !c.is_alphanumeric())
                        .to_string()
                })
                .collect();
            let period = period_phrases()
                .find(&question_text)
                .map(|found| found.as_str().to_string());
            let outside: Vec<String> = match &period {
                Some(phrase) => words
                    .into_iter()
                    .filter(|word| !phrase.contains(word.as_str()))
                    .collect(),
                None => words,
            };
            let query = search_words(&outside, None).join(" OR ");
            let mut arguments = json!({ "query": query });
            if let Some(period) = period {
                arguments["period"] = json!(period);
            }
            let note = if russian {
                "Ищу в архиве. "
            } else {
                "Searching the archive. "
            };
            stream(note, cancel, on_delta)?;
            on_delta(Delta::ToolCallStarted {
                name: "search_messages",
            });
            return Ok(ChatResponse {
                blocks: vec![
                    Block::text(note),
                    Block::ToolCall {
                        id: "demo_search".to_string(),
                        name: "search_messages".to_string(),
                        arguments,
                    },
                ],
                stop: StopReason::ToolUse,
                usage: usage(20),
                model: request.model.clone(),
            });
        }

        let evidence = if after_tools {
            request
                .messages
                .last()
                .map(|message| {
                    message
                        .blocks
                        .iter()
                        .filter_map(|block| match block {
                            Block::ToolResult { content, .. } => Some(content.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default()
        } else {
            question_text.clone()
        };
        let text = compose(&evidence, russian);
        stream(&text, cancel, on_delta)?;
        Ok(ChatResponse {
            usage: usage(homedeck_tokens::estimate_tokens_fallback(text.len() as u64)),
            blocks: vec![Block::text(text)],
            stop: StopReason::EndTurn,
            model: request.model.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periods_are_read_out_of_the_common_phrases() {
        for (text, expected) in [
            ("what about banks in the last 7 days?", "last 7 days"),
            ("что про аренду за последнюю неделю", "за последнюю неделю"),
            ("noticias de ayer", "ayer"),
            ("rent 30d please", "30d"),
            ("banks 2026-11", "2026-11"),
        ] {
            assert_eq!(
                period_phrases().find(text).map(|m| m.as_str()),
                Some(expected),
                "{text}"
            );
        }
        assert!(period_phrases().find("banks of Uruguay").is_none());
    }

    #[test]
    fn hits_are_read_back_from_a_tool_result() {
        let text = "period: A – B (UTC)\ntotal: 2, shown: 2\n[c:-1:5] 2026-12-01 10:00 · T · u1\n  first one\n[c:-1:6] d · T · u2\n  second\n";
        let hits = hits_in(text);
        assert_eq!(hits.len(), 2);
        assert_eq!(
            (hits[0].marker.as_str(), hits[0].snippet.as_str()),
            ("[c:-1:5]", "first one")
        );
        let answer = compose(text, false);
        assert!(answer.contains("- first one [c:-1:5]") && answer.contains("Period: A – B (UTC)"));
    }

    #[test]
    fn a_missing_period_becomes_a_question() {
        assert!(compose("period_required: say which period", false).starts_with("Which period"));
        assert!(compose("period_required: x", true).starts_with("За какой период"));
    }
}
