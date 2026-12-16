//! `import-chatimport`: the preview of what would be taken over from the Python ChatImport,
//! and with `--yes` the import itself. ChatImport's session is never read (guide §14.3).

use homedeck_telegram::import::{ImportPlan, apply_import, default_source_dir, plan_import};
use homedeck_telegram::{paths as telegram_paths, settings as telegram_settings};
use serde::Serialize;

use super::paths;
use crate::cli::TelegramImportArgs;
use crate::error::{CliError, Result};
use crate::exit::Outcome;
use crate::output::{self, Format};

#[derive(Serialize)]
struct SkippedLine {
    key: String,
    reason: String,
}

#[derive(Serialize)]
struct ImportReport {
    source: String,
    applied: bool,
    imported: Vec<String>,
    skipped: Vec<SkippedLine>,
    api_hash: bool,
    library: Option<String>,
    library_entries: usize,
    library_kept: bool,
    archive_root: Option<String>,
}

fn report(plan: &ImportPlan, applied: bool) -> ImportReport {
    ImportReport {
        source: plan.source.display().to_string(),
        applied,
        imported: plan.imported.clone(),
        skipped: plan
            .skipped
            .iter()
            .map(|skip| SkippedLine {
                key: skip.key.clone(),
                reason: skip.reason.clone(),
            })
            .collect(),
        api_hash: plan.api_hash.is_some(),
        library: plan
            .library
            .as_ref()
            .map(|library| library.path.display().to_string()),
        library_entries: plan.library.as_ref().map_or(0, |library| library.entries),
        library_kept: plan
            .library
            .as_ref()
            .is_some_and(|library| library.kept_existing),
        archive_root: plan
            .archive_root
            .as_ref()
            .map(|root| root.display().to_string()),
    }
}

fn print(report: &ImportReport) {
    output::line(format!("From {}:", report.source));
    output::line(format!(
        "  settings taken over: {}",
        report.imported.join(", ")
    ));
    if report.api_hash {
        output::line("  api_hash: goes into the system's credential store");
    }
    match (&report.library, report.library_kept) {
        (Some(path), false) => output::line(format!(
            "  library: {path} ({} chat(s)) is copied",
            report.library_entries
        )),
        (Some(path), true) => output::line(format!(
            "  library: {path} is not copied, homedeck already has one"
        )),
        (None, _) => output::line("  library: none found"),
    }
    if let Some(root) = &report.archive_root {
        output::line(format!("  archive: {root}"));
    }
    for skip in &report.skipped {
        output::line(format!("  left out: {} ({})", skip.key, skip.reason));
    }
    output::line(
        "  ChatImport's session is not taken: sign in again with `homedeck telegram login`.",
    );
    if report.applied {
        output::line("Imported.");
    } else {
        output::line("Nothing was written. Add --yes to import.");
    }
}

pub(super) fn import(args: &TelegramImportArgs, format: Format) -> Result<Outcome> {
    let paths = paths()?;
    let source = args
        .config_dir
        .clone()
        .or_else(default_source_dir)
        .ok_or_else(|| {
            CliError::message("ChatImport's folder is unknown here; name it with --config-dir")
        })?;
    let plan = plan_import(
        &source,
        &telegram_settings::load(&paths),
        &telegram_paths::library_path(&paths),
    )
    .map_err(CliError::from_display)?;
    if args.yes {
        apply_import(&paths, &plan).map_err(CliError::from_display)?;
    }
    let report = report(&plan, args.yes);
    if format.is_json() {
        output::emit_json("telegram_import_chatimport", &report)?;
    } else {
        print(&report);
    }
    Ok(Outcome::Success)
}
