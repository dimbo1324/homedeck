//! The steps of `hdctl check`. Each answers with an [`Outcome`]; none prints, none panics, and
//! every failure says what broke and what to do about it.

use std::path::Path;
use std::time::{Duration, Instant};

use homedeck_chats::time::UtcSeconds;
use server_common::api::{AskResponse, SearchPage};
use server_common::selfcheck::{CHAT_ID, MESSAGES};

use super::chat::{self, Probe, Removal};
use super::outcome::Outcome;
use super::remote;
use crate::client::Client;
use crate::error::CliError;

const MAX_PURGES: usize = 4;
const MODEL_GATEWAY: &str = "model gateway";
const TIMED_OUT: &str = "the answer took longer than";
const QUIET: &str = "the queues are empty";

#[derive(Debug, Clone, Copy)]
pub(crate) struct Timing {
    pub(crate) index_wait: Duration,
    pub(crate) search_wait: Duration,
    pub(crate) drain_wait: Duration,
    pub(crate) poll: Duration,
    pub(crate) settle: Duration,
}

impl Timing {
    pub(crate) fn from_wait(wait_s: u64) -> Self {
        Self {
            index_wait: Duration::from_secs(wait_s),
            search_wait: Duration::from_secs(45),
            drain_wait: Duration::from_secs(30),
            poll: Duration::from_secs(3),
            settle: Duration::from_secs(3),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModelKey {
    Present,
    Absent,
    Unknown,
}

pub(crate) struct Env<'a> {
    pub(crate) client: &'a Client,
    pub(crate) archive: &'a Path,
    pub(crate) agent_on: bool,
    pub(crate) key: ModelKey,
    pub(crate) timing: Timing,
    pub(crate) now: UtcSeconds,
}

/// What is wrong and what to do, from an error of a call.
pub(crate) fn explain(error: &CliError) -> (String, String) {
    match error {
        CliError::Unauthorized(_) => (
            "the control API refuses the token".to_string(),
            "use the content of the internal_token secret: --token-file <secrets folder>/internal_token.txt; hdctl doctor shows what is wrong".to_string(),
        ),
        CliError::Transport { target, reason } => (
            format!("{target} cannot be reached: {reason}"),
            "is the stack up? docker compose ps in server/deploy; hdctl doctor says what is wrong; from another machine give --api and --agent".to_string(),
        ),
        CliError::Api { code, message } if code == "http_404" || code == "http_405" => (
            format!("the control API does not know this call ({code}): {message}"),
            "the control API is older than this hdctl: docker compose up -d --build control-api".to_string(),
        ),
        CliError::Api { code, message } => (
            format!("{code}: {message}"),
            "docker compose logs --tail 50 control-api agent (in server/deploy) says why".to_string(),
        ),
        CliError::Usage(message) | CliError::Other(message) => (
            message.clone(),
            "hdctl doctor looks at the setup".to_string(),
        ),
    }
}

fn failed_from(error: &CliError) -> Outcome {
    let (what, fix) = explain(error);
    Outcome::Failed { what, fix }
}

pub(crate) async fn reach(env: &Env<'_>) -> Outcome {
    match remote::status(env.client).await {
        Ok(report) => Outcome::Passed(format!(
            "the control API answers and takes the token, {} services listed",
            report.services.len()
        )),
        Err(error) => failed_from(&error),
    }
}

/// An earlier run that was stopped may have left its chat behind; the index would then answer
/// at once and prove nothing.
pub(crate) async fn prepare(env: &Env<'_>) -> Outcome {
    let removal = match chat::remove(env.archive) {
        Ok(removal) => removal,
        Err(error) => {
            return Outcome::failed(
                error.to_string(),
                "remove the self-check folder from the archive folder by hand, then run this again",
            );
        }
    };
    match remote::purge(env.client).await {
        Ok(purged) if purged.total == 0 && removal == Removal::Absent => {
            Outcome::Passed("nothing was left from an earlier run".to_string())
        }
        Ok(purged) => Outcome::Passed(format!(
            "cleared what an earlier run left ({} rows)",
            purged.total
        )),
        Err(error) => failed_from(&error),
    }
}

pub(crate) fn write(env: &Env<'_>) -> Outcome {
    match chat::write(env.archive, env.now) {
        Ok(written) => Outcome::Passed(format!(
            "{} messages in {} parts, written the way the collector writes them",
            written.messages, written.parts
        )),
        Err(error) => Outcome::failed(
            format!("the invented chat could not be written: {error}"),
            "the archive folder must be writable from here: run this on the host, from the repository (or give --deploy-dir)",
        ),
    }
}

async fn diagnose_index(env: &Env<'_>, seen: Option<i64>) -> Outcome {
    let seen_text = seen.map_or_else(
        || "the chat did not appear".to_string(),
        |count| format!("{count} of {MESSAGES} messages were indexed"),
    );
    let waited = env.timing.index_wait.as_secs();
    if let Ok(report) = remote::status(env.client).await
        && let Some(indexer) = report
            .services
            .iter()
            .find(|item| item.service == "indexer")
        && indexer.state != "up"
    {
        return Outcome::failed(
            format!(
                "not indexed within {waited} s: {seen_text}, and the indexer is {}",
                indexer.state
            ),
            "docker compose ps indexer, then docker compose logs --tail 50 indexer (in server/deploy)",
        );
    }
    Outcome::failed(
        format!("not indexed within {waited} s: {seen_text}"),
        "the indexer is up but slow or stuck: docker compose logs --tail 50 indexer; hdctl status shows the queues; a longer wait is --wait 300",
    )
}

pub(crate) async fn index(env: &Env<'_>) -> Outcome {
    let started = Instant::now();
    let mut seen = None;
    loop {
        match remote::the_chat(env.client).await {
            Ok(Some(chat)) if chat.local_only => {
                return Outcome::failed(
                    "the invented chat is marked local_only, which no model may then read",
                    "a library entry claims this chat id; remove it with hdctl chats remove",
                );
            }
            Ok(Some(chat)) if chat.messages >= MESSAGES => {
                return Outcome::Passed(format!(
                    "all {MESSAGES} messages are indexed after {} s",
                    started.elapsed().as_secs()
                ));
            }
            Ok(Some(chat)) => seen = Some(chat.messages),
            Ok(None) => {}
            Err(error) => return failed_from(&error),
        }
        if started.elapsed() >= env.timing.index_wait {
            return diagnose_index(env, seen).await;
        }
        tokio::time::sleep(env.timing.poll).await;
    }
}

/// The first hit that is a message of the invented chat the probe expects.
pub(crate) fn matching_hit(page: &SearchPage, probe: &Probe) -> Option<i64> {
    page.hits
        .iter()
        .find(|hit| hit.chat_id == CHAT_ID && probe.expected.contains(&hit.msg_id))
        .map(|hit| hit.msg_id)
}

pub(crate) async fn search(env: &Env<'_>, probe: &Probe) -> Outcome {
    if !env.agent_on {
        return Outcome::Skipped("the ai profile is off, so no agent runs to search".to_string());
    }
    let started = Instant::now();
    loop {
        let hits_seen = match remote::search(env.client, probe.query).await {
            Ok(page) => {
                if let Some(found) = matching_hit(&page, probe) {
                    return Outcome::Passed(format!(
                        "message {found} found for \"{}\"",
                        probe.query
                    ));
                }
                page.hits.len()
            }
            Err(error) => return failed_from(&error),
        };
        if started.elapsed() >= env.timing.search_wait {
            return Outcome::failed(
                format!(
                    "\"{}\" found {} of the chat's messages, not the one expected, after {} s",
                    probe.query,
                    hits_seen,
                    env.timing.search_wait.as_secs()
                ),
                format!(
                    "the chat is indexed but not searchable in {}: docker compose logs --tail 50 indexer agent, then run hdctl check again (it removes the invented chat, so there is nothing to reindex)",
                    probe.language
                ),
            );
        }
        tokio::time::sleep(env.timing.poll).await;
    }
}

/// Every citation must be a message of the invented chat (the question was limited to it), and
/// there must be at least one: an answer with no source proves the tools did not run.
pub(crate) fn judge_answer(answer: &AskResponse) -> Result<String, (String, String)> {
    if answer.answer_md.trim().is_empty() {
        return Err((
            "the agent answered with nothing".to_string(),
            "docker compose logs --tail 50 agent litellm (in server/deploy)".to_string(),
        ));
    }
    if answer.citations.is_empty() {
        return Err((
            "the agent answered without citing a message".to_string(),
            "its search tool may not have run: docker compose logs --tail 50 agent; hdctl doctor --models checks the model".to_string(),
        ));
    }
    let strangers = answer
        .citations
        .iter()
        .filter(|citation| {
            citation.chat_id != CHAT_ID || !chat::is_invented_message(citation.msg_id)
        })
        .count();
    if strangers > 0 {
        return Err((
            format!("{strangers} citations point at something other than the invented chat"),
            "the question was limited to the invented chat, so the scope was ignored: docker compose logs --tail 50 agent".to_string(),
        ));
    }
    let unverified = answer.unverified_citations.len();
    Ok(format!(
        "{} citations of the invented chat, answered by {} in {} ms{}",
        answer.citations.len(),
        answer.model,
        answer.took_ms,
        if unverified > 0 {
            format!(" ({unverified} markers the tools never returned)")
        } else {
            String::new()
        }
    ))
}

fn model_unavailable(error: &CliError) -> Option<String> {
    match error {
        CliError::Api { code, message }
            if code == "upstream"
                && message.contains(MODEL_GATEWAY)
                && !message.contains(TIMED_OUT) =>
        {
            Some(format!(
                "the model gateway did not answer ({}): no usable provider key, a spent quota or an outage; hdctl doctor --models says which",
                crate::output::clip(message, 100)
            ))
        }
        _ => None,
    }
}

pub(crate) async fn ask(env: &Env<'_>) -> Outcome {
    if !env.agent_on {
        return Outcome::Skipped("the ai profile is off, so no agent runs".to_string());
    }
    if env.key == ModelKey::Absent {
        return Outcome::Skipped(
            "no model provider key is filled in, so no model can answer; the keys are in the secrets folder".to_string(),
        );
    }
    match remote::ask(env.client, chat::QUESTION).await {
        Ok(answer) => match judge_answer(&answer) {
            Ok(detail) => Outcome::Passed(detail),
            Err((what, fix)) => Outcome::Failed { what, fix },
        },
        Err(error) => match model_unavailable(&error) {
            Some(reason) => Outcome::Skipped(reason),
            None => failed_from(&error),
        },
    }
}

async fn queues_quiet(env: &Env<'_>) -> bool {
    let started = Instant::now();
    loop {
        if let Ok(report) = remote::status(env.client).await
            && report
                .queues
                .iter()
                .all(|queue| queue.pending == 0 && queue.ack_pending == 0)
        {
            return true;
        }
        if started.elapsed() >= env.timing.drain_wait {
            return false;
        }
        tokio::time::sleep(env.timing.poll).await;
    }
}

/// Removes the folder first, so the indexer cannot read the chat again; waits for the queues,
/// whose events may still carry the chat; then purges until a pass finds nothing.
pub(crate) async fn cleanup(env: &Env<'_>) -> Outcome {
    if let Err(error) = chat::remove(env.archive) {
        return Outcome::failed(
            error.to_string(),
            "remove the self-check folder from the archive folder by hand; the next run clears the index",
        );
    }
    let quiet = queues_quiet(env).await;
    let mut total = 0_u64;
    let mut last = u64::MAX;
    for round in 0..MAX_PURGES {
        match remote::purge(env.client).await {
            Ok(purged) => {
                total = total.saturating_add(purged.total);
                last = purged.total;
            }
            Err(error) => {
                let (what, _) = explain(&error);
                return Outcome::failed(
                    format!("the chat is not removed from the index: {what}"),
                    "run hdctl check again: it begins by clearing what is left",
                );
            }
        }
        if round >= 1 && last == 0 {
            break;
        }
        tokio::time::sleep(env.timing.settle).await;
    }
    if last != 0 {
        return Outcome::failed(
            format!("rows of the chat kept appearing: {last} were removed by the last pass"),
            "events of the chat are still in flight: wait a minute and run hdctl check again, it begins by clearing",
        );
    }
    match remote::the_chat(env.client).await {
        Ok(None) => Outcome::Passed(format!(
            "the folder and {total} rows are gone; {}",
            if quiet {
                QUIET.to_string()
            } else {
                "the queues were still busy, so it was purged twice".to_string()
            }
        )),
        Ok(Some(_)) => Outcome::failed(
            "the chat still shows in the library after the purge",
            "run hdctl check again; if it stays, hdctl status and the indexer's log say why",
        ),
        Err(error) => failed_from(&error),
    }
}

#[cfg(test)]
mod tests;
