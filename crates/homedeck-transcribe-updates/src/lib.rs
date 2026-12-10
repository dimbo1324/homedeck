//! Updates of the transcription engine, its models and the model catalog — the second
//! crate permitted to reach the network (invariant I1, owner decision 2026-12-10, Q68).
//!
//! Nothing here runs unless a person presses a button: no check at start-up or on opening
//! the module. Requests go over HTTPS to an allowlist of hosts, every redirect checked
//! against it; every downloaded file is verified by SHA-256 before it is used; a new
//! engine is smoke-tested before it is switched to, and the version it replaces is kept
//! for a rollback. Only the two front ends may depend on this crate.

mod allowlist;
mod apply;
mod check;
mod download;
mod engine_install;
mod error;
mod model;
mod net;
mod rollback;
mod sources;
mod unpack;
mod util;

#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;

use std::path::Path;

use homedeck_core::CancellationToken;
use homedeck_transcribe::{EngineBuild, TargetArch, TargetOs, ToolsLayout};

pub use error::{UpdateError, code};
pub use model::*;

/// Runs a freshly unpacked engine with the asset's arguments.
pub type SmokeTest = Box<dyn Fn(&Path, &[String]) -> Result<String, String> + Send + Sync>;

/// Everything an update needs to know about this machine and this tools folder.
pub struct UpdateContext {
    pub layout: ToolsLayout,
    pub platform: (TargetOs, TargetArch),
    /// The version of the engine build in use, however it was installed (the desktop
    /// wires this to the transcription crate's engine detection).
    pub installed_engine_version: Box<dyn Fn(EngineBuild) -> Option<String> + Send + Sync>,
    /// Runs a freshly unpacked engine with the asset's arguments and returns the version it
    /// reports, or why it failed.
    pub smoke_test: SmokeTest,
}

impl UpdateContext {
    /// The context for a tools folder as `homedeck-transcribe` sees it: the engine in use
    /// is found and asked for its version, and a new engine is smoke-tested by asking it
    /// for its version and its backends. Refused on a platform the catalog cannot name.
    pub fn for_installed_tools(layout: ToolsLayout) -> Result<Self, UpdateError> {
        let platform = homedeck_transcribe::catalog::current_platform().ok_or_else(|| {
            UpdateError::NoAsset {
                asset: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
                version: "any".to_string(),
            }
        })?;
        let version_layout = layout.clone();
        Ok(Self {
            layout,
            platform,
            installed_engine_version: Box::new(move |build| {
                let catalog = homedeck_transcribe::catalog::load(&version_layout);
                let engine = homedeck_transcribe::find_engine(&version_layout, &catalog, build)?;
                homedeck_transcribe::engine_info(&engine.executable, &engine.args)
                    .ok()?
                    .version
            }),
            smoke_test: Box::new(|executable: &Path, args: &[String]| {
                let info = homedeck_transcribe::engine_info(executable, args)
                    .map_err(|error| error.to_string())?;
                if info.backends.is_empty() {
                    return Err("the engine listed no backends".to_string());
                }
                info.version
                    .ok_or_else(|| "the engine reported no version".to_string())
            }),
        })
    }
}

/// Reads what is published and compares it with what is installed. Downloads metadata
/// only; the one thing it may write is the install state, to remember the SHA-256 of a
/// model file it had to hash.
pub fn check(ctx: &UpdateContext, cancel: &CancellationToken) -> Result<UpdateCheck, UpdateError> {
    check::check_with(&net::UreqFetcher::new(), ctx, cancel)
}

/// Installs the selected items of `check`, each independently of the others.
pub fn apply(
    ctx: &UpdateContext,
    check: &UpdateCheck,
    selection: &UpdateSelection,
    cancel: &CancellationToken,
    on_event: &(dyn Fn(ApplyEvent) + Sync),
) -> Result<ApplyReport, UpdateError> {
    apply::apply_with(
        &net::UreqFetcher::new(),
        ctx,
        check,
        selection,
        cancel,
        on_event,
    )
}

/// Puts back the version an update replaced.
pub fn rollback(ctx: &UpdateContext, target: &RollbackTarget) -> Result<(), UpdateError> {
    rollback::rollback_with(ctx, target)
}
