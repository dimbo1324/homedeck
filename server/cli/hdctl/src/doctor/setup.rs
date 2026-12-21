//! `deploy/.env` and the files it names, and `server.toml`.

use std::path::Path;

use server_common::config::{ServerConfig, StorageConfig};

use super::finding::{Finding, Group};
use super::stack::{has_profile, parse_profiles};
use crate::layout::{Layout, Mode, Vars};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EnvFound {
    pub(crate) values: Vars,
    pub(crate) files: Vec<(String, bool)>,
    pub(crate) litellm_config: Option<(String, bool)>,
    pub(crate) data_dir_exists: Option<bool>,
    pub(crate) secrets_dir_exists: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EnvFact {
    NotChecked(String),
    NoDeployDir,
    Missing(String),
    Found(Box<EnvFound>),
}

#[derive(Debug, Clone)]
pub(crate) enum ConfigFact {
    NotChecked(String),
    Missing(String),
    Failed(String),
    Loaded(Box<ServerConfig>),
}

impl ConfigFact {
    pub(crate) fn storage(&self) -> StorageConfig {
        match self {
            Self::Loaded(config) => config.storage,
            _ => StorageConfig::default(),
        }
    }
}

/// The compose files `COMPOSE_FILE` names, in order.
pub(crate) fn compose_files(values: &Vars) -> Vec<String> {
    let separator = values
        .get("COMPOSE_PATH_SEPARATOR")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .unwrap_or(if cfg!(windows) { ";" } else { ":" });
    values
        .get("COMPOSE_FILE")
        .map(|value| {
            value
                .split(separator)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn gather_env(layout: &Layout) -> EnvFact {
    if layout.mode == Mode::Container {
        return EnvFact::NotChecked(
            "the .env file and the compose files are on the host: run hdctl doctor there"
                .to_string(),
        );
    }
    let Some(deploy) = &layout.deploy_dir else {
        return EnvFact::NoDeployDir;
    };
    let Some(values) = &layout.dotenv else {
        return EnvFact::Missing(deploy.join(".env").display().to_string());
    };
    let files = compose_files(values)
        .into_iter()
        .map(|name| {
            let exists = deploy.join(&name).is_file();
            (name, exists)
        })
        .collect();
    let litellm_config = values
        .get("LITELLM_CONFIG")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(|name| {
            let exists = deploy.join("litellm").join(name).is_file();
            (name.to_string(), exists)
        });
    let dir_exists = |key: &str| {
        values
            .get(key)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(|value| Path::new(value).is_dir())
    };
    EnvFact::Found(Box::new(EnvFound {
        values: values.clone(),
        files,
        litellm_config,
        data_dir_exists: dir_exists("HOMEDECK_DATA"),
        secrets_dir_exists: dir_exists("HOMEDECK_SECRETS"),
    }))
}

pub(crate) fn judge_env(fact: &EnvFact) -> Vec<Finding> {
    let group = Group::Setup;
    match fact {
        EnvFact::NotChecked(reason) => vec![Finding::not_checked(
            "setup.env",
            group,
            "The .env file",
            reason.clone(),
        )],
        EnvFact::NoDeployDir => vec![Finding::problem(
            "setup.env",
            group,
            "The deploy folder",
            "no compose.yaml found here or above",
            "run hdctl from the repository, or pass --deploy-dir <path to server/deploy>",
        )],
        EnvFact::Missing(path) => vec![Finding::problem(
            "setup.env",
            group,
            "The .env file",
            format!("{path} does not exist"),
            "run server\\deploy\\setup.ps1: it writes .env, the folders and the internal secrets",
        )],
        EnvFact::Found(found) => judge_found(found),
    }
}

fn judge_found(found: &EnvFound) -> Vec<Finding> {
    let group = Group::Setup;
    let value = |key: &str| {
        found
            .values
            .get(key)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
    };
    let mut findings = Vec::new();
    if value("COMPOSE_FILE").is_none() || value("COMPOSE_PROFILES").is_none() {
        findings.push(Finding::problem(
            "setup.profile",
            group,
            "The machine profile",
            ".env has no COMPOSE_FILE or no COMPOSE_PROFILES",
            "run server\\deploy\\setup.ps1 -Force, or copy the lines of deploy/machines/cpu.env or nvidia.env into .env",
        ));
    }
    for (name, exists) in &found.files {
        if !exists {
            findings.push(Finding::problem(
                "setup.compose_file",
                group,
                format!("Compose file {name}"),
                "named in COMPOSE_FILE but not in the deploy folder",
                "correct COMPOSE_FILE in .env, or restore the file from git",
            ));
        }
    }
    if let Some((name, false)) = &found.litellm_config {
        findings.push(Finding::problem(
            "setup.litellm_config",
            group,
            format!("LiteLLM config {name}"),
            "named in LITELLM_CONFIG but not in deploy/litellm",
            "set LITELLM_CONFIG to config.yaml (with a local model) or config.cloud.yaml (without)",
        ));
    }
    for (key, exists) in [
        ("HOMEDECK_DATA", found.data_dir_exists),
        ("HOMEDECK_SECRETS", found.secrets_dir_exists),
    ] {
        match exists {
            Some(false) => findings.push(Finding::problem(
                "setup.folder",
                group,
                format!("The {key} folder"),
                "does not exist",
                "create it, or run server\\deploy\\setup.ps1 with the folder you want",
            )),
            None => findings.push(Finding::problem(
                "setup.folder",
                group,
                format!("The {key} folder"),
                "is not set in .env",
                "set it in .env (setup.ps1 writes it)",
            )),
            Some(true) => {}
        }
    }
    let profiles = value("COMPOSE_PROFILES")
        .map(parse_profiles)
        .unwrap_or_default();
    let local_on =
        value("HOMEDECK_LOCAL_MODEL").is_some_and(|mode| mode.eq_ignore_ascii_case("on"));
    if local_on != has_profile(&profiles, "local-llm") {
        findings.push(Finding::warning(
            "setup.local_model",
            group,
            "The local model",
            "HOMEDECK_LOCAL_MODEL and the local-llm profile disagree",
            "set both on (an NVIDIA machine) or both off, as deploy/machines/*.env does",
        ));
    }
    let config_is_local = found
        .litellm_config
        .as_ref()
        .is_some_and(|(name, _)| name == "config.yaml");
    if found.litellm_config.is_some() && local_on != config_is_local {
        findings.push(Finding::warning(
            "setup.litellm_alias",
            group,
            "The LiteLLM config",
            "it does not match HOMEDECK_LOCAL_MODEL",
            "use config.yaml with a local model and config.cloud.yaml without one",
        ));
    }
    if findings.is_empty() {
        findings.push(Finding::ok(
            "setup.env",
            group,
            "The .env file",
            format!(
                "profiles {}, files {}",
                value("COMPOSE_PROFILES").unwrap_or("-"),
                found
                    .files
                    .iter()
                    .map(|(name, _)| name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    findings
}

pub(crate) fn gather_config(layout: &Layout) -> ConfigFact {
    let Some(paths) = &layout.paths else {
        return ConfigFact::NotChecked(
            "the data folder is not known (HOMEDECK_DATA is not in .env)".to_string(),
        );
    };
    let file = paths.server_toml();
    if !file.is_file() {
        if layout.mode == Mode::Container && !paths.config.is_dir() {
            return ConfigFact::NotChecked(
                "this container does not mount the config folder".to_string(),
            );
        }
        return ConfigFact::Missing(file.display().to_string());
    }
    match ServerConfig::load(&file) {
        Ok(config) => ConfigFact::Loaded(Box::new(config)),
        Err(error) => ConfigFact::Failed(
            error
                .to_string()
                .lines()
                .next()
                .unwrap_or_default()
                .to_string(),
        ),
    }
}

pub(crate) fn judge_config(fact: &ConfigFact) -> Vec<Finding> {
    let group = Group::Setup;
    match fact {
        ConfigFact::NotChecked(reason) => vec![Finding::not_checked(
            "setup.server_toml",
            group,
            "server.toml",
            reason.clone(),
        )],
        ConfigFact::Missing(path) => vec![Finding::problem(
            "setup.server_toml",
            group,
            "server.toml",
            format!("{path} does not exist"),
            "copy deploy/config/server.toml.example there (setup.ps1 does it) and set owner.telegram_ids",
        )],
        ConfigFact::Failed(reason) => vec![Finding::problem(
            "setup.server_toml",
            group,
            "server.toml does not load",
            reason.clone(),
            "correct the line it names; every service refuses a file that does not parse",
        )],
        ConfigFact::Loaded(config) => {
            if config.owner.telegram_ids.is_empty() {
                return vec![Finding::problem(
                    "setup.server_toml",
                    group,
                    "server.toml",
                    "owner.telegram_ids is empty, so the bot answers nobody",
                    "put your Telegram user id in [owner] telegram_ids and restart the bot",
                )];
            }
            vec![Finding::ok(
                "setup.server_toml",
                group,
                "server.toml",
                format!(
                    "loads, {} owner id(s), time zone {}",
                    config.owner.telegram_ids.len(),
                    config.owner.timezone
                ),
            )]
        }
    }
}

#[cfg(test)]
mod tests;
