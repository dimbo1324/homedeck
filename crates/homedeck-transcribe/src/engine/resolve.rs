use std::path::PathBuf;

use homedeck_core::relative_from_stored;
use walkdir::WalkDir;

use crate::catalog::{assets_for, current_platform};
use crate::layout::ToolsLayout;
use crate::model::{Catalog, EngineAsset, EngineBuild};

const LEGACY_SEARCH_DEPTH: usize = 2;

/// An engine build that can be started: its executable and the arguments every call of
/// this build needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedEngine {
    pub build: EngineBuild,
    pub executable: PathBuf,
    pub args: Vec<String>,
    /// Installed by the updater, as opposed to a folder set up by hand.
    pub managed: bool,
    pub version_hint: Option<String>,
}

/// The build's executable: the installed one the install state names, else a folder laid
/// out by hand (`crispasr-vulkan/…` for the GPU, `crispasr-cpu/…` for the CPU, two levels
/// deep), else `None`. Where the catalog publishes one asset for both builds (macOS on
/// Apple silicon) the CPU build is the GPU executable run with the CPU asset's arguments.
pub fn find_engine(
    layout: &ToolsLayout,
    catalog: &Catalog,
    build: EngineBuild,
) -> Option<ResolvedEngine> {
    let assets = platform_assets(catalog);
    let own = assets.iter().find(|asset| asset.build == build).copied();
    if build == EngineBuild::Cpu
        && let (Some(cpu), Some(gpu)) = (
            own,
            assets
                .iter()
                .find(|asset| asset.build == EngineBuild::Gpu)
                .copied(),
        )
        && cpu.asset == gpu.asset
    {
        let shared = find_own(layout, EngineBuild::Gpu, gpu.args.as_slice())?;
        return Some(ResolvedEngine {
            build,
            args: cpu.args.clone(),
            ..shared
        });
    }
    let args = own.map(|asset| asset.args.clone()).unwrap_or_default();
    find_own(layout, build, &args)
}

fn platform_assets(catalog: &Catalog) -> Vec<&EngineAsset> {
    match (catalog.engine.as_ref(), current_platform()) {
        (Some(source), Some((os, arch))) => assets_for(source, os, arch),
        _ => Vec::new(),
    }
}

fn find_own(layout: &ToolsLayout, build: EngineBuild, args: &[String]) -> Option<ResolvedEngine> {
    if let Some((executable, version)) = installed(layout, build) {
        return Some(ResolvedEngine {
            build,
            executable,
            args: args.to_vec(),
            managed: true,
            version_hint: Some(version),
        });
    }
    legacy(layout, build).map(|executable| ResolvedEngine {
        build,
        executable,
        args: args.to_vec(),
        managed: false,
        version_hint: None,
    })
}

fn installed(layout: &ToolsLayout, build: EngineBuild) -> Option<(PathBuf, String)> {
    let state = layout.read_install_state().ok()?;
    let version = state.current.get(&build)?;
    let engine = state
        .engines
        .iter()
        .find(|engine| engine.build == build && &engine.version == version)?;
    let executable = relative_from_stored(&engine.executable).ok()?;
    let dir = relative_from_stored(&engine.dir).ok();
    let candidates = std::iter::once(layout.root().join(&executable))
        .chain(dir.map(|dir| layout.root().join(dir).join(&executable)));
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .map(|path| (path, version.clone()))
}

fn legacy(layout: &ToolsLayout, build: EngineBuild) -> Option<PathBuf> {
    let folder = match build {
        EngineBuild::Gpu => "crispasr-vulkan",
        EngineBuild::Cpu => "crispasr-cpu",
    };
    let root = layout.root().join(folder);
    let name = executable_name();
    WalkDir::new(&root)
        .follow_links(false)
        .min_depth(1)
        .max_depth(LEGACY_SEARCH_DEPTH)
        .sort_by_file_name()
        .into_iter()
        .filter_map(|entry| entry.ok())
        .find(|entry| entry.file_type().is_file() && entry.file_name() == name)
        .map(|entry| entry.into_path())
}

fn executable_name() -> &'static str {
    if cfg!(windows) {
        "crispasr.exe"
    } else {
        "crispasr"
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::catalog;
    use crate::model::{InstallState, InstalledEngine};

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"").unwrap();
    }

    fn built_in_catalog(layout: &ToolsLayout) -> Catalog {
        catalog::load(layout)
    }

    #[test]
    fn the_legacy_layout_is_found_for_each_build() {
        let dir = tempfile::tempdir().unwrap();
        let layout = ToolsLayout::new(dir.path());
        let name = executable_name();
        touch(&dir.path().join("crispasr-vulkan/crispasr-x/").join(name));
        touch(&dir.path().join("crispasr-cpu/crispasr-y/").join(name));
        let catalog = built_in_catalog(&layout);
        let gpu = find_engine(&layout, &catalog, EngineBuild::Gpu).unwrap();
        assert!(gpu.executable.to_string_lossy().contains("crispasr-vulkan"));
        assert!(!gpu.managed);
        if current_platform()
            != Some((
                crate::model::TargetOs::Macos,
                crate::model::TargetArch::Aarch64,
            ))
        {
            let cpu = find_engine(&layout, &catalog, EngineBuild::Cpu).unwrap();
            assert!(cpu.executable.to_string_lossy().contains("crispasr-cpu"));
        }
    }

    #[test]
    fn nothing_installed_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let layout = ToolsLayout::new(dir.path());
        let catalog = built_in_catalog(&layout);
        assert!(find_engine(&layout, &catalog, EngineBuild::Gpu).is_none());
    }

    #[test]
    fn the_install_state_wins_over_the_legacy_layout() {
        let dir = tempfile::tempdir().unwrap();
        let layout = ToolsLayout::new(dir.path());
        let name = executable_name();
        touch(&dir.path().join("crispasr-vulkan/crispasr-x/").join(name));
        touch(&dir.path().join("engines/gpu-0.9.0/bin").join(name));
        let mut state = InstallState::default();
        state.current.insert(EngineBuild::Gpu, "0.9.0".to_string());
        state.engines.push(InstalledEngine {
            build: EngineBuild::Gpu,
            version: "0.9.0".to_string(),
            dir: "engines/gpu-0.9.0".to_string(),
            executable: format!("engines/gpu-0.9.0/bin/{name}"),
            archive_sha256: "00".repeat(32),
            installed_utc: "2026-12-10T00:00:00Z".to_string(),
        });
        layout.write_install_state(&state).unwrap();
        let catalog = built_in_catalog(&layout);
        let gpu = find_engine(&layout, &catalog, EngineBuild::Gpu).unwrap();
        assert!(gpu.managed);
        assert_eq!(gpu.version_hint.as_deref(), Some("0.9.0"));
        assert!(gpu.executable.to_string_lossy().contains("gpu-0.9.0"));
    }

    #[test]
    fn an_installed_engine_whose_file_is_gone_falls_back_and_an_escaping_path_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let layout = ToolsLayout::new(dir.path());
        let mut state = InstallState::default();
        state.current.insert(EngineBuild::Gpu, "0.9.0".to_string());
        state.engines.push(InstalledEngine {
            build: EngineBuild::Gpu,
            version: "0.9.0".to_string(),
            dir: "engines/x".to_string(),
            executable: "../outside/crispasr".to_string(),
            archive_sha256: "00".repeat(32),
            installed_utc: "2026-12-10T00:00:00Z".to_string(),
        });
        layout.write_install_state(&state).unwrap();
        let catalog = built_in_catalog(&layout);
        assert!(find_engine(&layout, &catalog, EngineBuild::Gpu).is_none());
    }

    #[test]
    fn one_asset_for_both_builds_makes_the_cpu_build_the_gpu_executable_with_extra_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let layout = ToolsLayout::new(dir.path());
        let name = executable_name();
        touch(&dir.path().join("crispasr-vulkan/x").join(name));
        let mut catalog = built_in_catalog(&layout);
        let Some((os, arch)) = current_platform() else {
            return;
        };
        let source = catalog.engine.as_mut().unwrap();
        source
            .assets
            .retain(|asset| !(asset.os == os && asset.arch == arch));
        for build in [EngineBuild::Gpu, EngineBuild::Cpu] {
            source.assets.push(EngineAsset {
                os,
                arch,
                build,
                asset: "shared.tar.gz".to_string(),
                executable: name.to_string(),
                args: if build == EngineBuild::Cpu {
                    vec!["--gpu-backend".to_string(), "cpu".to_string()]
                } else {
                    Vec::new()
                },
            });
        }
        let cpu = find_engine(&layout, &catalog, EngineBuild::Cpu).unwrap();
        assert!(cpu.executable.to_string_lossy().contains("crispasr-vulkan"));
        assert_eq!(cpu.args, ["--gpu-backend", "cpu"]);
        assert_eq!(cpu.build, EngineBuild::Cpu);
    }
}
