use std::path::Path;

use pretty_assertions::assert_eq;

use super::{
    ConfigFact, EnvFact, EnvFound, compose_files, gather_config, gather_env, judge_config,
    judge_env,
};
use crate::doctor::finding::Status;
use crate::layout::{Layout, Mode, Vars, data_paths};

fn vars(pairs: &[(&str, &str)]) -> Vars {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

fn found(pairs: &[(&str, &str)], files: &[(&str, bool)]) -> EnvFound {
    EnvFound {
        values: vars(pairs),
        files: files
            .iter()
            .map(|(name, exists)| ((*name).to_string(), *exists))
            .collect(),
        litellm_config: None,
        data_dir_exists: Some(true),
        secrets_dir_exists: Some(true),
    }
}

const CPU: &[(&str, &str)] = &[
    ("COMPOSE_FILE", "compose.yaml"),
    ("COMPOSE_PROFILES", "core,ai,media,ops"),
    ("HOMEDECK_LOCAL_MODEL", "off"),
    ("HOMEDECK_DATA", "x"),
    ("HOMEDECK_SECRETS", "y"),
];

fn titles(findings: &[crate::doctor::finding::Finding]) -> Vec<(&str, Status)> {
    findings
        .iter()
        .map(|finding| (finding.title.as_str(), finding.status))
        .collect()
}

#[test]
fn compose_files_follow_the_separator_of_the_env_file() {
    assert_eq!(
        compose_files(&vars(&[
            ("COMPOSE_PATH_SEPARATOR", ";"),
            ("COMPOSE_FILE", "compose.yaml;compose.gpu.yaml")
        ])),
        ["compose.yaml", "compose.gpu.yaml"]
    );
    assert_eq!(
        compose_files(&vars(&[
            ("COMPOSE_PATH_SEPARATOR", "|"),
            ("COMPOSE_FILE", "a|b|")
        ])),
        ["a", "b"]
    );
    assert!(compose_files(&vars(&[])).is_empty());
}

#[test]
fn a_good_env_is_one_ok_line() {
    let fact = EnvFact::Found(Box::new(found(CPU, &[("compose.yaml", true)])));
    let findings = judge_env(&fact);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].status, Status::Ok);
    assert_eq!(
        findings[0].detail,
        "profiles core,ai,media,ops, files compose.yaml"
    );
}

#[test]
fn a_missing_profile_a_missing_file_and_a_missing_folder_are_each_a_problem() {
    let mut env = found(
        &[("HOMEDECK_LOCAL_MODEL", "off")],
        &[("compose.yaml", true), ("compose.gpu.yaml", false)],
    );
    env.data_dir_exists = Some(false);
    env.secrets_dir_exists = None;
    let findings = judge_env(&EnvFact::Found(Box::new(env)));
    assert_eq!(
        titles(&findings),
        [
            ("The machine profile", Status::Problem),
            ("Compose file compose.gpu.yaml", Status::Problem),
            ("The HOMEDECK_DATA folder", Status::Problem),
            ("The HOMEDECK_SECRETS folder", Status::Problem),
        ]
    );
    assert!(findings.iter().all(|finding| finding.fix.is_some()));
}

#[test]
fn the_local_model_must_agree_with_its_profile_and_its_litellm_config() {
    let mut env = found(
        &[
            ("COMPOSE_FILE", "compose.yaml"),
            ("COMPOSE_PROFILES", "core,ai"),
            ("HOMEDECK_LOCAL_MODEL", "on"),
            ("HOMEDECK_DATA", "x"),
            ("HOMEDECK_SECRETS", "y"),
        ],
        &[("compose.yaml", true)],
    );
    env.litellm_config = Some(("config.cloud.yaml".to_string(), true));
    let findings = judge_env(&EnvFact::Found(Box::new(env)));
    assert_eq!(
        titles(&findings),
        [
            ("The local model", Status::Warning),
            ("The LiteLLM config", Status::Warning)
        ]
    );
}

#[test]
fn a_missing_litellm_config_file_is_a_problem() {
    let mut env = found(CPU, &[("compose.yaml", true)]);
    env.litellm_config = Some(("config.cloud.yaml".to_string(), false));
    let findings = judge_env(&EnvFact::Found(Box::new(env)));
    assert_eq!(findings[0].status, Status::Problem);
    assert_eq!(findings[0].title, "LiteLLM config config.cloud.yaml");
}

#[test]
fn the_other_env_outcomes_are_named() {
    assert_eq!(judge_env(&EnvFact::NoDeployDir)[0].status, Status::Problem);
    assert_eq!(
        judge_env(&EnvFact::Missing("x/.env".to_string()))[0].status,
        Status::Problem
    );
    assert_eq!(
        judge_env(&EnvFact::NotChecked("host only".to_string()))[0].status,
        Status::NotChecked
    );
}

#[test]
fn the_env_is_gathered_from_the_deploy_folder() {
    let dir = tempfile::tempdir().expect("a directory");
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).expect("a folder");
    std::fs::write(dir.path().join("compose.yaml"), "name: x\n").expect("a file");
    std::fs::create_dir_all(dir.path().join("litellm")).expect("a folder");
    std::fs::write(dir.path().join("litellm").join("config.cloud.yaml"), "x").expect("a file");
    std::fs::write(
        dir.path().join(".env"),
        format!(
            "COMPOSE_FILE=compose.yaml;compose.gpu.yaml\nCOMPOSE_PATH_SEPARATOR=;\nLITELLM_CONFIG=config.cloud.yaml\nHOMEDECK_DATA={}\nHOMEDECK_SECRETS={}\n",
            data.display(),
            dir.path().join("nowhere").display()
        ),
    )
    .expect("a file");
    let layout = Layout::resolve(Mode::Host, Vars::new(), Some(dir.path()), dir.path());
    let EnvFact::Found(env) = gather_env(&layout) else {
        panic!("found");
    };
    assert_eq!(
        env.files,
        [
            ("compose.yaml".to_string(), true),
            ("compose.gpu.yaml".to_string(), false)
        ]
    );
    assert_eq!(
        env.litellm_config,
        Some(("config.cloud.yaml".to_string(), true))
    );
    assert_eq!(env.data_dir_exists, Some(true));
    assert_eq!(env.secrets_dir_exists, Some(false));
}

#[test]
fn the_env_gather_tells_no_folder_from_no_file_from_a_container() {
    let dir = tempfile::tempdir().expect("a directory");
    let none = Layout::resolve(Mode::Host, Vars::new(), None, dir.path());
    assert_eq!(gather_env(&none), EnvFact::NoDeployDir);
    std::fs::write(dir.path().join("compose.yaml"), "name: x\n").expect("a file");
    let no_env = Layout::resolve(Mode::Host, Vars::new(), Some(dir.path()), dir.path());
    assert!(matches!(gather_env(&no_env), EnvFact::Missing(_)));
    let container = Layout::resolve(
        Mode::Container,
        vars(&[("HOMEDECK_SERVICE", "agent")]),
        None,
        dir.path(),
    );
    assert!(matches!(gather_env(&container), EnvFact::NotChecked(_)));
}

fn host_layout(data: &Path) -> Layout {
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

fn write_config(data: &Path, text: &str) {
    std::fs::create_dir_all(data.join("config")).expect("a folder");
    std::fs::write(data.join("config").join("server.toml"), text).expect("a file");
}

#[test]
fn server_toml_is_loaded_and_its_owner_counted_without_naming_them() {
    let dir = tempfile::tempdir().expect("a directory");
    write_config(
        dir.path(),
        "[owner]\ntelegram_ids = [111222333]\ntimezone = \"America/Montevideo\"\n[storage]\nwarn_free_percent = 20.0\ncritical_free_percent = 8.0\n",
    );
    let fact = gather_config(&host_layout(dir.path()));
    assert_eq!(fact.storage().warn_free_percent, 20.0);
    let findings = judge_config(&fact);
    assert_eq!(findings[0].status, Status::Ok);
    assert_eq!(
        findings[0].detail,
        "loads, 1 owner id(s), time zone America/Montevideo"
    );
    assert!(!findings[0].detail.contains("111222333"));
}

#[test]
fn an_empty_owner_list_is_a_problem() {
    let dir = tempfile::tempdir().expect("a directory");
    write_config(dir.path(), "[owner]\ntelegram_ids = []\n");
    let findings = judge_config(&gather_config(&host_layout(dir.path())));
    assert_eq!(findings[0].status, Status::Problem);
    assert!(findings[0].detail.contains("owner.telegram_ids is empty"));
}

#[test]
fn a_file_that_does_not_parse_is_a_problem_in_one_line() {
    let dir = tempfile::tempdir().expect("a directory");
    write_config(dir.path(), "[owner\ntelegram_ids = [1]\n");
    let fact = gather_config(&host_layout(dir.path()));
    let ConfigFact::Failed(reason) = &fact else {
        panic!("{fact:?}");
    };
    assert!(!reason.contains('\n'));
    assert_eq!(fact.storage(), Default::default());
    assert_eq!(judge_config(&fact)[0].status, Status::Problem);
}

#[test]
fn an_invalid_threshold_is_reported_by_the_loader() {
    let dir = tempfile::tempdir().expect("a directory");
    write_config(
        dir.path(),
        "[owner]\ntelegram_ids = [1]\n[storage]\nwarn_free_percent = 5.0\ncritical_free_percent = 9.0\n",
    );
    let fact = gather_config(&host_layout(dir.path()));
    assert!(matches!(fact, ConfigFact::Failed(_)), "{fact:?}");
}

#[test]
fn a_missing_file_and_an_unknown_data_folder_are_told_apart() {
    let dir = tempfile::tempdir().expect("a directory");
    let missing = gather_config(&host_layout(dir.path()));
    assert!(matches!(missing, ConfigFact::Missing(_)));
    assert_eq!(judge_config(&missing)[0].status, Status::Problem);
    let mut unknown = host_layout(dir.path());
    unknown.paths = None;
    let skipped = gather_config(&unknown);
    assert!(matches!(skipped, ConfigFact::NotChecked(_)));
    assert_eq!(judge_config(&skipped)[0].status, Status::NotChecked);
}

#[test]
fn a_container_without_the_config_mount_does_not_call_it_missing() {
    let dir = tempfile::tempdir().expect("a directory");
    let mut layout = host_layout(dir.path());
    layout.mode = Mode::Container;
    assert!(matches!(gather_config(&layout), ConfigFact::NotChecked(_)));
}
