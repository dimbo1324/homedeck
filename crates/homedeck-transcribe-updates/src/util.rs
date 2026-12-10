use std::cmp::Ordering;
use std::io::Read;
use std::path::Path;

use homedeck_core::CancellationToken;
use homedeck_core::time::UtcDateTime;
use homedeck_transcribe::{EngineBuild, TranscribeError};
use sha2::{Digest, Sha256};

use crate::UpdateError;

pub(crate) fn io_error(context: impl Into<String>, source: std::io::Error) -> UpdateError {
    UpdateError::Io {
        context: context.into(),
        source,
    }
}

pub(crate) fn path_io(what: &str, path: &Path, source: std::io::Error) -> UpdateError {
    io_error(format!("{what} {}", path.display()), source)
}

pub(crate) fn tools_error(error: TranscribeError) -> UpdateError {
    io_error("the tools folder", std::io::Error::other(error.to_string()))
}

pub(crate) fn now_utc() -> String {
    UtcDateTime::now().format_iso8601_utc()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn sha256_text(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

pub(crate) fn sha256_file(path: &Path, cancel: &CancellationToken) -> Result<String, UpdateError> {
    let mut hasher = Sha256::new();
    feed_file(path, &mut hasher, cancel)?;
    Ok(hex(&hasher.finalize()))
}

/// Streams a file into `hasher`, a megabyte at a time, checking for cancellation between
/// reads; returns the bytes read.
pub(crate) fn feed_file(
    path: &Path,
    hasher: &mut Sha256,
    cancel: &CancellationToken,
) -> Result<u64, UpdateError> {
    let mut file =
        std::fs::File::open(path).map_err(|source| path_io("cannot open", path, source))?;
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut total = 0u64;
    loop {
        if cancel.is_cancelled() {
            return Err(UpdateError::Cancelled);
        }
        let read = file
            .read(&mut buffer)
            .map_err(|source| path_io("cannot read", path, source))?;
        if read == 0 {
            return Ok(total);
        }
        hasher.update(&buffer[..read]);
        total += read as u64;
    }
}

pub(crate) fn build_name(build: EngineBuild) -> &'static str {
    match build {
        EngineBuild::Gpu => "gpu",
        EngineBuild::Cpu => "cpu",
    }
}

pub(crate) fn engine_item(build: EngineBuild) -> String {
    format!("engine:{}", build_name(build))
}

/// `v0.8.58` is version `0.8.58`.
pub(crate) fn version_from_tag(tag: &str) -> String {
    let tag = tag.trim();
    tag.strip_prefix(['v', 'V']).unwrap_or(tag).to_string()
}

/// Dot-separated parts compared as numbers; a missing part counts as zero and a part
/// without leading digits as zero.
pub(crate) fn compare_versions(left: &str, right: &str) -> Ordering {
    let parts = |text: &str| -> Vec<u64> {
        version_from_tag(text)
            .split('.')
            .map(|part| {
                let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
                digits.parse().unwrap_or(0)
            })
            .collect()
    };
    let (left, right) = (parts(left), parts(right));
    for index in 0..left.len().max(right.len()) {
        let order = left
            .get(index)
            .unwrap_or(&0)
            .cmp(right.get(index).unwrap_or(&0));
        if order != Ordering::Equal {
            return order;
        }
    }
    Ordering::Equal
}

/// `2025-05-07T12:34:56.789Z` as `2025-05-07T12:34:56Z`; anything else as it came.
pub(crate) fn normalise_utc(text: &str) -> String {
    let text = text.trim();
    let utc = text.ends_with('Z') || text.ends_with("+00:00");
    if utc && text.len() >= 19 && text.is_char_boundary(19) && text.as_bytes()[10] == b'T' {
        format!("{}Z", &text[..19])
    } else {
        text.to_string()
    }
}

/// Everything outside the unreserved set of RFC 3986 is percent-encoded.
pub(crate) fn encode_segment(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn is_name_part(part: &str) -> bool {
    !part.is_empty()
        && part != "."
        && part != ".."
        && part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_'))
}

/// `owner/name`, each part a plain name. A catalog layer is fetched from the network, so
/// a repository it names is checked before it becomes part of a URL.
pub(crate) fn is_repo_id(text: &str) -> bool {
    text.split_once('/')
        .is_some_and(|(owner, name)| is_name_part(owner) && is_name_part(name))
}

pub(crate) fn is_revision(text: &str) -> bool {
    is_name_part(text)
}

pub(crate) fn normalise_sha256(text: &str) -> Option<String> {
    let text = text.trim().to_ascii_lowercase();
    let text = text.strip_prefix("sha256:").unwrap_or(&text);
    (text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically_per_part() {
        assert_eq!(compare_versions("0.8.58", "0.8.9"), Ordering::Greater);
        assert_eq!(compare_versions("v0.8.58", "0.8.58"), Ordering::Equal);
        assert_eq!(compare_versions("0.9", "0.9.0"), Ordering::Equal);
        assert_eq!(compare_versions("0.10.0", "0.9.9"), Ordering::Greater);
        assert_eq!(compare_versions("1.0.0", "1.0.1"), Ordering::Less);
        assert_eq!(compare_versions("0.8.58-rc1", "0.8.58"), Ordering::Equal);
    }

    #[test]
    fn tags_lose_the_v() {
        assert_eq!(version_from_tag("v0.8.58"), "0.8.58");
        assert_eq!(version_from_tag("0.8.58"), "0.8.58");
        assert_eq!(version_from_tag(" V1.2 "), "1.2");
    }

    #[test]
    fn timestamps_are_cut_to_seconds() {
        assert_eq!(
            normalise_utc("2025-05-07T12:34:56.789Z"),
            "2025-05-07T12:34:56Z"
        );
        assert_eq!(
            normalise_utc("2025-05-07T12:34:56+00:00"),
            "2025-05-07T12:34:56Z"
        );
        assert_eq!(
            normalise_utc("2025-05-07T12:34:56+03:00"),
            "2025-05-07T12:34:56+03:00"
        );
        assert_eq!(normalise_utc("yesterday"), "yesterday");
    }

    #[test]
    fn repositories_and_revisions_are_plain_names() {
        assert!(is_repo_id("ggml-org/whisper.cpp"));
        assert!(!is_repo_id("a/b/c"));
        assert!(!is_repo_id("a/.."));
        assert!(!is_repo_id("a/b?x=1"));
        assert!(!is_repo_id("../b"));
        assert!(!is_repo_id("nosplit"));
        assert!(is_revision("0123abc"));
        assert!(!is_revision("a/b"));
        assert!(!is_revision(""));
    }

    #[test]
    fn digests_are_normalised() {
        let sha = "AB".repeat(32);
        assert_eq!(
            normalise_sha256(&format!("sha256:{sha}")),
            Some(sha.to_lowercase())
        );
        assert_eq!(normalise_sha256("sha256:abc"), None);
    }

    #[test]
    fn segments_are_percent_encoded() {
        assert_eq!(encode_segment("a b/c.gguf"), "a%20b%2Fc.gguf");
        assert_eq!(encode_segment("model-1.0_q8.bin"), "model-1.0_q8.bin");
    }

    #[test]
    fn a_file_hash_is_streamed_and_cancellable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(
            sha256_file(&path, &CancellationToken::new()).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(matches!(
            sha256_file(&path, &cancelled),
            Err(UpdateError::Cancelled)
        ));
    }
}
