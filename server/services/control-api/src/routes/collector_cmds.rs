use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::{Extension, Json};
use server_common::api::{
    Accepted, CheckRequest, LoginCode, LoginPassword, LoginStart, LoginState, RecheckRequest,
    TrimRequest,
};
use server_common::ctl::{CollectorReply, CollectorRequest, DialogWire, commands};

use crate::auth::Caller;
use crate::chat_key;
use crate::collector::{self, request_for};
use crate::failure::{ApiFailure, ApiResult};
use crate::input::{ApiJson, ApiQuery, ConfirmQuery, body_confirm, optional_json, require_confirm};
use crate::state::AppState;

fn accepted(reply: CollectorReply) -> Accepted {
    let detail = match reply {
        CollectorReply::Chats { count } => Some(format!("{count} chats")),
        _ => None,
    };
    Accepted {
        accepted: true,
        detail,
        job_id: None,
    }
}

fn unexpected() -> ApiFailure {
    ApiFailure::upstream("the collector answered with something this command does not expect")
}

async fn chat_command(
    state: &AppState,
    caller: &Caller,
    key: &str,
    command: &str,
    days: Option<u32>,
) -> ApiResult<Accepted> {
    if days.is_some_and(|days| !(1..=3650).contains(&days)) {
        return Err(ApiFailure::bad_request("days is between 1 and 3650"));
    }
    let target = chat_key::resolve(state, key).await?;
    let request = CollectorRequest {
        chat_id: Some(target.require_chat_id()?),
        days,
        ..request_for(caller)
    };
    Ok(Json(accepted(
        collector::call(state, command, request).await?,
    )))
}

pub(crate) async fn pause_chat(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(key): Path<String>,
) -> ApiResult<Accepted> {
    chat_command(&state, &caller, &key, commands::PAUSE, None).await
}

pub(crate) async fn resume_chat(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(key): Path<String>,
) -> ApiResult<Accepted> {
    chat_command(&state, &caller, &key, commands::RESUME, None).await
}

pub(crate) async fn recheck_chat(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(key): Path<String>,
    body: Bytes,
) -> ApiResult<Accepted> {
    let options: RecheckRequest = optional_json(&body)?;
    chat_command(&state, &caller, &key, commands::RECHECK, options.days).await
}

pub(crate) async fn refetch_chat(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(key): Path<String>,
    body: Bytes,
) -> ApiResult<Accepted> {
    let options: RecheckRequest = optional_json(&body)?;
    chat_command(&state, &caller, &key, commands::REFETCH, options.days).await
}

pub(crate) async fn backfill_deeper(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(key): Path<String>,
    body: Bytes,
) -> ApiResult<Accepted> {
    let options: RecheckRequest = optional_json(&body)?;
    chat_command(
        &state,
        &caller,
        &key,
        commands::BACKFILL_DEEPER,
        options.days,
    )
    .await
}

pub(crate) async fn pause_all(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> ApiResult<Accepted> {
    let reply = collector::call(&state, commands::PAUSE, request_for(&caller)).await?;
    Ok(Json(accepted(reply)))
}

pub(crate) async fn resume_all(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> ApiResult<Accepted> {
    let reply = collector::call(&state, commands::RESUME, request_for(&caller)).await?;
    Ok(Json(accepted(reply)))
}

pub(crate) async fn trim(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiQuery(query): ApiQuery<ConfirmQuery>,
    ApiJson(body): ApiJson<TrimRequest>,
) -> ApiResult<CollectorReply> {
    require_confirm(body.confirm || query.confirm, "trimming the archive")?;
    if !(1..=95).contains(&body.percent) {
        return Err(ApiFailure::bad_request("percent is between 1 and 95"));
    }
    let chat_id = match &body.chat {
        Some(key) => Some(chat_key::resolve(&state, key).await?.require_chat_id()?),
        None => None,
    };
    let request = CollectorRequest {
        chat_id,
        percent: Some(body.percent),
        ..request_for(&caller)
    };
    match collector::call(&state, commands::TRIM, request).await? {
        reply @ CollectorReply::Trimmed { .. } => Ok(Json(reply)),
        _ => Err(unexpected()),
    }
}

pub(crate) async fn check(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    body: Bytes,
) -> ApiResult<CollectorReply> {
    let options: CheckRequest = optional_json(&body)?;
    let request = CollectorRequest {
        repair: options.repair,
        ..request_for(&caller)
    };
    match collector::call(&state, commands::CHECK, request).await? {
        reply @ CollectorReply::Checked { .. } => Ok(Json(reply)),
        _ => Err(unexpected()),
    }
}

fn login_state(reply: CollectorReply) -> ApiResult<LoginState> {
    match reply {
        CollectorReply::Login {
            step,
            problem,
            wait_seconds,
        } => Ok(Json(LoginState {
            step,
            problem,
            wait_seconds,
        })),
        _ => Err(unexpected()),
    }
}

fn clean_phone(phone: &str) -> Result<String, ApiFailure> {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    let allowed = phone
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | ' ' | '-' | '(' | ')'));
    if !allowed || !(7..=15).contains(&digits.len()) {
        return Err(ApiFailure::bad_request("the phone number is not valid"));
    }
    Ok(format!("+{digits}"))
}

pub(crate) async fn login_start(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiJson(body): ApiJson<LoginStart>,
) -> ApiResult<LoginState> {
    let request = CollectorRequest {
        phone: Some(clean_phone(&body.phone)?),
        ..request_for(&caller)
    };
    login_state(collector::call(&state, commands::LOGIN_START, request).await?)
}

/// The bot sends the code spaced out (`1 2 3 4 5`); everything that is not a digit goes.
pub(crate) async fn login_code(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiJson(body): ApiJson<LoginCode>,
) -> ApiResult<LoginState> {
    let code: String = body.code.chars().filter(char::is_ascii_digit).collect();
    if !(4..=8).contains(&code.len()) {
        return Err(ApiFailure::bad_request("the code is 4 to 8 digits"));
    }
    let request = CollectorRequest {
        code: Some(code),
        ..request_for(&caller)
    };
    login_state(collector::call(&state, commands::LOGIN_CODE, request).await?)
}

/// The second password is accepted only from the terminal (spec F-COL-5).
pub(crate) async fn login_password(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiJson(body): ApiJson<LoginPassword>,
) -> ApiResult<LoginState> {
    if !caller.is_cli() {
        return Err(ApiFailure::forbidden(
            "the 2FA password is accepted only from hdctl",
        ));
    }
    if body.password.is_empty() || body.password.chars().count() > 256 {
        return Err(ApiFailure::bad_request("the password is empty or too long"));
    }
    let request = CollectorRequest {
        password: Some(body.password),
        ..request_for(&caller)
    };
    login_state(collector::call(&state, commands::LOGIN_PASSWORD, request).await?)
}

pub(crate) async fn logout(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiQuery(query): ApiQuery<ConfirmQuery>,
    body: Bytes,
) -> ApiResult<Accepted> {
    require_confirm(
        query.confirm || body_confirm(&body),
        "logging out of Telegram",
    )?;
    let reply = collector::call(&state, commands::LOGOUT, request_for(&caller)).await?;
    Ok(Json(accepted(reply)))
}

pub(crate) async fn dialogs(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> ApiResult<Vec<DialogWire>> {
    match collector::call(&state, commands::LIST_DIALOGS, request_for(&caller)).await? {
        CollectorReply::Dialogs { dialogs } => Ok(Json(dialogs)),
        _ => Err(unexpected()),
    }
}

#[cfg(test)]
mod tests;
