//! What a choice of targets means: which consequences follow, and whether the typed phrase
//! is needed. Pure, so every combination can be tested.

use std::collections::BTreeSet;

use server_common::api::{CleanupTarget, consequence};

/// The consequence codes of removing exactly `targets`, in a fixed order.
pub(crate) fn consequences(targets: &BTreeSet<CleanupTarget>) -> Vec<&'static str> {
    use CleanupTarget::{Archive, Backups, Database, Exports, Logs};
    let has = |target: CleanupTarget| targets.contains(&target);
    let mut codes = Vec::new();
    match (has(Database), has(Archive)) {
        (true, false) => {
            codes.push(consequence::DATABASE_IS_REBUILT_FROM_ARCHIVE);
            codes.push(consequence::SEARCH_EMPTY_UNTIL_REINDEXED);
            codes.push(consequence::ENRICHMENT_IS_REDONE);
        }
        (true, true) => {
            codes.push(consequence::SEARCH_LOSES_OLD_MESSAGES);
            codes.push(consequence::COLLECTION_RESTARTS_FROM_TELEGRAM);
        }
        (false, true) => {
            codes.push(consequence::OLD_MESSAGES_ONLY_IN_DATABASE);
            codes.push(consequence::COLLECTION_RESTARTS_FROM_TELEGRAM);
        }
        (false, false) => {}
    }
    if has(Database) {
        codes.push(consequence::DIGESTS_AND_CONVERSATIONS_LOST);
    }
    if has(Archive) {
        codes.push(consequence::COLLECTOR_RESTARTS);
    }
    if has(Backups) {
        codes.push(consequence::NO_BACKUP_LEFT);
    }
    if has(Database) && has(Archive) && has(Backups) {
        codes.push(consequence::NO_WAY_BACK);
    }
    if has(Logs) {
        codes.push(consequence::OLD_LOGS_LOST);
        codes.push(consequence::CONTAINER_LOGS_STAY);
    }
    if has(Exports) {
        codes.push(consequence::EXPORTS_LOST);
    }
    codes
}

/// Removing every target needs the phrase, not only a button.
pub(crate) fn needs_phrase(targets: &BTreeSet<CleanupTarget>) -> bool {
    CleanupTarget::ALL
        .iter()
        .all(|target| targets.contains(target))
}

/// The order a cleanup runs in. The archive goes before the database, so a database that
/// is emptied too is not refilled from an archive that is about to go.
pub(crate) fn order(targets: &BTreeSet<CleanupTarget>) -> Vec<CleanupTarget> {
    [
        CleanupTarget::Archive,
        CleanupTarget::Database,
        CleanupTarget::Backups,
        CleanupTarget::Logs,
        CleanupTarget::Exports,
    ]
    .into_iter()
    .filter(|target| targets.contains(target))
    .collect()
}

#[cfg(test)]
mod tests;
