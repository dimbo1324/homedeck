//! A registry over invented disks, for the tests of this module.

use jiff::Timestamp;
use server_common::storage::{
    ArchiveState, Kind, PartDirs, PartEntry, PartMeta, Registry, Storage,
};

pub(crate) fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

pub(crate) struct Disks {
    pub(crate) dir: tempfile::TempDir,
}

impl Disks {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("data/archive")).unwrap();
        std::fs::create_dir_all(dir.path().join("data/config")).unwrap();
        Self { dir }
    }

    pub(crate) fn open_part(&self, number: u32, installation: &str, state: ArchiveState) {
        let root = self.dir.path().join("parts").join(number.to_string());
        std::fs::create_dir_all(root.join("archive")).unwrap();
        let mut meta = PartMeta::new(number, installation, at("2026-12-01T00:00:00Z"));
        meta.archive = state;
        meta.write(&root.join("part.json")).unwrap();
    }

    pub(crate) fn storage(&self, parts: &[(u32, bool)], active: &[(Kind, u32)]) -> Storage {
        let mut registry = Registry::single();
        registry.installation = "inst".to_string();
        for (number, attached) in parts {
            registry = registry
                .with_part(PartEntry {
                    number: *number,
                    host_path: format!("E:/part-{number}"),
                    opened_at: at("2026-12-01T00:00:00Z"),
                    attached: *attached,
                })
                .unwrap();
        }
        for (kind, number) in active {
            registry = registry.with_active(*kind, *number).unwrap();
        }
        Storage::new(
            registry,
            PartDirs::under(&self.dir.path().join("data")),
            self.dir.path().join("parts"),
            self.dir.path().join("data/config/storage.toml"),
        )
    }
}
