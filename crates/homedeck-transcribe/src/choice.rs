use std::collections::BTreeMap;

use crate::engine::version_at_least;
use crate::layout::ToolsLayout;
use crate::model::{Catalog, CatalogModel, EngineBuild};
use crate::{Result, TranscribeError};

pub(crate) mod problem {
    pub(crate) const NOT_INSTALLED: &str = "not_installed";
    pub(crate) const ENGINE_MISSING: &str = "engine_missing";
    pub(crate) const BACKEND_UNKNOWN: &str = "backend_unknown";
    pub(crate) const ENGINE_TOO_OLD: &str = "engine_too_old";
}

/// What an installed engine build says about itself, as far as model choice cares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EngineFacts {
    pub(crate) build: EngineBuild,
    pub(crate) version: Option<String>,
    pub(crate) backends: Vec<String>,
}

/// The catalog seen from this machine: which model files exist and which installed
/// engines can run them.
pub(crate) struct ModelEnv<'a> {
    pub(crate) layout: &'a ToolsLayout,
    pub(crate) catalog: &'a Catalog,
    pub(crate) engines: &'a [EngineFacts],
}

impl<'a> ModelEnv<'a> {
    /// Why the model cannot be used right now, as a stable code, or `None` when it can.
    pub(crate) fn problem(&self, model: &CatalogModel) -> Option<&'static str> {
        if !self.layout.model_file(&model.entry.source.file).is_file() {
            return Some(problem::NOT_INSTALLED);
        }
        if self.engines.is_empty() {
            return Some(problem::ENGINE_MISSING);
        }
        let listing: Vec<&EngineFacts> = self
            .engines
            .iter()
            .filter(|engine| {
                engine
                    .backends
                    .iter()
                    .any(|backend| backend == &model.entry.engine_backend)
            })
            .collect();
        if listing.is_empty() {
            return Some(problem::BACKEND_UNKNOWN);
        }
        let minimum = model.entry.min_engine.as_deref();
        let new_enough = listing
            .iter()
            .any(|engine| match (minimum, engine.version.as_deref()) {
                (Some(minimum), Some(version)) => version_at_least(version, minimum),
                _ => true,
            });
        (!new_enough).then_some(problem::ENGINE_TOO_OLD)
    }

    fn usable(&self, model: &CatalogModel, language: &str) -> bool {
        speaks(model, language) && self.problem(model).is_none()
    }

    /// One model for one language: the explicit id, else the person's preference, else the
    /// catalog's preference list, else the fallback order — the first that speaks the
    /// language, is installed and runs on the installed engine.
    pub(crate) fn choose(
        &self,
        language: &str,
        explicit: Option<&str>,
        preferences: &BTreeMap<String, String>,
    ) -> Result<&'a CatalogModel> {
        if let Some(id) = explicit {
            return self.explicit(id, language);
        }
        let by_id = |id: &String| self.catalog.model(id);
        let preferred = preferences
            .get(language)
            .into_iter()
            .filter_map(by_id)
            .find(|model| self.usable(model, language));
        let listed = || {
            self.catalog
                .preferences
                .get(language)
                .into_iter()
                .flatten()
                .filter_map(by_id)
                .find(|model| self.usable(model, language))
        };
        let fallback = || {
            self.catalog
                .fallback_order
                .iter()
                .filter_map(by_id)
                .find(|model| self.usable(model, language))
        };
        preferred
            .or_else(listed)
            .or_else(fallback)
            .ok_or_else(|| TranscribeError::NoModelForLanguage(language.to_string()))
    }

    fn explicit(&self, id: &str, language: &str) -> Result<&'a CatalogModel> {
        let model = self
            .catalog
            .model(id)
            .ok_or_else(|| TranscribeError::UnknownModel(id.to_string()))?;
        if !speaks(model, language) {
            return Err(TranscribeError::ModelNoLanguage {
                model: model.entry.title.clone(),
                language: language.to_string(),
            });
        }
        match self.problem(model) {
            None => Ok(model),
            Some(problem::NOT_INSTALLED) => Err(TranscribeError::ModelNotInstalled(
                self.layout.model_file(&model.entry.source.file),
            )),
            Some(reason) => Err(TranscribeError::ModelIncompatible {
                model: model.entry.title.clone(),
                reason: reason.to_string(),
            }),
        }
    }
}

pub(crate) fn speaks(model: &CatalogModel, language: &str) -> bool {
    model
        .entry
        .languages
        .as_ref()
        .is_none_or(|languages| languages.iter().any(|spoken| spoken == language))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog;
    use crate::model::EngineBuild;

    struct Fixture {
        _dir: tempfile::TempDir,
        layout: ToolsLayout,
        catalog: Catalog,
    }

    fn fixture(installed: &[&str]) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let layout = ToolsLayout::new(dir.path());
        std::fs::create_dir_all(layout.models_dir()).unwrap();
        let catalog = catalog::load(&layout);
        for id in installed {
            let file = &catalog.model(id).unwrap().entry.source.file;
            std::fs::write(layout.model_file(file), b"").unwrap();
        }
        Fixture {
            _dir: dir,
            layout,
            catalog,
        }
    }

    fn engine(backends: &[&str], version: &str) -> EngineFacts {
        EngineFacts {
            build: EngineBuild::Gpu,
            version: Some(version.to_string()),
            backends: backends.iter().map(|name| name.to_string()).collect(),
        }
    }

    fn choose(
        fixture: &Fixture,
        engines: &[EngineFacts],
        language: &str,
        explicit: Option<&str>,
        preferences: &[(&str, &str)],
    ) -> Result<String> {
        let env = ModelEnv {
            layout: &fixture.layout,
            catalog: &fixture.catalog,
            engines,
        };
        let preferences = preferences
            .iter()
            .map(|(language, id)| (language.to_string(), id.to_string()))
            .collect();
        env.choose(language, explicit, &preferences)
            .map(|model| model.entry.id.clone())
    }

    const ALL: [&str; 3] = ["gigaam", "cohere_v2", "whisper"];

    #[test]
    fn the_catalog_preference_picks_the_first_usable_model() {
        let fixture = fixture(&["gigaam", "cohere", "whisper"]);
        let engines = [engine(&ALL, "0.8.58")];
        assert_eq!(
            choose(&fixture, &engines, "ru", None, &[]).unwrap(),
            "gigaam"
        );
        assert_eq!(
            choose(&fixture, &engines, "en", None, &[]).unwrap(),
            "cohere"
        );
    }

    #[test]
    fn a_missing_file_or_backend_skips_to_the_next() {
        let fixture = fixture(&["gigaam", "whisper"]);
        let engines = [engine(&ALL, "0.8.58")];
        assert_eq!(
            choose(&fixture, &engines, "en", None, &[]).unwrap(),
            "gigaam"
        );
        let engines = [engine(&["whisper"], "0.8.58")];
        assert_eq!(
            choose(&fixture, &engines, "ru", None, &[]).unwrap(),
            "whisper"
        );
    }

    #[test]
    fn the_persons_preference_outranks_the_catalog_when_usable() {
        let fixture = fixture(&["gigaam", "cohere", "whisper"]);
        let engines = [engine(&ALL, "0.8.58")];
        assert_eq!(
            choose(&fixture, &engines, "ru", None, &[("ru", "whisper")]).unwrap(),
            "whisper"
        );
        let unusable = [("ru", "cohere")];
        assert_eq!(
            choose(&fixture, &engines, "ru", None, &unusable).unwrap(),
            "gigaam"
        );
        assert_eq!(
            choose(&fixture, &engines, "ru", None, &[("ru", "not-a-model")]).unwrap(),
            "gigaam"
        );
    }

    #[test]
    fn a_language_without_a_preference_uses_the_fallback_order() {
        let fixture = fixture(&["gigaam", "cohere", "whisper"]);
        let engines = [engine(&ALL, "0.8.58")];
        assert_eq!(
            choose(&fixture, &engines, "it", None, &[]).unwrap(),
            "gigaam"
        );
        assert_eq!(
            choose(&fixture, &engines, "ja", None, &[]).unwrap(),
            "cohere"
        );
        assert_eq!(
            choose(&fixture, &engines, "sw", None, &[]).unwrap(),
            "whisper"
        );
    }

    #[test]
    fn nothing_usable_is_an_error_naming_the_language() {
        let fixture = fixture(&[]);
        let engines = [engine(&ALL, "0.8.58")];
        let error = choose(&fixture, &engines, "ru", None, &[]).unwrap_err();
        assert!(matches!(error, TranscribeError::NoModelForLanguage(language) if language == "ru"));
    }

    #[test]
    fn an_explicit_model_gets_the_matching_error() {
        let fixture = fixture(&["gigaam"]);
        let engines = [engine(&ALL, "0.8.58")];
        assert_eq!(
            choose(&fixture, &engines, "ru", Some("gigaam"), &[]).unwrap(),
            "gigaam"
        );
        assert!(matches!(
            choose(&fixture, &engines, "ru", Some("nope"), &[]),
            Err(TranscribeError::UnknownModel(_))
        ));
        assert!(matches!(
            choose(&fixture, &engines, "ja", Some("gigaam"), &[]),
            Err(TranscribeError::ModelNoLanguage { .. })
        ));
        assert!(matches!(
            choose(&fixture, &engines, "en", Some("cohere"), &[]),
            Err(TranscribeError::ModelNotInstalled(_))
        ));
        let engines = [engine(&["whisper"], "0.8.58")];
        assert!(matches!(
            choose(&fixture, &engines, "ru", Some("gigaam"), &[]),
            Err(TranscribeError::ModelIncompatible { .. })
        ));
    }

    fn problem_of(fixture: &Fixture, engines: &[EngineFacts], id: &str) -> Option<&'static str> {
        let env = ModelEnv {
            layout: &fixture.layout,
            catalog: &fixture.catalog,
            engines,
        };
        env.problem(fixture.catalog.model(id).unwrap())
    }

    #[test]
    fn problems_have_stable_codes_in_order() {
        let fixture = fixture(&["gigaam"]);
        assert_eq!(problem_of(&fixture, &[], "gigaam"), Some("engine_missing"));
        assert_eq!(problem_of(&fixture, &[], "cohere"), Some("not_installed"));
        let silent = [engine(&["whisper"], "0.8.58")];
        assert_eq!(
            problem_of(&fixture, &silent, "gigaam"),
            Some("backend_unknown")
        );
        let good = [engine(&ALL, "0.8.58")];
        assert_eq!(problem_of(&fixture, &good, "gigaam"), None);
    }

    #[test]
    fn an_old_engine_is_refused_by_min_engine() {
        let mut fixture = fixture(&["gigaam"]);
        fixture
            .catalog
            .models
            .iter_mut()
            .find(|model| model.entry.id == "gigaam")
            .unwrap()
            .entry
            .min_engine = Some("0.9.0".to_string());
        let gigaam = fixture.catalog.model("gigaam").unwrap();
        let engines = [engine(&ALL, "0.8.58")];
        let env = ModelEnv {
            layout: &fixture.layout,
            catalog: &fixture.catalog,
            engines: &engines,
        };
        assert_eq!(env.problem(gigaam), Some("engine_too_old"));
    }
}
