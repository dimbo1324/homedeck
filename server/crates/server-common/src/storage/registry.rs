use std::collections::BTreeSet;
use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{FIRST_PART, Kind, MAX_PART, StorageError, write_atomic};

const MAX_INSTALLATION_CHARS: usize = 64;
const MAX_HOST_PATH_CHARS: usize = 4096;

/// Which part each kind is written to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Active {
    pub archive: u32,
    pub backups: u32,
    pub exports: u32,
}

impl Active {
    pub fn of(&self, kind: Kind) -> u32 {
        match kind {
            Kind::Archive => self.archive,
            Kind::Backups => self.backups,
            Kind::Exports => self.exports,
        }
    }

    fn set(&mut self, kind: Kind, number: u32) {
        match kind {
            Kind::Archive => self.archive = number,
            Kind::Backups => self.backups = number,
            Kind::Exports => self.exports = number,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartEntry {
    pub number: u32,
    /// Where the host keeps the folder: for the script and the humans, never for a container.
    pub host_path: String,
    pub opened_at: Timestamp,
    pub attached: bool,
}

/// `config/storage.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registry {
    pub installation: String,
    pub active: Active,
    #[serde(rename = "part", default)]
    pub parts: Vec<PartEntry>,
}

impl Registry {
    /// The registry a system without the file has: part 1, active for everything.
    pub fn single() -> Self {
        Self {
            installation: String::new(),
            active: Active {
                archive: FIRST_PART,
                backups: FIRST_PART,
                exports: FIRST_PART,
            },
            parts: vec![PartEntry {
                number: FIRST_PART,
                host_path: String::new(),
                opened_at: Timestamp::UNIX_EPOCH,
                attached: true,
            }],
        }
    }

    pub fn part(&self, number: u32) -> Option<&PartEntry> {
        self.parts.iter().find(|entry| entry.number == number)
    }

    /// The numbers of the parts that are marked attached, oldest first.
    pub fn attached(&self) -> Vec<u32> {
        self.parts
            .iter()
            .filter(|entry| entry.attached)
            .map(|entry| entry.number)
            .collect()
    }

    pub fn next_number(&self) -> u32 {
        self.parts
            .iter()
            .map(|entry| entry.number)
            .max()
            .map_or(FIRST_PART, |highest| highest + 1)
    }

    pub fn parse(text: &str) -> Result<Self, StorageError> {
        let mut registry: Self =
            toml::from_str(text).map_err(|error| StorageError::BadRegistry(error.to_string()))?;
        registry.parts.sort_by_key(|entry| entry.number);
        registry.validate()?;
        Ok(registry)
    }

    /// `Ok(None)` for a missing file; an unreadable or invalid one is an error, never "one
    /// part": a service that guessed would write into the wrong disk.
    pub fn read(path: &Path) -> Result<Option<Self>, StorageError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(StorageError::Read {
                    path: path.to_path_buf(),
                    source,
                });
            }
        };
        Self::parse(text.trim_start_matches('\u{feff}')).map(Some)
    }

    pub fn to_toml(&self) -> Result<String, StorageError> {
        self.validate()?;
        let mut sorted = self.clone();
        sorted.parts.sort_by_key(|entry| entry.number);
        toml::to_string(&sorted).map_err(|error| StorageError::BadRegistry(error.to_string()))
    }

    pub fn write(&self, path: &Path) -> Result<(), StorageError> {
        write_atomic(path, self.to_toml()?.as_bytes())
    }

    pub fn validate(&self) -> Result<(), StorageError> {
        let bad = |reason: String| Err(StorageError::BadRegistry(reason));
        let installation = &self.installation;
        if installation.chars().count() > MAX_INSTALLATION_CHARS
            || !installation
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            return bad("installation holds letters, digits, - and _ only, at most 64".into());
        }
        let mut seen = BTreeSet::new();
        for entry in &self.parts {
            if !(FIRST_PART..=MAX_PART).contains(&entry.number) {
                return bad(format!(
                    "part number {} is outside 1..={MAX_PART}",
                    entry.number
                ));
            }
            if !seen.insert(entry.number) {
                return bad(format!("part {} is listed twice", entry.number));
            }
            if entry.host_path.chars().count() > MAX_HOST_PATH_CHARS
                || entry.host_path.chars().any(char::is_control)
            {
                return bad(format!("part {} has an unusable host_path", entry.number));
            }
            if entry.number != FIRST_PART && entry.host_path.is_empty() {
                return bad(format!("part {} has no host_path", entry.number));
            }
        }
        if !seen.contains(&FIRST_PART) {
            return bad("part 1 is missing".into());
        }
        for kind in Kind::ALL {
            let number = self.active.of(kind);
            match self.part(number) {
                None => {
                    return bad(format!(
                        "{kind} is active in part {number}, which is not listed"
                    ));
                }
                Some(entry) if !entry.attached => {
                    return bad(format!(
                        "{kind} is active in part {number}, which is not attached"
                    ));
                }
                Some(_) => {}
            }
        }
        Ok(())
    }

    /// A copy with `kind` active in `number`, which must be an attached part.
    pub fn with_active(&self, kind: Kind, number: u32) -> Result<Self, StorageError> {
        let entry = self.part(number).ok_or(StorageError::UnknownPart(number))?;
        if !entry.attached {
            return Err(StorageError::NotAttached(number));
        }
        let mut next = self.clone();
        next.active.set(kind, number);
        Ok(next)
    }

    pub fn with_part(&self, entry: PartEntry) -> Result<Self, StorageError> {
        if self.part(entry.number).is_some() {
            return Err(StorageError::PartExists(entry.number));
        }
        let mut next = self.clone();
        next.parts.push(entry);
        next.parts.sort_by_key(|entry| entry.number);
        next.validate()?;
        Ok(next)
    }

    /// A copy with the part marked attached or not, and, when given, a new host path. A part
    /// that is active for something cannot be detached.
    pub fn with_attached(
        &self,
        number: u32,
        attached: bool,
        host_path: Option<&str>,
    ) -> Result<Self, StorageError> {
        self.part(number).ok_or(StorageError::UnknownPart(number))?;
        if !attached {
            if let Some(kind) = Kind::ALL
                .into_iter()
                .find(|kind| self.active.of(*kind) == number)
            {
                return Err(StorageError::PartActive(number, kind));
            }
        }
        let mut next = self.clone();
        for entry in &mut next.parts {
            if entry.number == number {
                entry.attached = attached;
                if let Some(path) = host_path {
                    entry.host_path = path.to_string();
                }
            }
        }
        next.validate()?;
        Ok(next)
    }
}
