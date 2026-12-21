use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    #[error("the path is not a valid storage path")]
    Malformed,
    #[error("the path could leave the archive")]
    Unsafe,
    #[error("the file is missing or is not a plain file")]
    Missing,
    #[error("part {0} is not in the registry")]
    UnknownPart(u32),
    #[error("part {0} is not attached")]
    PartOffline(u32),
}

/// `relative` is data from the bus: plain names separated by `/` only, and no link on the
/// way (invariant I7). The result is a plain file under `root`.
pub fn resolve_plain_file(root: &Path, relative: &str) -> Result<PathBuf, ResolveError> {
    // `Path::components` drops a `.` in the middle, so the raw text is checked first.
    let plain = relative
        .split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..");
    if !plain || relative.contains('\\') || relative.contains('\0') {
        return Err(ResolveError::Unsafe);
    }
    let mut full = root.to_path_buf();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(name) => full.push(name),
            _ => return Err(ResolveError::Unsafe),
        }
        let metadata = std::fs::symlink_metadata(&full).map_err(|_| ResolveError::Missing)?;
        if metadata.file_type().is_symlink() {
            return Err(ResolveError::Unsafe);
        }
    }
    let metadata = std::fs::symlink_metadata(&full).map_err(|_| ResolveError::Missing)?;
    if metadata.is_file() {
        Ok(full)
    } else {
        Err(ResolveError::Missing)
    }
}
