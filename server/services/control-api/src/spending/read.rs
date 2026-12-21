//! Today's report: the ledger's rows turned into the typed figures of `GET /v1/spending`.

use std::collections::BTreeMap;

use jiff::Timestamp;
use server_common::api::{
    AliasSpending, ChainFigure, ChainState, ModelUse, SpendingReport, SpendingStatus,
};
use server_common::config::SpendingConfig;
use server_common::privacy::ModelAlias;
use server_common::spending::day_of;
use sqlx::FromRow;

use crate::state::AppState;

#[derive(Debug, Clone, FromRow)]
pub(crate) struct ModelDay {
    pub(crate) alias: String,
    pub(crate) model: String,
    pub(crate) calls: i64,
    pub(crate) tokens_in: i64,
    pub(crate) tokens_out: i64,
    pub(crate) estimated_calls: i64,
    pub(crate) estimated_tokens: i64,
}

#[derive(Debug, Clone, Default, FromRow)]
pub(crate) struct ChainDay {
    pub(crate) alias: String,
    pub(crate) refused: i64,
    pub(crate) degraded: i64,
    pub(crate) exhausted: i64,
    pub(crate) clean: i64,
    pub(crate) last_degraded_s: Option<i64>,
    pub(crate) last_exhausted_s: Option<i64>,
    pub(crate) last_clean_s: Option<i64>,
}

pub(crate) async fn report(state: &AppState) -> Result<SpendingReport, sqlx::Error> {
    let now = Timestamp::now();
    let zone = state.config.spending_zone();
    let day = day_of(now, &zone);
    let models: Vec<ModelDay> = sqlx::query_as(
        "SELECT alias, model, calls, tokens_in, tokens_out, estimated_calls, estimated_tokens
         FROM model_spending WHERE day = $1::text::date ORDER BY alias, model",
    )
    .bind(&day)
    .fetch_all(&state.pool)
    .await?;
    let chains: Vec<ChainDay> = sqlx::query_as(
        "SELECT alias, refused, degraded, exhausted, clean,
                extract(epoch FROM last_degraded_at)::bigint AS last_degraded_s,
                extract(epoch FROM last_exhausted_at)::bigint AS last_exhausted_s,
                extract(epoch FROM last_clean_at)::bigint AS last_clean_s
         FROM model_chain_days WHERE day = $1::text::date ORDER BY alias",
    )
    .bind(&day)
    .fetch_all(&state.pool)
    .await?;
    let zone_name = zone.iana_name().unwrap_or("UTC").to_string();
    Ok(assemble(
        &state.config.spending,
        now,
        &day,
        &zone_name,
        &models,
        &chains,
    ))
}

pub(crate) fn status_of(config: &SpendingConfig, alias: &str, used: u64) -> SpendingStatus {
    if !config.is_paid(alias) {
        return SpendingStatus::Free;
    }
    match config.limit_for(alias) {
        None => SpendingStatus::Unlimited,
        Some(limit) if used >= limit => SpendingStatus::LimitReached,
        Some(limit) if used >= config.warn_at(limit) => SpendingStatus::Warning,
        Some(_) => SpendingStatus::Ok,
    }
}

/// Whether the newest thing that happened to a chain today was bad: a failure or a degraded
/// reply with no clean one after it.
pub(crate) fn chain_state(chain: &ChainDay) -> ChainState {
    let clean = chain.last_clean_s.unwrap_or(i64::MIN);
    let after_clean = |last: Option<i64>| last.is_some_and(|at| at >= clean);
    if chain.exhausted > 0 && after_clean(chain.last_exhausted_s) {
        ChainState::Exhausted
    } else if chain.degraded > 0 && after_clean(chain.last_degraded_s) {
        ChainState::Degraded
    } else {
        ChainState::Ok
    }
}

pub(crate) fn assemble(
    config: &SpendingConfig,
    at: Timestamp,
    day: &str,
    zone: &str,
    models: &[ModelDay],
    chains: &[ChainDay],
) -> SpendingReport {
    let mut names: Vec<&str> = config.paid_aliases.iter().map(String::as_str).collect();
    names.extend(models.iter().map(|row| row.alias.as_str()));
    names.extend(chains.iter().map(|row| row.alias.as_str()));
    names.sort_unstable();
    names.dedup();

    let aliases = names
        .iter()
        .map(|alias| alias_line(config, alias, models, chains))
        .collect();
    let figures = chains
        .iter()
        .filter(|chain| chain_alias_is_cloud(&chain.alias))
        .map(|chain| ChainFigure {
            alias: chain.alias.clone(),
            state: chain_state(chain),
            clean: chain.clean,
            degraded: chain.degraded,
            exhausted: chain.exhausted,
        })
        .collect();
    SpendingReport {
        at,
        day: day.to_string(),
        zone: zone.to_string(),
        warn_percent: config.warn_percent,
        aliases,
        chains: figures,
    }
}

fn chain_alias_is_cloud(alias: &str) -> bool {
    ModelAlias::from_name(alias).is_none_or(|known| !known.is_local())
}

fn alias_line(
    config: &SpendingConfig,
    alias: &str,
    models: &[ModelDay],
    chains: &[ChainDay],
) -> AliasSpending {
    let rows: Vec<&ModelDay> = models.iter().filter(|row| row.alias == alias).collect();
    let tokens_in: i64 = rows.iter().map(|row| row.tokens_in).sum();
    let tokens_out: i64 = rows.iter().map(|row| row.tokens_out).sum();
    let used = u64::try_from(tokens_in.saturating_add(tokens_out)).unwrap_or(0);
    let limit = config.limit_for(alias);
    let mut by_model: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
    for row in &rows {
        let entry = by_model.entry(row.model.as_str()).or_default();
        entry.0 += row.calls;
        entry.1 += row.tokens_in + row.tokens_out;
    }
    AliasSpending {
        alias: alias.to_string(),
        paid: config.is_paid(alias),
        limit,
        tokens_in,
        tokens_out,
        calls: rows.iter().map(|row| row.calls).sum(),
        estimated_calls: rows.iter().map(|row| row.estimated_calls).sum(),
        estimated_tokens: rows.iter().map(|row| row.estimated_tokens).sum(),
        percent: limit.map(|limit| used as f64 * 100.0 / limit as f64),
        status: status_of(config, alias, used),
        refused: chains
            .iter()
            .filter(|chain| chain.alias == alias)
            .map(|chain| chain.refused)
            .sum(),
        models: by_model
            .into_iter()
            .map(|(model, (calls, tokens))| ModelUse {
                model: model.to_string(),
                calls,
                tokens,
            })
            .collect(),
    }
}
