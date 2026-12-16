use std::fmt;

use homedeck_core::time::{UtcDateTime, parse_iso8601_to_unix_seconds};

/// A moment in whole seconds since the Unix epoch, UTC.
///
/// Every date of the archive is one of these in memory and `YYYY-MM-DDTHH:MM:SSZ` on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UtcSeconds(pub i64);

impl UtcSeconds {
    /// Reads what Python's `datetime.fromisoformat` read for ChatImport: any offset and any
    /// fraction, reduced to whole UTC seconds. A date without an offset is refused, since
    /// Python resolved it in the machine's own zone and the archive never holds one.
    pub fn parse(text: &str) -> Option<Self> {
        parse_iso8601_to_unix_seconds(text).map(Self)
    }

    /// The on-disk form, `2026-11-30T15:04:05Z`.
    pub fn format_z(self) -> String {
        UtcDateTime::from_unix_seconds(self.0).format_iso8601_utc()
    }

    /// `YYYY-MM`, the month of a part's name.
    pub fn month_key(self) -> String {
        let date = UtcDateTime::from_unix_seconds(self.0);
        format!("{:04}-{:02}", date.year, date.month)
    }

    /// The first second of the month `YYYY-MM`.
    pub fn month_start(month: &str) -> Option<Self> {
        Self::parse(&format!("{month}-01T00:00:00Z"))
    }
}

const MONTHS_IN_YEAR: u8 = 12;

/// The month after `YYYY-MM`, in the same form.
pub fn next_month_key(month: &str) -> Option<String> {
    let (year, number) = month.split_once('-')?;
    let (year, number): (u16, u8) = (year.parse().ok()?, number.parse().ok()?);
    Some(if number == MONTHS_IN_YEAR {
        format!("{:04}-01", year + 1)
    } else {
        format!("{year:04}-{:02}", number + 1)
    })
}

impl fmt::Display for UtcSeconds {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.format_z())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_with_offsets_and_fractions_are_read_as_utc() {
        for text in [
            "2026-11-30T15:04:05Z",
            "2026-11-30T15:04:05+00:00",
            "2026-11-30T15:04:05.987654Z",
            "2026-11-30T12:04:05-03:00",
        ] {
            let parsed = UtcSeconds::parse(text).expect(text);
            assert_eq!(parsed.format_z(), "2026-11-30T15:04:05Z", "{text}");
        }
    }

    #[test]
    fn the_month_is_the_utc_month() {
        let late = UtcSeconds::parse("2026-11-30T23:30:00-03:00").expect("valid");
        assert_eq!(late.month_key(), "2026-12");
    }

    #[test]
    fn a_month_starts_at_its_first_second_and_is_followed_by_the_next() {
        assert_eq!(
            UtcSeconds::month_start("2026-11")
                .map(UtcSeconds::format_z)
                .as_deref(),
            Some("2026-11-01T00:00:00Z")
        );
        assert_eq!(next_month_key("2026-11").as_deref(), Some("2026-12"));
        assert_eq!(next_month_key("2026-12").as_deref(), Some("2027-01"));
        assert_eq!(next_month_key("nope"), None);
        assert_eq!(UtcSeconds::month_start("nope"), None);
    }
}
