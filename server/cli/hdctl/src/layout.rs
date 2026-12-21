//! Where the deployment's folders are, seen from the place `hdctl` runs: on the host (the
//! folders come from `deploy/.env`) or in a container (they are the mounts `compose.yaml` makes).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use server_common::env::DataPaths;

pub(crate) type Vars = BTreeMap<String, String>;

pub(crate) const CONTAINER_SECRETS: &str = "/run/secrets";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Host,
    Container,
}

impl Mode {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Container => "container",
        }
    }

    /// `HOMEDECK_SERVICE` is set by `compose.yaml` on every service; `/.dockerenv` is Docker's own mark.
    pub(crate) fn detect(vars: &Vars, dockerenv_exists: bool) -> Self {
        if vars.contains_key("HOMEDECK_SERVICE") || dockerenv_exists {
            Self::Container
        } else {
            Self::Host
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Layout {
    pub(crate) mode: Mode,
    pub(crate) deploy_dir: Option<PathBuf>,
    pub(crate) dotenv: Option<Vars>,
    pub(crate) vars: Vars,
    pub(crate) data_dir: Option<PathBuf>,
    pub(crate) secrets_dir: Option<PathBuf>,
    pub(crate) paths: Option<DataPaths>,
}

impl Layout {
    /// The layout of the process `hdctl` runs in: its environment, its place, its folder.
    pub(crate) fn from_process(deploy_arg: Option<&Path>) -> Self {
        let vars: Vars = std::env::vars_os()
            .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
            .collect();
        let mode = Mode::detect(&vars, Path::new("/.dockerenv").exists());
        let cwd = std::env::current_dir().unwrap_or_default();
        Self::resolve(mode, vars, deploy_arg, &cwd)
    }

    pub(crate) fn resolve(mode: Mode, vars: Vars, deploy_arg: Option<&Path>, cwd: &Path) -> Self {
        let deploy_dir = match mode {
            Mode::Host => find_deploy_dir(deploy_arg, cwd),
            Mode::Container => None,
        };
        let dotenv = deploy_dir
            .as_ref()
            .and_then(|dir| std::fs::read_to_string(dir.join(".env")).ok())
            .map(|text| parse_env_file(&text));
        let mut layout = Self {
            mode,
            deploy_dir,
            dotenv,
            vars,
            data_dir: None,
            secrets_dir: None,
            paths: None,
        };
        match mode {
            Mode::Host => {
                let data = layout.value("HOMEDECK_DATA").map(PathBuf::from);
                let secrets = layout.value("HOMEDECK_SECRETS").map(PathBuf::from);
                layout.paths = data.as_deref().map(data_paths);
                layout.data_dir = data;
                layout.secrets_dir = secrets;
            }
            Mode::Container => {
                layout.paths = Some(DataPaths::from_env());
                layout.secrets_dir = Some(PathBuf::from(CONTAINER_SECRETS));
            }
        }
        layout
    }

    /// The process environment first, then `.env`: the order Compose itself uses.
    pub(crate) fn value(&self, key: &str) -> Option<&str> {
        lookup(&self.vars, key).or_else(|| self.dotenv.as_ref().and_then(|vars| lookup(vars, key)))
    }

    pub(crate) fn secret_file(&self, name: &str) -> Option<PathBuf> {
        let dir = self.secrets_dir.as_ref()?;
        Some(match self.mode {
            Mode::Host => dir.join(format!("{name}.txt")),
            Mode::Container => dir.join(name),
        })
    }

    /// A secret file's text, trimmed; `None` when it is absent, unreadable or empty. Only for
    /// the caller that sends the value on; it must never reach a finding or a log.
    pub(crate) fn read_secret_text(&self, name: &str) -> Option<String> {
        let bytes = std::fs::read(self.secret_file(name)?).ok()?;
        let text = String::from_utf8(bytes).ok()?;
        let text = text.trim_start_matches('\u{feff}').trim();
        (!text.is_empty()).then(|| text.to_string())
    }
}

fn lookup<'a>(vars: &'a Vars, key: &str) -> Option<&'a str> {
    vars.get(key)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
}

pub(crate) fn data_paths(data: &Path) -> DataPaths {
    DataPaths {
        archive: data.join("archive"),
        config: data.join("config"),
        exports: data.join("exports"),
        backups: data.join("backups"),
        models: data.join("models"),
        session: data.join("session"),
    }
}

/// The folder holding `compose.yaml`: the one given, else the first of `.`, `deploy` and
/// `server/deploy` found walking up from `cwd`.
pub(crate) fn find_deploy_dir(explicit: Option<&Path>, cwd: &Path) -> Option<PathBuf> {
    let is_deploy = |dir: &Path| dir.join("compose.yaml").is_file();
    if let Some(dir) = explicit {
        return is_deploy(dir).then(|| dir.to_path_buf());
    }
    for ancestor in cwd.ancestors() {
        for relative in ["", "deploy", "server/deploy"] {
            let candidate = if relative.is_empty() {
                ancestor.to_path_buf()
            } else {
                ancestor.join(relative)
            };
            if is_deploy(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// `KEY=VALUE` lines of a Compose `.env`: comments, blank lines, one pair of quotes and a
/// trailing ` # comment` of an unquoted value are understood; nothing is expanded.
pub(crate) fn parse_env_file(text: &str) -> Vars {
    let mut values = Vars::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let value = value.trim();
        let quoted = value
            .strip_prefix('"')
            .and_then(|inner| inner.strip_suffix('"'))
            .or_else(|| {
                value
                    .strip_prefix('\'')
                    .and_then(|inner| inner.strip_suffix('\''))
            });
        let value = match quoted {
            Some(inner) => inner,
            None => value.split(" #").next().unwrap_or_default().trim(),
        };
        values.insert(key.to_string(), value.to_string());
    }
    values
}

#[cfg(test)]
mod tests;
