use homedeck_transcribe::{CompanionRole, EngineBuild};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemState {
    UpToDate,
    UpdateAvailable,
    NotInstalled,
    /// The source could not be read; the item's `error` says why.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineUpdate {
    pub build: EngineBuild,
    pub state: ItemState,
    pub installed_version: Option<String>,
    pub latest_version: Option<String>,
    pub asset: Option<String>,
    pub size_bytes: Option<u64>,
    /// From the release asset's published digest.
    pub sha256: Option<String>,
    pub published_utc: Option<String>,
    pub release_url: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Model,
    Companion,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileUpdate {
    /// The catalog id.
    pub id: String,
    pub title: String,
    pub kind: FileKind,
    pub role: Option<CompanionRole>,
    pub file: String,
    pub state: ItemState,
    pub installed_sha256: Option<String>,
    pub latest_sha256: Option<String>,
    pub size_bytes: Option<u64>,
    /// The Hugging Face commit the latest file belongs to.
    pub revision: Option<String>,
    pub last_modified_utc: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogUpdate {
    pub state: ItemState,
    pub installed_sha256: Option<String>,
    pub latest_sha256: Option<String>,
    /// Model ids the remote layer would add.
    pub added_models: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewsKind {
    /// A model repository by a watched author that no catalog layer names.
    ModelRepository,
    /// An engine release newer than the installed one.
    EngineRelease,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsItem {
    pub kind: NewsKind,
    pub title: String,
    pub url: String,
    pub published_utc: Option<String>,
}

/// The answer to "check for updates": what is installed, what is published, and what is
/// new at the sources. Nothing is downloaded but metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCheck {
    /// UTC, `YYYY-MM-DDTHH:MM:SSZ`.
    pub checked_utc: String,
    pub engines: Vec<EngineUpdate>,
    pub files: Vec<FileUpdate>,
    pub catalog: CatalogUpdate,
    pub news: Vec<NewsItem>,
    /// Watched sources that could not be read; the rest of the check still stands.
    #[serde(default)]
    pub news_errors: Vec<String>,
}

/// What to install from a check.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSelection {
    pub engines: Vec<EngineBuild>,
    /// Catalog ids of models and companions.
    pub files: Vec<String>,
    pub catalog: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplyPhase {
    Downloading,
    Verifying,
    Extracting,
    SmokeTest,
    Installing,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyEvent {
    /// `engine:gpu`, `engine:cpu`, `catalog`, or a catalog id.
    pub item: String,
    /// 1-based.
    pub index: usize,
    pub total: usize,
    pub phase: ApplyPhase,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedItem {
    pub item: String,
    pub ok: bool,
    /// The version or SHA-256 now in use.
    pub installed: Option<String>,
    pub error_code: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyReport {
    pub items: Vec<AppliedItem>,
    pub cancelled: bool,
}

/// What a rollback puts back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RollbackTarget {
    Engine {
        build: EngineBuild,
    },
    /// A model or companion, by catalog id.
    File {
        id: String,
    },
}
