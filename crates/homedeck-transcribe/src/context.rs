use std::path::{Path, PathBuf};

use crate::choice::{EngineFacts, ModelEnv};
use crate::engine::{EngineSet, cached_engine_info, find_engine};
use crate::layout::{ToolsLayout, resolve_tools_dir_from_env};
use crate::model::{Catalog, CatalogLayer, EngineBuild, ToolsDirSource};
use crate::process::Launcher;
use crate::tools::{find_browser_on_this_machine, find_media_tool, host_memory};
use crate::{Result, TranscribeError, catalog};

/// What this machine offers, read once at the start of a run, a plan or a comparison.
pub(crate) struct Host {
    pub(crate) ffmpeg: Option<PathBuf>,
    pub(crate) ffprobe: Option<PathBuf>,
    pub(crate) browser: Option<PathBuf>,
    pub(crate) logical_cpus: u32,
    pub(crate) total_memory: Option<u64>,
    pub(crate) available_memory: Option<u64>,
}

impl Host {
    pub(crate) fn detect(layout: &ToolsLayout) -> Self {
        let (total_memory, available_memory) = host_memory();
        Self {
            ffmpeg: find_media_tool(layout, "ffmpeg"),
            ffprobe: find_media_tool(layout, "ffprobe"),
            browser: find_browser_on_this_machine(),
            logical_cpus: homedeck_system::logical_cpus().max(1),
            total_memory,
            available_memory,
        }
    }
}

pub(crate) struct Context<'a> {
    pub(crate) launcher: &'a dyn Launcher,
    pub(crate) layout: ToolsLayout,
    pub(crate) source: ToolsDirSource,
    pub(crate) catalog: Catalog,
    pub(crate) engines: EngineSet,
    pub(crate) facts: Vec<EngineFacts>,
    pub(crate) host: Host,
}

impl<'a> Context<'a> {
    /// The tools folder as the settings and environment name it, with everything found in
    /// it. Nothing is refused here; each caller checks what it needs.
    pub(crate) fn detect(launcher: &'a dyn Launcher, setting: Option<&Path>) -> Result<Self> {
        let (root, source) = resolve_tools_dir_from_env(setting)
            .ok_or_else(|| TranscribeError::EngineMissing(PathBuf::new()))?;
        let layout = ToolsLayout::new(root);
        let host = Host::detect(&layout);
        Ok(Self::assemble(launcher, layout, source, host))
    }

    /// [`Self::detect`] for a caller that has to describe a machine with no tools folder
    /// at all: an unresolvable folder is an empty one that finds nothing.
    pub(crate) fn detect_or_empty(launcher: &'a dyn Launcher, setting: Option<&Path>) -> Self {
        let (root, source) = resolve_tools_dir_from_env(setting)
            .unwrap_or_else(|| (PathBuf::new(), ToolsDirSource::Default));
        let layout = ToolsLayout::new(root);
        let host = Host::detect(&layout);
        Self::assemble(launcher, layout, source, host)
    }

    pub(crate) fn assemble(
        launcher: &'a dyn Launcher,
        layout: ToolsLayout,
        source: ToolsDirSource,
        host: Host,
    ) -> Self {
        let unresolved = layout.root().as_os_str().is_empty();
        let catalog = if unresolved {
            catalog::merge(
                vec![(CatalogLayer::BuiltIn, catalog::built_in())],
                Vec::new(),
            )
        } else {
            catalog::load(&layout)
        };
        let find = |build| {
            (!unresolved)
                .then(|| find_engine(&layout, &catalog, build))
                .flatten()
        };
        let gpu = find(EngineBuild::Gpu);
        let cpu = find(EngineBuild::Cpu);
        let facts = [gpu.as_ref(), cpu.as_ref()]
            .into_iter()
            .flatten()
            .map(|engine| {
                let info = cached_engine_info(launcher, &engine.executable, &engine.args)
                    .unwrap_or_default();
                EngineFacts {
                    build: engine.build,
                    version: info.version.or_else(|| engine.version_hint.clone()),
                    backends: info.backends,
                }
            })
            .collect();
        Self {
            launcher,
            layout,
            source,
            catalog,
            engines: EngineSet { gpu, cpu },
            facts,
            host,
        }
    }

    pub(crate) fn model_env(&self) -> ModelEnv<'_> {
        ModelEnv {
            layout: &self.layout,
            catalog: &self.catalog,
            engines: &self.facts,
        }
    }

    /// The tools folder is usable (plain ASCII), an engine can be found, and ffmpeg and
    /// ffprobe are there.
    pub(crate) fn require_tools(&self) -> Result<(&Path, &Path)> {
        if !self.layout.is_ascii() {
            return Err(TranscribeError::NonAsciiTools(
                self.layout.root().to_path_buf(),
            ));
        }
        if self.engines.gpu.is_none() && self.engines.cpu.is_none() {
            return Err(TranscribeError::EngineMissing(
                self.layout.root().to_path_buf(),
            ));
        }
        let ffmpeg = self
            .host
            .ffmpeg
            .as_deref()
            .ok_or(TranscribeError::FfmpegMissing("ffmpeg"))?;
        let ffprobe = self
            .host
            .ffprobe
            .as_deref()
            .ok_or(TranscribeError::FfmpegMissing("ffprobe"))?;
        Ok((ffmpeg, ffprobe))
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use crate::testing::FakeLauncher;

    pub(crate) struct Tools {
        pub(crate) dir: tempfile::TempDir,
    }

    /// A tools folder holding the legacy layout, every model file and both companions.
    pub(crate) fn tools(models: &[&str]) -> Tools {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let name = if cfg!(windows) {
            "crispasr.exe"
        } else {
            "crispasr"
        };
        for build in ["crispasr-vulkan", "crispasr-cpu"] {
            let folder = root.join(build).join("x");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(name), b"").unwrap();
        }
        let layout = ToolsLayout::new(root);
        std::fs::create_dir_all(layout.models_dir()).unwrap();
        let catalog = catalog::load(&layout);
        for id in models {
            let file = &catalog.model(id).unwrap().entry.source.file;
            std::fs::write(layout.model_file(file), b"").unwrap();
        }
        for companion in &catalog.companions {
            std::fs::write(layout.model_file(&companion.entry.source.file), b"").unwrap();
        }
        Tools { dir }
    }

    pub(crate) fn host() -> Host {
        Host {
            ffmpeg: Some(PathBuf::from("ffmpeg")),
            ffprobe: Some(PathBuf::from("ffprobe")),
            browser: Some(PathBuf::from("browser")),
            logical_cpus: 8,
            total_memory: Some(64 << 30),
            available_memory: Some(32 << 30),
        }
    }

    pub(crate) fn context<'a>(tools: &Tools, launcher: &'a FakeLauncher) -> Context<'a> {
        Context::assemble(
            launcher,
            ToolsLayout::new(tools.dir.path()),
            ToolsDirSource::Setting,
            host(),
        )
    }
}

#[cfg(test)]
mod tests;
