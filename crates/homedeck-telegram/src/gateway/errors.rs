//! The library's errors, as the collector's own.

use std::future::Future;
use std::time::Duration;

use grammers_client::{InvocationError, SignInError};

use crate::error::GatewayError;

pub(crate) fn classify(error: &InvocationError) -> GatewayError {
    match error {
        InvocationError::Rpc(rpc) => {
            if rpc.is("PEER_FLOOD") {
                return GatewayError::PeerFlood;
            }
            if rpc.code == 420 || rpc.is("FLOOD_WAIT*") || rpc.is("SLOWMODE_WAIT*") {
                return GatewayError::FloodWait(rpc.value.unwrap_or(1));
            }
            if rpc.is("PHONE_CODE_INVALID") || rpc.is("PHONE_CODE_EMPTY") {
                return GatewayError::WrongCode;
            }
            if rpc.is("PHONE_CODE_EXPIRED") {
                return GatewayError::CodeExpired;
            }
            if rpc.is("PASSWORD_HASH_INVALID") {
                return GatewayError::WrongPassword;
            }
            if rpc.is("PHONE_NUMBER_INVALID") || rpc.is("PHONE_NUMBER_BANNED") {
                return GatewayError::BadPhone;
            }
            if rpc.code == RPC_UNAUTHORIZED
                || rpc.is("AUTH_KEY_UNREGISTERED")
                || rpc.is("SESSION_REVOKED")
                || rpc.is("SESSION_EXPIRED")
                || rpc.is("USER_DEACTIVATED*")
                || rpc.is("AUTH_KEY_DUPLICATED")
            {
                return GatewayError::SessionRevoked;
            }
            if rpc.is("CHANNEL_PRIVATE")
                || rpc.is("CHANNEL_INVALID")
                || rpc.is("CHAT_FORBIDDEN")
                || rpc.is("CHAT_INVALID")
                || rpc.is("USER_BANNED_IN_CHANNEL")
                || rpc.is("PEER_ID_INVALID")
            {
                return GatewayError::AccessLost;
            }
            GatewayError::Rpc {
                code: rpc.code,
                name: rpc.name.clone(),
            }
        }
        InvocationError::Io(_)
        | InvocationError::Transport(_)
        | InvocationError::Deserialize(_)
        | InvocationError::Authentication(_)
        | InvocationError::Dropped(_) => GatewayError::Network,
        InvocationError::Session(_) | InvocationError::InvalidDc => {
            GatewayError::Unexpected("session or dc")
        }
    }
}

pub(crate) fn classify_sign_in(error: &SignInError) -> GatewayError {
    match error {
        SignInError::InvalidCode => GatewayError::WrongCode,
        SignInError::InvalidPassword(_) => GatewayError::WrongPassword,
        SignInError::SignUpRequired => GatewayError::Unexpected("no account for this number"),
        SignInError::PasswordRequired(_) => GatewayError::Unexpected("password required"),
        SignInError::Other(error) => classify(error),
    }
}

pub(super) const CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// The RPC error code that sends a request to another data centre.
pub(super) const RPC_SEE_OTHER: i32 = 303;
/// The RPC error code of a session that is not (or no longer) signed in.
const RPC_UNAUTHORIZED: i32 = 401;

pub(super) async fn call<T>(
    future: impl Future<Output = Result<T, InvocationError>>,
) -> Result<T, GatewayError> {
    match tokio::time::timeout(CALL_TIMEOUT, future).await {
        Err(_) => Err(GatewayError::Timeout),
        Ok(Err(error)) => Err(classify(&error)),
        Ok(Ok(value)) => Ok(value),
    }
}

/// Runs the future as its own task, so a panic inside the library comes back as an error.
pub(super) async fn guarded<T: 'static>(
    future: impl Future<Output = Result<T, GatewayError>> + 'static,
) -> Result<T, GatewayError> {
    match tokio::time::timeout(CALL_TIMEOUT, tokio::task::spawn_local(future)).await {
        Err(_) => Err(GatewayError::Timeout),
        Ok(Err(_)) => Err(GatewayError::Library),
        Ok(Ok(result)) => result,
    }
}
