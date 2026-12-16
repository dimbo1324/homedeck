//! Which packs are mounted. A small `packs.toml` in `<settings_dir>/knowledge/`; unmounting
//! forgets the pack's search index and the registry entry, and leaves its files alone.

use std::path::{Path, PathBuf};

use homedeck_chats::fileio::{atomic_write, unlink_file};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table};

use super::{PacksError, Result, checked_id, read_manifest, valid_pack_id};

const FILE: &str = "packs.toml";
const ENTRY: &str = "pack";
const MAX_MOUNTED: usize = 256;

/// `<data_dir>/knowledge/index/<pack_id>.sqlite`: the index of one pack.
pub fn pack_index_path(data_dir: &Path, pack_id: &str) -> Result<PathBuf> {
    checked_id(pack_id)?;
    Ok(data_dir
        .join("knowledge")
        .join("index")
        .join(format!("{pack_id}.sqlite")))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountedPack {
    pub id: String,
    pub title: String,
    /// The pack folder.
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct PackRegistry {
    file: PathBuf,
    doc: DocumentMut,
}

impl PackRegistry {
    pub fn open(settings_dir: &Path) -> Result<Self> {
        let file = settings_dir.join("knowledge").join(FILE);
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(source) => return Err(PacksError::io("read", &file, source)),
        };
        let doc: DocumentMut = text.parse().map_err(|error: toml_edit::TomlError| {
            PacksError::Registry(error.message().to_string())
        })?;
        Ok(Self { file, doc })
    }

    /// The mounted packs in the order they were mounted. An entry whose id is not a pack id is
    /// left out, since an id becomes a file name.
    pub fn mounted(&self) -> Vec<MountedPack> {
        self.doc
            .get(ENTRY)
            .and_then(Item::as_array_of_tables)
            .into_iter()
            .flatten()
            .filter_map(|table| {
                let id = table.get("id")?.as_str()?;
                let path = PathBuf::from(table.get("path")?.as_str()?);
                valid_pack_id(id).then(|| MountedPack {
                    id: id.to_string(),
                    title: table
                        .get("title")
                        .and_then(Item::as_str)
                        .unwrap_or(id)
                        .to_string(),
                    path,
                })
            })
            .collect()
    }

    /// Mounts the pack folder `path`, whose manifest names its id. Mounting it again changes
    /// where it is found.
    pub fn mount(&mut self, path: &Path) -> Result<MountedPack> {
        let manifest = read_manifest(path)?;
        if path.file_name().and_then(|name| name.to_str()) != Some(manifest.id.as_str()) {
            return Err(PacksError::Unsafe(
                "a pack folder is named after its id".to_string(),
            ));
        }
        let mounted = MountedPack {
            id: manifest.id,
            title: manifest.title,
            path: path.to_path_buf(),
        };
        let mut all: Vec<MountedPack> = self
            .mounted()
            .into_iter()
            .filter(|pack| pack.id != mounted.id)
            .collect();
        if all.len() >= MAX_MOUNTED {
            return Err(PacksError::Registry("too many mounted packs".to_string()));
        }
        all.push(mounted.clone());
        self.store(&all);
        Ok(mounted)
    }

    /// Forgets the pack and its index file; the pack's own files are not touched. `false` when
    /// it was not mounted.
    pub fn unmount(&mut self, id: &str, data_dir: &Path) -> Result<bool> {
        let index = pack_index_path(data_dir, id)?;
        let before = self.mounted();
        let after: Vec<MountedPack> = before
            .iter()
            .filter(|pack| pack.id != id)
            .cloned()
            .collect();
        if after.len() == before.len() {
            return Ok(false);
        }
        self.store(&after);
        for suffix in ["", "-wal", "-shm"] {
            let mut name = index.as_os_str().to_os_string();
            name.push(suffix);
            unlink_file(&PathBuf::from(name), true)?;
        }
        Ok(true)
    }

    fn store(&mut self, packs: &[MountedPack]) {
        let mut tables = ArrayOfTables::new();
        for pack in packs {
            let mut table = Table::new();
            table["id"] = toml_edit::value(pack.id.as_str());
            table["title"] = toml_edit::value(pack.title.as_str());
            table["path"] = toml_edit::value(pack.path.to_string_lossy().as_ref());
            tables.push(table);
        }
        self.doc[ENTRY] = Item::ArrayOfTables(tables);
    }

    pub fn save(&self) -> Result<()> {
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)
                .map_err(|source| PacksError::io("create", folder, source))?;
        }
        Ok(atomic_write(&self.file, self.doc.to_string().as_bytes())?)
    }
}
