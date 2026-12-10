use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use homedeck_archive::{ExtractLimits, extract_zip_with_limits};
use homedeck_core::CancellationToken;
use tar::EntryType;

use crate::UpdateError;

const GIB: u64 = 1024 * 1024 * 1024;
pub(crate) const MAX_TOTAL_BYTES: u64 = 4 * GIB;
pub(crate) const MAX_ENTRY_BYTES: u64 = 2 * GIB;
pub(crate) const MAX_ENTRIES: usize = 20_000;
pub(crate) const MAX_DEPTH: usize = 16;
const MAX_LINK_HOPS: usize = 8;
const EXECUTABLE_SEARCH_DEPTH: usize = 4;

fn refuse(item: &str, reason: impl Into<String>) -> UpdateError {
    UpdateError::Extract {
        item: item.to_string(),
        reason: reason.into(),
    }
}

/// Unpacks an engine archive into the empty folder `destination`.
#[cfg(test)]
pub(crate) fn unpack(item: &str, archive: &Path, destination: &Path) -> Result<(), UpdateError> {
    unpack_cancellable(item, archive, destination, &CancellationToken::new())
}

/// [`unpack`], stopping when `cancel` is set: before a `.zip` is opened (its extraction
/// runs in `homedeck-archive`, bounded by the size limits below) and between the entries
/// of a `.tar.gz`.
pub(crate) fn unpack_cancellable(
    item: &str,
    archive: &Path,
    destination: &Path,
    cancel: &CancellationToken,
) -> Result<(), UpdateError> {
    if cancel.is_cancelled() {
        return Err(UpdateError::Cancelled);
    }
    let name = archive
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name.ends_with(".zip") {
        let limits = ExtractLimits {
            max_total_bytes: MAX_TOTAL_BYTES,
            max_entry_bytes: MAX_ENTRY_BYTES,
            max_entries: MAX_ENTRIES,
            max_depth: MAX_DEPTH,
        };
        extract_zip_with_limits(archive, destination, limits)
            .map(|_| ())
            .map_err(|error| refuse(item, error.to_string()))
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        extract_tar_gz(item, archive, destination, cancel)
    } else {
        Err(refuse(
            item,
            format!("{name} is not a .zip or .tar.gz archive"),
        ))
    }
}

/// A member name as segments, rejecting what could leave the folder: an absolute path, a
/// drive or UNC prefix, a backslash, `..`, a NUL. Split on `/` by hand, so the answer is
/// the same on every platform.
fn safe_segments(name: &str) -> Option<Vec<String>> {
    if name.starts_with('/') || name.contains('\\') || name.contains('\0') {
        return None;
    }
    let mut segments = Vec::new();
    for segment in name.split('/') {
        match segment {
            "" | "." => {}
            ".." => return None,
            other if !portable_segment(other) => return None,
            other => segments.push(other.to_string()),
        }
    }
    Some(segments)
}

const RESERVED_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// A name that means the same on every filesystem: no `:` anywhere (a drive on Windows,
/// an alternate data stream after it), no trailing dot or space (Windows drops them, so
/// two names would meet), and no device name such as `CON` or `nul.txt`.
fn portable_segment(segment: &str) -> bool {
    let base = segment.split('.').next().unwrap_or_default().trim_end();
    !segment.contains(':')
        && !segment.ends_with(['.', ' '])
        && !RESERVED_NAMES
            .iter()
            .any(|reserved| reserved.eq_ignore_ascii_case(base))
}

/// Where a link inside the archive points, as segments from the archive root; `None`
/// when the target is absolute or climbs out of it.
fn link_target(link_dir: &[String], target: &str) -> Option<Vec<String>> {
    if target.starts_with('/') || target.contains('\\') || target.contains('\0') {
        return None;
    }
    let mut resolved: Vec<String> = link_dir.to_vec();
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                resolved.pop()?;
            }
            other if !portable_segment(other) => return None,
            other => resolved.push(other.to_string()),
        }
    }
    Some(resolved)
}

fn join(root: &Path, segments: &[String]) -> PathBuf {
    segments
        .iter()
        .fold(root.to_path_buf(), |path, segment| path.join(segment))
}

struct Budget {
    entries: usize,
    bytes: u64,
}

impl Budget {
    fn entry(&mut self, item: &str) -> Result<(), UpdateError> {
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err(refuse(item, format!("more than {MAX_ENTRIES} entries")));
        }
        Ok(())
    }

    fn bytes(&mut self, item: &str, count: u64) -> Result<(), UpdateError> {
        self.bytes = self.bytes.saturating_add(count);
        if self.bytes > MAX_TOTAL_BYTES {
            return Err(refuse(item, format!("more than {MAX_TOTAL_BYTES} bytes")));
        }
        Ok(())
    }
}

fn extract_tar_gz(
    item: &str,
    archive: &Path,
    destination: &Path,
    cancel: &CancellationToken,
) -> Result<(), UpdateError> {
    let file = std::fs::File::open(archive)
        .map_err(|source| crate::util::path_io("cannot open", archive, source))?;
    let mut tar = tar::Archive::new(GzDecoder::new(file));
    let entries = tar
        .entries()
        .map_err(|error| refuse(item, error.to_string()))?;

    let mut budget = Budget {
        entries: 0,
        bytes: 0,
    };
    let mut links: BTreeMap<Vec<String>, Vec<String>> = BTreeMap::new();

    for entry in entries {
        if cancel.is_cancelled() {
            return Err(UpdateError::Cancelled);
        }
        let mut entry = entry.map_err(|error| refuse(item, error.to_string()))?;
        budget.entry(item)?;
        let kind = entry.header().entry_type();
        if matches!(kind, EntryType::XGlobalHeader | EntryType::XHeader) {
            continue;
        }
        let raw_name = entry.path_bytes().into_owned();
        let name =
            String::from_utf8(raw_name).map_err(|_| refuse(item, "an entry name is not UTF-8"))?;
        let segments = safe_segments(&name)
            .ok_or_else(|| refuse(item, format!("entry {name:?} leaves the folder")))?;
        if segments.is_empty() {
            continue;
        }
        if segments.len() > MAX_DEPTH {
            return Err(refuse(item, format!("entry {name:?} is nested too deeply")));
        }
        let target = join(destination, &segments);

        match kind {
            EntryType::Directory => {
                std::fs::create_dir_all(&target)
                    .map_err(|error| refuse(item, format!("{name}: {error}")))?;
            }
            EntryType::Regular | EntryType::Continuous => {
                let size = entry.header().size().unwrap_or(u64::MAX);
                if size > MAX_ENTRY_BYTES {
                    return Err(refuse(
                        item,
                        format!("entry {name:?} is larger than {MAX_ENTRY_BYTES} bytes"),
                    ));
                }
                budget.bytes(item, size)?;
                write_member(item, &name, &target, &mut entry)?;
            }
            EntryType::Symlink | EntryType::Link => {
                let link = entry
                    .link_name_bytes()
                    .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                    .ok_or_else(|| refuse(item, format!("link {name:?} has no target")))?;
                let resolved = if kind == EntryType::Symlink {
                    link_target(&segments[..segments.len() - 1], &link)
                } else {
                    safe_segments(&link)
                };
                let resolved = resolved.ok_or_else(|| {
                    refuse(
                        item,
                        format!("link {name:?} points outside the archive ({link:?})"),
                    )
                })?;
                links.insert(segments, resolved);
            }
            other => {
                return Err(refuse(
                    item,
                    format!("entry {name:?} is of a kind that is not unpacked ({other:?})"),
                ));
            }
        }
    }
    materialise_links(item, destination, &links, &mut budget)
}

fn write_member<R: Read>(
    item: &str,
    name: &str,
    target: &Path,
    entry: &mut tar::Entry<'_, R>,
) -> Result<(), UpdateError> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| refuse(item, format!("{name}: {error}")))?;
    }
    let mut output =
        std::fs::File::create(target).map_err(|error| refuse(item, format!("{name}: {error}")))?;
    let copied = std::io::copy(
        &mut Read::take(&mut *entry, MAX_ENTRY_BYTES + 1),
        &mut output,
    )
    .map_err(|error| refuse(item, format!("{name}: {error}")))?;
    if copied > MAX_ENTRY_BYTES {
        return Err(refuse(
            item,
            format!("entry {name:?} is larger than {MAX_ENTRY_BYTES} bytes"),
        ));
    }
    #[cfg(unix)]
    if let Ok(mode) = entry.header().mode() {
        use std::os::unix::fs::PermissionsExt;
        let permissions = std::fs::Permissions::from_mode((mode & 0o755) | 0o600);
        std::fs::set_permissions(target, permissions)
            .map_err(|error| refuse(item, format!("{name}: {error}")))?;
    }
    Ok(())
}

/// Every link becomes a copy of what it points at, so nothing in the unpacked folder is a
/// link that could later be followed out of it.
fn materialise_links(
    item: &str,
    root: &Path,
    links: &BTreeMap<Vec<String>, Vec<String>>,
    budget: &mut Budget,
) -> Result<(), UpdateError> {
    for (link, first_target) in links {
        let mut target = first_target.clone();
        let mut hops = 0;
        while let Some(next) = links.get(&target) {
            hops += 1;
            if hops > MAX_LINK_HOPS {
                return Err(refuse(
                    item,
                    format!("links around {} do not end", link.join("/")),
                ));
            }
            target = next.clone();
        }
        let source = join(root, &target);
        let destination = join(root, link);
        let meta = std::fs::metadata(&source).map_err(|_| {
            refuse(
                item,
                format!(
                    "link {} points at {}, which is not in the archive",
                    link.join("/"),
                    target.join("/")
                ),
            )
        })?;
        if meta.is_dir() {
            return Err(refuse(
                item,
                format!("link {} points at a folder", link.join("/")),
            ));
        }
        budget.entry(item)?;
        budget.bytes(item, meta.len())?;
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| refuse(item, format!("{}: {error}", link.join("/"))))?;
        }
        std::fs::copy(&source, &destination)
            .map_err(|error| refuse(item, format!("{}: {error}", link.join("/"))))?;
    }
    Ok(())
}

/// The executable named `executable`, wherever it sits within a few levels.
pub(crate) fn find_executable(root: &Path, executable: &str) -> Option<PathBuf> {
    fn search(dir: &Path, executable: &str, depth: usize) -> Option<PathBuf> {
        let mut folders = Vec::new();
        let mut entries: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let file_type = entry.file_type().ok()?;
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_file()
                && entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(executable)
            {
                return Some(entry.path());
            }
            if file_type.is_dir() {
                folders.push(entry.path());
            }
        }
        if depth == 0 {
            return None;
        }
        folders
            .into_iter()
            .find_map(|folder| search(&folder, executable, depth - 1))
    }
    search(root, executable, EXECUTABLE_SEARCH_DEPTH)
}

#[cfg(unix)]
pub(crate) fn make_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)?.permissions().mode();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode | 0o755))
}

#[cfg(not(unix))]
pub(crate) fn make_executable(_path: &Path) -> std::io::Result<()> {
    Ok(())
}
