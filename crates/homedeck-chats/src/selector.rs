//! Which chat a person means by `--chat`: a numeric id, `@username`, a `t.me` link, a folder
//! name, a title, or a name or reference from the library. Ported from ChatImport's
//! `offline.resolve_chat_selector`; the search's `chat:` filter matches through
//! [`KnownChat::answers_to`] as well, so the two agree on what a name means.

use std::path::Path;

use crate::Result;
use crate::library::{ChatEntry, Library};
use crate::refs::{RefKind, parse_ref};
use crate::state::{ChatFolder, scan_chat_folders};
use crate::textnorm::{casefold, fold, slugify, trim_python_space};

/// A chat as the archive knows it, enough to match a name against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownChat {
    pub chat_id: i64,
    pub folder: String,
    pub title: String,
    pub username: Option<String>,
}

impl KnownChat {
    /// The library name the folder was made from: the folder's name without `_<id>`.
    pub fn folder_slug(&self) -> Option<&str> {
        self.folder.strip_suffix(&format!("_{}", self.chat_id))
    }

    /// Whether `selector` names this chat by id, title, folder, folder slug or username.
    pub fn answers_to(&self, selector: &str) -> bool {
        let parsed = parse_ref(selector);
        if parsed.number() == Some(self.chat_id) {
            return true;
        }
        let folded = fold(selector);
        if fold(&self.title) == folded
            || fold(&self.folder) == folded
            || self.folder_slug().is_some_and(|slug| fold(slug) == folded)
        {
            return true;
        }
        let wanted = match parsed.kind() {
            RefKind::Public => parsed.username(),
            _ => Some(casefold(
                trim_python_space(selector).trim_start_matches('@'),
            )),
        };
        self.username
            .as_deref()
            .map(casefold)
            .is_some_and(|name| Some(name) == wanted)
    }

    /// Whether the library entry names this chat: by id, by username, by the folder its name
    /// produced, or by an exact title.
    fn named_by(&self, entry: &ChatEntry) -> bool {
        let parsed = parse_ref(&entry.reference);
        match parsed.kind() {
            RefKind::Numeric => return parsed.number() == Some(self.chat_id),
            RefKind::Public => {
                return self.username.as_deref().map(casefold) == parsed.username();
            }
            RefKind::Invite | RefKind::Title => {}
        }
        if let Some(name) = entry.name.as_deref() {
            let slug = slugify(name);
            if slug != slugify("") && self.folder == format!("{slug}_{}", self.chat_id) {
                return true;
            }
        }
        parsed.kind() == RefKind::Title && fold(&self.title) == fold(parsed.value())
    }
}

/// Why a selector names no single chat.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SelectError {
    #[error("the chat selector is empty")]
    Empty,
    #[error("no known chat matches {0:?}")]
    NoMatch(String),
    #[error("{0:?} matches several chats; use the numeric chat id")]
    Ambiguous(String),
    #[error(
        "{} chat folder(s) cannot be read right now ({}); retry, or use the numeric chat id",
        .0.len(),
        .0.join(", ")
    )]
    Unreadable(Vec<String>),
}

/// The chats of an archive, and the folders whose state cannot be read at the moment.
#[derive(Debug, Clone, Default)]
pub struct ArchiveChats {
    pub known: Vec<KnownChat>,
    pub unreadable: Vec<String>,
}

pub fn scan_archive(root: &Path) -> Result<ArchiveChats> {
    let name_of = |folder: &Path| {
        folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let scanned = scan_chat_folders(root)?;
    Ok(ArchiveChats {
        known: scanned
            .chats
            .into_iter()
            .map(|ChatFolder { folder, state }| KnownChat {
                chat_id: state.chat_id,
                folder: name_of(&folder),
                title: state.title,
                username: state.username,
            })
            .collect(),
        unreadable: scanned
            .unreadable
            .iter()
            .map(|folder| name_of(folder))
            .collect(),
    })
}

/// The one chat `selector` names among `chats`, consulting the library entry it may be.
pub fn select_chat(
    chats: &ArchiveChats,
    library: Option<&Library>,
    selector: &str,
) -> std::result::Result<i64, SelectError> {
    let needle = trim_python_space(selector);
    if needle.is_empty() {
        return Err(SelectError::Empty);
    }
    if let Some(number) = plain_number(needle) {
        return Ok(number);
    }
    let mut hits: Vec<i64> = chats
        .known
        .iter()
        .filter(|chat| chat.answers_to(needle))
        .map(|chat| chat.chat_id)
        .collect();
    if let Some(entry) = library.and_then(|library| library.find(needle)) {
        hits.extend(
            chats
                .known
                .iter()
                .filter(|chat| chat.named_by(entry))
                .map(|chat| chat.chat_id),
        );
        if hits.is_empty() {
            hits.extend(parse_ref(&entry.reference).number());
        }
    }
    if !chats.unreadable.is_empty() {
        return Err(SelectError::Unreadable(chats.unreadable.clone()));
    }
    hits.sort_unstable();
    hits.dedup();
    match hits[..] {
        [chat_id] => Ok(chat_id),
        [] => Err(SelectError::NoMatch(needle.to_string())),
        _ => Err(SelectError::Ambiguous(needle.to_string())),
    }
}

/// `-?\d+` in ASCII digits, as ChatImport's selector reads an id.
fn plain_number(text: &str) -> Option<i64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(chat_id: i64, folder: &str, title: &str, username: Option<&str>) -> KnownChat {
        KnownChat {
            chat_id,
            folder: folder.to_string(),
            title: title.to_string(),
            username: username.map(str::to_string),
        }
    }

    fn archive() -> ArchiveChats {
        ArchiveChats {
            known: vec![
                chat(-1001, "bancos_-1001", "Bancos Uruguay", Some("bancosuy")),
                chat(-1002, "vivienda_-1002", "Vivienda", None),
                chat(-1003, "vivienda_-1003", "Vivienda", None),
            ],
            unreadable: Vec::new(),
        }
    }

    fn library(text: &str) -> Library {
        crate::library::parse_library(text).expect("a valid library")
    }

    #[test]
    fn an_id_a_username_a_link_a_title_and_a_folder_each_name_the_chat() {
        let chats = archive();
        for selector in [
            "-1001",
            "@BancosUY",
            "bancosuy",
            "https://t.me/bancosuy",
            "bancos uruguay",
            "bancos_-1001",
            "bancos",
        ] {
            assert_eq!(select_chat(&chats, None, selector), Ok(-1001), "{selector}");
        }
    }

    #[test]
    fn a_title_two_chats_share_is_ambiguous_and_an_unknown_one_matches_nothing() {
        let chats = archive();
        assert!(matches!(
            select_chat(&chats, None, "Vivienda"),
            Err(SelectError::Ambiguous(_))
        ));
        assert!(matches!(
            select_chat(&chats, None, "nowhere"),
            Err(SelectError::NoMatch(_))
        ));
        assert_eq!(select_chat(&chats, None, "  "), Err(SelectError::Empty));
    }

    #[test]
    fn a_library_name_reaches_the_chat_its_reference_names() {
        let chats = archive();
        let library = library("[[chat]]\nref = \"@bancosuy\"\nname = \"Money\"\n");
        assert_eq!(select_chat(&chats, Some(&library), "money"), Ok(-1001));
    }

    #[test]
    fn a_numeric_library_entry_not_yet_on_disk_still_gives_its_id() {
        let chats = archive();
        let library = library("[[chat]]\nref = \"-1009\"\nname = \"Later\"\n");
        assert_eq!(select_chat(&chats, Some(&library), "later"), Ok(-1009));
    }

    #[test]
    fn an_unreadable_folder_stops_a_name_but_not_an_id() {
        let mut chats = archive();
        chats.unreadable.push("locked_-1004".to_string());
        assert_eq!(select_chat(&chats, None, "-1004"), Ok(-1004));
        assert!(matches!(
            select_chat(&chats, None, "bancos"),
            Err(SelectError::Unreadable(_))
        ));
    }

    #[test]
    fn a_scan_reads_the_state_of_every_chat_folder() {
        let root = tempfile::tempdir().expect("root");
        let folder = root.path().join("bancos_-1001");
        std::fs::create_dir_all(&folder).expect("mkdir");
        let state = crate::state::ChatState::new(
            -1001,
            "Bancos Uruguay",
            Some("bancosuy"),
            crate::UtcSeconds(1),
        );
        crate::state::save_state(&folder, &state).expect("save");
        std::fs::create_dir_all(root.path().join("_exports")).expect("service folder");
        let chats = scan_archive(root.path()).expect("scan");
        assert_eq!(chats.known.len(), 1);
        assert_eq!(chats.known[0].folder, "bancos_-1001");
        assert!(chats.unreadable.is_empty());
    }
}
