//! The mounted packs as sources of a search: their indexes brought up to date, and one call
//! that gives a front end the toolbox over everything it should see.

use std::path::Path;

use homedeck_chats::UtcSeconds;
use homedeck_core::CancellationToken;

use super::{ARCHIVE_DIR, PackRegistry, pack_index_path};
use crate::error::{KnowledgeError, Result};
use crate::index::{IndexBuilder, IndexSource, IndexWriter, SearchSources};
use crate::tools::KnowledgeToolBox;
use crate::userdata::user_data_path;

/// A mounted pack that cannot be searched now, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedPack {
    pub id: String,
    pub reason: String,
}

/// The mounted packs whose index is ready, and the ones left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MountedSources {
    pub sources: Vec<IndexSource>,
    pub skipped: Vec<SkippedPack>,
}

/// Opens the registry in `settings_dir`, and builds or refreshes the index of each mounted
/// pack under `<data_dir>/knowledge/index/<pack_id>.sqlite`.
///
/// A pack whose folder is gone (a flash drive that is not plugged in), whose index cannot be
/// built, or that was stopped is skipped and reported; it stays mounted. When another homedeck
/// is refreshing a pack's index, what is there is used. Only a registry that cannot be read is
/// an error. A refresh costs one `stat` per part when nothing changed.
pub fn mounted_sources(
    settings_dir: &Path,
    data_dir: &Path,
    now: UtcSeconds,
    cancel: &CancellationToken,
) -> Result<MountedSources> {
    let registry = PackRegistry::open(settings_dir)?;
    let mut found = MountedSources::default();
    for pack in registry.mounted() {
        let skip = |reason: String| SkippedPack {
            id: pack.id.clone(),
            reason,
        };
        let root = pack.path.join(ARCHIVE_DIR);
        if !root.is_dir() {
            found
                .skipped
                .push(skip(format!("{} is not there", pack.path.display())));
            continue;
        }
        let index = pack_index_path(data_dir, &pack.id)?;
        match refresh(&index, &root, now, cancel) {
            Ok(true) => {}
            Ok(false) => {
                found
                    .skipped
                    .push(skip("stopped before its index was ready".to_string()));
                continue;
            }
            Err(error) => {
                found.skipped.push(skip(error.to_string()));
                continue;
            }
        }
        found.sources.push(IndexSource {
            id: pack.id,
            path: index,
        });
    }
    Ok(found)
}

/// `false` when cancelled.
fn refresh(index: &Path, root: &Path, now: UtcSeconds, cancel: &CancellationToken) -> Result<bool> {
    match IndexWriter::open(index, root) {
        Ok(mut writer) => Ok(IndexBuilder::new(&mut writer, root).run_pass(now, cancel, |_| {})?),
        Err(KnowledgeError::Busy) => Ok(index.is_file()),
        Err(error) => Err(error),
    }
}

/// What a front end searches and asks: the live index, the mounted packs and the notes file.
pub struct OverEverything {
    pub toolbox: KnowledgeToolBox,
    pub sources: SearchSources,
    pub skipped: Vec<SkippedPack>,
}

/// The toolbox over the live archive, every mounted pack and `knowledge.sqlite`, with the
/// packs' indexes refreshed first. The live index is the caller's to bring up to date.
pub fn toolbox_over_everything(
    live_index: &Path,
    settings_dir: &Path,
    data_dir: &Path,
    now: UtcSeconds,
    cancel: &CancellationToken,
) -> Result<OverEverything> {
    let mounted = mounted_sources(settings_dir, data_dir, now, cancel)?;
    let sources = mounted
        .sources
        .iter()
        .fold(SearchSources::new(live_index), |sources, pack| {
            sources.with_pack(&pack.id, &pack.path)
        });
    Ok(OverEverything {
        toolbox: KnowledgeToolBox::new(live_index)
            .with_packs(mounted.sources)
            .with_notes(user_data_path(data_dir)),
        sources,
        skipped: mounted.skipped,
    })
}
