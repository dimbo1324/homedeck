//! The owner's switch of what is written where: `prepare` checks and issues a confirmation
//! bound to the actor, `run` spends it. Backups and exports only change the registry; the
//! archive is a command to the collector, which copies and writes its own entry last.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use serde_json::json;
use server_common::CommonError;
use server_common::api::{
    StorageSwitchPlan, StorageSwitchPrepareRequest, StorageSwitchResult, StorageSwitchRunRequest,
    StorageSwitchStep,
};
use server_common::ctl::{CollectorReply, CollectorRequest, commands};
use server_common::logging::{note, observe};
use server_common::process;
use server_common::storage::{Kind, Storage};
use server_common::subjects;

use super::error::StorageApiError;
use super::{SwitchPlan, load, require_owner, watch};
use crate::auth::Caller;
use crate::state::AppState;

/// Copying the recent months and starting the collector again takes a while on a large archive.
const SWITCH_TIMEOUT: Duration = Duration::from_secs(15 * 60);

pub(crate) fn parse_kinds(only: &[String]) -> Result<BTreeSet<Kind>, StorageApiError> {
    if only.is_empty() {
        return Ok(Kind::ALL.into_iter().collect());
    }
    only.iter()
        .map(|word| Kind::parse(word).ok_or_else(|| StorageApiError::BadKind(word.clone())))
        .collect()
}

/// What can be known without touching anything: the part is known, attached, online and this
/// installation's; the archive may move only to a part that holds nothing of its own. Returns
/// the kinds that actually move (those already written there are left out).
pub(crate) fn check(
    storage: &Storage,
    number: u32,
    kinds: &BTreeSet<Kind>,
) -> Result<BTreeSet<Kind>, StorageApiError> {
    let entry = storage
        .registry()
        .part(number)
        .ok_or(StorageApiError::UnknownPart(number))?;
    if !entry.attached || !storage.is_online(number) {
        return Err(StorageApiError::Offline(number));
    }
    let meta = storage.verify_part(number)?;
    let moving: BTreeSet<Kind> = kinds
        .iter()
        .copied()
        .filter(|kind| storage.active(*kind) != number)
        .collect();
    if moving.is_empty() {
        return Err(StorageApiError::AlreadyActive(number));
    }
    if moving.contains(&Kind::Archive) && !meta.archive.is_rewritable() {
        return Err(StorageApiError::InUse(number));
    }
    Ok(moving)
}

pub(crate) fn consequences(kinds: &BTreeSet<Kind>) -> Vec<String> {
    let mut found = Vec::new();
    if kinds.contains(&Kind::Archive) {
        found.push("collection_pauses_for_a_minute".to_string());
        found.push("recent_months_are_copied".to_string());
        found.push("the_old_archive_becomes_read_only".to_string());
    }
    if kinds.contains(&Kind::Backups) {
        found.push("new_backups_go_to_the_new_part".to_string());
    }
    if kinds.contains(&Kind::Exports) {
        found.push("new_exports_go_to_the_new_part".to_string());
    }
    found.push("nothing_already_written_is_moved".to_string());
    found
}

pub(crate) async fn prepare(
    state: &AppState,
    caller: &Caller,
    request: StorageSwitchPrepareRequest,
) -> Result<StorageSwitchPlan, StorageApiError> {
    require_owner(caller)?;
    let asked = parse_kinds(&request.only)?;
    let storage = load(state).await?;
    let moving = check(&storage, request.number, &asked)?;
    let (token, expires_at) = state.storage.tokens.issue(
        &caller.actor,
        SwitchPlan {
            number: request.number,
            kinds: moving.clone(),
        },
        Timestamp::now(),
    );
    Ok(StorageSwitchPlan {
        token,
        expires_at,
        number: request.number,
        kinds: moving
            .iter()
            .map(|kind| kind.as_str().to_string())
            .collect(),
        consequences: consequences(&moving),
    })
}

pub(crate) async fn run(
    state: &AppState,
    caller: &Caller,
    request: StorageSwitchRunRequest,
) -> Result<StorageSwitchResult, StorageApiError> {
    require_owner(caller)?;
    state
        .storage
        .tokens
        .peek(&request.token, &caller.actor, Timestamp::now())?;
    let _running = state
        .storage
        .running
        .try_lock()
        .map_err(|_| StorageApiError::Busy)?;
    let _backup = state
        .backup_lock
        .try_lock()
        .map_err(|_| StorageApiError::Busy)?;
    let _check = state
        .check_lock
        .try_lock()
        .map_err(|_| StorageApiError::Busy)?;
    let _cleanup = state
        .cleanup
        .running
        .try_lock()
        .map_err(|_| StorageApiError::Busy)?;
    let plan = state
        .storage
        .tokens
        .spend(&request.token, &caller.actor, Timestamp::now())?;
    let names: Vec<&str> = plan.kinds.iter().map(|kind| kind.as_str()).collect();
    server_db::audit::record(
        &state.pool,
        &caller.actor,
        &caller.channel,
        "storage.switch.started",
        json!({ "part": plan.number, "kinds": names }),
        "started",
    )
    .await?;
    let span = process!("control.storage_switch", part = plan.number, actor = %caller.actor);
    let result = observe(span, async {
        Ok::<_, StorageApiError>(execute(state, caller, &plan).await)
    })
    .await?;
    let recorded = server_db::audit::record(
        &state.pool,
        &caller.actor,
        &caller.channel,
        "storage.switch.finished",
        json!({ "part": plan.number, "steps": result.steps.iter().map(step_json).collect::<Vec<_>>() }),
        &result.outcome,
    )
    .await;
    if let Err(error) = recorded {
        tracing::error!(%error, "could not write the audit record of a finished switch");
    }
    watch::refresh_logged(state).await;
    Ok(result)
}

fn step_json(step: &StorageSwitchStep) -> serde_json::Value {
    json!({ "kind": step.kind, "outcome": step.outcome, "reason": step.reason,
            "chats": step.chats, "files": step.files, "bytes": step.bytes })
}

async fn execute(state: &AppState, caller: &Caller, plan: &SwitchPlan) -> StorageSwitchResult {
    let started = Instant::now();
    let mut steps = Vec::new();
    let mut may_finish = false;
    for kind in Kind::ALL
        .into_iter()
        .filter(|kind| plan.kinds.contains(kind))
    {
        if may_finish {
            steps.push(not_run(kind));
            continue;
        }
        let step = match kind {
            Kind::Archive => archive_step(state, caller, plan.number).await,
            other => registry_step(state, other, plan.number).await,
        };
        note(kind.as_str(), step.outcome.as_str());
        may_finish = kind == Kind::Archive && step.reason.as_deref() == Some("timeout");
        steps.push(step);
    }
    let outcome = outcome_of(&steps);
    note("result", outcome);
    note("collector_may_finish", may_finish);
    StorageSwitchResult {
        outcome: outcome.to_string(),
        number: plan.number,
        steps,
        took_s: started.elapsed().as_secs_f64(),
        collector_may_finish: may_finish,
    }
}

/// `ok` when every step did, `failed` when none did, else `partial`.
pub(crate) fn outcome_of(steps: &[StorageSwitchStep]) -> &'static str {
    let done = steps.iter().filter(|step| step.outcome == "ok").count();
    if done == steps.len() {
        "ok"
    } else if done == 0 {
        "failed"
    } else {
        "partial"
    }
}

/// A step that was not tried: the archive switch may still be running in the collector, which
/// writes the registry itself when it ends, so nothing else writes it meanwhile.
fn not_run(kind: Kind) -> StorageSwitchStep {
    StorageSwitchStep {
        kind: kind.as_str().to_string(),
        outcome: "not_run".to_string(),
        reason: Some("archive_may_still_finish".to_string()),
        chats: 0,
        files: 0,
        bytes: 0,
    }
}

fn failed(kind: Kind, reason: &str) -> StorageSwitchStep {
    StorageSwitchStep {
        kind: kind.as_str().to_string(),
        outcome: "failed".to_string(),
        reason: Some(reason.to_string()),
        chats: 0,
        files: 0,
        bytes: 0,
    }
}

async fn registry_step(state: &AppState, kind: Kind, number: u32) -> StorageSwitchStep {
    let paths = state.env.paths.clone();
    let outcome = tokio::task::spawn_blocking(move || -> Result<(), StorageApiError> {
        let storage = Storage::load(&paths)?;
        check(&storage, number, &BTreeSet::from([kind]))?;
        let next = storage.registry().with_active(kind, number)?;
        next.write(storage.registry_path())?;
        Ok(())
    })
    .await;
    match outcome {
        Ok(Ok(())) => StorageSwitchStep {
            kind: kind.as_str().to_string(),
            outcome: "ok".to_string(),
            reason: None,
            chats: 0,
            files: 0,
            bytes: 0,
        },
        Ok(Err(error)) => {
            tracing::warn!(kind = kind.as_str(), %error, "a storage switch step was refused");
            failed(kind, reason_of(&error))
        }
        Err(error) => {
            tracing::error!(%error, "a storage switch task failed");
            failed(kind, "task_failed")
        }
    }
}

fn reason_of(error: &StorageApiError) -> &'static str {
    match error {
        StorageApiError::Offline(_) => "part_offline",
        StorageApiError::ForeignPart(_) => "foreign_part",
        StorageApiError::InUse(_) => "part_in_use",
        StorageApiError::AlreadyActive(_) => "already_active",
        StorageApiError::UnknownPart(_) => "unknown_part",
        StorageApiError::Registry(_) => "registry_unreadable",
        _ => "switch_failed",
    }
}

async fn archive_step(state: &AppState, caller: &Caller, number: u32) -> StorageSwitchStep {
    let request = CollectorRequest {
        actor: caller.actor.clone(),
        number: Some(number),
        ..CollectorRequest::default()
    };
    let subject = subjects::ctl_collector(commands::STORAGE_SWITCH);
    let reply = state
        .bus
        .request::<CollectorRequest, CollectorReply>(&subject, &request, SWITCH_TIMEOUT)
        .await;
    match reply {
        Ok(CollectorReply::Switched {
            chats,
            files,
            bytes,
            ..
        }) => StorageSwitchStep {
            kind: Kind::Archive.as_str().to_string(),
            outcome: "ok".to_string(),
            reason: None,
            chats: u64::try_from(chats).unwrap_or(u64::MAX),
            files,
            bytes,
        },
        Ok(CollectorReply::Error { code, .. }) => {
            tracing::warn!(%code, "the collector refused the archive switch");
            failed(Kind::Archive, &code)
        }
        Ok(_) => failed(Kind::Archive, "unexpected_reply"),
        Err(CommonError::Request { reason, .. }) if reason.starts_with("no reply within") => {
            failed(Kind::Archive, "timeout")
        }
        Err(CommonError::Request { .. }) => failed(Kind::Archive, "collector_unavailable"),
        Err(_) => failed(Kind::Archive, "bus_error"),
    }
}

#[cfg(test)]
mod tests;
