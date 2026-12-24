//! Dates and times for templates and daily notes: the local wall clock, and Moment-style
//! formats (`YYYY-MM-DD`, `dddd D MMMM`, `HH:mm`), the syntax Obsidian's users write.

/// A wall-clock moment. `weekday`: 0 is Sunday.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateTime {
    /// The year.
    pub year: i64,
    /// From 1.
    pub month: u32,
    /// From 1.
    pub day: u32,
    /// From 0 to 23.
    pub hour: u32,
    /// From 0 to 59.
    pub minute: u32,
    /// From 0 to 59.
    pub second: u32,
    /// From 0 (Sunday) to 6.
    pub weekday: u32,
}

/// The civil date of a day count since 1970-01-01 (Howard Hinnant's algorithm).
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days.saturating_add(719_468);
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let y = yoe.saturating_add(era.saturating_mul(400)).saturating_add(i64::from(m <= 2));
    (y, m, d)
}

/// The day count since 1970-01-01 of a civil date (the inverse of [`civil_from_days`]).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y.saturating_sub(1) } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(m);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era.saturating_mul(146_097).saturating_add(doe).saturating_sub(719_468)
}

impl DateTime {
    /// The moment `secs` seconds after 1970-01-01 00:00 (already shifted to the wanted zone).
    pub fn from_unix(secs: i64) -> DateTime {
        let days = secs.div_euclid(86_400);
        let rest = secs.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        let n = |x: i64| u32::try_from(x).unwrap_or(0);
        DateTime {
            year,
            month,
            day,
            hour: n(rest / 3600),
            minute: n(rest % 3600 / 60),
            second: n(rest % 60),
            weekday: n(days.saturating_add(4).rem_euclid(7)),
        }
    }

    /// `YYYY-MM-DD`, optionally followed by `THH:MM` and `:SS` (a space works for the `T`).
    pub fn parse(s: &str) -> Option<DateTime> {
        let num =
            |a: usize, b: usize| s.get(a..b).filter(|t| t.bytes().all(|c| c.is_ascii_digit()))?.parse::<i64>().ok();
        let sep = |i: usize, c: &[u8]| s.as_bytes().get(i).is_some_and(|b| c.contains(b));
        if !(sep(4, b"-") && sep(7, b"-")) {
            return None;
        }
        let (y, m, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
        let (hh, mm, ss) = match s.len() {
            10 => (0, 0, 0),
            16 if sep(10, b"T ") && sep(13, b":") => (num(11, 13)?, num(14, 16)?, 0),
            19 if sep(10, b"T ") && sep(13, b":") && sep(16, b":") => (num(11, 13)?, num(14, 16)?, num(17, 19)?),
            _ => return None,
        };
        let (m, d) = (u32::try_from(m).ok()?, u32::try_from(d).ok()?);
        if !(1..=12).contains(&m) || d == 0 || d > 31 || hh > 23 || mm > 59 || ss > 59 {
            return None;
        }
        let days = days_from_civil(y, m, d);
        // A day past the month's end (`02-30`) is refused rather than rolled over.
        if civil_from_days(days) != (y, m, d) {
            return None;
        }
        Some(DateTime::from_unix(days.saturating_mul(86_400).saturating_add(hh * 3600 + mm * 60 + ss)))
    }
}

/// The time now. On the web `std`'s clock panics: the browser's gives it.
pub fn system_now() -> std::time::SystemTime {
    #[cfg(target_arch = "wasm32")]
    return std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64((js_sys::Date::now() / 1000.0).max(0.0));
    #[cfg(not(target_arch = "wasm32"))]
    std::time::SystemTime::now()
}

/// Seconds since 1970 (universal time).
pub fn seconds() -> u64 {
    system_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Now, on the local wall clock (UTC where the zone is unknown, as on the web).
pub fn now() -> DateTime {
    let secs = i64::try_from(seconds()).unwrap_or(0);
    DateTime::from_unix(secs.saturating_add(local_offset()))
}

/// A Unix time (seconds) on the local wall clock.
pub fn local(secs: i64) -> DateTime {
    DateTime::from_unix(secs.saturating_add(local_offset()))
}

#[cfg(not(target_arch = "wasm32"))]
fn local_offset() -> i64 {
    use chrono::Offset;
    i64::from(chrono::Local::now().offset().fix().local_minus_utc())
}

#[cfg(target_arch = "wasm32")]
fn local_offset() -> i64 {
    0
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

fn ordinal(n: u32) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// Format with Moment-style tokens: `YYYY YY MMMM MMM MM M Do DD D dddd ddd dd d HH H hh h mm
/// m ss s A a`; `[text]` is copied as is, any other character too.
pub fn format(fmt: &str, t: &DateTime) -> String {
    let month = MONTHS.get(t.month.saturating_sub(1) as usize).copied().unwrap_or("");
    let day = DAYS.get(t.weekday as usize).copied().unwrap_or("");
    let short = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    let h12 = if t.hour.is_multiple_of(12) { 12 } else { t.hour % 12 };
    let tokens: [(&str, String); 23] = [
        ("YYYY", format!("{:04}", t.year)),
        ("YY", format!("{:02}", t.year.rem_euclid(100))),
        ("MMMM", month.to_string()),
        ("MMM", short(month, 3)),
        ("MM", format!("{:02}", t.month)),
        ("M", t.month.to_string()),
        ("Do", ordinal(t.day)),
        ("DD", format!("{:02}", t.day)),
        ("D", t.day.to_string()),
        ("dddd", day.to_string()),
        ("ddd", short(day, 3)),
        ("dd", short(day, 2)),
        ("d", t.weekday.to_string()),
        ("HH", format!("{:02}", t.hour)),
        ("H", t.hour.to_string()),
        ("hh", format!("{h12:02}")),
        ("h", h12.to_string()),
        ("mm", format!("{:02}", t.minute)),
        ("m", t.minute.to_string()),
        ("ss", format!("{:02}", t.second)),
        ("s", t.second.to_string()),
        ("A", if t.hour < 12 { "AM" } else { "PM" }.to_string()),
        ("a", if t.hour < 12 { "am" } else { "pm" }.to_string()),
    ];
    let mut out = String::new();
    let mut rest = fmt;
    'outer: while let Some(c) = rest.chars().next() {
        if c == '['
            && let Some(end) = rest.find(']')
        {
            out.push_str(rest.get(1..end).unwrap_or(""));
            rest = rest.get(end.saturating_add(1)..).unwrap_or("");
            continue;
        }
        for (tok, val) in &tokens {
            if let Some(r) = rest.strip_prefix(tok) {
                out.push_str(val);
                rest = r;
                continue 'outer;
            }
        }
        out.push(c);
        rest = rest.get(c.len_utf8()..).unwrap_or("");
    }
    out
}

/// The day a text written in `fmt` names (`2026-11-20` in `YYYY-MM-DD`): the inverse of
/// [`format()`] for the formats of numbers (`YYYY YY MM M DD D`; the time's `HH H mm m ss s` are
/// read and left aside). `None` when the text doesn't follow the format, the day doesn't exist,
/// or the format names months or days in words, which can't be read back for sure.
pub fn parse_day(fmt: &str, text: &str) -> Option<(i64, u32, u32)> {
    /// Digits taken by a token: at least, at most.
    const NUMBERS: [(&str, usize, usize); 12] = [
        ("YYYY", 4, 4),
        ("YY", 2, 2),
        ("MM", 2, 2),
        ("M", 1, 2),
        ("DD", 2, 2),
        ("D", 1, 2),
        ("HH", 2, 2),
        ("H", 1, 2),
        ("mm", 2, 2),
        ("m", 1, 2),
        ("ss", 2, 2),
        ("s", 1, 2),
    ];
    const WORDS: [&str; 10] = ["MMMM", "MMM", "Do", "dddd", "ddd", "dd", "d", "A", "a", "hh"];
    let (mut year, mut month, mut day) = (None, None, None);
    let (mut f, mut t) = (fmt, text);
    'outer: while let Some(c) = f.chars().next() {
        if c == '['
            && let Some(end) = f.find(']')
        {
            t = t.strip_prefix(f.get(1..end)?)?;
            f = f.get(end.saturating_add(1)..)?;
            continue;
        }
        if WORDS.iter().any(|w| f.starts_with(w)) || f.starts_with('h') {
            return None;
        }
        for (tok, least, most) in NUMBERS {
            if let Some(rest) = f.strip_prefix(tok) {
                let digits = t.bytes().take(most).take_while(u8::is_ascii_digit).count();
                if digits < least {
                    return None;
                }
                let n: i64 = t.get(..digits)?.parse().ok()?;
                match tok {
                    "YYYY" => year = Some(n),
                    "YY" => year = Some(2000 + n),
                    "MM" | "M" => month = Some(u32::try_from(n).ok()?),
                    "DD" | "D" => day = Some(u32::try_from(n).ok()?),
                    _ => {}
                }
                t = t.get(digits..)?;
                f = rest;
                continue 'outer;
            }
        }
        t = t.strip_prefix(c)?;
        f = f.get(c.len_utf8()..)?;
    }
    let (y, m, d) = (year?, month?, day?);
    let real = t.is_empty() && civil_from_days(days_from_civil(y, m, d)) == (y, m, d);
    real.then_some((y, m, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_read_back_from_its_format() {
        assert_eq!(parse_day("YYYY-MM-DD", "2026-11-20"), Some((2026, 11, 20)));
        assert_eq!(parse_day("DD.MM.YY", "05.03.26"), Some((2026, 3, 5)));
        assert_eq!(parse_day("[Journal] D-M-YYYY", "Journal 5-3-2026"), Some((2026, 3, 5)));
        assert_eq!(parse_day("YYYY/MM/YYYY-MM-DD", "2026/11/2026-11-20"), Some((2026, 11, 20)));
        assert_eq!(parse_day("YYYYMMDDHHmm", "202611202130"), Some((2026, 11, 20)));
        for (fmt, text) in [
            ("YYYY-MM-DD", "2026-02-30"),
            ("YYYY-MM-DD", "2026-11-20 copy"),
            ("YYYY-MM-DD", "Notes"),
            ("YYYY-MM-DD", "２０２６-11-20"),
            ("dddd D MMMM YYYY", "Friday 20 November 2026"),
            ("YYYY-MM", "2026-11"),
        ] {
            assert_eq!(parse_day(fmt, text), None, "{fmt} {text}");
        }
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_746), (2026, 10, 20));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        for d in [-800_000, -1, 0, 11_016, 20_746, 3_000_000] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
    }

    #[test]
    fn moment_formats() {
        let t = DateTime::parse("2026-10-21T09:05:03").unwrap();
        assert_eq!(t.weekday, 3);
        assert_eq!(format("YYYY-MM-DD", &t), "2026-10-21");
        assert_eq!(format("dddd, MMMM Do YYYY", &t), "Wednesday, October 21st 2026");
        assert_eq!(format("ddd D MMM YY", &t), "Wed 21 Oct 26");
        assert_eq!(format("HH:mm:ss", &t), "09:05:03");
        assert_eq!(format("h:mm A", &DateTime::parse("2026-10-21 00:30").unwrap()), "12:30 AM");
        assert_eq!(format("[Week of] YYYY [at] é", &t), "Week of 2026 at é");
        // An unclosed bracket is text, and its letters are tokens (as in Moment).
        assert_eq!(format("[unclosed", &t), "[unclo3e3");
    }

    #[test]
    fn hostile_dates_are_refused() {
        for s in [
            "",
            "2026-02-30",
            "2026-13-01",
            "2026-1-01",
            "2026-10-21T25:00",
            "２０２６-10-21",
            "2026-10-21Txx:yy",
            "9999-99-99",
        ] {
            assert_eq!(DateTime::parse(s), None, "{s}");
        }
        DateTime::from_unix(i64::MAX);
        DateTime::from_unix(i64::MIN);
    }
}
