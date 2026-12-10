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
