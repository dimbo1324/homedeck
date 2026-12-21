use std::time::Duration;

use jiff::Timestamp;
use knowledge_core::hot::{self as formula, MmrCandidate};
use server_common::api::DigestItemView;
use server_common::digest_render;
use server_common::events::{AlertLevel, DigestBuildJob, DigestEvent, DigestStatus};
use server_common::logging::{note, skipped};
use server_common::process;
use server_common::subjects;
use server_common::time::display;

use crate::DigestDeps;
use crate::compose::{self, Composition, Hints};
use crate::context;
use crate::editorial;
use crate::error::{DigestError, Result};
use crate::hot_source::{self, Candidate};
use crate::observed::observed;
use crate::profile::{self, MemberId};
use crate::scope;
use crate::store::{self, Started, StoredItem, StoredMember};

const POOL_SIZE: usize = 40;
const EMIT_ATTEMPTS: u32 = 3;
const DEFAULT_MODEL: &str = "smart";

/// Builds a draft: inserts the row (`building`), fills it, marks it `draft` and emits
/// `digest.draft`. A failure marks the row `failed` and raises the `digest_failed` alert.
/// `job_id` is the event id of the job: the same job delivered again never makes a second digest.
pub async fn build(
    deps: &DigestDeps,
    job: &DigestBuildJob,
    job_id: &str,
) -> Result<i64, DigestError> {
    let target = if job.target.trim().is_empty() {
        deps.config.digest.default_target.clone()
    } else {
        job.target.clone()
    };
    observed(
        process!("digest.build"),
        build_draft(deps, job, job_id, target),
    )
    .await
}

async fn build_draft(
    deps: &DigestDeps,
    job: &DigestBuildJob,
    job_id: &str,
    target: String,
) -> Result<i64> {
    let id = match store::start_build(&deps.pool, job, &target, job_id).await? {
        Started::Building(id) => id,
        Started::Drafted(id) => {
            note("digest_id", id);
            note("already_drafted", true);
            emit_draft(deps, id, &target, job.period_from, job.period_to).await?;
            return Ok(id);
        }
        Started::Decided(id) => {
            note("digest_id", id);
            skipped();
            return Ok(id);
        }
    };
    note("digest_id", id);
    match assemble(deps, job, id).await {
        Ok(()) => {
            emit_draft(deps, id, &target, job.period_from, job.period_to).await?;
            Ok(id)
        }
        Err(error) => {
            tracing::error!(
                digest_id = id,
                reason = error.reason(),
                "building a digest failed"
            );
            if let Err(write_error) = store::fail(&deps.pool, id, &error.to_string()).await {
                tracing::error!(digest_id = id, %write_error, "could not mark the digest failed");
            }
            let raised = deps
                .bus
                .alert(
                    AlertLevel::Warning,
                    "digest_failed",
                    "A digest could not be built.",
                    serde_json::json!({ "digest_id": id, "transient": error.is_transient() }),
                )
                .await;
            if let Err(alert_error) = raised {
                tracing::warn!(%alert_error, "could not raise the digest_failed alert");
            }
            Err(error)
        }
    }
}

pub(crate) async fn emit_draft(
    deps: &DigestDeps,
    id: i64,
    target: &str,
    from: Timestamp,
    to: Timestamp,
) -> Result<()> {
    let mut last = None;
    for attempt in 0..EMIT_ATTEMPTS {
        let event = DigestEvent {
            digest_id: id,
            status: DigestStatus::Draft,
            target: target.to_string(),
            period_from: from,
            period_to: to,
            publish_at: None,
        };
        match deps
            .bus
            .emit(subjects::DIGEST_DRAFT, subjects::DIGEST_DRAFT, event)
            .await
        {
            Ok(()) => return Ok(()),
            Err(error) => {
                tracing::warn!(digest_id = id, attempt, %error, "digest.draft was not published");
                last = Some(error);
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    Err(last.map_or_else(
        || DigestError::Bus("digest.draft was not published".to_string()),
        DigestError::from,
    ))
}

async fn announce_left_out(deps: &DigestDeps, id: i64, count: usize) {
    let raised = deps
        .bus
        .alert(
            AlertLevel::Info,
            "digest_private_left_out",
            format!(
                "{count} private chats were left out of digest {id}: this machine has no local model"
            ),
            serde_json::json!({ "digest_id": id, "private_left_out": count }),
        )
        .await;
    if let Err(error) = raised {
        tracing::warn!(%error, "could not raise the digest_private_left_out alert");
    }
}

struct Profiled {
    candidate: Candidate,
    ids: Vec<MemberId>,
    centroid: Option<Vec<f32>>,
}

async fn assemble(deps: &DigestDeps, job: &DigestBuildJob, id: i64) -> Result<()> {
    let resolved = scope::resolve_for(&deps.pool, job, !deps.local_model).await?;
    if resolved.private_left_out > 0 {
        note("private_left_out", resolved.private_left_out);
        announce_left_out(deps, id, resolved.private_left_out).await;
    }
    let scope = resolved.chat_ids;
    if scope.is_empty() {
        return Err(DigestError::NothingToReport);
    }
    let mut candidates = hot_source::load(
        &deps.pool,
        &deps.config,
        job.period_from,
        job.period_to,
        &scope,
    )
    .await?;
    candidates.retain(|candidate| candidate.score.is_finite());
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    candidates.truncate(POOL_SIZE);

    let mut profiled = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let ids = profile::member_ids(
            &deps.pool,
            candidate.kind,
            job.period_from,
            job.period_to,
            &scope,
        )
        .await?;
        if ids.is_empty() {
            continue;
        }
        let centroid = profile::centroid(&deps.pool, &ids).await?;
        profiled.push(Profiled {
            candidate,
            ids,
            centroid,
        });
    }
    if profiled.is_empty() {
        return Err(DigestError::NothingToReport);
    }

    let digest_config = &deps.config.digest;
    let picked = {
        let input: Vec<MmrCandidate<'_>> = profiled
            .iter()
            .map(|entry| MmrCandidate {
                score: entry.candidate.score,
                embedding: entry.centroid.as_deref(),
                chat_ids: &entry.candidate.chat_ids,
            })
            .collect();
        formula::mmr(
            &input,
            f64::from(digest_config.mmr_lambda),
            digest_config.top_n,
            digest_config.max_per_chat,
        )
    };

    let mut items: Vec<StoredItem> = Vec::with_capacity(picked.len());
    let mut unavailable = 0usize;
    let mut extractive = 0usize;
    let mut model: Option<String> = None;
    for index in picked {
        let entry = &profiled[index];
        let central = profile::central(
            &deps.pool,
            &entry.ids,
            entry.centroid.as_deref(),
            digest_config.central_messages,
        )
        .await?;
        let context = context::load(&deps.pool, &central).await?;
        if context.members.is_empty() {
            continue;
        }
        let hints = Hints {
            label: entry.candidate.label.as_deref(),
            terms: &entry.candidate.terms,
            msgs: entry.candidate.features.msgs,
            chats: entry.candidate.features.chats,
        };
        let composed = match compose::compose(
            deps,
            &entry.candidate.chat_ids,
            &context,
            &hints,
            job.style.as_deref(),
        )
        .await?
        {
            Composition::Written(composed) => composed,
            Composition::Extractive(composed) => {
                extractive += 1;
                composed
            }
            Composition::Unavailable => {
                unavailable += 1;
                compose::extractive(&context, &hints)
            }
        };
        if model.is_none() {
            model = composed.model.clone();
        }
        items.push(StoredItem {
            view: DigestItemView {
                no: items.len() as u32 + 1,
                rubric: composed.rubric,
                title: composed.title,
                body: composed.body,
                links: composed.links,
                score: entry.candidate.score,
                removed: false,
            },
            item_type: entry.candidate.kind.item_type().to_string(),
            item_id: entry.candidate.kind.item_id(),
            features: entry.candidate.features,
            chat_ids: entry.candidate.chat_ids.clone(),
            members: context
                .members
                .iter()
                .map(|member| StoredMember {
                    chat_id: member.id.0,
                    msg_id: member.id.1,
                })
                .collect(),
        });
    }
    if items.is_empty() {
        return Err(DigestError::NothingToReport);
    }
    if unavailable == items.len() {
        return Err(DigestError::Llm(
            "the model gateway could not be reached for any item".to_string(),
        ));
    }

    note("items", items.len());
    note("extractive", extractive);
    note("unavailable", unavailable);
    let fallback_title = editorial::default_title(job.period_from, job.period_to, &deps.zone);
    let edited =
        editorial::edit(deps, &mut items, fallback_title, true, job.style.as_deref()).await?;
    let model = edited
        .model
        .or(model)
        .unwrap_or_else(|| DEFAULT_MODEL.to_string());
    note("model", model.as_str());

    let views: Vec<DigestItemView> = items.iter().map(|item| item.view.clone()).collect();
    let label = format!(
        "{} — {}",
        display(job.period_from, &deps.zone),
        display(job.period_to, &deps.zone)
    );
    let content = digest_render::markdown(&edited.title, &label, &views);
    store::finish_build(&deps.pool, id, &content, &items, &model).await
}
