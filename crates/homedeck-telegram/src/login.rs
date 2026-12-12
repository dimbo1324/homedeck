//! Sign-in as a small state machine driven by the front end: phone, code, and a password
//! when the account has one. An error leaves the state where it was, with a short word that
//! tells the person what to do. The phone number, the code and the password are handed to
//! the gateway and kept nowhere here.

use crate::error::GatewayError;
use crate::events::LoginStep;
use crate::gateway::{SignInOutcome, TelegramGateway};
use crate::secret::SecretString;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginReply {
    pub step: LoginStep,
    pub problem: Option<&'static str>,
    /// With `problem == "flood_wait"`: how long Telegram asks to wait.
    pub wait_seconds: Option<u32>,
}

#[derive(Debug)]
pub(crate) struct LoginFlow {
    step: LoginStep,
}

impl LoginFlow {
    pub(crate) fn new(authorized: bool) -> Self {
        Self {
            step: if authorized {
                LoginStep::Authorized
            } else {
                LoginStep::NeedPhone
            },
        }
    }

    pub(crate) fn logged_out(&mut self) {
        self.step = LoginStep::NeedPhone;
    }

    fn reply(&self, error: Option<&GatewayError>) -> LoginReply {
        LoginReply {
            step: self.step,
            problem: error.map(GatewayError::code),
            wait_seconds: match error {
                Some(GatewayError::FloodWait(seconds)) => Some(*seconds),
                _ => None,
            },
        }
    }

    pub(crate) async fn request_code<G: TelegramGateway>(
        &mut self,
        gateway: &G,
        phone: &str,
    ) -> LoginReply {
        if self.step != LoginStep::NeedPhone && self.step != LoginStep::NeedCode {
            return self.reply(Some(&GatewayError::NoLoginInProgress));
        }
        match gateway.request_login_code(phone).await {
            Ok(()) => {
                self.step = LoginStep::NeedCode;
                self.reply(None)
            }
            Err(error) => self.reply(Some(&error)),
        }
    }

    pub(crate) async fn submit_code<G: TelegramGateway>(
        &mut self,
        gateway: &G,
        code: &str,
    ) -> LoginReply {
        if self.step != LoginStep::NeedCode {
            return self.reply(Some(&GatewayError::NoLoginInProgress));
        }
        match gateway.sign_in(code).await {
            Ok(SignInOutcome::Authorized) => {
                self.step = LoginStep::Authorized;
                self.reply(None)
            }
            Ok(SignInOutcome::PasswordRequired) => {
                self.step = LoginStep::NeedPassword;
                self.reply(None)
            }
            Err(error) => self.reply(Some(&error)),
        }
    }

    /// The password is passed to the check and dropped with this call.
    pub(crate) async fn submit_password<G: TelegramGateway>(
        &mut self,
        gateway: &G,
        password: SecretString,
    ) -> LoginReply {
        if self.step != LoginStep::NeedPassword {
            return self.reply(Some(&GatewayError::NoLoginInProgress));
        }
        let outcome = gateway.check_password(&password).await;
        drop(password);
        match outcome {
            Ok(()) => {
                self.step = LoginStep::Authorized;
                self.reply(None)
            }
            Err(error) => self.reply(Some(&error)),
        }
    }
}
