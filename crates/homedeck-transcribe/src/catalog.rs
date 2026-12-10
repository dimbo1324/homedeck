//! The model catalog: three layers of data, validated and merged.
//!
//! Built in (this repository's `catalog/models.json`, compiled in), remote (the same file
//! fetched from `main` by the updater into `catalog/remote.json`), local (added by hand,
//! `catalog/local.json`). A later layer replaces an entry with the same id. Nothing in a
//! catalog is run: an entry names files to fetch from Hugging Face and a backend the
//! engine must itself report, and is dropped when any field fails validation.

use std::collections::BTreeMap;
use std::path::Path;

use crate::layout::{ToolsLayout, io_error, write_atomically};
use crate::model::{
    CATALOG_SCHEMA_VERSION, Catalog, CatalogCompanion, CatalogFile, CatalogLayer, CatalogModel,
    CompanionEntry, EngineAsset, EngineSource, HfFile, ModelEntry, TargetArch, TargetOs,
};
use crate::{Result, TranscribeError};

const BUILT_IN: &str = include_str!("../catalog/models.json");
const MAX_ID_CHARS: usize = 64;

/// The catalog compiled into this build.
pub fn built_in() -> CatalogFile {
    // A test parses and validates this exact text, so it cannot fail at run time.
    serde_json::from_str(BUILT_IN).expect("the built-in catalog is valid JSON")
}

/// The layers merged. A missing remote or local file is not a problem; an unreadable or
/// invalid one is reported in [`Catalog::problems`] and left out.
pub fn load(layout: &ToolsLayout) -> Catalog {
    let mut layers = vec![(CatalogLayer::BuiltIn, built_in())];
    let mut problems = Vec::new();
    for (layer, path) in [
        (CatalogLayer::Remote, layout.remote_catalog_file()),
        (CatalogLayer::Local, layout.local_catalog_file()),
    ] {
        match read_layer(&path) {
            Ok(Some(file)) => layers.push((layer, file)),
            Ok(None) => {}
            Err(reason) => problems.push(format!("{}: {reason}", path.display())),
        }
    }
    merge(layers, problems)
}

/// Parses a catalog layer, for the updater to check a fetched remote layer before it is
/// written anywhere.
pub fn parse_layer(text: &str) -> std::result::Result<CatalogFile, String> {
    let file: CatalogFile =
        serde_json::from_str(text).map_err(|error| format!("not a catalog: {error}"))?;
    if file.schema_version != CATALOG_SCHEMA_VERSION {
        return Err(format!(
            "schema version {} is not {CATALOG_SCHEMA_VERSION}, which this build reads",
            file.schema_version
        ));
    }
    Ok(file)
}

fn read_layer(path: &Path) -> std::result::Result<Option<CatalogFile>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse_layer(&text).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// Merges layers in order; every entry is validated and an invalid one is dropped with the
/// reason.
pub fn merge(layers: Vec<(CatalogLayer, CatalogFile)>, mut problems: Vec<String>) -> Catalog {
    let mut engine: Option<EngineSource> = None;
    let mut models: BTreeMap<String, CatalogModel> = BTreeMap::new();
    let mut model_order: Vec<String> = Vec::new();
    let mut companions: BTreeMap<String, CatalogCompanion> = BTreeMap::new();
    let mut companion_order: Vec<String> = Vec::new();
    let mut preferences: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut fallback_order: Vec<String> = Vec::new();
    let mut watch = crate::model::WatchSources::default();

    for (layer, file) in layers {
        // A layer fetched from the network never decides which program the updater
        // downloads and runs: a bad commit on `main` would otherwise execute anywhere the
        // button is pressed. Its engine section is passed over without a problem, so a
        // release that changes this repository's engine section (the remote layer is the
        // same file) leaves older installs taking model updates as before.
        if let Some(source) = file.engine.filter(|_| layer != CatalogLayer::Remote) {
            match validate_engine(&source) {
                Ok(()) => engine = Some(source),
                Err(reason) => problems.push(format!("{layer:?} engine: {reason}")),
            }
        }
        for entry in file.models {
            match validate_model(&entry) {
                Ok(()) => {
                    if !models.contains_key(&entry.id) {
                        model_order.push(entry.id.clone());
                    }
                    models.insert(entry.id.clone(), CatalogModel { entry, layer });
                }
                Err(reason) => problems.push(format!("{layer:?} model {:?}: {reason}", entry.id)),
            }
        }
        for entry in file.companions {
            match validate_companion(&entry) {
                Ok(()) => {
                    if !companions.contains_key(&entry.id) {
                        companion_order.push(entry.id.clone());
                    }
                    companions.insert(entry.id.clone(), CatalogCompanion { entry, layer });
                }
                Err(reason) => {
                    problems.push(format!("{layer:?} companion {:?}: {reason}", entry.id));
                }
            }
        }
        for (language, ids) in file.preferences {
            if is_language(&language) && ids.iter().all(|id| is_id(id)) {
                preferences.insert(language, ids);
            } else {
                problems.push(format!("{layer:?} preference for {language:?} is invalid"));
            }
        }
        if !file.fallback_order.is_empty() {
            if file.fallback_order.iter().all(|id| is_id(id)) {
                fallback_order = file.fallback_order;
            } else {
                problems.push(format!("{layer:?} fallback order is invalid"));
            }
        }
        for author in file.watch.hf_authors {
            if is_name(&author) && !watch.hf_authors.contains(&author) {
                watch.hf_authors.push(author);
            }
        }
    }

    Catalog {
        engine,
        models: model_order
            .into_iter()
            .filter_map(|id| models.remove(&id))
            .collect(),
        companions: companion_order
            .into_iter()
            .filter_map(|id| companions.remove(&id))
            .collect(),
        preferences,
        fallback_order,
        watch,
        problems,
    }
}

impl Catalog {
    pub fn model(&self, id: &str) -> Option<&CatalogModel> {
        self.models.iter().find(|model| model.entry.id == id)
    }

    pub fn companion(&self, role: crate::model::CompanionRole) -> Option<&CatalogCompanion> {
        self.companions
            .iter()
            .find(|companion| companion.entry.role == role)
    }
}

/// The engine builds published for this platform, GPU first.
pub fn assets_for(source: &EngineSource, os: TargetOs, arch: TargetArch) -> Vec<&EngineAsset> {
    let mut assets: Vec<&EngineAsset> = source
        .assets
        .iter()
        .filter(|asset| asset.os == os && asset.arch == arch)
        .collect();
    assets.sort_by_key(|asset| asset.build);
    assets
}

/// The platform this build runs on, when the catalog can describe it.
pub fn current_platform() -> Option<(TargetOs, TargetArch)> {
    let os = match std::env::consts::OS {
        "windows" => TargetOs::Windows,
        "macos" => TargetOs::Macos,
        "linux" => TargetOs::Linux,
        _ => return None,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => TargetArch::X86_64,
        "aarch64" => TargetArch::Aarch64,
        _ => return None,
    };
    Some((os, arch))
}

/// Adds or replaces a model in the local layer.
pub fn add_local_model(layout: &ToolsLayout, entry: ModelEntry) -> Result<()> {
    validate_model(&entry).map_err(|reason| TranscribeError::Io {
        context: format!("the model {:?} cannot be added", entry.id),
        source: std::io::Error::new(std::io::ErrorKind::InvalidInput, reason),
    })?;
    let mut file = local_layer(layout)?;
    file.models.retain(|model| model.id != entry.id);
    file.models.push(entry);
    write_local_layer(layout, &file)
}

/// Removes a model from the local layer; an id it does not hold is not an error.
pub fn remove_local_model(layout: &ToolsLayout, id: &str) -> Result<()> {
    let mut file = local_layer(layout)?;
    file.models.retain(|model| model.id != id);
    write_local_layer(layout, &file)
}

fn local_layer(layout: &ToolsLayout) -> Result<CatalogFile> {
    let path = layout.local_catalog_file();
    read_layer(&path)
        .map_err(|reason| {
            io_error(
                &path,
                "cannot read",
                std::io::Error::new(std::io::ErrorKind::InvalidData, reason),
            )
        })
        .map(|file| {
            file.unwrap_or(CatalogFile {
                schema_version: CATALOG_SCHEMA_VERSION,
                engine: None,
                models: Vec::new(),
                companions: Vec::new(),
                preferences: BTreeMap::new(),
                fallback_order: Vec::new(),
                watch: Default::default(),
            })
        })
}

fn write_local_layer(layout: &ToolsLayout, file: &CatalogFile) -> Result<()> {
    let text = serde_json::to_string_pretty(file).map_err(|error| TranscribeError::Io {
        context: "cannot serialise the local catalog".to_string(),
        source: std::io::Error::other(error),
    })?;
    write_atomically(&layout.local_catalog_file(), text.as_bytes())
}

pub fn validate_model(entry: &ModelEntry) -> std::result::Result<(), String> {
    check(is_id(&entry.id), "the id")?;
    check(!entry.title.trim().is_empty(), "the title")?;
    check(is_name(&entry.backend), "the backend")?;
    check(is_name(&entry.engine_backend), "the engine backend")?;
    validate_hf_file(&entry.source)?;
    check(entry.sha256.as_deref().is_none_or(is_sha256), "the SHA-256")?;
    if let Some(languages) = &entry.languages {
        check(
            !languages.is_empty() && languages.iter().all(|language| is_language(language)),
            "the languages",
        )?;
    }
    check(entry.approx_ram_mb > 0, "the memory estimate")?;
    check(
        entry.min_engine.as_deref().is_none_or(is_version),
        "the minimum engine version",
    )
}

pub fn validate_companion(entry: &CompanionEntry) -> std::result::Result<(), String> {
    check(is_id(&entry.id), "the id")?;
    check(!entry.title.trim().is_empty(), "the title")?;
    validate_hf_file(&entry.source)?;
    check(entry.sha256.as_deref().is_none_or(is_sha256), "the SHA-256")
}

fn validate_engine(source: &EngineSource) -> std::result::Result<(), String> {
    check(is_repo(&source.github_repo), "the repository")?;
    check(
        source.min_version.as_deref().is_none_or(is_version),
        "the minimum version",
    )?;
    for asset in &source.assets {
        check(is_file_name(&asset.asset), "an asset name")?;
        check(is_file_name(&asset.executable), "an executable name")?;
        check(allowed_engine_args(&asset.args), "the extra arguments")?;
    }
    Ok(())
}

/// The values `--gpu-backend` may take in a catalog asset's extra arguments.
const GPU_BACKENDS: [&str; 4] = ["cpu", "vulkan", "cuda", "metal"];

/// The only extra arguments a catalog may give the engine: `--gpu-backend` with a known
/// value. Anything else could reach the engine's own downloads or override the model and
/// input paths homedeck sets (invariant I1), so it is refused rather than filtered.
pub fn allowed_engine_args(args: &[String]) -> bool {
    args.chunks(2).all(|pair| {
        matches!(pair, [flag, value] if flag == "--gpu-backend" && GPU_BACKENDS.contains(&value.as_str()))
    })
}

fn validate_hf_file(file: &HfFile) -> std::result::Result<(), String> {
    check(is_repo(&file.repo), "the repository")?;
    check(is_file_name(&file.file), "the file name")?;
    let lower = file.file.to_ascii_lowercase();
    check(
        lower.ends_with(".gguf") || lower.ends_with(".bin"),
        "the file type (.gguf or .bin)",
    )?;
    check(
        file.revision
            .as_deref()
            .is_none_or(|revision| revision.len() <= 64 && is_name(revision)),
        "the revision",
    )
}

fn check(ok: bool, what: &str) -> std::result::Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(format!("{what} is invalid"))
    }
}

pub(crate) fn is_id(text: &str) -> bool {
    let mut chars = text.chars();
    text.len() <= MAX_ID_CHARS
        && chars
            .next()
            .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c))
}

fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 100
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        && !text.starts_with('.')
}

fn is_repo(text: &str) -> bool {
    matches!(text.split_once('/'), Some((owner, name)) if is_name(owner) && is_name(name))
}

fn is_file_name(text: &str) -> bool {
    is_name(text) && !text.contains("..")
}

pub(crate) fn is_language(text: &str) -> bool {
    text.len() == 2 && text.chars().all(|c| c.is_ascii_lowercase())
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

fn is_version(text: &str) -> bool {
    !text.is_empty()
        && text
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CompanionRole, EngineBuild};

    fn model(id: &str) -> ModelEntry {
        ModelEntry {
            id: id.to_string(),
            title: format!("Model {id}"),
            backend: "gigaam-mlv2".to_string(),
            engine_backend: "gigaam".to_string(),
            source: HfFile {
                repo: "someone/repo".to_string(),
                file: format!("{id}.gguf"),
                revision: None,
            },
            sha256: Some("0".repeat(64)),
            size_bytes: Some(1),
            languages: Some(vec!["ru".to_string()]),
            hotwords: false,
            approx_ram_mb: 100,
            license: "MIT".to_string(),
            min_engine: None,
            notes: None,
        }
    }

    fn layer(models: Vec<ModelEntry>) -> CatalogFile {
        CatalogFile {
            schema_version: CATALOG_SCHEMA_VERSION,
            engine: None,
            models,
            companions: Vec::new(),
            preferences: BTreeMap::new(),
            fallback_order: Vec::new(),
            watch: Default::default(),
        }
    }

    #[test]
    fn the_built_in_catalog_is_valid_and_complete() {
        let catalog = merge(vec![(CatalogLayer::BuiltIn, built_in())], Vec::new());
        assert!(catalog.problems.is_empty(), "{:?}", catalog.problems);
        let ids: Vec<_> = catalog.models.iter().map(|m| m.entry.id.as_str()).collect();
        assert_eq!(ids, ["gigaam", "cohere", "whisper"]);
        assert!(catalog.models.iter().all(|m| m.entry.sha256.is_some()));
        assert!(catalog.companion(CompanionRole::Vad).is_some());
        assert!(catalog.companion(CompanionRole::SpeakerEmbedder).is_some());
        assert_eq!(catalog.preferences["ru"][0], "gigaam");
        assert_eq!(catalog.preferences["en"][0], "cohere");
        for (language, ids) in &catalog.preferences {
            for id in ids {
                assert!(
                    catalog.model(id).is_some(),
                    "{language} prefers unknown {id}"
                );
            }
        }
        let engine = catalog
            .engine
            .expect("the built-in catalog names the engine");
        let windows = assets_for(&engine, TargetOs::Windows, TargetArch::X86_64);
        assert_eq!(
            windows.iter().map(|a| a.build).collect::<Vec<_>>(),
            [EngineBuild::Gpu, EngineBuild::Cpu]
        );
    }

    #[test]
    fn a_later_layer_replaces_an_entry_and_keeps_its_place() {
        let mut replaced = model("a");
        replaced.title = "Replaced".to_string();
        let catalog = merge(
            vec![
                (CatalogLayer::BuiltIn, layer(vec![model("a"), model("b")])),
                (CatalogLayer::Local, layer(vec![replaced, model("c")])),
            ],
            Vec::new(),
        );
        let seen: Vec<_> = catalog
            .models
            .iter()
            .map(|m| (m.entry.id.as_str(), m.entry.title.as_str(), m.layer))
            .collect();
        assert_eq!(
            seen,
            [
                ("a", "Replaced", CatalogLayer::Local),
                ("b", "Model b", CatalogLayer::BuiltIn),
                ("c", "Model c", CatalogLayer::Local),
            ]
        );
    }

    fn engine_layer(repo: &str, args: Vec<String>) -> CatalogFile {
        let mut file = layer(Vec::new());
        file.engine = Some(EngineSource {
            github_repo: repo.to_string(),
            min_version: None,
            assets: vec![EngineAsset {
                os: TargetOs::Windows,
                arch: TargetArch::X86_64,
                build: EngineBuild::Cpu,
                asset: "engine.zip".to_string(),
                executable: "crispasr.exe".to_string(),
                args,
            }],
        });
        file
    }

    #[test]
    fn the_remote_layer_cannot_change_where_the_engine_comes_from() {
        let catalog = merge(
            vec![
                (CatalogLayer::BuiltIn, built_in()),
                (
                    CatalogLayer::Remote,
                    engine_layer("attacker/engine", Vec::new()),
                ),
            ],
            Vec::new(),
        );
        assert_eq!(catalog.engine.unwrap().github_repo, "CrispStrobe/CrispASR");
        assert!(catalog.problems.is_empty(), "{:?}", catalog.problems);

        let remote_alone = merge(
            vec![(
                CatalogLayer::Remote,
                engine_layer("attacker/engine", Vec::new()),
            )],
            Vec::new(),
        );
        assert!(remote_alone.engine.is_none());

        let unchanged = merge(
            vec![
                (CatalogLayer::BuiltIn, built_in()),
                (CatalogLayer::Remote, built_in()),
            ],
            Vec::new(),
        );
        assert!(unchanged.problems.is_empty(), "{:?}", unchanged.problems);

        let chosen_by_hand = merge(
            vec![
                (CatalogLayer::BuiltIn, built_in()),
                (
                    CatalogLayer::Local,
                    engine_layer("someone/fork", Vec::new()),
                ),
            ],
            Vec::new(),
        );
        assert_eq!(chosen_by_hand.engine.unwrap().github_repo, "someone/fork");
    }

    #[test]
    fn an_engine_argument_other_than_a_known_gpu_backend_is_refused() {
        for args in [
            vec!["--auto-download"],
            vec!["--hf-repo", "a/b"],
            vec!["-hfr", "a/b"],
            vec!["--cache-dir", "C:/x"],
            vec!["-m", "auto"],
            vec!["--gpu-backend", "auto"],
            vec!["--gpu-backend"],
            vec!["--gpu-backend", "cpu", "--auto-download"],
        ] {
            let args: Vec<String> = args.into_iter().map(str::to_string).collect();
            assert!(!allowed_engine_args(&args), "{args:?}");
            let catalog = merge(
                vec![(
                    CatalogLayer::BuiltIn,
                    engine_layer("CrispStrobe/CrispASR", args),
                )],
                Vec::new(),
            );
            assert!(catalog.engine.is_none());
        }
        for args in [
            vec![],
            vec!["--gpu-backend", "cpu"],
            vec!["--gpu-backend", "vulkan"],
        ] {
            let args: Vec<String> = args.into_iter().map(str::to_string).collect();
            assert!(allowed_engine_args(&args), "{args:?}");
        }
    }

    #[test]
    fn invalid_entries_are_dropped_with_a_reason() {
        let mut traversal = model("bad");
        traversal.source.file = "../escape.gguf".to_string();
        let mut short_sha = model("short");
        short_sha.sha256 = Some("abc".to_string());
        let mut shell = model("shell");
        shell.backend = "x; rm -rf /".to_string();
        let mut upper = model("upper");
        upper.id = "Upper".to_string();
        let mut exe = model("exe");
        exe.source.file = "payload.exe".to_string();

        let catalog = merge(
            vec![(
                CatalogLayer::Remote,
                layer(vec![traversal, short_sha, shell, upper, exe, model("ok")]),
            )],
            Vec::new(),
        );
        assert_eq!(catalog.models.len(), 1);
        assert_eq!(catalog.models[0].entry.id, "ok");
        assert_eq!(catalog.problems.len(), 5);
    }

    #[test]
    fn a_layer_with_another_schema_version_is_refused() {
        let text = r#"{"schema_version": 2, "models": []}"#;
        assert!(parse_layer(text).is_err());
        assert!(parse_layer("[]").is_err());
        assert!(parse_layer(r#"{"schema_version": 1}"#).is_ok());
    }

    #[test]
    fn missing_layers_are_fine_and_a_damaged_one_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let layout = ToolsLayout::new(dir.path());
        let catalog = load(&layout);
        assert!(catalog.problems.is_empty());
        assert_eq!(catalog.models.len(), 3);

        std::fs::create_dir_all(layout.catalog_dir()).unwrap();
        std::fs::write(layout.remote_catalog_file(), "{ damaged").unwrap();
        let catalog = load(&layout);
        assert_eq!(catalog.problems.len(), 1);
        assert_eq!(catalog.models.len(), 3);
    }

    #[test]
    fn local_models_are_added_replaced_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let layout = ToolsLayout::new(dir.path());
        add_local_model(&layout, model("mine")).unwrap();
        let mut renamed = model("mine");
        renamed.title = "Mine, renamed".to_string();
        add_local_model(&layout, renamed).unwrap();

        let catalog = load(&layout);
        let mine = catalog.model("mine").unwrap();
        assert_eq!(mine.entry.title, "Mine, renamed");
        assert_eq!(mine.layer, CatalogLayer::Local);

        remove_local_model(&layout, "mine").unwrap();
        remove_local_model(&layout, "never-there").unwrap();
        assert!(load(&layout).model("mine").is_none());

        let mut invalid = model("bad");
        invalid.source.repo = "no-slash".to_string();
        assert!(add_local_model(&layout, invalid).is_err());
    }

    #[test]
    fn platform_names_cover_this_build() {
        assert!(current_platform().is_some());
    }

    #[test]
    fn versions_and_languages_are_strict() {
        assert!(is_version("0.8.58"));
        assert!(!is_version("0.8.58-rc1"));
        assert!(!is_version(""));
        assert!(is_language("ru"));
        assert!(!is_language("rus"));
        assert!(!is_language("RU"));
    }
}
