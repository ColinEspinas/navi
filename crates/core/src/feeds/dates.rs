//! The dates feeds give their items, as seconds since the Unix epoch.
//!
//! RSS writes them as mail does (RFC 822: `Mon, 02 Jan 2006 15:04:05
//! GMT`), Atom and JSON Feed as RFC 3339 (`2006-01-02T15:04:05Z`). Feeds
//! written by hand stray from both: a day of one digit, no day of the week,
//! a full month name, a zone named by its letters or not at all, a year of
//! two digits. Each is read here as best it can be; a date that cannot be
//! is none, and the item keeps its place in the feed.

/// The date `text` says, in seconds since the Unix epoch, read as RFC 3339
/// or as RFC 822, leniently. A date without a zone is taken as UTC.
pub fn parse(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    rfc3339(text).or_else(|| rfc822(text))
}

/// Days from 1970-01-01 to the date, in the proleptic Gregorian calendar.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let month = i64::from(month);
    let day_of_year =
        (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = of_era * 365 + of_era / 4 - of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn seconds(
    (year, month, day): (i64, u32, u32),
    (hour, minute, second): (u32, u32, u32),
    offset: i64,
) -> Option<i64> {
    let valid = (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour <= 24
        && minute < 60
        && second <= 60;
    valid.then(|| {
        days_from_civil(year, month, day) * 86_400
            + i64::from(hour) * 3_600
            + i64::from(minute) * 60
            + i64::from(second)
            - offset
    })
}

/// The leading digits of `text`, as a number, and what follows them.
fn number(text: &str) -> Option<(u32, &str)> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    if end == 0 {
        return None;
    }
    Some((text[..end].parse().ok()?, &text[end..]))
}

/// An offset written `+01:00`, `+0100`, `+01` or `Z`, in seconds east of
/// UTC.
fn numeric_offset(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("z") {
        return Some(0);
    }
    let (sign, rest) = match text.chars().next()? {
        '+' => (1, &text[1..]),
        '-' => (-1, &text[1..]),
        _ => return None,
    };
    let digits: String = rest.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != rest.len() - rest.matches(':').count() {
        return None;
    }
    let (hours, minutes) = match digits.len() {
        1 | 2 => (digits.parse::<i64>().ok()?, 0),
        3 | 4 => {
            let split = digits.len() - 2;
            (
                digits[..split].parse::<i64>().ok()?,
                digits[split..].parse::<i64>().ok()?,
            )
        }
        _ => return None,
    };
    (hours <= 23 && minutes < 60).then_some(sign * (hours * 3_600 + minutes * 60))
}

/// `2006-01-02T15:04:05.123+01:00`, with a space for the `T`, without
/// seconds, or the date alone.
fn rfc3339(text: &str) -> Option<i64> {
    let (year, rest) = number(text)?;
    let rest = rest.strip_prefix('-')?;
    let (month, rest) = number(rest)?;
    let rest = rest.strip_prefix('-')?;
    let (day, rest) = number(rest)?;
    let date = (i64::from(year), month, day);
    let Some(rest) = rest.strip_prefix(['T', 't', ' ']) else {
        return rest
            .trim()
            .is_empty()
            .then(|| seconds(date, (0, 0, 0), 0))?;
    };
    let (hour, rest) = number(rest)?;
    let rest = rest.strip_prefix(':')?;
    let (minute, mut rest) = number(rest)?;
    let mut second = 0;
    if let Some(after) = rest.strip_prefix(':') {
        let (read, after) = number(after)?;
        second = read;
        rest = after;
    }
    // A fraction of a second says nothing a row needs.
    if let Some(after) = rest.strip_prefix(['.', ',']) {
        rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let offset = match rest.trim() {
        "" => 0,
        zone => numeric_offset(zone).or_else(|| named_offset(zone))?,
    };
    seconds(date, (hour, minute, second), offset)
}

/// The offset of a zone named by its letters, as RFC 822 lists them.
fn named_offset(zone: &str) -> Option<i64> {
    let hours = match zone.to_ascii_uppercase().as_str() {
        "GMT" | "UT" | "UTC" | "Z" => 0,
        "EST" => -5,
        "EDT" => -4,
        "CST" => -6,
        "CDT" => -5,
        "MST" => -7,
        "MDT" => -6,
        "PST" => -8,
        "PDT" => -7,
        "CET" => 1,
        "CEST" => 2,
        "BST" => 1,
        _ => return None,
    };
    Some(hours * 3_600)
}

fn month_named(word: &str) -> Option<u32> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let word = word.to_ascii_lowercase();
    let word = word.trim_end_matches('.');
    if word.len() < 3 {
        return None;
    }
    // "Sept" is written too.
    let start = word.get(..3)?;
    MONTHS
        .iter()
        .position(|month| *month == start)
        .map(|at| at as u32 + 1)
}

/// `Mon, 02 Jan 2006 15:04:05 GMT` and the ways feeds stray from it: the
/// parts are told apart by what they look like, not by where they stand.
fn rfc822(text: &str) -> Option<i64> {
    let mut day = None;
    let mut month = None;
    let mut year = None;
    let mut time = None;
    let mut offset = None;
    for word in text.split([' ', ',', '\t']).filter(|word| !word.is_empty()) {
        if word.contains(':') && time.is_none() && word.starts_with(|c: char| c.is_ascii_digit()) {
            // A time can carry its zone: `15:04:05+0100`, `15:04:05Z`.
            let zone_at = word.find(['+', '-', 'Z', 'z']);
            let (clock, zone) = match zone_at {
                Some(at) => (&word[..at], Some(&word[at..])),
                None => (word, None),
            };
            let mut parts = clock.split(':').map(str::parse::<u32>);
            let hour = parts.next()?.ok()?;
            let minute = parts.next()?.ok()?;
            let second = parts.next().transpose().ok()?.unwrap_or(0);
            time = Some((hour, minute, second));
            if let Some(zone) = zone {
                offset = Some(numeric_offset(zone)?);
            }
        } else if let Some(read) = month_named(word).filter(|_| month.is_none()) {
            month = Some(read);
        } else if word.starts_with(['+', '-']) {
            offset = Some(numeric_offset(word)?);
        } else if word.chars().all(|c| c.is_ascii_digit()) {
            let value: u32 = word.parse().ok()?;
            if word.len() >= 3 || day.is_some() {
                year = Some(match (word.len(), value) {
                    // Two digits: this century up to 49, the last from 50.
                    (2, value) if value < 50 => 2000 + i64::from(value),
                    (2, value) => 1900 + i64::from(value),
                    (_, value) => i64::from(value),
                });
            } else {
                day = Some(value);
            }
        } else if let Some(zone) = named_offset(word) {
            offset = Some(zone);
        }
        // A day of the week, or a word not understood, says nothing.
    }
    seconds(
        (year?, month?, day?),
        time.unwrap_or((0, 0, 0)),
        offset.unwrap_or(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2006-01-02T15:04:05Z.
    const REFERENCE: i64 = 1_136_214_245;

    #[test]
    fn rfc_3339_dates_are_read_with_their_offsets() {
        assert_eq!(parse("2006-01-02T15:04:05Z"), Some(REFERENCE));
        assert_eq!(parse("2006-01-02T16:04:05+01:00"), Some(REFERENCE));
        assert_eq!(parse("2006-01-02T10:04:05-0500"), Some(REFERENCE));
        assert_eq!(parse("2006-01-02t15:04:05.999z"), Some(REFERENCE));
        assert_eq!(parse("2006-01-02 15:04:05"), Some(REFERENCE));
        assert_eq!(parse("2006-01-02T15:04Z"), Some(REFERENCE - 5));
        assert_eq!(
            parse("2006-01-02"),
            Some(REFERENCE - 15 * 3_600 - 4 * 60 - 5)
        );
    }

    #[test]
    fn rfc_822_dates_are_read_as_rss_writes_them() {
        assert_eq!(parse("Mon, 02 Jan 2006 15:04:05 GMT"), Some(REFERENCE));
        assert_eq!(parse("Mon, 02 Jan 2006 15:04:05 +0000"), Some(REFERENCE));
        assert_eq!(parse("Mon, 02 Jan 2006 10:04:05 EST"), Some(REFERENCE));
        assert_eq!(parse("Mon, 02 Jan 2006 07:04:05 -0800"), Some(REFERENCE));
    }

    #[test]
    fn odd_dates_are_read_too() {
        // No day of the week, a day of one digit, a full month name.
        assert_eq!(parse("2 January 2006 15:04:05 GMT"), Some(REFERENCE));
        // The month first, as some write it.
        assert_eq!(parse("Jan 2, 2006 15:04:05"), Some(REFERENCE));
        // No zone: UTC. A year of two digits.
        assert_eq!(parse("Mon, 02 Jan 06 15:04:05"), Some(REFERENCE));
        // An offset with a colon, and a full day name.
        assert_eq!(
            parse("Monday, 02 Jan 2006 16:04:05 +01:00"),
            Some(REFERENCE)
        );
        // The zone stuck to the time.
        assert_eq!(parse("02 Jan 2006 15:04:05Z"), Some(REFERENCE));
        // No time: midnight.
        assert_eq!(
            parse("02 Jan 2006"),
            Some(REFERENCE - 15 * 3_600 - 4 * 60 - 5)
        );
        assert_eq!(parse("Sept 2 2006"), parse("2006-09-02"));
    }

    #[test]
    fn what_is_no_date_is_none() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("yesterday"), None);
        assert_eq!(parse("2006-13-02"), None);
        assert_eq!(parse("Mon, 32 Jan 2006 15:04:05 GMT"), None);
        assert_eq!(parse("Mon, 02 Foo 2006"), None);
    }

    #[test]
    fn dates_before_the_epoch_and_leap_days_count_right() {
        assert_eq!(parse("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse("1969-12-31T23:59:59Z"), Some(-1));
        assert_eq!(parse("2024-02-29T00:00:00Z"), Some(1_709_164_800));
        assert_eq!(parse("2000-03-01T00:00:00Z"), Some(951_868_800));
    }
}
