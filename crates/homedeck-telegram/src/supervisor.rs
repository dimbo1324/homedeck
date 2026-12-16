//! Runs long-lived tasks and restarts the ones that fail, with exponential backoff:
//! 1, 2, 4 … 300 seconds, back to 1 once a run lasted a minute. The client library can
//! panic, so a panic is a failure like any other, never the end of the collector.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use tokio::task::{AbortHandle, JoinHandle};

use crate::backoff::Backoff;
use crate::error::GatewayError;
use crate::events::{Level, Notifier};
use crate::halt::{Halt, HaltResult};

pub(crate) const FIRST_DELAY: Duration = Duration::from_secs(1);
pub(crate) const MAX_DELAY: Duration = Duration::from_secs(300);
pub(crate) const STABLE_AFTER: Duration = Duration::from_secs(60);
const BACKOFF: Backoff = Backoff::new(FIRST_DELAY, MAX_DELAY);

struct AbortOnDrop(JoinHandle<HaltResult<()>>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(crate) struct Supervisor {
    notifier: Notifier,
    errors: Rc<RefCell<BTreeMap<String, &'static str>>>,
    revoked: Rc<Cell<bool>>,
    tasks: RefCell<Vec<JoinHandle<()>>>,
}

impl Supervisor {
    pub(crate) fn new(notifier: Notifier) -> Self {
        Self {
            notifier,
            errors: Rc::default(),
            revoked: Rc::default(),
            tasks: RefCell::new(Vec::new()),
        }
    }

    pub(crate) fn errors(&self) -> BTreeMap<String, &'static str> {
        self.errors.borrow().clone()
    }

    pub(crate) fn session_revoked(&self) -> bool {
        self.revoked.get()
    }

    /// `factory` gets the number of the attempt, so a restart can rebuild what failed.
    pub(crate) fn spawn<F, Fut>(&self, name: String, mut factory: F, restart: bool) -> AbortHandle
    where
        F: FnMut(u32) -> Fut + 'static,
        Fut: Future<Output = HaltResult<()>> + 'static,
    {
        let (errors, revoked, notifier) = (
            Rc::clone(&self.errors),
            Rc::clone(&self.revoked),
            self.notifier.clone(),
        );
        let task = tokio::task::spawn_local(async move {
            let (mut delay, mut attempt) = (FIRST_DELAY, 0u32);
            loop {
                let started = tokio::time::Instant::now();
                errors.borrow_mut().remove(&name);
                let mut running = AbortOnDrop(tokio::task::spawn_local(factory(attempt)));
                let code: &'static str = match (&mut running.0).await {
                    Ok(Ok(()) | Err(Halt::Stop)) => return,
                    Ok(Err(Halt::Gateway(GatewayError::SessionRevoked))) => {
                        errors.borrow_mut().insert(name.clone(), "session_revoked");
                        revoked.set(true);
                        notifier.notify(
                            Level::Error,
                            None,
                            "session_revoked",
                            "The Telegram session was revoked; sign in again",
                        );
                        return;
                    }
                    Ok(Err(error)) => error.code(),
                    Err(_) => "panic",
                };
                errors.borrow_mut().insert(name.clone(), code);
                notifier.log(
                    Level::Warning,
                    "supervisor",
                    None,
                    format!("task {name} failed ({code})"),
                );
                if !restart {
                    return;
                }
                if started.elapsed() >= STABLE_AFTER {
                    delay = FIRST_DELAY;
                }
                tokio::time::sleep(delay).await;
                delay = BACKOFF.after(delay);
                attempt += 1;
            }
        });
        let abort = task.abort_handle();
        let mut tasks = self.tasks.borrow_mut();
        tasks.retain(|task| !task.is_finished());
        tasks.push(task);
        abort
    }

    pub(crate) fn stop_all(&self) {
        for task in self.tasks.borrow_mut().drain(..) {
            task.abort();
        }
    }
}
