//! What the service tells its front end. No message text, name, phone number or invite hash
//! ever travels in these: ids, counters and short codes only.

use crossbeam_channel::Sender;

use crate::status::ServiceStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

impl Level {
    /// The word the windows and the command line show; a contract with the web view.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginStep {
    NeedPhone,
    NeedCode,
    NeedPassword,
    Authorized,
}

impl LoginStep {
    /// The word the windows show; a contract with the web view.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NeedPhone => "need_phone",
            Self::NeedCode => "need_code",
            Self::NeedPassword => "need_password",
            Self::Authorized => "authorized",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ServiceEvent {
    Status(Box<ServiceStatus>),
    Log {
        level: Level,
        component: &'static str,
        chat_id: Option<i64>,
        message: String,
    },
    Login {
        step: LoginStep,
        problem: Option<&'static str>,
    },
    Notification {
        level: Level,
        chat_id: Option<i64>,
        title: &'static str,
        message: String,
    },
}

/// The sending end every component holds. A closed receiver is not an error: the service
/// goes on collecting without a window.
#[derive(Clone)]
pub struct Notifier {
    sender: Sender<ServiceEvent>,
}

impl Notifier {
    pub fn new(sender: Sender<ServiceEvent>) -> Self {
        Self { sender }
    }

    pub(crate) fn send(&self, event: ServiceEvent) {
        let _ = self.sender.send(event);
    }

    pub(crate) fn log(
        &self,
        level: Level,
        component: &'static str,
        chat_id: Option<i64>,
        message: impl Into<String>,
    ) {
        self.send(ServiceEvent::Log {
            level,
            component,
            chat_id,
            message: message.into(),
        });
    }

    pub(crate) fn notify(
        &self,
        level: Level,
        chat_id: Option<i64>,
        title: &'static str,
        message: impl Into<String>,
    ) {
        self.send(ServiceEvent::Notification {
            level,
            chat_id,
            title,
            message: message.into(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Level, LoginStep};

    #[test]
    fn the_words_of_a_level_and_a_login_step_are_a_contract() {
        let levels = [Level::Info, Level::Warning, Level::Error].map(Level::as_str);
        assert_eq!(levels, ["info", "warning", "error"]);
        let steps = [
            LoginStep::NeedPhone,
            LoginStep::NeedCode,
            LoginStep::NeedPassword,
            LoginStep::Authorized,
        ]
        .map(LoginStep::as_str);
        assert_eq!(
            steps,
            ["need_phone", "need_code", "need_password", "authorized"]
        );
    }
}
