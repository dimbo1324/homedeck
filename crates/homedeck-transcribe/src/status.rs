use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use homedeck_core::display_path;

use crate::context::Context;
use crate::engine::ResolvedEngine;
use crate::model::{
    CompanionRole, CompanionStatus, EngineBuild, EngineStatus, ExternalTool, InstallState,
    ModelStatus, ToolsStatus,
};
use crate::process::{Launcher, SystemLauncher};
use crate::tools::tool_version;

/// Everything the module shows about its tools, read from the machine without network
/// access: the engines and what they can run, which model files are present, the helper
/// tools, and what a run would choose for each language.
pub fn status(
    tools_dir_setting: Option<&Path>,
    model_preferences: &BTreeMap<String, String>,
) -> ToolsStatus {
    let launcher = SystemLauncher;
    let context = Context::detect_or_empty(&launcher, tools_dir_setting);
    status_with(&context, model_preferences)
}

pub(crate) fn status_with(
    context: &Context<'_>,
    model_preferences: &BTreeMap<String, String>,
) -> ToolsStatus {
    let layout = &context.layout;
    let state = layout.read_install_state().unwrap_or_default();
    let env = context.model_env();

    let engines = [
        (EngineBuild::Gpu, context.engines.gpu.as_ref()),
        (EngineBuild::Cpu, context.engines.cpu.as_ref()),
    ]
    .into_iter()
    .map(|(build, resolved)| engine_status(context, &state, build, resolved))
    .collect();

    let models: Vec<ModelStatus> = context
        .catalog
        .models
        .iter()
        .map(|model| {
            let file = layout.model_file(&model.entry.source.file);
            let problem = env.problem(model);
            ModelStatus {
                id: model.entry.id.clone(),
                title: model.entry.title.clone(),
                layer: model.layer,
                file: model.entry.source.file.clone(),
                present: file.is_file(),
                size_bytes: std::fs::metadata(&file).ok().map(|metadata| metadata.len()),
                languages: model.entry.languages.clone(),
                hotwords: model.entry.hotwords,
                license: model.entry.license.clone(),
                approx_ram_mb: model.entry.approx_ram_mb,
                compatible: problem.is_none(),
                problem: problem.map(str::to_string),
                has_previous: state
                    .files
                    .get(&model.entry.source.file)
                    .is_some_and(|installed| installed.previous.is_some()),
            }
        })
        .collect();

    let companions: Vec<CompanionStatus> = context
        .catalog
        .companions
        .iter()
        .map(|companion| {
            let file = layout.model_file(&companion.entry.source.file);
            CompanionStatus {
                id: companion.entry.id.clone(),
                role: companion.entry.role,
                title: companion.entry.title.clone(),
                layer: companion.layer,
                file: companion.entry.source.file.clone(),
                present: file.is_file(),
                size_bytes: std::fs::metadata(&file).ok().map(|metadata| metadata.len()),
                license: companion.entry.license.clone(),
            }
        })
        .collect();

    let languages: BTreeSet<&String> = context
        .catalog
        .preferences
        .keys()
        .chain(model_preferences.keys())
        .collect();
    let effective_models = languages
        .into_iter()
        .filter_map(|language| {
            env.choose(language, None, model_preferences)
                .ok()
                .map(|model| (language.clone(), model.entry.id.clone()))
        })
        .collect();

    let ffmpeg = external(context.launcher, context.host.ffmpeg.as_deref());
    let ffprobe = external(context.launcher, context.host.ffprobe.as_deref());
    let vad_present = companions
        .iter()
        .any(|companion| companion.role == CompanionRole::Vad && companion.present);
    let ready = models.iter().any(|model| model.compatible)
        && vad_present
        && ffmpeg.path.is_some()
        && ffprobe.path.is_some();

    ToolsStatus {
        tools_dir: display_path(layout.root()),
        tools_dir_source: context.source,
        tools_dir_ascii: layout.is_ascii(),
        engines,
        models,
        companions,
        ffmpeg,
        ffprobe,
        pdf_browser: context.host.browser.as_deref().map(display_path),
        effective_models,
        catalog_problems: context.catalog.problems.clone(),
        logical_cpus: context.host.logical_cpus,
        total_memory_bytes: context.host.total_memory,
        available_memory_bytes: context.host.available_memory,
        ready,
    }
}

fn engine_status(
    context: &Context<'_>,
    state: &InstallState,
    build: EngineBuild,
    resolved: Option<&ResolvedEngine>,
) -> EngineStatus {
    let facts = context.facts.iter().find(|facts| facts.build == build);
    let problem = match (resolved, facts) {
        (None, _) => Some("not_installed"),
        (Some(_), Some(facts)) if facts.backends.is_empty() => Some("no_answer"),
        _ => None,
    };
    EngineStatus {
        build,
        executable: resolved.map(|engine| display_path(&engine.executable)),
        version: facts.and_then(|facts| facts.version.clone()),
        managed: resolved.is_some_and(|engine| engine.managed),
        previous_version: state.previous.get(&build).cloned(),
        backends: facts
            .map(|facts| facts.backends.clone())
            .unwrap_or_default(),
        problem: problem.map(str::to_string),
    }
}

fn external(launcher: &dyn Launcher, path: Option<&Path>) -> ExternalTool {
    ExternalTool {
        path: path.map(display_path),
        version: path.and_then(|path| tool_version(launcher, path)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::fixtures::{context, tools};
    use crate::testing::FakeLauncher;

    #[test]
    fn a_complete_folder_is_ready_and_lists_what_it_has() {
        let tools = tools(&["gigaam", "whisper"]);
        let launcher = FakeLauncher::default();
        let context = context(&tools, &launcher);
        let status = status_with(&context, &BTreeMap::new());

        assert!(status.ready);
        assert!(status.tools_dir_ascii);
        assert_eq!(status.engines.len(), 2);
        let gpu = &status.engines[0];
        assert_eq!(gpu.build, EngineBuild::Gpu);
        assert_eq!(gpu.version.as_deref(), Some("0.8.58"));
        assert_eq!(gpu.backends, ["gigaam", "cohere_v2", "whisper"]);
        assert!(!gpu.managed);
        assert_eq!(gpu.problem, None);

        let by_id = |id: &str| status.models.iter().find(|model| model.id == id).unwrap();
        assert!(by_id("gigaam").present && by_id("gigaam").compatible);
        assert_eq!(by_id("cohere").problem.as_deref(), Some("not_installed"));
        assert!(!by_id("cohere").present);
        assert!(status.companions.iter().all(|companion| companion.present));
        assert_eq!(status.effective_models["ru"], "gigaam");
        assert_eq!(status.effective_models["en"], "gigaam");
        assert!(status.catalog_problems.is_empty());
        assert_eq!(status.logical_cpus, 8);
        assert_eq!(status.pdf_browser.as_deref(), Some("browser"));
    }

    #[test]
    fn the_persons_preference_shows_in_the_effective_models() {
        let tools = tools(&["gigaam", "whisper"]);
        let launcher = FakeLauncher::default();
        let context = context(&tools, &launcher);
        let preferences = BTreeMap::from([("ru".to_string(), "whisper".to_string())]);
        let status = status_with(&context, &preferences);
        assert_eq!(status.effective_models["ru"], "whisper");
    }

    #[test]
    fn missing_pieces_make_it_not_ready_with_stable_problems() {
        let tools = tools(&["gigaam"]);
        std::fs::remove_dir_all(tools.dir.path().join("crispasr-cpu")).unwrap();
        let launcher = FakeLauncher {
            backends: vec!["whisper".to_string()],
            ..FakeLauncher::default()
        };
        let mut context = context(&tools, &launcher);
        let status = status_with(&context, &BTreeMap::new());
        assert!(!status.ready);
        if crate::testing::cpu_shares_gpu_executable() {
            assert_eq!(status.engines[1].problem, None);
            assert!(status.engines[1].executable.is_some());
        } else {
            assert_eq!(status.engines[1].problem.as_deref(), Some("not_installed"));
            assert_eq!(status.engines[1].executable, None);
        }
        let gigaam = status
            .models
            .iter()
            .find(|model| model.id == "gigaam")
            .unwrap();
        assert_eq!(gigaam.problem.as_deref(), Some("backend_unknown"));
        assert!(!gigaam.compatible);
        assert!(
            !status.effective_models.contains_key("ru")
                || status.effective_models["ru"] == "whisper"
        );

        context.host.ffmpeg = None;
        assert!(
            status_with(&context, &BTreeMap::new())
                .ffmpeg
                .path
                .is_none()
        );
    }

    #[test]
    fn an_empty_tools_folder_has_no_engine_and_is_not_ready() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::default();
        let context = Context::assemble(
            &launcher,
            crate::layout::ToolsLayout::new(dir.path()),
            crate::model::ToolsDirSource::Default,
            crate::context::fixtures::host(),
        );
        let status = status_with(&context, &BTreeMap::new());
        assert!(!status.ready);
        assert!(
            status
                .engines
                .iter()
                .all(|engine| engine.executable.is_none())
        );
        assert!(status.models.iter().all(|model| !model.present));
        assert!(status.effective_models.is_empty());
    }

    #[test]
    fn previous_versions_come_from_the_install_state() {
        let tools = tools(&["gigaam"]);
        let launcher = FakeLauncher::default();
        let layout = crate::layout::ToolsLayout::new(tools.dir.path());
        let mut state = InstallState::default();
        state
            .previous
            .insert(EngineBuild::Gpu, "0.8.50".to_string());
        state.files.insert(
            "gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf".to_string(),
            crate::model::InstalledFile {
                sha256: "00".repeat(32),
                size_bytes: 1,
                revision: None,
                installed_utc: "2026-12-10T00:00:00Z".to_string(),
                previous: Some("models/previous/old.gguf".to_string()),
                previous_sha256: None,
            },
        );
        layout.write_install_state(&state).unwrap();
        let context = context(&tools, &launcher);
        let status = status_with(&context, &BTreeMap::new());
        assert_eq!(
            status.engines[0].previous_version.as_deref(),
            Some("0.8.50")
        );
        let gigaam = status
            .models
            .iter()
            .find(|model| model.id == "gigaam")
            .unwrap();
        assert!(gigaam.has_previous);
    }
}
