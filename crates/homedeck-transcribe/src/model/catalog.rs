use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const CATALOG_SCHEMA_VERSION: u32 = 1;
pub const INSTALL_STATE_SCHEMA_VERSION: u32 = 1;

/// The catalog file in this repository: compiled in as the built-in layer and fetched from
/// `main` as the remote layer.
pub const CATALOG_REPO_PATH: &str = "crates/homedeck-transcribe/catalog/models.json";

/// Where a catalog entry came from. A later layer replaces an earlier entry with the same
/// id: built in, then remote, then local.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogLayer {
    BuiltIn,
    Remote,
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineBuild {
    Gpu,
    Cpu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetOs {
    Windows,
    Macos,
    Linux,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetArch {
    X86_64,
    Aarch64,
}

/// A file on Hugging Face, pinned by name; `revision` pins a commit when present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HfFile {
    /// `owner/name`.
    pub repo: String,
    /// A bare file name: no separator, no `..`.
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
}

/// One release asset of the engine for one platform and build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineAsset {
    pub os: TargetOs,
    pub arch: TargetArch,
    pub build: EngineBuild,
    /// The asset's name in a GitHub release, such as `crispasr-windows-x86_64-vulkan.zip`.
    pub asset: String,
    /// The executable's file name inside the archive, found wherever it sits.
    pub executable: String,
    /// Extra arguments this build needs to run as `build`, such as `--gpu-backend cpu`
    /// when a platform has a single build for both.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineSource {
    /// `owner/name` on GitHub.
    pub github_repo: String,
    pub assets: Vec<EngineAsset>,
    /// The oldest engine version the built-in catalog was checked against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_version: Option<String>,
}

/// A recognition model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelEntry {
    /// `[a-z0-9][a-z0-9._-]*`, at most 64 characters.
    pub id: String,
    pub title: String,
    /// The engine's `--backend` value.
    pub backend: String,
    /// The name the engine lists for that backend in `--list-backends-json`, which may
    /// differ from the `--backend` alias (`gigaam-mlv2` is listed as `gigaam`).
    pub engine_backend: String,
    pub source: HfFile,
    /// Lowercase hex. Present in every built-in entry; a local entry may leave it out and
    /// is then verified against what Hugging Face publishes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// ISO 639-1 codes; `None` means every language the engine knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub languages: Option<Vec<String>>,
    /// Takes a hotwords file.
    #[serde(default)]
    pub hotwords: bool,
    /// Working set of one engine process with this model, for the memory forecast.
    pub approx_ram_mb: u32,
    pub license: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompanionRole {
    /// Voice activity detection: cuts silence and music, without which models invent text.
    Vad,
    /// Speaker embeddings for telling voices apart across the whole recording.
    SpeakerEmbedder,
}

/// A model the engine needs beside the recognition model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanionEntry {
    pub id: String,
    pub role: CompanionRole,
    pub title: String,
    pub source: HfFile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    pub license: String,
}

/// Where the update screen looks for news: models not yet in the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WatchSources {
    #[serde(default)]
    pub hf_authors: Vec<String>,
}

/// One catalog layer as stored. Data only: nothing in it is run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogFile {
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<EngineSource>,
    #[serde(default)]
    pub models: Vec<ModelEntry>,
    #[serde(default)]
    pub companions: Vec<CompanionEntry>,
    /// Language → model ids, best first.
    #[serde(default)]
    pub preferences: BTreeMap<String, Vec<String>>,
    /// The order tried for a language no preference names.
    #[serde(default)]
    pub fallback_order: Vec<String>,
    #[serde(default)]
    pub watch: WatchSources,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogModel {
    #[serde(flatten)]
    pub entry: ModelEntry,
    pub layer: CatalogLayer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogCompanion {
    #[serde(flatten)]
    pub entry: CompanionEntry,
    pub layer: CatalogLayer,
}

/// The three layers merged, each entry marked with the layer it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub engine: Option<EngineSource>,
    pub models: Vec<CatalogModel>,
    pub companions: Vec<CatalogCompanion>,
    pub preferences: BTreeMap<String, Vec<String>>,
    pub fallback_order: Vec<String>,
    pub watch: WatchSources,
    /// Entries or whole layers left out, as readable reasons.
    pub problems: Vec<String>,
}

/// One engine build installed by the updater, paths relative to the tools folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledEngine {
    pub build: EngineBuild,
    pub version: String,
    pub dir: String,
    pub executable: String,
    pub archive_sha256: String,
    pub installed_utc: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledFile {
    pub sha256: String,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    pub installed_utc: String,
    /// The replaced copy kept for a rollback, relative to the tools folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_sha256: Option<String>,
}

/// `homedeck-installed.json` in the tools folder: what the updater installed. Absent for a
/// folder set up by hand, whose layout is then recognised as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallState {
    pub schema_version: u32,
    #[serde(default)]
    pub engines: Vec<InstalledEngine>,
    /// Build → version in use.
    #[serde(default)]
    pub current: BTreeMap<EngineBuild, String>,
    /// Build → version kept for a rollback.
    #[serde(default)]
    pub previous: BTreeMap<EngineBuild, String>,
    /// File name in `models/` → what was installed there.
    #[serde(default)]
    pub files: BTreeMap<String, InstalledFile>,
    /// SHA-256 of the remote catalog layer in use, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_catalog_sha256: Option<String>,
}

impl Default for InstallState {
    fn default() -> Self {
        Self {
            schema_version: INSTALL_STATE_SCHEMA_VERSION,
            engines: Vec::new(),
            current: BTreeMap::new(),
            previous: BTreeMap::new(),
            files: BTreeMap::new(),
            remote_catalog_sha256: None,
        }
    }
}
