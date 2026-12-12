//! Where the archive in use is, resolved from the settings on every call, so that a change
//! made by another part of homedeck or by the command line is seen at once.

use std::path::{Path, PathBuf};

use homedeck_chats::archive_settings::{self, ActiveArchive};
use homedeck_core::AppPaths;
use homedeck_knowledge::index::{index_path_for, live_index_path};

use crate::error::{CommandError, CommandResult, code};

#[derive(Debug, Clone)]
pub struct Places {
    pub settings_dir: PathBuf,
    pub data_dir: PathBuf,
    pub desktop: Option<PathBuf>,
}

/// The archive the settings point at, and the index of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Active {
    pub archive: ActiveArchive,
    pub index: PathBuf,
}

impl Places {
    pub fn resolve() -> CommandResult<Self> {
        let paths = AppPaths::resolve().map_err(|error| {
            CommandError::coded(
                code::NO_APP_DIRECTORIES,
                format!("cannot find the application's folders: {error}"),
            )
        })?;
        Ok(Self {
            settings_dir: paths.settings_dir().to_path_buf(),
            data_dir: paths.data_dir().to_path_buf(),
            desktop: homedeck_core::desktop_dir(),
        })
    }

    pub fn active(&self) -> CommandResult<Active> {
        let settings = archive_settings::load(&self.settings_dir)?;
        let chosen = settings.use_demo || settings.archive_root.is_some();
        let desktop = match (&self.desktop, chosen) {
            (Some(desktop), _) => desktop.as_path(),
            (None, true) => Path::new(""),
            (None, false) => {
                return Err(CommandError::coded(
                    code::NO_DEFAULT_FOLDER,
                    "cannot find the Desktop; choose the archive folder",
                ));
            }
        };
        let archive = archive_settings::active_archive(&settings, desktop, &self.data_dir);
        let index = if archive.is_demo() {
            index_path_for(&self.data_dir, &archive.root)
        } else {
            live_index_path(&self.data_dir)
        };
        Ok(Active { archive, index })
    }
}
