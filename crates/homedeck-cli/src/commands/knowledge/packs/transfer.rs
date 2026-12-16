//! The packs commands that move data between the archive, a pack and a file.

use homedeck_archive::ArchiveFormat;
use homedeck_knowledge::packs::{
    DEFAULT_LIMITS, export_and_remove, export_pack, import_pack, merge_back, move_out_period,
    preview_move_out,
};
use homedeck_tokens::format_bytes;
use serde::Serialize;

use super::super::index::now;
use super::super::printable;
use super::{PackLine, PackPayload, chat_ids, find_pack, pack_line, place, print_pack, registry};
use crate::cli::{PackFormatArg, PacksExportArgs, PacksIdArgs, PacksImportArgs, PacksMoveOutArgs};
use crate::commands::telegram::{busy, lock_archive};
use crate::error::{CliError, Result};
use crate::exit::Outcome;
use crate::output::{self, Format};

#[derive(Serialize)]
struct MovedChat {
    chat_id: i64,
    title: String,
    parts: usize,
    records: u64,
    bytes: u64,
}

#[derive(Serialize)]
struct MoveOutPayload {
    applied: bool,
    before: String,
    parts: usize,
    records: u64,
    bytes: u64,
    chats: Vec<MovedChat>,
    pack: Option<PackLine>,
}

pub(super) fn move_out(args: &PacksMoveOutArgs, format: Format) -> Result<Outcome> {
    let place = place(&args.archive, true)?;
    let Some(lock) = lock_archive(&place.root)? else {
        return Ok(busy(format));
    };
    let chats = chat_ids(&place.root, &args.chat)?;
    let preview =
        preview_move_out(&place.root, &chats, &args.before).map_err(CliError::from_display)?;
    let mut payload = MoveOutPayload {
        applied: false,
        before: args.before.clone(),
        parts: preview.iter().map(|chat| chat.parts).sum(),
        records: preview.iter().map(|chat| chat.records).sum(),
        bytes: preview.iter().map(|chat| chat.bytes).sum(),
        chats: preview
            .iter()
            .map(|chat| MovedChat {
                chat_id: chat.chat_id,
                title: chat.title.clone(),
                parts: chat.parts,
                records: chat.records,
                bytes: chat.bytes,
            })
            .collect(),
        pack: None,
    };
    if args.yes {
        let done = move_out_period(&lock, &args.title, &chats, &args.before, now())
            .map_err(CliError::from_display)?;
        payload.applied = true;
        payload.pack = Some(pack_line(&done.manifest, &done.pack_dir, false));
    }
    drop(lock);
    if format.is_json() {
        output::emit_json("knowledge_packs_move_out", &payload)?;
        return Ok(Outcome::Success);
    }
    for chat in &payload.chats {
        output::line(format!(
            "  {}  {}  {} part(s), {} record(s)",
            chat.chat_id,
            printable(&chat.title),
            chat.parts,
            chat.records
        ));
    }
    let summary = format!(
        "{} part(s), {} record(s), {} before {}",
        payload.parts,
        payload.records,
        format_bytes(payload.bytes),
        payload.before
    );
    match &payload.pack {
        Some(pack) => output::line(format!("Moved {summary} into the pack {}.", pack.id)),
        None if payload.parts == 0 => output::line("There is nothing before that month."),
        None => output::line(format!(
            "Would move {summary} into a pack and raise the floor, so they are not fetched again. \
             Add --yes to do it."
        )),
    }
    Ok(Outcome::Success)
}

fn format_of(arg: PackFormatArg) -> ArchiveFormat {
    match arg {
        PackFormatArg::Zip => ArchiveFormat::Zip,
        PackFormatArg::SevenZip => ArchiveFormat::SevenZip,
    }
}

#[derive(Serialize)]
struct ExportPayload {
    applied: bool,
    id: String,
    archive: String,
    format: &'static str,
    files: usize,
    bytes: u64,
    removed: bool,
}

pub(super) fn export(args: &PacksExportArgs, format: Format) -> Result<Outcome> {
    let place = place(&args.archive, false)?;
    let (mut registry, paths) = registry()?;
    let dir = find_pack(&registry, &place.packs, &args.id)?;
    let kind = format_of(args.format);
    let mut payload = ExportPayload {
        applied: false,
        id: args.id.clone(),
        archive: args.out.display().to_string(),
        format: kind.as_str(),
        files: 0,
        bytes: 0,
        removed: false,
    };
    let cancel = crate::commands::interrupt::cancelled_by_signals();
    if args.remove && !args.yes {
        // Nothing is written until the person has seen that the folder will go.
    } else if args.remove {
        let done = export_and_remove(
            &place.packs,
            &args.id,
            &args.out,
            kind,
            DEFAULT_LIMITS,
            &cancel,
        )
        .map_err(CliError::from_display)?;
        payload.applied = true;
        payload.removed = true;
        payload.files = done.file_count;
        payload.bytes = done.archive_bytes;
        if registry
            .unmount(&args.id, paths.data_dir())
            .map_err(CliError::from_display)?
        {
            registry.save().map_err(CliError::from_display)?;
        }
    } else {
        let done = export_pack(&dir, &args.out, kind, &cancel).map_err(CliError::from_display)?;
        payload.applied = true;
        payload.files = done.file_count;
        payload.bytes = done.archive_bytes;
    }
    if format.is_json() {
        output::emit_json("knowledge_packs_export", &payload)?;
        return Ok(Outcome::Success);
    }
    match (payload.applied, payload.removed) {
        (true, true) => output::line(format!(
            "Wrote {} ({}), read it back and deleted the pack's folder.",
            payload.archive,
            format_bytes(payload.bytes)
        )),
        (true, false) => output::line(format!(
            "Wrote {} ({}, {} files).",
            payload.archive,
            format_bytes(payload.bytes),
            payload.files
        )),
        (false, _) => output::line(format!(
            "Would write {}, read it back and delete the folder of the pack {}. Add --yes to do it.",
            payload.archive, payload.id
        )),
    }
    Ok(Outcome::Success)
}

pub(super) fn import(args: &PacksImportArgs, format: Format) -> Result<Outcome> {
    let place = place(&args.archive, true)?;
    let cancel = crate::commands::interrupt::cancelled_by_signals();
    let manifest = import_pack(&args.file, &place.packs, DEFAULT_LIMITS, &cancel)
        .map_err(CliError::from_display)?;
    let dir = place.packs.join(&manifest.id);
    if args.mount {
        let (mut registry, _) = registry()?;
        registry.mount(&dir).map_err(CliError::from_display)?;
        registry.save().map_err(CliError::from_display)?;
    }
    let line = pack_line(&manifest, &dir, args.mount);
    if format.is_json() {
        output::emit_json("knowledge_packs_import", PackPayload { pack: line })?;
    } else {
        output::line(format!("Imported the pack {}.", manifest.id));
        print_pack(&line);
    }
    Ok(Outcome::Success)
}

#[derive(Serialize)]
struct MergePayload {
    id: String,
    added: u64,
    months: usize,
    floors_lowered: Vec<i64>,
}

pub(super) fn merge(args: &PacksIdArgs, format: Format) -> Result<Outcome> {
    let place = place(&args.archive, true)?;
    let (registry, paths) = registry()?;
    let dir = find_pack(&registry, &place.packs, &args.id)?;
    let Some(lock) = lock_archive(&place.root)? else {
        return Ok(busy(format));
    };
    let chunk = homedeck_telegram::settings::load(&paths).max_chunk_bytes();
    let done = merge_back(&lock, &dir, chunk, now()).map_err(CliError::from_display)?;
    drop(lock);
    let payload = MergePayload {
        id: args.id.clone(),
        added: done.added,
        months: done.months,
        floors_lowered: done.floors_lowered,
    };
    if format.is_json() {
        output::emit_json("knowledge_packs_merge_back", &payload)?;
    } else {
        output::line(format!(
            "Put {} record(s) of {} month(s) back; {} chat(s) can be fetched below their old floor again.",
            payload.added,
            payload.months,
            payload.floors_lowered.len()
        ));
    }
    Ok(Outcome::Success)
}
