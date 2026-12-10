use std::collections::BTreeMap;

use super::fixtures::{host, tools};
use super::*;
use crate::code;
use crate::model::EngineBuild;
use crate::testing::FakeLauncher;

fn assemble_in<'a>(root: &Path, launcher: &'a FakeLauncher, host: Host) -> Context<'a> {
    Context::assemble(
        launcher,
        ToolsLayout::new(root),
        ToolsDirSource::Setting,
        host,
    )
}

#[test]
fn a_complete_tools_folder_passes_the_requirements() {
    let tools = tools(&["gigaam"]);
    let launcher = FakeLauncher::default();
    let context = assemble_in(tools.dir.path(), &launcher, host());
    let (ffmpeg, ffprobe) = context.require_tools().unwrap();
    assert_eq!(ffmpeg, Path::new("ffmpeg"));
    assert_eq!(ffprobe, Path::new("ffprobe"));
}

#[test]
fn both_builds_are_found_and_their_facts_come_from_the_engine() {
    let tools = tools(&[]);
    let launcher = FakeLauncher::default();
    let context = assemble_in(tools.dir.path(), &launcher, host());
    assert!(context.engines.gpu.is_some());
    assert!(context.engines.cpu.is_some());
    let builds: Vec<EngineBuild> = context.facts.iter().map(|facts| facts.build).collect();
    assert_eq!(builds, [EngineBuild::Gpu, EngineBuild::Cpu]);
    for facts in &context.facts {
        assert_eq!(facts.backends, ["gigaam", "cohere_v2", "whisper"]);
    }
}

#[test]
fn an_engine_that_cannot_be_asked_still_yields_facts_without_backends() {
    let tools = tools(&[]);
    let launcher = FakeLauncher {
        backends: Vec::new(),
        ..FakeLauncher::default()
    };
    let context = assemble_in(tools.dir.path(), &launcher, host());
    assert!(!context.facts.is_empty());
    assert!(context.facts.iter().all(|facts| facts.backends.is_empty()));
}

#[test]
fn an_empty_tools_folder_has_no_engine() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = FakeLauncher::default();
    let context = assemble_in(dir.path(), &launcher, host());
    assert!(context.engines.gpu.is_none() && context.engines.cpu.is_none());
    assert!(context.facts.is_empty());
    let error = context.require_tools().unwrap_err();
    assert_eq!(error.code(), code::ENGINE_MISSING);
    assert!(
        error
            .to_string()
            .contains(&dir.path().display().to_string())
    );
}

#[test]
fn a_single_build_is_enough_to_work() {
    let tools = tools(&[]);
    std::fs::remove_dir_all(tools.dir.path().join("crispasr-cpu")).unwrap();
    let launcher = FakeLauncher::default();
    let context = assemble_in(tools.dir.path(), &launcher, host());
    assert!(context.engines.gpu.is_some());
    assert!(context.require_tools().is_ok());
}

#[test]
fn missing_ffmpeg_and_ffprobe_are_named_separately() {
    let tools = tools(&[]);
    let launcher = FakeLauncher::default();
    let no_ffmpeg = Host {
        ffmpeg: None,
        ..host()
    };
    let error = assemble_in(tools.dir.path(), &launcher, no_ffmpeg)
        .require_tools()
        .unwrap_err();
    assert_eq!(error.code(), code::FFMPEG_MISSING);
    assert!(error.to_string().starts_with("ffmpeg "));

    let no_ffprobe = Host {
        ffprobe: None,
        ..host()
    };
    let error = assemble_in(tools.dir.path(), &launcher, no_ffprobe)
        .require_tools()
        .unwrap_err();
    assert_eq!(error.code(), code::FFMPEG_MISSING);
    assert!(error.to_string().starts_with("ffprobe "));
}

#[test]
fn a_tools_folder_with_non_latin_characters_is_refused_before_anything_else() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("инструменты");
    let launcher = FakeLauncher::default();
    let no_ffmpeg = Host {
        ffmpeg: None,
        ..host()
    };
    let context = assemble_in(&root, &launcher, no_ffmpeg);
    let error = context.require_tools().unwrap_err();
    assert_eq!(error.code(), code::NON_ASCII_TOOLS);
}

#[test]
fn a_folder_that_cannot_be_resolved_is_an_empty_machine_with_the_built_in_catalog() {
    let launcher = FakeLauncher::default();
    let context = Context::assemble(
        &launcher,
        ToolsLayout::new(PathBuf::new()),
        ToolsDirSource::Default,
        host(),
    );
    assert!(context.engines.gpu.is_none() && context.engines.cpu.is_none());
    assert!(context.facts.is_empty());
    assert!(!context.catalog.models.is_empty());
    assert!(
        context
            .catalog
            .models
            .iter()
            .all(|model| { model.layer == CatalogLayer::BuiltIn })
    );
    assert_eq!(
        context.require_tools().unwrap_err().code(),
        code::ENGINE_MISSING
    );
}

#[test]
fn the_model_environment_chooses_only_an_installed_compatible_model() {
    let tools = tools(&["gigaam"]);
    let launcher = FakeLauncher::default();
    let context = assemble_in(tools.dir.path(), &launcher, host());
    let model = context
        .model_env()
        .choose("ru", None, &BTreeMap::new())
        .unwrap();
    assert_eq!(model.entry.id, "gigaam");

    let error = context
        .model_env()
        .choose("en", Some("cohere"), &BTreeMap::new())
        .unwrap_err();
    assert_eq!(error.code(), code::MODEL_NOT_INSTALLED);
}

#[test]
fn without_a_working_engine_no_model_is_chosen() {
    let tools = tools(&["gigaam"]);
    std::fs::remove_dir_all(tools.dir.path().join("crispasr-vulkan")).unwrap();
    std::fs::remove_dir_all(tools.dir.path().join("crispasr-cpu")).unwrap();
    let launcher = FakeLauncher::default();
    let context = assemble_in(tools.dir.path(), &launcher, host());
    let error = context
        .model_env()
        .choose("ru", None, &BTreeMap::new())
        .unwrap_err();
    assert_eq!(error.code(), code::NO_MODEL_FOR_LANGUAGE);
}

#[test]
fn host_detection_never_reports_zero_cpus() {
    let layout = ToolsLayout::new(PathBuf::from("nowhere"));
    assert!(Host::detect(&layout).logical_cpus >= 1);
}
