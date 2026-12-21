//! The daily retention job (Q73 item 13): removes what `[retention]` of `server.toml` says is
//! old, and logs how much. Database backups and log archives are pruned by the backup job
//! itself; this one takes the rest. A kind whose value is 0 is left alone, and the collected
//! archive and the messages are never touched.

use server_common::config::RetentionConfig;
use server_common::logging::note;
use server_db::{DbError, PgPool, retention};

use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Pruned {
    pub(crate) transcripts: u64,
    pub(crate) figures: u64,
    pub(crate) reports: u64,
    pub(crate) spending: u64,
}

pub(crate) async fn run(state: &AppState) -> Result<String, DbError> {
    let pruned = prune(&state.pool, &state.config.retention).await?;
    note("transcripts", pruned.transcripts);
    note("figures", pruned.figures);
    note("reports", pruned.reports);
    note("spending", pruned.spending);
    Ok(summary(&pruned))
}

pub(crate) async fn prune(pool: &PgPool, config: &RetentionConfig) -> Result<Pruned, DbError> {
    Ok(Pruned {
        transcripts: retention::prune_transcripts(pool, config.transcripts_days).await?,
        figures: retention::prune_figures(pool, config.figures_days).await?,
        reports: retention::prune_reports(pool, config.reports_days).await?,
        spending: retention::prune_spending(pool, config.spending_days).await?,
    })
}

pub(crate) fn summary(pruned: &Pruned) -> String {
    format!(
        "removed {} transcripts, {} figure rows, {} reports, {} spending rows",
        pruned.transcripts, pruned.figures, pruned.reports, pruned.spending
    )
}

#[cfg(test)]
mod tests;
