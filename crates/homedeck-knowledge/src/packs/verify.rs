use std::collections::BTreeSet;
use std::path::Path;

use super::files::{list_files, read_checksums, sha256_of};
use super::{CHECKSUMS_FILE, Result};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerifyReport {
    pub matched: Vec<String>,
    /// Listed, present, and not what was written down.
    pub changed: Vec<String>,
    /// Listed and gone.
    pub missing: Vec<String>,
    /// Present and not listed.
    pub unlisted: Vec<String>,
}

impl VerifyReport {
    pub fn is_clean(&self) -> bool {
        self.changed.is_empty() && self.missing.is_empty() && self.unlisted.is_empty()
    }
}

/// Recomputes the SHA-256 of every file of a pack and compares it with `checksums.sha256`.
/// A link in the folder is an error, not a finding.
pub fn verify_pack(dir: &Path) -> Result<VerifyReport> {
    let listed = read_checksums(dir)?;
    let present = list_files(dir)?;
    let mut report = VerifyReport::default();
    let mut seen = BTreeSet::new();
    for file in present.iter().filter(|file| file.rel != CHECKSUMS_FILE) {
        seen.insert(file.rel.clone());
        match listed.get(&file.rel) {
            None => report.unlisted.push(file.rel.clone()),
            Some(hash) if *hash == sha256_of(&file.path)? => report.matched.push(file.rel.clone()),
            Some(_) => report.changed.push(file.rel.clone()),
        }
    }
    report.missing = listed
        .keys()
        .filter(|rel| !seen.contains(*rel))
        .cloned()
        .collect();
    Ok(report)
}
