use super::{FIRST_PART, MAX_PART};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a valid storage reference")]
pub struct KeyError;

fn forbidden(text: &str) -> bool {
    text.contains([':', '/', '\\', '\0'])
}

/// A part number written the one canonical way: no sign, no leading zero, `2..=MAX_PART`
/// (part 1 is written without a prefix, so `p1` is never valid).
fn prefixed_number(digits: &str) -> Option<u32> {
    if digits.is_empty()
        || digits.len() > 2
        || digits.starts_with('0')
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let number: u32 = digits.parse().ok()?;
    (FIRST_PART + 1..=MAX_PART)
        .contains(&number)
        .then_some(number)
}

/// `archive_part` and `archive_progress.part`: `2026-12_001` for part 1, `p2:2026-12_001`
/// for part 2. The same builder serves a part key and a part file name.
pub fn part_key(part: u32, key: &str) -> String {
    if part <= FIRST_PART {
        key.to_string()
    } else {
        format!("p{part}:{key}")
    }
}

pub fn parse_part_key(text: &str) -> Result<(u32, &str), KeyError> {
    if let Some(rest) = text.strip_prefix('p') {
        if rest.starts_with(|c: char| c.is_ascii_digit()) {
            let (digits, key) = rest.split_once(':').ok_or(KeyError)?;
            let number = prefixed_number(digits).ok_or(KeyError)?;
            if key.is_empty() || forbidden(key) {
                return Err(KeyError);
            }
            return Ok((number, key));
        }
    }
    if text.is_empty() || forbidden(text) {
        return Err(KeyError);
    }
    Ok((FIRST_PART, text))
}

/// `message_media.file_path` and `MediaJob.file_path`: the path under the archive for part
/// 1, `p2/<path>` for part 2.
pub fn media_path(part: u32, relative: &str) -> String {
    if part <= FIRST_PART {
        relative.to_string()
    } else {
        format!("p{part}/{relative}")
    }
}

/// A first segment shaped `p` and digits is a part prefix and must be canonical: a chat's
/// folder always ends in `_<chat id>`, so no real folder looks like that. The rest of the
/// path is checked by [`super::resolve_plain_file`].
pub fn parse_media_path(text: &str) -> Result<(u32, &str), KeyError> {
    if text.is_empty() {
        return Err(KeyError);
    }
    let first = text.split('/').next().unwrap_or_default();
    if let Some(digits) = first.strip_prefix('p') {
        if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
            let number = prefixed_number(digits).ok_or(KeyError)?;
            let rest = text.get(first.len() + 1..).filter(|rest| !rest.is_empty());
            return rest.map(|rest| (number, rest)).ok_or(KeyError);
        }
    }
    Ok((FIRST_PART, text))
}
