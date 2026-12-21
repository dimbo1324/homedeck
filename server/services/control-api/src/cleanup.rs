//! The owner's cleanup (Q72 item 6): remove all of the system's data or chosen parts of it.
//! Two steps on purpose: [`prepare`] says what would go and issues a single-use token,
//! [`run`] spends it. It exists only as the owner's button (the bot, `hdctl`), never as a
//! tool of the agent or of MCP. `docs/runbook.md` describes it for the person.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

use jiff::Timestamp;
use server_common::api::{
    CLEANUP_PHRASE, CleanupOverview, CleanupPlan, CleanupResult, CleanupRunRequest,
    CleanupStepResult, CleanupTarget, CleanupTargetView, phrase_matches,
};
use server_common::logging::{note, observe};
use server_common::process;
use server_common::storage::Kind as StorageKind;
use server_db::settings::{self, keys};

use self::error::{Reason, StepFailure};
use self::files::Counts;
use crate::auth::Caller;
use crate::backup::manifest::Kind;
use crate::state::AppState;

mod archive;
pub(crate) mod database;
mod error;
mod files;
mod plan;
mod report;
mod tokens;

pub(crate) use error::CleanupError;
pub(crate) use tokens::CleanupGate;

pub(crate) async fn overview(state: &AppState) -> Result<CleanupOverview, CleanupError> {
    Ok(CleanupOverview {
        targets: views(state, &CleanupTarget::ALL).await,
        busy: is_busy(state),
    })
}

/// Only the owner's own doors: the bot's buttons and `hdctl`. An outside agent over MCP, the
/// scheduler and a bare API caller are refused, whatever token they hold.
pub(crate) fn require_owner(caller: &Caller) -> Result<(), CleanupError> {
    let owner_channel = matches!(caller.channel.as_str(), "bot" | "cli");
    let owner_actor = caller.actor == "cli" || caller.actor.starts_with("tg:");
    if owner_channel && owner_actor {
        Ok(())
    } else {
        Err(CleanupError::NotOwner)
    }
}

pub(crate) async fn prepare(
    state: &AppState,
    caller: &Caller,
    requested: Vec<CleanupTarget>,
) -> Result<CleanupPlan, CleanupError> {
    require_owner(caller)?;
    let targets: BTreeSet<CleanupTarget> = requested.into_iter().collect();
    if targets.is_empty() {
        return Err(CleanupError::NothingChosen);
    }
    let kept: Vec<CleanupTarget> = CleanupTarget::ALL
        .into_iter()
        .filter(|target| !targets.contains(target))
        .collect();
    let chosen: Vec<CleanupTarget> = plan::order(&targets);
    let remove = views(state, &chosen).await;
    let keep = views(state, &kept).await;
    let (token, expires_at) = state
        .cleanup
        .issue(&caller.actor, targets.clone(), Timestamp::now());
    let needs_phrase = plan::needs_phrase(&targets);
    Ok(CleanupPlan {
        token,
        expires_at,
        remove,
        keep,
        consequences: plan::consequences(&targets)
            .into_iter()
            .map(str::to_string)
            .collect(),
        needs_phrase,
        phrase: needs_phrase.then(|| CLEANUP_PHRASE.to_string()),
        offline_parts: offline_parts(state).await,
    })
}

/// Spends the token and removes the targets. A step that fails does not stop the others;
/// the result says which failed, with a fixed reason.
pub(crate) async fn run(
    state: &AppState,
    caller: &Caller,
    request: CleanupRunRequest,
) -> Result<CleanupResult, CleanupError> {
    require_owner(caller)?;
    let targets = state
        .cleanup
        .peek(&request.token, &caller.actor, Timestamp::now())?;
    if plan::needs_phrase(&targets) && !request.phrase.as_deref().is_some_and(phrase_matches) {
        return Err(CleanupError::PhraseRequired);
    }
    let _running = state
        .cleanup
        .running
        .try_lock()
        .map_err(|_| CleanupError::Busy)?;
    let _backup = state
        .backup_lock
        .try_lock()
        .map_err(|_| CleanupError::Busy)?;
    let _check = state
        .check_lock
        .try_lock()
        .map_err(|_| CleanupError::Busy)?;
    state
        .cleanup
        .spend(&request.token, &caller.actor, Timestamp::now())?;

    let ordered = plan::order(&targets);
    report::audit_started(state, caller, &ordered).await?;
    let span = process!(
        "control.cleanup",
        targets = %report::names(&ordered).join(","),
        actor = %caller.actor
    );
    let result = observe(span, async {
        Ok::<_, CleanupError>(execute(state, caller, &ordered).await)
    })
    .await?;
    report::audit_finished(state, caller, &ordered, &result).await;
    report::alert(state, &result).await;
    Ok(result)
}

async fn execute(state: &AppState, caller: &Caller, ordered: &[CleanupTarget]) -> CleanupResult {
    let started = Instant::now();
    let with_database = ordered.contains(&CleanupTarget::Database);
    let mut steps = Vec::with_capacity(ordered.len());
    for &target in ordered {
        steps.push(step(state, caller, target, with_database).await);
    }
    let outcome = report::outcome_of(&steps);
    note("result", outcome);
    note(
        "failed_steps",
        steps.iter().filter(|step| step.outcome == "failed").count(),
    );
    note(
        "items",
        steps
            .iter()
            .filter(|step| step.outcome == "ok")
            .map(|step| step.items)
            .sum::<u64>(),
    );
    note(
        "bytes",
        steps
            .iter()
            .filter(|step| step.outcome == "ok")
            .map(|step| step.bytes)
            .sum::<u64>(),
    );
    CleanupResult {
        outcome: outcome.to_string(),
        steps,
        took_s: started.elapsed().as_secs_f64(),
        offline_parts: offline_parts(state).await,
    }
}

async fn step(
    state: &AppState,
    caller: &Caller,
    target: CleanupTarget,
    with_database: bool,
) -> CleanupStepResult {
    let span = process!(debug, "control.cleanup_step", target = target.as_str());
    match observe(span, remove(state, caller, target, with_database)).await {
        Ok(counts) => CleanupStepResult {
            target,
            outcome: "ok".to_string(),
            items: counts.items,
            bytes: counts.bytes,
            reason: None,
        },
        Err(failure) => {
            tracing::warn!(
                target = target.as_str(),
                reason = failure.reason.as_str(),
                detail = %failure.detail,
                "a cleanup step failed"
            );
            CleanupStepResult {
                target,
                outcome: "failed".to_string(),
                items: 0,
                bytes: 0,
                reason: Some(failure.reason.as_str().to_string()),
            }
        }
    }
}

async fn remove(
    state: &AppState,
    caller: &Caller,
    target: CleanupTarget,
    with_database: bool,
) -> Result<Counts, StepFailure> {
    match target {
        CleanupTarget::Archive => {
            let removed = archive::wipe(state, &caller.actor).await?;
            if !with_database {
                let detached = database::forget_archive(&state.pool)
                    .await
                    .map_err(|error| {
                        tracing::error!(
                            %error,
                            "the archive is gone but the database still points at it; \
                             the indexer may drop old rows until archive_progress is emptied"
                        );
                        StepFailure::from(error)
                    })?;
                note("detached_messages", detached);
            }
            Ok(removed)
        }
        CleanupTarget::Database => database::run(state).await,
        CleanupTarget::Backups => {
            empty_folders(online_roots(state, StorageKind::Backups, Some(Kind::Postgres)).await?)
                .await
        }
        CleanupTarget::Logs => {
            let removed =
                empty_folders(online_roots(state, StorageKind::Backups, Some(Kind::Logs)).await?)
                    .await?;
            settings::set(&state.pool, keys::LOG_ARCHIVE_UNTIL, &Timestamp::now())
                .await
                .map_err(|error| StepFailure::new(Reason::Database, error))?;
            Ok(removed)
        }
        CleanupTarget::Exports => {
            empty_folders(online_roots(state, StorageKind::Exports, None).await?).await
        }
    }
}

/// The folders of one kind in every online part. A part that is not attached has none to
/// offer: what it holds stays, and the plan and the result say so (`offline_parts`).
async fn online_roots(
    state: &AppState,
    kind: StorageKind,
    backup_kind: Option<Kind>,
) -> Result<Vec<PathBuf>, CleanupError> {
    let storage = crate::storage::load(state)
        .await
        .map_err(|error| match error {
            crate::storage::StorageApiError::Registry(inner) => CleanupError::Registry(inner),
            other => CleanupError::Task(other.to_string()),
        })?;
    Ok(storage
        .online_dirs(kind)
        .into_iter()
        .map(|(_, dir)| backup_kind.map_or(dir.clone(), |sub| dir.join(sub.directory())))
        .collect())
}

/// The parts that are not attached, which every plan and result of a cleanup names.
async fn offline_parts(state: &AppState) -> Vec<u32> {
    match crate::storage::load(state).await {
        Ok(storage) => storage
            .offline_parts()
            .into_iter()
            .filter(|number| {
                *number != server_common::storage::FIRST_PART
                    || storage
                        .registry()
                        .part(*number)
                        .is_some_and(|entry| !entry.attached)
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

async fn empty_folders(roots: Vec<PathBuf>) -> Result<Counts, StepFailure> {
    let mut total = Counts::default();
    for root in roots {
        let removed = tokio::task::spawn_blocking(move || files::empty(&root)).await??;
        total.items += removed.items;
        total.bytes = total.bytes.saturating_add(removed.bytes);
    }
    Ok(total)
}

async fn measure(state: &AppState, target: CleanupTarget) -> Result<Counts, CleanupError> {
    match target {
        CleanupTarget::Database => Ok(database::measure(&state.pool).await?),
        CleanupTarget::Archive => archive::measure(state).await,
        CleanupTarget::Backups => {
            measure_folders(online_roots(state, StorageKind::Backups, Some(Kind::Postgres)).await?)
                .await
        }
        CleanupTarget::Logs => {
            measure_folders(online_roots(state, StorageKind::Backups, Some(Kind::Logs)).await?)
                .await
        }
        CleanupTarget::Exports => {
            measure_folders(online_roots(state, StorageKind::Exports, None).await?).await
        }
    }
}

async fn measure_folders(roots: Vec<PathBuf>) -> Result<Counts, CleanupError> {
    let mut total = Counts::default();
    for root in roots {
        let counts = tokio::task::spawn_blocking(move || files::measure(&root)).await??;
        total.items += counts.items;
        total.bytes = total.bytes.saturating_add(counts.bytes);
    }
    Ok(total)
}

async fn views(state: &AppState, targets: &[CleanupTarget]) -> Vec<CleanupTargetView> {
    let mut views = Vec::with_capacity(targets.len());
    for &target in targets {
        let (counts, error) = match measure(state, target).await {
            Ok(counts) => (counts, None),
            Err(error) => {
                tracing::warn!(target = target.as_str(), %error, "a cleanup target could not be measured");
                (
                    Counts::default(),
                    Some(Reason::from(&error).as_str().to_string()),
                )
            }
        };
        views.push(CleanupTargetView {
            target,
            bytes: counts.bytes,
            items: counts.items,
            effect: target.effect().to_string(),
            error,
        });
    }
    views
}

fn is_busy(state: &AppState) -> bool {
    state.cleanup.running.try_lock().is_err()
        || state.backup_lock.try_lock().is_err()
        || state.check_lock.try_lock().is_err()
}

#[cfg(test)]
mod tests;
