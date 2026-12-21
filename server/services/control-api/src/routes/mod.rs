//! The `/v1` router. Authentication and the audit trail wrap every route; `/healthz` and
//! `/readyz` sit beside them, unauthenticated.

mod audit;
mod chats;
mod cleanup;
mod collector_cmds;
mod export;
mod interests;
mod jobs;
mod logs;
mod media;
mod reports;
mod secrets;
mod selfcheck;
mod settings;
mod spending;
pub(crate) mod status;
mod storage;
pub(crate) mod usage;

use axum::Router;
use axum::middleware;
use axum::routing::{get, patch, post, put};
use server_common::health::{self, NatsReady, ReadinessCheck};
use server_db::PgReady;

use crate::auth;
use crate::digests::routes as digests;
use crate::state::AppState;

pub(crate) fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/v1/status", get(status::get_status))
        .route("/v1/chats", get(chats::list).post(chats::add))
        .route(
            "/v1/chats/{key}",
            patch(chats::update).delete(chats::remove),
        )
        .route("/v1/chats/{key}/pause", post(collector_cmds::pause_chat))
        .route("/v1/chats/{key}/resume", post(collector_cmds::resume_chat))
        .route(
            "/v1/chats/{key}/recheck",
            post(collector_cmds::recheck_chat),
        )
        .route(
            "/v1/chats/{key}/refetch",
            post(collector_cmds::refetch_chat),
        )
        .route(
            "/v1/chats/{key}/backfill-deeper",
            post(collector_cmds::backfill_deeper),
        )
        .route("/v1/collector/pause", post(collector_cmds::pause_all))
        .route("/v1/collector/resume", post(collector_cmds::resume_all))
        .route("/v1/collector/trim", post(collector_cmds::trim))
        .route("/v1/collector/check", post(collector_cmds::check))
        .route(
            "/v1/telegram/login/start",
            post(collector_cmds::login_start),
        )
        .route("/v1/telegram/login/code", post(collector_cmds::login_code))
        .route(
            "/v1/telegram/login/password",
            post(collector_cmds::login_password),
        )
        .route("/v1/telegram/logout", post(collector_cmds::logout))
        .route("/v1/telegram/dialogs", get(collector_cmds::dialogs))
        .route("/v1/digests", get(digests::list).post(digests::build))
        .route(
            "/v1/digests/mode",
            get(digests::get_mode).put(digests::put_mode),
        )
        .route("/v1/digests/{id}", get(digests::get))
        .route("/v1/digests/{id}/rendering", get(digests::rendering))
        .route("/v1/digests/{id}/approve", post(digests::approve))
        .route("/v1/digests/{id}/publish", post(digests::publish))
        .route("/v1/digests/{id}/reject", post(digests::reject))
        .route("/v1/digests/{id}/rewrite", post(digests::rewrite))
        .route(
            "/v1/digests/{id}/items/{no}/remove",
            post(digests::remove_item),
        )
        .route("/v1/digests/{id}/content", put(digests::edit_content))
        .route("/v1/digests/{id}/feedback", post(digests::feedback))
        .route("/v1/digests/{id}/published", post(digests::published))
        .route("/v1/jobs", get(jobs::list))
        .route("/v1/jobs/{name}/run", post(jobs::run))
        .route("/v1/reindex", post(jobs::reindex))
        .route("/v1/backup", post(jobs::backup_now))
        .route("/v1/backup/check", post(jobs::backup_check))
        .route("/v1/backups", get(jobs::backup_list))
        .route("/v1/media/queues", get(media::get_queues))
        .route("/v1/usage", get(usage::get_usage))
        .route("/v1/spending", get(spending::get_spending))
        .route("/v1/secrets", get(secrets::get_secrets))
        .route("/v1/secrets/bot-token", post(secrets::post_bot_token))
        .route("/v1/reports/morning", get(reports::morning))
        .route("/v1/reports/weekly", get(reports::weekly))
        .route("/v1/interests", get(interests::get_interests))
        .route("/v1/interests/examples", post(interests::add_example))
        .route("/v1/logs/{service}", get(logs::get_logs))
        .route(
            "/v1/services/{service}/restart",
            post(logs::restart_service),
        )
        .route(
            "/v1/settings",
            get(settings::get_settings).patch(settings::patch_settings),
        )
        .route("/v1/cleanup", get(cleanup::overview))
        .route("/v1/cleanup/prepare", post(cleanup::prepare))
        .route("/v1/cleanup/run", post(cleanup::run))
        .route("/v1/export/markdown", post(export::markdown))
        .route("/v1/storage", get(storage::overview))
        .route("/v1/storage/switch/prepare", post(storage::prepare))
        .route("/v1/storage/switch/run", post(storage::run))
        .route("/v1/selfcheck/purge", post(selfcheck::purge))
        .route("/v1/audit", post(audit::record))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::authenticate,
        ))
        .with_state(state.clone());

    let checks: Vec<Box<dyn ReadinessCheck>> = vec![
        Box::new(PgReady(state.pool.clone())),
        Box::new(NatsReady(state.bus.client().clone())),
    ];
    api.merge(health::router(checks))
}
