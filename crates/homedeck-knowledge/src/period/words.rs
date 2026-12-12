//! The vocabulary of periods. Everything arrives as a search key: lower case, without accents
//! (`ultimos`, `ano`), with one space between words.

use jiff::civil::Date;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unit {
    Hour,
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Word {
    Today,
    Yesterday,
    /// The rolling one: "the past 7 days".
    Last,
    /// The calendar one before this: "last week" in the sense of Monday to Monday.
    Past,
    This,
    To,
    Number(i64),
    Unit(Unit),
    Month(i8),
    /// An ISO day, month or pair of dates, as its first and last day.
    Iso(Date, Date),
}

const FILLERS: &[&str] = &[
    "за", "в", "во", "на", "с", "со", "от", "the", "in", "on", "for", "over", "during", "from",
    "of", "el", "la", "los", "las", "en", "de", "del", "desde", "durante", "por", "г", "года",
    "году",
];
const TO: &[&str] = &[
    "по", "до", "to", "until", "till", "al", "a", "hasta", "-", "\u{2013}", "\u{2014}", "..",
];
const TODAY: &[&str] = &["сегодня", "today", "hoy"];
const YESTERDAY: &[&str] = &["вчера", "yesterday", "ayer"];
const THIS: &[&str] = &[
    "этой",
    "эта",
    "эту",
    "этом",
    "этот",
    "текущей",
    "текущем",
    "this",
    "current",
    "esta",
    "este",
];
const LAST: &[&str] = &[
    "последние",
    "последних",
    "последний",
    "последнюю",
    "последняя",
    "последнее",
    "past",
    "ultimos",
    "ultimas",
    "ultimo",
    "ultima",
];
const PAST: &[&str] = &[
    "прошлой",
    "прошлая",
    "прошлую",
    "прошлом",
    "прошлый",
    "previous",
    "pasada",
    "pasado",
];
const UNITS: &[(Unit, &[&str])] = &[
    (
        Unit::Hour,
        &[
            "h",
            "ч",
            "час",
            "часа",
            "часов",
            "hour",
            "hours",
            "hora",
            "horas",
        ],
    ),
    (
        Unit::Day,
        &[
            "d",
            "д",
            "день",
            "дня",
            "дней",
            "сутки",
            "суток",
            "day",
            "days",
            "dia",
            "dias",
        ],
    ),
    (
        Unit::Week,
        &[
            "w",
            "неделя",
            "недели",
            "недель",
            "неделю",
            "неделе",
            "week",
            "weeks",
            "semana",
            "semanas",
        ],
    ),
    (
        Unit::Month,
        &[
            "m",
            "месяц",
            "месяца",
            "месяцев",
            "месяце",
            "month",
            "months",
            "mes",
            "meses",
        ],
    ),
    (
        Unit::Year,
        &["y", "год", "лет", "year", "years", "ano", "anos"],
    ),
];
const MONTHS: [&[&str]; 12] = [
    &["январь", "января", "январе", "january", "jan", "enero"],
    &[
        "февраль",
        "февраля",
        "феврале",
        "february",
        "feb",
        "febrero",
    ],
    &["март", "марта", "марте", "march", "mar", "marzo"],
    &["апрель", "апреля", "апреле", "april", "apr", "abril"],
    &["май", "мая", "мае", "may", "mayo"],
    &["июнь", "июня", "июне", "june", "jun", "junio"],
    &["июль", "июля", "июле", "july", "jul", "julio"],
    &["август", "августа", "августе", "august", "aug", "agosto"],
    &[
        "сентябрь",
        "сентября",
        "сентябре",
        "september",
        "sep",
        "septiembre",
        "setiembre",
    ],
    &["октябрь", "октября", "октябре", "october", "oct", "octubre"],
    &["ноябрь", "ноября", "ноябре", "november", "nov", "noviembre"],
    &[
        "декабрь",
        "декабря",
        "декабре",
        "december",
        "dec",
        "diciembre",
    ],
];

/// The meaning of every word; `None` as soon as one is unknown.
pub(super) fn words(key: &str) -> Option<Vec<Word>> {
    let spaced = key.replace("..", " .. ").replace(',', " ");
    let mut found: Vec<Word> = Vec::new();
    let mut anchored = false;
    for token in spaced.split_whitespace() {
        // "current year" ends in the same word that closes "2026 года", hence units first
        // only after a word that asks for one.
        if FILLERS.contains(&token) {
            let is_year = matches!(token, "года" | "году");
            if is_year && asks_for_unit(found.last()) {
                found.push(Word::Unit(Unit::Year));
            }
            anchored = true;
            continue;
        }
        found.extend(one(token)?);
    }
    english_last(&mut found, spaced.split_whitespace());
    // Spanish puts it after the unit: "semana pasada".
    if let [unit @ Word::Unit(_), Word::Past] = found[..] {
        found = vec![Word::Past, unit];
    }
    // A bare "week" says too little; "за неделю" says the last seven days.
    if matches!(found[..], [Word::Unit(_)]) && !anchored {
        return None;
    }
    Some(found)
}

fn asks_for_unit(word: Option<&Word>) -> bool {
    match word {
        Some(Word::This | Word::Past | Word::Last) => true,
        // "3 года", but not "2026 года".
        Some(Word::Number(number)) => *number < 1000,
        _ => false,
    }
}

/// "last week" is the calendar one and "last 2 weeks" is not.
fn english_last<'a>(found: &mut [Word], mut tokens: impl Iterator<Item = &'a str>) {
    if !tokens.any(|token| token == "last") {
        return;
    }
    let counted = found.iter().any(|word| matches!(word, Word::Number(_)));
    for word in found {
        if *word == Word::Last && !counted {
            *word = Word::Past;
        }
    }
}

fn one(token: &str) -> Option<Vec<Word>> {
    let simple = [
        (TO, Word::To),
        (TODAY, Word::Today),
        (YESTERDAY, Word::Yesterday),
        (THIS, Word::This),
        (LAST, Word::Last),
        (PAST, Word::Past),
        (&["last"], Word::Last),
    ];
    if let Some((_, word)) = simple.iter().find(|(tokens, _)| tokens.contains(&token)) {
        return Some(vec![*word]);
    }
    if let Some(unit) = unit(token) {
        return Some(vec![Word::Unit(unit)]);
    }
    if let Some(month) = MONTHS.iter().position(|names| names.contains(&token)) {
        return Some(vec![Word::Month(i8::try_from(month + 1).ok()?)]);
    }
    if let Some((first, last)) = iso(token) {
        return Some(vec![Word::Iso(first, last)]);
    }
    let digits = token.bytes().take_while(u8::is_ascii_digit).count();
    let number = Word::Number(token.get(..digits)?.parse().ok()?);
    match &token[digits..] {
        "" => Some(vec![number]),
        rest => match rest.strip_prefix(['-', '\u{2013}']) {
            Some(end) => Some(vec![number, Word::To, Word::Number(end.parse().ok()?)]),
            None => Some(vec![number, Word::Unit(unit(rest)?)]),
        },
    }
}

fn unit(token: &str) -> Option<Unit> {
    UNITS
        .iter()
        .find(|(_, names)| names.contains(&token))
        .map(|(unit, _)| *unit)
}

/// `2026-11-30` or `2026-11`.
fn iso(token: &str) -> Option<(Date, Date)> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = token.split('-').collect();
    if parts[0].len() != 4 || !parts.iter().all(|part| digits(part)) {
        return None;
    }
    match parts[..] {
        [year, month] if month.len() == 2 => {
            let first = Date::new(year.parse().ok()?, month.parse().ok()?, 1).ok()?;
            Some((first, first.last_of_month()))
        }
        [year, month, day] if month.len() == 2 && day.len() == 2 => {
            let date =
                Date::new(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?).ok()?;
            Some((date, date))
        }
        _ => None,
    }
}
