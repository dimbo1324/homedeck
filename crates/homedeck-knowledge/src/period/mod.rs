//! "Last week" as exact bounds. A model gets dates wrong, so code does this, and every answer
//! shows the bounds that were used.
//!
//! Two readings of "last week" exist. Here the rolling one is "the past week", "7d" or
//! "ultima semana" (the last seven days up to now), and the calendar one is "last week" or
//! "semana pasada" (Monday to Monday). Months and years counted back from now are 30 and 365
//! days long.

mod words;

use homedeck_chats::UtcSeconds;
use homedeck_chats::textnorm::search_key;
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, Zoned};

use words::{Unit, Word, words};

const HOURS_PER_DAY: i64 = 24;
const SECONDS_PER_HOUR: i64 = 3600;
/// Months and years counted back from now are not calendar ones.
const DAYS_IN_A_MONTH_BACK: i64 = 30;
const DAYS_IN_A_YEAR_BACK: i64 = 365;

/// What "now" and "midnight" mean for the person asking.
#[derive(Debug, Clone)]
pub struct PeriodContext {
    pub now: UtcSeconds,
    pub zone: TimeZone,
    pub week_starts_on: Weekday,
}

impl PeriodContext {
    pub fn new(now: UtcSeconds, zone: TimeZone) -> Self {
        Self {
            now,
            zone,
            week_starts_on: Weekday::Monday,
        }
    }

    /// `None` for a name the time zone database does not know.
    pub fn in_zone(now: UtcSeconds, name: &str) -> Option<Self> {
        Some(Self::new(now, TimeZone::get(name).ok()?))
    }

    /// The zone this computer is set to.
    pub fn in_system_zone(now: UtcSeconds) -> Self {
        Self::new(now, TimeZone::system())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPeriod {
    pub since: UtcSeconds,
    /// Exclusive.
    pub until: UtcSeconds,
    /// The name in the time zone database, or the offset when there is none.
    pub time_zone: String,
    /// `2026-12-04 14:10:00 – 2026-12-11 14:10:00 (UTC-03:00)`.
    pub label: String,
    /// What was read.
    pub source: String,
}

/// Reads a period in Russian, English or Spanish, or in ISO 8601. `None` when it is not
/// understood: a guess here would be a wrong answer later.
pub fn resolve(text: &str, context: &PeriodContext) -> Option<ResolvedPeriod> {
    let now = Timestamp::from_second(context.now.0)
        .ok()?
        .to_zoned(context.zone.clone());
    let resolver = Resolver {
        now: &now,
        week_starts_on: context.week_starts_on,
    };
    let (since, until) = resolver.read(&words(&search_key(text))?)?;
    (since < until).then(|| ResolvedPeriod {
        since: UtcSeconds(since.timestamp().as_second()),
        until: UtcSeconds(until.timestamp().as_second()),
        time_zone: context
            .zone
            .iana_name()
            .map_or_else(|| offset(&now), str::to_string),
        label: label(&since, &until),
        source: text.trim().to_string(),
    })
}

fn offset(moment: &Zoned) -> String {
    format!("UTC{}", moment.strftime("%:z"))
}

fn label(since: &Zoned, until: &Zoned) -> String {
    let clock = |moment: &Zoned| moment.strftime("%Y-%m-%d %H:%M:%S").to_string();
    if since.offset() == until.offset() {
        return format!(
            "{} \u{2013} {} ({})",
            clock(since),
            clock(until),
            offset(until)
        );
    }
    format!(
        "{} ({}) \u{2013} {} ({})",
        clock(since),
        offset(since),
        clock(until),
        offset(until)
    )
}

struct Resolver<'a> {
    now: &'a Zoned,
    week_starts_on: Weekday,
}

type Bounds = (Zoned, Zoned);

impl Resolver<'_> {
    fn read(&self, words: &[Word]) -> Option<Bounds> {
        use Word::{Last, Month, Number, Past, This, To, Today, Unit as Of, Yesterday};
        let today = self.now.date();
        match words {
            [Today] => self.until_now(today),
            [Yesterday] => self.days(today.yesterday().ok()?, today.yesterday().ok()?),
            [Of(unit)] | [Last, Of(unit)] => self.back(1, *unit),
            [Number(count), Of(unit)] | [Last, Number(count), Of(unit)] => self.back(*count, *unit),
            [This, Of(unit)] => self.until_now(self.start_of(*unit, today)?),
            [Past, Of(unit)] => {
                let end = self.start_of(*unit, today)?;
                let start = self.start_of(*unit, end.yesterday().ok()?)?;
                self.days(start, end.yesterday().ok()?)
            }
            [Month(month)] => self.month(self.latest_year(*month, 1)?, *month),
            [Month(month), Number(year)] if *year > 31 => self.month(year_of(*year)?, *month),
            [Number(day), Month(month)] | [Month(month), Number(day)] => {
                let day = self.date(None, *month, *day)?;
                self.days(day, day)
            }
            [Number(from), To, Number(to), Month(month), rest @ ..] => {
                self.span((*from, *month), (*to, *month), rest)
            }
            [Month(month), Number(from), To, Number(to), rest @ ..] => {
                self.span((*from, *month), (*to, *month), rest)
            }
            [
                Number(from),
                Month(first),
                To,
                Number(to),
                Month(last),
                rest @ ..,
            ] => self.span((*from, *first), (*to, *last), rest),
            [Number(day), Month(month), Number(year)] => {
                let day = self.date(Some(*year), *month, *day)?;
                self.days(day, day)
            }
            [Word::Iso(first, last)] => self.days(*first, *last),
            [Word::Iso(first, _), To, Word::Iso(_, last)] => self.days(*first, *last),
            [Number(year)] => {
                let year = year_of(*year)?;
                self.days(Date::new(year, 1, 1).ok()?, Date::new(year, 12, 31).ok()?)
            }
            _ => None,
        }
    }

    /// Midnight of `day`, or the first moment that exists when the clock skips midnight.
    fn midnight(&self, day: Date) -> Option<Zoned> {
        day.to_zoned(self.now.time_zone().clone()).ok()
    }

    /// Both days included.
    fn days(&self, first: Date, last: Date) -> Option<Bounds> {
        Some((self.midnight(first)?, self.midnight(last.tomorrow().ok()?)?))
    }

    fn until_now(&self, first: Date) -> Option<Bounds> {
        Some((self.midnight(first)?, self.now.clone()))
    }

    fn back(&self, count: i64, unit: Unit) -> Option<Bounds> {
        let hours = match unit {
            Unit::Hour => 1,
            Unit::Day => HOURS_PER_DAY,
            Unit::Week => 7 * HOURS_PER_DAY,
            Unit::Month => DAYS_IN_A_MONTH_BACK * HOURS_PER_DAY,
            Unit::Year => DAYS_IN_A_YEAR_BACK * HOURS_PER_DAY,
        };
        let seconds = count.checked_mul(hours)?.checked_mul(SECONDS_PER_HOUR)?;
        let since = self
            .now
            .checked_sub(Span::new().try_seconds(seconds).ok()?)
            .ok()?;
        Some((since, self.now.clone()))
    }

    fn start_of(&self, unit: Unit, day: Date) -> Option<Date> {
        match unit {
            Unit::Hour => None,
            Unit::Day => Some(day),
            Unit::Week => {
                let into = day.weekday().since(self.week_starts_on);
                day.checked_sub(Span::new().days(into)).ok()
            }
            Unit::Month => Some(day.first_of_month()),
            Unit::Year => Some(day.first_of_year()),
        }
    }

    /// The year of the latest `day`.`month` that has begun.
    fn latest_year(&self, month: i8, day: i64) -> Option<i16> {
        let today = self.now.date();
        let day = i8::try_from(day).ok()?;
        let passed = (month, day) <= (today.month(), today.day());
        Some(today.year() - i16::from(!passed))
    }

    fn month(&self, year: i16, month: i8) -> Option<Bounds> {
        let first = Date::new(year, month, 1).ok()?;
        self.days(first, first.last_of_month())
    }

    fn date(&self, year: Option<i64>, month: i8, day: i64) -> Option<Date> {
        let year = match year {
            Some(year) => year_of(year)?,
            None => self.latest_year(month, day)?,
        };
        Date::new(year, month, i8::try_from(day).ok()?).ok()
    }

    /// `rest` may hold the year. Without one the span is the latest that has begun.
    fn span(&self, from: (i64, i8), to: (i64, i8), rest: &[Word]) -> Option<Bounds> {
        let crosses_new_year = from.1 > to.1;
        let (first_year, last_year) = match rest {
            [] => {
                let first = self.latest_year(from.1, from.0)?;
                (first, first + i16::from(crosses_new_year))
            }
            [Word::Number(year)] => {
                let last = year_of(*year)?;
                (last - i16::from(crosses_new_year), last)
            }
            _ => return None,
        };
        self.days(
            self.date(Some(first_year.into()), from.1, from.0)?,
            self.date(Some(last_year.into()), to.1, to.0)?,
        )
    }
}

fn year_of(number: i64) -> Option<i16> {
    i16::try_from(number)
        .ok()
        .filter(|year| (2000..=2100).contains(year))
}
