use server_common::api::DigestItemView;
use server_common::digest_render;
use server_common::events::DigestRewriteJob;
use server_common::logging::note;
use server_common::process;
use server_common::time::display;

use crate::DigestDeps;
use crate::build::emit_draft;
use crate::compose::{self, Composition, Hints};
use crate::context;
use crate::editorial;
use crate::error::{DigestError, Result};
use crate::observed::observed;
use crate::profile::MemberId;
use crate::store::{self, StoredItem};

/// Rewrites a whole digest or one item (`item_no`, 1-based) with the owner's instructions
/// appended. Removed items stay removed; numbers never change, because feedback refers to
/// them. The result is a draft again, and `digest.draft` is emitted.
pub async fn rewrite(deps: &DigestDeps, job: &DigestRewriteJob) -> Result<(), DigestError> {
    let span = process!("digest.rewrite", digest_id = job.digest_id);
    observed(span, rewrite_items(deps, job)).await
}

async fn rewrite_items(deps: &DigestDeps, job: &DigestRewriteJob) -> Result<(), DigestError> {
    let row = store::load(&deps.pool, job.digest_id).await?;
    if !matches!(row.status.as_str(), "draft" | "approved") {
        return Err(DigestError::Invalid(format!(
            "a digest in status {} cannot be rewritten",
            row.status
        )));
    }
    let mut items = row.stored_items()?;
    let (from, to) = row.period();
    let instructions = job.instructions.as_deref();

    let targets: Vec<usize> = match job.item_no {
        Some(number) => {
            let index = items
                .iter()
                .position(|item| item.view.no == number)
                .ok_or_else(|| DigestError::Invalid(format!("the digest has no item {number}")))?;
            if items[index].view.removed {
                return Err(DigestError::Invalid(format!("item {number} was removed")));
            }
            vec![index]
        }
        None => (0..items.len())
            .filter(|index| !items[*index].view.removed)
            .collect(),
    };
    if targets.is_empty() {
        return Err(DigestError::NothingToReport);
    }

    note("items", targets.len());
    let mut kept = 0usize;
    let mut private_kept = 0usize;
    let mut model: Option<String> = None;
    for index in targets {
        let item = &mut items[index];
        if !deps.local_model && deps.lookup.any_local_only(&item.chat_ids).await? {
            kept += 1;
            private_kept += 1;
            continue;
        }
        let ids: Vec<MemberId> = item
            .members
            .iter()
            .map(|member| (member.chat_id, member.msg_id))
            .collect();
        let context = context::load(&deps.pool, &ids).await?;
        if context.members.is_empty() {
            tracing::warn!(
                digest_id = job.digest_id,
                item_no = item.view.no,
                "an item's messages are gone; kept as it was"
            );
            kept += 1;
            continue;
        }
        let hints = Hints {
            label: None,
            terms: &[],
            msgs: item.features.msgs,
            chats: item.features.chats,
        };
        match compose::compose(deps, &item.chat_ids, &context, &hints, instructions).await? {
            Composition::Written(composed) => {
                item.view.title = composed.title;
                item.view.body = composed.body;
                item.view.links = composed.links;
                item.view.rubric = composed.rubric;
                model = model.or(composed.model);
            }
            Composition::Extractive(_) => {
                tracing::warn!(
                    digest_id = job.digest_id,
                    item_no = item.view.no,
                    "no acceptable rewrite; the item is kept as it was"
                );
                kept += 1;
            }
            Composition::Unavailable => {
                return Err(DigestError::Llm(
                    "the model gateway could not be reached".to_string(),
                ));
            }
        }
    }

    note("kept", kept);
    if private_kept > 0 {
        note("private_left_out", private_kept);
    }
    let title = row
        .title()
        .unwrap_or_else(|| editorial::default_title(from, to, &deps.zone));
    let title = if job.item_no.is_none() {
        let edited = editorial::edit(deps, &mut items, title, false, instructions).await?;
        model = edited.model.or(model);
        edited.title
    } else {
        title
    };

    let views: Vec<DigestItemView> = items
        .iter()
        .map(|item: &StoredItem| item.view.clone())
        .collect();
    let label = format!(
        "{} — {}",
        display(from, &deps.zone),
        display(to, &deps.zone)
    );
    let content = digest_render::markdown(&title, &label, &views);
    store::finish_rewrite(
        &deps.pool,
        job.digest_id,
        &content,
        &items,
        model.as_deref().unwrap_or("smart"),
    )
    .await?;
    emit_draft(deps, job.digest_id, &row.target_chat, from, to).await?;
    note("model", model.as_deref().unwrap_or("smart"));
    Ok(())
}
