//! Text keys that behave the same for Cyrillic, Spanish and English input: matching what a
//! person typed (`fold`, `search_key`) and safe ASCII folder names (`transliterate`,
//! `slugify`). Pure functions, ported from ChatImport's `textnorm.py` and `search_fold.py`.
//!
//! The Unicode tables ChatImport relied on (full case folding, the `Mn` category, decimal
//! digits) are generated from Python's own database into `tables.rs`.

mod tables;

use unicode_normalization::UnicodeNormalization;

pub use tables::UNICODE_VERSION;

const SLUG_MAX: usize = 40;
const SLUG_FALLBACK: &str = "chat";
/// The lower-case letters "a" to "ya" of the Russian alphabet are consecutive from here.
const RUSSIAN_FIRST: u32 = 0x0430;
const RUSSIAN_LETTERS: u32 = 32;
const CYRILLIC_FIRST: u32 = 0x0400;
const CYRILLIC_LAST: u32 = 0x052F;

/// Latin for U+0430 through U+044F in order; `-` marks the silent hard and soft signs.
const RUSSIAN_ALPHABET: [&str; 32] = [
    "a", "b", "v", "g", "d", "e", "zh", "z", "i", "i", "k", "l", "m", "n", "o", "p", "r", "s", "t",
    "u", "f", "kh", "ts", "ch", "sh", "shch", "-", "y", "-", "e", "yu", "ya",
];

const EXTRA_LETTERS: [(char, &str); 14] = [
    ('\u{451}', "yo"),
    ('\u{456}', "i"),
    ('\u{457}', "yi"),
    ('\u{454}', "ye"),
    ('\u{491}', "g"),
    ('\u{45E}', "u"),
    ('\u{DF}', "ss"),
    ('\u{F8}', "o"),
    ('\u{142}', "l"),
    ('\u{E6}', "ae"),
    ('\u{153}', "oe"),
    ('\u{111}', "d"),
    ('\u{FE}', "th"),
    ('\u{F0}', "d"),
];

/// Whitespace as Python's `str.isspace` and the regex `\s` count it: Unicode `White_Space`
/// plus the four information separators U+001C to U+001F.
pub fn is_python_space(character: char) -> bool {
    character.is_whitespace() || ('\u{1C}'..='\u{1F}').contains(&character)
}

/// Python's `str.strip()` with no argument.
pub fn trim_python_space(text: &str) -> &str {
    text.trim_matches(is_python_space)
}

fn casefold_char(character: char, out: &mut String) {
    if let Ok(position) =
        tables::CASEFOLD_DIFFERENCES.binary_search_by_key(&character, |&(key, _)| key)
    {
        out.push_str(tables::CASEFOLD_DIFFERENCES[position].1);
    } else {
        out.extend(character.to_lowercase());
    }
}

/// Python's `str.casefold()`.
pub fn casefold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        casefold_char(character, &mut out);
    }
    out
}

/// NFC, case-folded, runs of whitespace collapsed to one space and trimmed: the key for
/// matching user input.
pub fn fold(text: &str) -> String {
    let folded = casefold(&text.nfc().collect::<String>());
    let mut out = String::with_capacity(folded.len());
    let mut pending_space = false;
    for character in folded.chars() {
        if is_python_space(character) {
            pending_space = !out.is_empty();
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(character);
        }
    }
    out
}

fn lowercase_latin(character: char) -> Option<&'static str> {
    let code = character as u32;
    if (RUSSIAN_FIRST..RUSSIAN_FIRST + RUSSIAN_LETTERS).contains(&code) {
        let latin = RUSSIAN_ALPHABET[(code - RUSSIAN_FIRST) as usize];
        return Some(if latin == "-" { "" } else { latin });
    }
    EXTRA_LETTERS
        .iter()
        .find(|(letter, _)| *letter == character)
        .map(|&(_, latin)| latin)
}

fn capitalize(latin: &str) -> String {
    let mut characters = latin.chars();
    characters
        .next()
        .map(|first| first.to_ascii_uppercase().to_string() + characters.as_str())
        .unwrap_or_default()
}

fn transliterate_char(character: char) -> Option<String> {
    if let Some(latin) = lowercase_latin(character) {
        return Some(latin.to_string());
    }
    let mut lowered = character.to_lowercase();
    let lower = lowered.next()?;
    if lowered.next().is_some() || lower == character {
        return None;
    }
    let latin = lowercase_latin(lower)?;
    let mut raised = lower.to_uppercase();
    (raised.next() == Some(character) && raised.next().is_none()).then(|| capitalize(latin))
}

/// Cyrillic to Latin, then accents and other European letters to plain ASCII.
pub fn transliterate(text: &str) -> String {
    let mut latin = String::with_capacity(text.len());
    for character in text.nfc() {
        match transliterate_char(character) {
            Some(replacement) => latin.push_str(&replacement),
            None => latin.push(character),
        }
    }
    latin.nfkd().filter(char::is_ascii).collect()
}

/// A safe ASCII folder component; Cyrillic is transliterated, accents are dropped.
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    for character in transliterate(name).chars().map(|c| c.to_ascii_lowercase()) {
        let safe = character.is_ascii_lowercase()
            || character.is_ascii_digit()
            || matches!(character, '-' | '_');
        let written = if safe { character } else { '_' };
        if written == '_' && slug.ends_with('_') {
            continue;
        }
        slug.push(written);
    }
    slug.truncate(SLUG_MAX);
    let slug = slug.trim_matches(['_', '-']);
    if slug.is_empty() {
        SLUG_FALLBACK.to_string()
    } else {
        slug.to_string()
    }
}

fn is_nonspacing_mark(character: char) -> bool {
    let code = character as u32;
    tables::NONSPACING_MARKS
        .binary_search_by(|&(low, high)| {
            if code < low {
                std::cmp::Ordering::Greater
            } else if code > high {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn is_cyrillic(character: Option<char>) -> bool {
    character.is_some_and(|c| (CYRILLIC_FIRST..=CYRILLIC_LAST).contains(&(c as u32)))
}

/// The value of a decimal digit of any script (Unicode `Nd`), as Python's `int()` reads it.
pub fn decimal_digit_value(character: char) -> Option<u32> {
    if character.is_ascii_digit() {
        return character.to_digit(10);
    }
    let code = character as u32;
    let position = tables::DECIMAL_DIGIT_ZEROS.partition_point(|&zero| zero <= code);
    let zero = *tables::DECIMAL_DIGIT_ZEROS.get(position.checked_sub(1)?)?;
    (code - zero < 10).then_some(code - zero)
}

/// Case-folded, accent-free, yo-as-ye key with collapsed spaces.
///
/// Combining marks are dropped from Latin and other scripts, so `cafe` finds an accented e;
/// after a Cyrillic letter they are kept, so the short i with a breve stays distinct from
/// plain i. Both the stored text and the typed query go through this one function.
pub fn search_key(text: &str) -> String {
    let cleaned: String = text.chars().filter(|&c| c != '\0').collect();
    let folded: String = fold(&cleaned)
        .chars()
        .map(|c| if c == '\u{451}' { '\u{435}' } else { c })
        .collect();
    let mut kept = String::with_capacity(folded.len());
    let mut base = None;
    for character in folded.nfd() {
        if is_nonspacing_mark(character) {
            if is_cyrillic(base) {
                kept.push(character);
            }
            continue;
        }
        base = Some(character);
        kept.push(character);
    }
    fold(&kept)
}
