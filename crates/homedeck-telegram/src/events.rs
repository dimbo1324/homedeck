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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginStep {
    NeedPhone,
    NeedCode,
    NeedPassword,
    Authorized,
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
