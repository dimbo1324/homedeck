use std::path::Path;

use pretty_assertions::assert_eq;

use super::{Layout, Mode, Vars, data_paths, find_deploy_dir, parse_env_file};

fn vars(pairs: &[(&str, &str)]) -> Vars {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

#[test]
fn an_env_file_is_read_the_way_compose_reads_it() {
    let text = "\u{feff}# a comment\n\nCOMPOSE_PROFILES=core,ai\nHOMEDECK_DATA=\"D:/data dir\"\nQUOTED='x y'\nTRAILING=value # why\nEMPTY=\nnot a pair\n=nokey\nBAD KEY=1\n";
    let values = parse_env_file(text);
    assert_eq!(values["COMPOSE_PROFILES"], "core,ai");
    assert_eq!(values["HOMEDECK_DATA"], "D:/data dir");
    assert_eq!(values["QUOTED"], "x y");
    assert_eq!(values["TRAILING"], "value");
    assert_eq!(values["EMPTY"], "");
    assert_eq!(values.len(), 5, "{values:?}");
}

#[test]
fn the_last_line_of_a_key_wins() {
    assert_eq!(parse_env_file("A=1\nA=2\n")["A"], "2");
}

#[test]
fn a_container_is_recognised_by_its_service_name_or_dockerenv() {
    assert_eq!(Mode::detect(&vars(&[]), false), Mode::Host);
    assert_eq!(
        Mode::detect(&vars(&[("HOMEDECK_SERVICE", "agent")]), false),
        Mode::Container
    );
    assert_eq!(Mode::detect(&vars(&[]), true), Mode::Container);
}

#[test]
fn the_deploy_folder_is_found_from_the_repository_root_and_from_below_it() {
    let dir = tempfile::tempdir().expect("a directory");
    let deploy = dir.path().join("server").join("deploy");
    std::fs::create_dir_all(deploy.join("config")).expect("folders");
    std::fs::write(deploy.join("compose.yaml"), "name: x\n").expect("a file");
    assert_eq!(find_deploy_dir(None, dir.path()), Some(deploy.clone()));
    assert_eq!(
        find_deploy_dir(None, &deploy.join("config")),
        Some(deploy.clone())
    );
    assert_eq!(
        find_deploy_dir(Some(&deploy), Path::new("/nowhere")),
        Some(deploy)
    );
    assert_eq!(find_deploy_dir(Some(dir.path()), dir.path()), None);
}

#[test]
fn no_deploy_folder_is_none() {
    let dir = tempfile::tempdir().expect("a directory");
    assert_eq!(find_deploy_dir(None, dir.path()), None);
}

#[test]
fn a_host_layout_takes_its_folders_from_the_env_file_and_the_process_overrides_it() {
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::write(dir.path().join("compose.yaml"), "name: x\n").expect("a file");
    std::fs::write(
        dir.path().join(".env"),
        "HOMEDECK_DATA=/from/env\nHOMEDECK_SECRETS=/secrets\n",
    )
    .expect("a file");
    let layout = Layout::resolve(
        Mode::Host,
        vars(&[("HOMEDECK_SECRETS", "/from/process")]),
        Some(dir.path()),
        dir.path(),
    );
    assert_eq!(layout.data_dir.as_deref(), Some(Path::new("/from/env")));
    assert_eq!(
        layout.secrets_dir.as_deref(),
        Some(Path::new("/from/process"))
    );
    assert_eq!(
        layout.paths.as_ref().expect("paths").archive,
        Path::new("/from/env").join("archive")
    );
    assert_eq!(
        layout.secret_file("bot_token"),
        Some(Path::new("/from/process").join("bot_token.txt"))
    );
}

#[test]
fn a_host_without_an_env_file_has_no_folders() {
    let dir = tempfile::tempdir().expect("a directory");
    let layout = Layout::resolve(Mode::Host, vars(&[]), None, dir.path());
    assert!(layout.deploy_dir.is_none());
    assert!(layout.data_dir.is_none());
    assert!(layout.paths.is_none());
    assert!(layout.secret_file("x").is_none());
}

#[test]
fn a_container_reads_secrets_without_an_extension() {
    let layout = Layout::resolve(
        Mode::Container,
        vars(&[("HOMEDECK_SERVICE", "agent")]),
        None,
        Path::new("/"),
    );
    assert_eq!(
        layout.secret_file("litellm_key"),
        Some(Path::new("/run/secrets").join("litellm_key"))
    );
    assert!(layout.deploy_dir.is_none());
}

#[test]
fn data_paths_sit_under_the_data_folder() {
    let paths = data_paths(Path::new("/d"));
    assert_eq!(paths.config, Path::new("/d/config"));
    assert_eq!(paths.models, Path::new("/d/models"));
    assert_eq!(paths.backups, Path::new("/d/backups"));
}

#[test]
fn an_empty_value_is_no_value() {
    let layout = Layout {
        mode: Mode::Host,
        deploy_dir: None,
        dotenv: Some(vars(&[("A", "  "), ("B", "x")])),
        vars: vars(&[("C", "")]),
        data_dir: None,
        secrets_dir: None,
        paths: None,
    };
    assert_eq!(layout.value("A"), None);
    assert_eq!(layout.value("B"), Some("x"));
    assert_eq!(layout.value("C"), None);
}

#[test]
fn a_secret_is_read_trimmed_without_a_byte_order_mark_and_empty_ones_are_nothing() {
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::write(dir.path().join("a.txt"), "\u{feff}  value\r\n").expect("a file");
    std::fs::write(dir.path().join("b.txt"), " \n").expect("a file");
    let mut vars = Vars::new();
    vars.insert(
        "HOMEDECK_SECRETS".to_string(),
        dir.path().display().to_string(),
    );
    let layout = Layout::resolve(Mode::Host, vars, None, Path::new("."));
    assert_eq!(layout.read_secret_text("a").as_deref(), Some("value"));
    assert_eq!(layout.read_secret_text("b"), None);
    assert_eq!(layout.read_secret_text("missing"), None);
}

#[test]
fn a_layout_without_a_secrets_folder_reads_no_secret() {
    let layout = Layout::resolve(Mode::Host, Vars::new(), None, Path::new("."));
    assert_eq!(layout.read_secret_text("a"), None);
}

mod parts {
    use pretty_assertions::assert_eq;
    use server_common::storage::{Kind, PartEntry, Registry};

    use super::*;

    fn layout_over(data: &Path) -> Layout {
        Layout {
            mode: Mode::Host,
            deploy_dir: None,
            dotenv: None,
            vars: Vars::new(),
            data_dir: Some(data.to_path_buf()),
            secrets_dir: None,
            paths: Some(data_paths(data)),
        }
    }

    fn registry(data: &Path, second: &Path, active: u32, attached: bool) {
        std::fs::create_dir_all(data.join("config")).unwrap();
        let at = "2026-12-01T00:00:00Z".parse().unwrap();
        let mut registry = Registry::single();
        registry.installation = "inst".to_string();
        registry = registry
            .with_part(PartEntry {
                number: 2,
                host_path: second.display().to_string(),
                opened_at: at,
                attached,
            })
            .unwrap();
        registry
            .with_active(Kind::Archive, active)
            .unwrap()
            .write(&data.join("config/storage.toml"))
            .unwrap();
    }

    #[test]
    fn without_a_registry_the_archive_is_the_data_folders_and_no_other_part_exists() {
        let dir = tempfile::tempdir().unwrap();
        let layout = layout_over(dir.path());
        assert_eq!(layout.active_archive().unwrap(), dir.path().join("archive"));
        assert!(layout.other_parts().unwrap().is_empty());
    }

    #[test]
    fn the_active_part_is_found_through_the_registrys_host_path() {
        let dir = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(second.path().join("archive")).unwrap();
        registry(dir.path(), second.path(), 2, true);
        let layout = layout_over(dir.path());
        assert_eq!(
            layout.active_archive().unwrap(),
            second.path().join("archive")
        );
        assert_eq!(
            layout.other_parts().unwrap(),
            [(2, second.path().to_path_buf())]
        );
    }

    #[test]
    fn part_one_stays_the_data_folder_while_it_is_the_active_one() {
        let dir = tempfile::tempdir().unwrap();
        registry(dir.path(), Path::new("E:/not-here"), 1, true);
        assert_eq!(
            layout_over(dir.path()).active_archive().unwrap(),
            dir.path().join("archive")
        );
    }

    #[test]
    fn a_folder_that_is_not_reachable_says_what_to_do_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("pulled-out");
        registry(dir.path(), &gone, 2, true);
        let message = layout_over(dir.path()).active_archive().unwrap_err();
        assert!(message.contains("part 2") && message.contains("cannot be reached"));
        assert!(message.contains("storage.ps1 refresh"));
        assert!(!gone.exists());
    }

    #[test]
    fn a_detached_part_is_not_listed_and_a_broken_registry_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        registry(dir.path(), Path::new("E:/two"), 1, false);
        assert!(layout_over(dir.path()).other_parts().unwrap().is_empty());
        std::fs::write(dir.path().join("config/storage.toml"), "installation = [").unwrap();
        assert!(layout_over(dir.path()).active_archive().is_err());
        assert!(layout_over(dir.path()).other_parts().is_err());
    }
}
