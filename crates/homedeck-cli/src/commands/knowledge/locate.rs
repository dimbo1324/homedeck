//! Which archive a command reads, and where its index lives.

use std::path::{Path, PathBuf};

use homedeck_chats::archive_settings;
use homedeck_core::AppPaths;
use homedeck_knowledge::index::{index_path_for, live_index_path};

use crate::cli::ArchiveArgs;
use crate::error::{CliError, Result};

#[derive(Debug)]
pub(crate) struct Location {
    pub root: PathBuf,
    pub index: PathBuf,
}

pub(crate) fn locate(args: &ArchiveArgs) -> Result<Location> {
    let paths = AppPaths::resolve()?;
    locate_in(
        args.archive.as_deref(),
        paths.settings_dir(),
        paths.data_dir(),
        homedeck_core::desktop_dir().as_deref(),
    )
}

/// `--archive` wins; without it the archive is the one the application is set to read: the
/// demo, the folder chosen in its settings, or ChatImport's place on the Desktop.
fn locate_in(
    archive: Option<&Path>,
    settings_dir: &Path,
    data_dir: &Path,
    desktop: Option<&Path>,
) -> Result<Location> {
    if let Some(folder) = archive {
        let root = crate::commands::resolve_project_root(folder)?;
        return Ok(Location {
            index: index_path_for(data_dir, &root),
            root,
        });
    }
    let settings = archive_settings::load(settings_dir).map_err(CliError::from_display)?;
    let chosen = settings.use_demo || settings.archive_root.is_some();
    let Some(desktop) = desktop.or(chosen.then_some(Path::new(""))) else {
        return Err(CliError::message(
            "cannot find the Desktop; name a folder with --archive",
        ));
    };
    let active = archive_settings::active_archive(&settings, desktop, data_dir);
    if !active.root.is_dir() {
        return Err(CliError::message(if active.is_demo() {
            "the demo archive has not been made yet; open it in the Telegram module of the \
             application, or name a folder with --archive"
                .to_string()
        } else {
            format!(
                "there is no archive at {}; name a folder with --archive",
                active.root.display()
            )
        }));
    }
    let index = if active.is_demo() {
        index_path_for(data_dir, &active.root)
    } else {
        live_index_path(data_dir)
    };
    Ok(Location {
        index,
        root: active.root,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use homedeck_chats::archive_settings::{self, ArchiveSettings, demo_root};

    use homedeck_knowledge::index::{index_path_for, live_index_path};

    use super::locate_in;

    fn folder(path: &Path) {
        std::fs::create_dir_all(path).expect("create");
    }

    #[test]
    fn without_archive_the_chosen_folder_is_used_and_the_index_is_the_live_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (settings, data, chosen) = (
            dir.path().join("settings"),
            dir.path().join("data"),
            dir.path().join("chosen"),
        );
        folder(&chosen);
        archive_settings::save(
            &settings,
            &ArchiveSettings {
                archive_root: Some(chosen.clone()),
                use_demo: false,
            },
        )
        .expect("save");
        let found = locate_in(None, &settings, &data, None).expect("locate");
        assert_eq!(found.root, chosen);
        assert_eq!(found.index, live_index_path(&data));
    }

    #[test]
    fn the_demo_setting_points_at_the_demo_archive_with_an_index_of_its_own() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (settings, data) = (dir.path().join("settings"), dir.path().join("data"));
        archive_settings::save(
            &settings,
            &ArchiveSettings {
                archive_root: None,
                use_demo: true,
            },
        )
        .expect("save");
        let missing = locate_in(None, &settings, &data, None).expect_err("not made yet");
        assert!(missing.to_string().contains("demo archive"), "{missing}");
        folder(&demo_root(&data));
        let found = locate_in(None, &settings, &data, None).expect("locate");
        assert_eq!(found.root, demo_root(&data));
        assert_eq!(found.index, index_path_for(&data, &found.root));
        assert_ne!(found.index, live_index_path(&data));
    }

    #[test]
    fn the_archive_option_beats_the_settings_and_a_broken_settings_file_is_reported() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (settings, data, named) = (
            dir.path().join("settings"),
            dir.path().join("data"),
            dir.path().join("named"),
        );
        folder(&named);
        folder(&settings);
        std::fs::write(archive_settings::settings_path(&settings), "{broken").expect("write");
        let found = locate_in(Some(&named), &settings, &data, None).expect("locate");
        assert!(found.root.ends_with("named"));
        let error = locate_in(None, &settings, &data, Some(dir.path())).expect_err("broken");
        assert!(error.to_string().contains("telegram.json"), "{error}");
    }

    #[test]
    fn with_nothing_chosen_the_desktop_default_is_used_or_explained() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (settings, data, desktop) = (
            dir.path().join("settings"),
            dir.path().join("data"),
            dir.path().join("desktop"),
        );
        folder(&desktop);
        let error = locate_in(None, &settings, &data, Some(&desktop)).expect_err("no archive");
        assert!(error.to_string().contains("--archive"), "{error}");
        folder(&desktop.join("ChatImport"));
        let found = locate_in(None, &settings, &data, Some(&desktop)).expect("locate");
        assert_eq!(found.root, desktop.join("ChatImport"));
        let none = locate_in(None, &settings, &data, None).expect_err("no desktop");
        assert!(none.to_string().contains("Desktop"), "{none}");
    }
}
