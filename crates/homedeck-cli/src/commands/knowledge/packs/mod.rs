//! `homedeck knowledge packs`: slices of the archive kept apart, carried away and searched on
//! their own. What changes the live archive (`move-out`, `merge-back`) holds its lock and says
//! so when the window has it; what deletes (`move-out`, `remove`, `export --remove`) shows what
//! it would do until `--yes`.

mod transfer;

use std::fs;
use std::path::{Path, PathBuf};

use homedeck_chats::layout::packs_dir;
use homedeck_chats::selector::scan_archive;
use homedeck_core::AppPaths;
use homedeck_knowledge::packs::{
    PackManifest, PackRegistry, PackSelection, create_pack, pack_dir, read_manifest, valid_pack_id,
    verify_pack,
};
use homedeck_tokens::format_bytes;
use serde::Serialize;

use super::index::now;
use super::printable;
use crate::cli::{
    ArchiveArgs, PacksArgs, PacksCommand, PacksCreateArgs, PacksIdArgs, PacksMountArgs,
    PacksRemoveArgs,
};
use crate::commands::telegram::{paths, resolve_archive};
use crate::error::{CliError, Result};
use crate::exit::Outcome;
use crate::output::{self, Format};

pub(super) fn run(args: &PacksArgs, format: Format) -> Result<Outcome> {
    match &args.command {
        PacksCommand::List(args) => list(args, format),
        PacksCommand::Create(args) => create(args, format),
        PacksCommand::MoveOut(args) => transfer::move_out(args, format),
        PacksCommand::Export(args) => transfer::export(args, format),
        PacksCommand::Import(args) => transfer::import(args, format),
        PacksCommand::Verify(args) => verify(args, format),
        PacksCommand::Mount(args) => mount(args, format),
        PacksCommand::Unmount(args) => unmount(args, format),
        PacksCommand::MergeBack(args) => transfer::merge(args, format),
        PacksCommand::Remove(args) => remove(args, format),
    }
}

/// Where the packs of the archive live.
pub(super) struct Place {
    pub(super) root: PathBuf,
    pub(super) packs: PathBuf,
}

pub(super) fn place(archive: &ArchiveArgs, for_writing: bool) -> Result<Place> {
    let active = resolve_archive(&paths()?, archive.archive.as_deref(), for_writing)?;
    Ok(Place {
        packs: packs_dir(&active.root),
        root: active.root,
    })
}

pub(super) fn registry() -> Result<(PackRegistry, AppPaths)> {
    let paths = paths()?;
    let registry = PackRegistry::open(paths.settings_dir()).map_err(CliError::from_display)?;
    Ok((registry, paths))
}

/// The folder of a pack: the one it is mounted from, else the one beside the archive.
pub(super) fn find_pack(registry: &PackRegistry, packs: &Path, id: &str) -> Result<PathBuf> {
    if !valid_pack_id(id) {
        return Err(CliError::message(format!(
            "{id:?} is not a pack id; see `homedeck knowledge packs list`"
        )));
    }
    if let Some(mounted) = registry.mounted().into_iter().find(|pack| pack.id == id) {
        return Ok(mounted.path);
    }
    let local = pack_dir(packs, id).map_err(CliError::from_display)?;
    if local.is_dir() {
        Ok(local)
    } else {
        Err(CliError::message(format!("there is no pack {id}")))
    }
}

#[derive(Serialize)]
pub(super) struct PackLine {
    pub(super) id: String,
    title: String,
    path: String,
    mounted: bool,
    chats: usize,
    records: u64,
    bytes: u64,
    since: String,
    until: String,
}

pub(super) fn pack_line(manifest: &PackManifest, path: &Path, mounted: bool) -> PackLine {
    PackLine {
        id: manifest.id.clone(),
        title: manifest.title.clone(),
        path: path.display().to_string(),
        mounted,
        chats: manifest.chats.len(),
        records: manifest.records,
        bytes: manifest.bytes,
        since: manifest.since.format_z(),
        until: manifest.until.format_z(),
    }
}

pub(super) fn print_pack(line: &PackLine) {
    output::line(format!(
        "{}  {}{}  {} record(s), {}, {} chat(s)",
        line.id,
        printable(&line.title),
        if line.mounted { "  (mounted)" } else { "" },
        line.records,
        format_bytes(line.bytes),
        line.chats
    ));
}

#[derive(Serialize)]
struct PacksPayload {
    packs: Vec<PackLine>,
}

#[derive(Serialize)]
pub(super) struct PackPayload {
    pub(super) pack: PackLine,
}

fn list(args: &ArchiveArgs, format: Format) -> Result<Outcome> {
    let (registry, _) = registry()?;
    let mounted = registry.mounted();
    let mut lines: Vec<PackLine> = Vec::new();
    if let Ok(place) = place(args, false)
        && let Ok(entries) = fs::read_dir(&place.packs)
    {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !valid_pack_id(&name) || !entry.path().is_dir() {
                continue;
            }
            match read_manifest(&entry.path()) {
                Ok(manifest) => {
                    let is_mounted = mounted.iter().any(|pack| pack.id == manifest.id);
                    lines.push(pack_line(&manifest, &entry.path(), is_mounted));
                }
                Err(error) => {
                    output::note(format!("warning: {name} is not a usable pack: {error}"))
                }
            }
        }
    }
    for pack in &mounted {
        if lines.iter().any(|line| line.id == pack.id) {
            continue;
        }
        match read_manifest(&pack.path) {
            Ok(manifest) => lines.push(pack_line(&manifest, &pack.path, true)),
            Err(error) => output::note(format!(
                "warning: the mounted pack {} is not readable at {}: {error}",
                pack.id,
                pack.path.display()
            )),
        }
    }
    lines.sort_by(|a, b| a.id.cmp(&b.id));
    if format.is_json() {
        output::emit_json("knowledge_packs_list", PacksPayload { packs: lines })?;
        return Ok(Outcome::Success);
    }
    for line in &lines {
        print_pack(line);
    }
    if lines.is_empty() {
        output::line("No packs.");
    }
    Ok(Outcome::Success)
}

pub(super) fn chat_ids(root: &Path, selectors: &[String]) -> Result<Vec<i64>> {
    let chats = scan_archive(root).map_err(CliError::from_display)?;
    selectors
        .iter()
        .map(|selector| {
            let found: Vec<i64> = chats
                .known
                .iter()
                .filter(|chat| chat.answers_to(selector))
                .map(|chat| chat.chat_id)
                .collect();
            match found[..] {
                [chat_id] => Ok(chat_id),
                [] => Err(CliError::message(format!(
                    "no chat of the archive is {selector:?}"
                ))),
                _ => Err(CliError::message(format!(
                    "{selector:?} names several chats; use the numeric chat id"
                ))),
            }
        })
        .collect()
}

fn create(args: &PacksCreateArgs, format: Format) -> Result<Outcome> {
    let place = place(&args.archive, true)?;
    let selection = PackSelection {
        chats: chat_ids(&place.root, &args.chat)?,
        since_month: args.since.clone(),
        until_month: args.until.clone(),
    };
    let manifest = create_pack(&place.root, &place.packs, &args.title, &selection, now())
        .map_err(CliError::from_display)?;
    let path = place.packs.join(&manifest.id);
    let line = pack_line(&manifest, &path, false);
    if format.is_json() {
        output::emit_json("knowledge_packs_create", PackPayload { pack: line })?;
    } else {
        output::line(format!("Made the pack {}.", manifest.id));
        print_pack(&line);
    }
    Ok(Outcome::Success)
}

#[derive(Serialize)]
struct VerifyPayload {
    id: String,
    clean: bool,
    matched: usize,
    changed: Vec<String>,
    missing: Vec<String>,
    unlisted: Vec<String>,
}

fn verify(args: &PacksIdArgs, format: Format) -> Result<Outcome> {
    let place = place(&args.archive, false)?;
    let (registry, _) = registry()?;
    let dir = find_pack(&registry, &place.packs, &args.id)?;
    read_manifest(&dir).map_err(CliError::from_display)?;
    let report = verify_pack(&dir).map_err(CliError::from_display)?;
    let payload = VerifyPayload {
        id: args.id.clone(),
        clean: report.is_clean(),
        matched: report.matched.len(),
        changed: report.changed,
        missing: report.missing,
        unlisted: report.unlisted,
    };
    if format.is_json() {
        output::emit_json("knowledge_packs_verify", &payload)?;
    } else {
        for (what, files) in [
            ("changed", &payload.changed),
            ("missing", &payload.missing),
            ("not listed", &payload.unlisted),
        ] {
            for file in files {
                output::line(format!("  {what}: {}", printable(file)));
            }
        }
        output::line(if payload.clean {
            format!("All {} file(s) match their checksums.", payload.matched)
        } else {
            format!("The pack {} does not match its checksums.", payload.id)
        });
    }
    Ok(if payload.clean {
        Outcome::Success
    } else {
        Outcome::Incomplete
    })
}

fn mount(args: &PacksMountArgs, format: Format) -> Result<Outcome> {
    let place = place(&args.archive, false)?;
    let (mut registry, _) = registry()?;
    let dir = match &args.path {
        Some(path) => path.clone(),
        None => find_pack(&registry, &place.packs, &args.id)?,
    };
    let mounted = registry.mount(&dir).map_err(CliError::from_display)?;
    if mounted.id != args.id {
        return Err(CliError::message(format!(
            "that folder holds the pack {}, not {}",
            mounted.id, args.id
        )));
    }
    registry.save().map_err(CliError::from_display)?;
    let manifest = read_manifest(&dir).map_err(CliError::from_display)?;
    let line = pack_line(&manifest, &dir, true);
    if format.is_json() {
        output::emit_json("knowledge_packs_mount", PackPayload { pack: line })?;
    } else {
        output::line(format!(
            "Mounted the pack {}; searches include it now.",
            mounted.id
        ));
    }
    Ok(Outcome::Success)
}

#[derive(Serialize)]
struct IdPayload {
    id: String,
}

fn unmount(args: &PacksIdArgs, format: Format) -> Result<Outcome> {
    let (mut registry, paths) = registry()?;
    if !registry
        .unmount(&args.id, paths.data_dir())
        .map_err(CliError::from_display)?
    {
        return Err(CliError::message(format!(
            "the pack {} is not mounted",
            args.id
        )));
    }
    registry.save().map_err(CliError::from_display)?;
    if format.is_json() {
        output::emit_json(
            "knowledge_packs_unmount",
            IdPayload {
                id: args.id.clone(),
            },
        )?;
    } else {
        output::line(format!(
            "Unmounted the pack {}. Its files are where they were.",
            args.id
        ));
    }
    Ok(Outcome::Success)
}

#[derive(Serialize)]
struct RemovePayload {
    applied: bool,
    id: String,
    path: String,
}

fn remove(args: &PacksRemoveArgs, format: Format) -> Result<Outcome> {
    let place = place(&args.archive, true)?;
    let (mut registry, paths) = registry()?;
    let dir = find_pack(&registry, &place.packs, &args.id)?;
    if dir.parent() != Some(place.packs.as_path()) {
        return Err(CliError::message(format!(
            "the pack {} is outside the archive's packs folder; unmount it and delete the folder \
             yourself",
            args.id
        )));
    }
    let is_real_folder = fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir());
    if !is_real_folder {
        return Err(CliError::message(format!(
            "{} is not a folder",
            dir.display()
        )));
    }
    if args.yes {
        if registry
            .unmount(&args.id, paths.data_dir())
            .map_err(CliError::from_display)?
        {
            registry.save().map_err(CliError::from_display)?;
        }
        fs::remove_dir_all(&dir).map_err(|error| {
            CliError::message(format!("cannot delete {}: {error}", dir.display()))
        })?;
    }
    let payload = RemovePayload {
        applied: args.yes,
        id: args.id.clone(),
        path: dir.display().to_string(),
    };
    if format.is_json() {
        output::emit_json("knowledge_packs_remove", &payload)?;
    } else if args.yes {
        output::line(format!("Deleted the pack {}.", args.id));
    } else {
        output::line(format!(
            "Would delete {} and everything in it. Add --yes to delete; this cannot be undone.",
            payload.path
        ));
    }
    Ok(Outcome::Success)
}
