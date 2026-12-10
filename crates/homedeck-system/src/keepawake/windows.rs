//! `SetThreadExecutionState` applies to the calling thread, so one thread holds it for the
//! life of the guard.
#![allow(unsafe_code)]

use std::io;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use windows_sys::Win32::System::Power::{
    ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};

use crate::model::SystemError;

#[derive(Debug)]
pub(super) struct Guard {
    release: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

fn os_error(call: &'static str, source: io::Error) -> SystemError {
    SystemError::Os { call, source }
}

pub(super) fn acquire(_reason: &str) -> Result<Guard, SystemError> {
    let (release, released) = mpsc::channel::<()>();
    let (ready_sender, ready) = mpsc::channel::<Result<(), io::Error>>();
    let thread = thread::Builder::new()
        .name("homedeck-keep-awake".to_owned())
        .spawn(move || {
            // SAFETY: no pointer arguments.
            let previous = unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
            if previous == 0 {
                let _ = ready_sender.send(Err(io::Error::last_os_error()));
                return;
            }
            let _ = ready_sender.send(Ok(()));
            // Returns when the guard sends, or drops its sender while unwinding.
            let _ = released.recv();
            // SAFETY: no pointer arguments.
            unsafe {
                SetThreadExecutionState(ES_CONTINUOUS);
            }
        })
        .map_err(|source| os_error("spawn keep-awake thread", source))?;
    let guard = Guard {
        release: Some(release),
        thread: Some(thread),
    };
    match ready.recv() {
        Ok(Ok(())) => Ok(guard),
        Ok(Err(source)) => Err(os_error("SetThreadExecutionState", source)),
        Err(_) => Err(os_error(
            "SetThreadExecutionState",
            io::Error::other("the keep-awake thread ended before reporting"),
        )),
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        drop(self.release.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(guard: &Guard) -> bool {
        guard
            .thread
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
    }

    #[test]
    fn acquiring_holds_a_thread_until_the_guard_drops() {
        let guard = acquire("homedeck test").expect("Windows always supports keeping awake");
        assert!(held(&guard));
        drop(guard);
    }

    #[test]
    fn guards_nest_and_release_in_any_order() {
        let first = acquire("first").unwrap();
        let second = acquire("second").unwrap();
        let third = acquire("third").unwrap();
        assert!(held(&first) && held(&second) && held(&third));
        drop(second);
        assert!(held(&first) && held(&third));
        drop(first);
        assert!(held(&third));
        drop(third);
    }

    #[test]
    fn a_released_guard_leaves_room_for_a_new_one() {
        for _ in 0..3 {
            let guard = acquire("again").unwrap();
            assert!(held(&guard));
        }
    }

    #[test]
    fn releasing_ends_the_thread_cleanly() {
        let mut guard = acquire("join").unwrap();
        let thread = guard.thread.take().unwrap();
        drop(guard.release.take());
        thread.join().expect("the keep-awake thread ends cleanly");
    }

    #[test]
    fn any_reason_is_accepted() {
        assert!(acquire("").is_ok());
        assert!(acquire(&"x".repeat(10_000)).is_ok());
    }
}
