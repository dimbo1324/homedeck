//! Text keys and exact-copy hashes, the same as the desktop's index computes them.

/// The search key of a text: NFKD-folded, lower-cased, accents and `ё` folded, whitespace
/// collapsed (ChatImport's folding, `homedeck_chats::textnorm`).
pub fn search_key(text: &str) -> String {
    homedeck_chats::textnorm::search_key(text)
}

/// The exact-copy hash of a text (spec F-IDX-5): digits written as `0` and links as `<url>`,
/// so a changed price or tracking link does not make a new text. `None` for a text too short
/// to be a copy ("thanks").
pub fn text_hash(text: &str) -> Option<i64> {
    homedeck_knowledge::dupes::dup_key(&search_key(text))
}

/// Characters in a text, the threshold unit of the enrichment levels (spec §6.3).
pub fn char_len(text: &str) -> usize {
    text.chars().count()
}

/// Whether a text deserves an embedding (level 1): at least 15 characters of something other
/// than links and whitespace.
pub fn worth_embedding(text: &str) -> bool {
    const MIN_CHARS: usize = 15;
    let meaningful = text
        .split_whitespace()
        .filter(|word| !crate::urls::looks_like_url(word))
        .map(|word| word.chars().filter(|c| c.is_alphanumeric()).count())
        .sum::<usize>();
    meaningful >= MIN_CHARS
}

/// A fragment of `text` around the first occurrence of any of `needles` (already search
/// keys), at most `max_chars` long, with the match wrapped in `«…»`. Falls back to the
/// start of the text when nothing matches (a semantic hit).
pub fn snippet(text: &str, needles: &[String], max_chars: usize) -> String {
    let lowered: Vec<char> = text.chars().collect();
    let key: Vec<char> = search_key(text).chars().collect();
    // The search key keeps one character per source character for the scripts we index
    // (Latin, Cyrillic); when it does not, positions are not comparable and we fall back.
    let aligned = key.len() == lowered.len();
    let hit = if aligned {
        needles
            .iter()
            .filter(|needle| !needle.is_empty())
            .filter_map(|needle| {
                let needle: Vec<char> = needle.chars().collect();
                find(&key, &needle).map(|start| (start, needle.len()))
            })
            .min_by_key(|(start, _)| *start)
    } else {
        None
    };
    match hit {
        Some((start, len)) => {
            let context = max_chars.saturating_sub(len) / 2;
            let from = start.saturating_sub(context);
            let to = (start + len + context).min(lowered.len());
            let mut out = String::new();
            if from > 0 {
                out.push('…');
            }
            out.extend(&lowered[from..start]);
            out.push('«');
            out.extend(&lowered[start..start + len]);
            out.push('»');
            out.extend(&lowered[start + len..to]);
            if to < lowered.len() {
                out.push('…');
            }
            out
        }
        None => {
            let mut out: String = lowered.iter().take(max_chars).collect();
            if lowered.len() > max_chars {
                out.push('…');
            }
            out
        }
    }
}

fn find(haystack: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len()).find(|&i| haystack[i..i + needle.len()] == *needle)
}

#[cfg(test)]
mod tests;
