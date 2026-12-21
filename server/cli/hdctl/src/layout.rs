//! Where the deployment's folders are, seen from the place `hdctl` runs: on the host (the
//! folders come from `deploy/.env`) or in a container (they are the mounts `compose.yaml` makes).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use server_common::env::DataPaths;
use server_common::storage::{FIRST_PART, Registry, parts_root_from_env};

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

impl Layout {
    /// The folders of the attached parts after the first, as this process sees them: the
    /// registry's `host_path` on the host, `/data/parts/<n>` in a container. Without a registry
    /// there is no other part. A registry that cannot be read is an error, never "one part".
    pub(crate) fn other_parts(&self) -> Result<Vec<(u32, PathBuf)>, String> {
        let Some(paths) = &self.paths else {
            return Ok(Vec::new());
        };
        let Some(registry) = Registry::read(&paths.config.join("storage.toml"))
            .map_err(|error| format!("the storage registry cannot be read: {error}"))?
        else {
            return Ok(Vec::new());
        };
        Ok(registry
            .parts
            .iter()
            .filter(|part| part.number != FIRST_PART && part.attached)
            .map(|part| {
                let folder = match self.mode {
                    Mode::Host => PathBuf::from(&part.host_path),
                    Mode::Container => parts_root_from_env().join(part.number.to_string()),
                };
                (part.number, folder)
            })
            .collect())
    }

    /// The archive folder of the part the archive is written to now, seen from here. Part 1 is
    /// the data folder's own. For another part it is `<host_path>/archive`, which must be
    /// reachable from this process: if it is not, the answer says what to do.
    pub(crate) fn active_archive(&self) -> Result<PathBuf, String> {
        let paths = self.paths.as_ref().ok_or_else(|| {
            "the data folder is not known: run from the repository or pass --deploy-dir <server/deploy>"
                .to_string()
        })?;
        let registry = Registry::read(&paths.config.join("storage.toml"))
            .map_err(|error| format!("the storage registry cannot be read: {error}"))?;
        let Some(registry) = registry else {
            return Ok(paths.archive.clone());
        };
        let number = registry.active.archive;
        if number == FIRST_PART {
            return Ok(paths.archive.clone());
        }
        let part = registry.part(number).ok_or_else(|| {
            format!("the archive is written to part {number}, which the registry does not list")
        })?;
        let folder = match self.mode {
            Mode::Host => PathBuf::from(&part.host_path).join("archive"),
            Mode::Container => parts_root_from_env()
                .join(number.to_string())
                .join("archive"),
        };
        if folder.is_dir() {
            Ok(folder)
        } else {
            Err(format!(
                "the archive is written to part {number}, whose folder {} cannot be reached from this machine; \
                 plug the disk in (then run deploy\\storage.ps1 refresh), or run this where that folder is",
                folder.display()
            ))
        }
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
