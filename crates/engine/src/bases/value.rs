//! What a base's expressions compute with: a property's value, a formula's result, a cell.
//! Dates are wall-clock moments (the vault's notes write them without a zone), kept as
//! milliseconds since 1970-01-01 00:00; a duration keeps its months apart, since a month has no
//! fixed length (`date + "1M"` lands on the same day of the next month).

use std::cmp::Ordering;
use std::sync::Arc;

use crate::clock::{self, DateTime, civil_from_days, days_from_civil};

/// A second, in milliseconds.
pub const MS_SECOND: i64 = 1000;
/// A minute.
pub const MS_MINUTE: i64 = 60 * MS_SECOND;
/// An hour.
pub const MS_HOUR: i64 = 60 * MS_MINUTE;
/// A day. Days here are all as long: the times are wall-clock ones, without a zone.
pub const MS_DAY: i64 = 24 * MS_HOUR;
/// A week. (A month has no length of its own: see [`Duration`].)
pub const MS_WEEK: i64 = 7 * MS_DAY;

/// A value.
#[derive(Clone, Debug)]
pub enum Value {
    /// Nothing: a property the note doesn't have.
    Null,
    /// Yes or no.
    Bool(bool),
    /// A number.
    Number(f64),
    /// Text.
    Str(Arc<str>),
    /// Milliseconds since 1970-01-01 00:00 on the wall clock; `time`: it has a time of day
    /// (`2025-01-02T10:00`), not only a day.
    #[allow(missing_docs)] // Milliseconds of wall-clock time; whether an hour was given.
    Date { ms: i64, time: bool },
    /// A length of time.
    Duration(Duration),
    /// A list; shared, for a value to be copied at no cost, as texts are.
    List(Arc<Vec<Value>>),
    /// An object's keys in their order.
    Object(Arc<Vec<(String, Value)>>),
    /// A link to a note or a file: its target as written, and the text it shows.
    #[allow(missing_docs)]
    Link { target: Arc<str>, display: Option<Arc<str>> },
    /// A file of the vault, by its vault path.
    File(Arc<str>),
    /// A pattern.
    Regex(Arc<Regex>),
    /// A picture to show (`image(…)`): a vault path or a URL.
    Image(Arc<str>),
    /// An icon to show (`icon(…)`), by name.
    Icon(Arc<str>),
    /// HTML to show (`html(…)`): shown as its text.
    Html(Arc<str>),
}

/// A regular expression literal, `/pattern/flags`.
#[derive(Debug)]
pub struct Regex {
    /// Between the slashes.
    pub source: String,
    /// After them.
    pub flags: String,
    /// The same, compiled.
    pub re: regex::Regex,
}

impl Regex {
    /// Whether `g` is among the flags: every match, not the first.
    pub fn global(&self) -> bool {
        self.flags.contains('g')
    }
}

/// A length of time: whole months, then milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Duration {
    /// Months, kept apart because they aren't all as long: a month after 31 January is a matter of
    /// calendar, not of milliseconds.
    pub months: i64,
    /// The rest.
    pub ms: i64,
}

impl Duration {
    /// Its length in milliseconds, a month counted 30 days (for comparing and dividing).
    pub fn approx_ms(self) -> i64 {
        self.months.saturating_mul(30 * MS_DAY).saturating_add(self.ms)
    }

    /// The other way in time.
    pub fn negated(self) -> Duration {
        Duration { months: self.months.saturating_neg(), ms: self.ms.saturating_neg() }
    }

    /// One, then the other.
    pub fn plus(self, o: Duration) -> Duration {
        Duration { months: self.months.saturating_add(o.months), ms: self.ms.saturating_add(o.ms) }
    }

    /// `k` times as long. Half a month isn't a number of months: it is then counted in milliseconds,
    /// a month taken at its average.
    pub fn scale(self, k: f64) -> Duration {
        let months = self.months as f64 * k;
        if months.fract() == 0.0 {
            Duration { months: months as i64, ms: (self.ms as f64 * k) as i64 }
        } else {
            Duration { months: 0, ms: (self.approx_ms() as f64 * k) as i64 }
        }
    }

    /// `"1d"`, `"2 weeks"`, `"1M 4h"`, `"-3 days"`: amounts each followed by a unit.
    pub fn parse(text: &str) -> Option<Duration> {
        let t = text.trim();
        if t.is_empty() {
            return None;
        }
        let (sign, t) = match t.strip_prefix('-') {
            Some(rest) => (-1, rest.trim_start()),
            None => (1, t.strip_prefix('+').unwrap_or(t).trim_start()),
        };
        let mut d = Duration::default();
        let mut rest = t;
        let mut any = false;
        while !rest.is_empty() {
            let num_len = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
            let amount: f64 = rest.get(..num_len)?.parse().ok()?;
            rest = rest.get(num_len..)?.trim_start();
            let unit_len = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
            let unit = rest.get(..unit_len)?;
            rest = rest.get(unit_len..)?.trim_start_matches([' ', ',']);
            let part = unit_duration(unit, amount)?;
            d = d.plus(part);
            any = true;
        }
        any.then(|| if sign < 0 { d.negated() } else { d })
    }
}

/// `amount` of `unit` (`y`, `M`, `w`, `d`, `h`, `m`, `s`, `ms` and their words).
fn unit_duration(unit: &str, amount: f64) -> Option<Duration> {
    let ms = |per: i64| Duration { months: 0, ms: (amount * per as f64) as i64 };
    let months = |per: f64| {
        let m = amount * per;
        if m.fract() == 0.0 {
            Duration { months: m as i64, ms: 0 }
        } else {
            Duration { months: 0, ms: (m * 30.0 * MS_DAY as f64) as i64 }
        }
    };
    Some(match unit {
        "y" | "year" | "years" => months(12.0),
        "M" | "month" | "months" => months(1.0),
        "w" | "week" | "weeks" => ms(MS_WEEK),
        "d" | "day" | "days" => ms(MS_DAY),
        "h" | "hour" | "hours" => ms(MS_HOUR),
        "m" | "minute" | "minutes" => ms(MS_MINUTE),
        "s" | "second" | "seconds" => ms(MS_SECOND),
        "ms" | "millisecond" | "milliseconds" => ms(1),
        _ => return None,
    })
}

/// A wall-clock moment's parts.
pub fn civil(ms: i64) -> DateTime {
    let mut t = DateTime::from_unix(ms.div_euclid(MS_SECOND));
    t.weekday = t.weekday.min(6);
    t
}

/// The milliseconds of a civil date and time.
pub fn from_civil(y: i64, m: u32, d: u32, hh: i64, mm: i64, ss: i64, milli: i64) -> i64 {
    days_from_civil(y, m, d)
        .saturating_mul(MS_DAY)
        .saturating_add(hh.saturating_mul(MS_HOUR))
        .saturating_add(mm.saturating_mul(MS_MINUTE))
        .saturating_add(ss.saturating_mul(MS_SECOND))
        .saturating_add(milli)
}

/// Add a duration to a moment: its months on the calendar (a day past the month's end lands
/// on its last day), then its milliseconds.
pub fn add_duration(ms: i64, d: Duration) -> i64 {
    let base = if d.months == 0 {
        ms
    } else {
        let day = ms.div_euclid(MS_DAY);
        let rest = ms.rem_euclid(MS_DAY);
        let (y, m, dd) = civil_from_days(day);
        let total = y.saturating_mul(12).saturating_add(i64::from(m) - 1).saturating_add(d.months);
        let (ny, nm) = (total.div_euclid(12), u32::try_from(total.rem_euclid(12) + 1).unwrap_or(1));
        let last = (28..=31).rev().find(|&x| civil_from_days(days_from_civil(ny, nm, x)) == (ny, nm, x)).unwrap_or(28);
        days_from_civil(ny, nm, dd.min(last)).saturating_mul(MS_DAY).saturating_add(rest)
    };
    base.saturating_add(d.ms)
}

/// Read a date: `YYYY-MM-DD`, with `THH:mm`, `:ss` and `.SSS` (a space for the `T`; a final
/// `Z` or zone is ignored: notes write wall-clock times).
pub fn parse_date(text: &str) -> Option<(i64, bool)> {
    let t = text.trim();
    let t = t.strip_suffix('Z').unwrap_or(t);
    let date = t.get(..10)?;
    let day = DateTime::parse(date)?;
    let base = from_civil(day.year, day.month, day.day, 0, 0, 0, 0);
    let rest = t.get(10..)?;
    if rest.is_empty() {
        return Some((base, false));
    }
    let rest = rest.strip_prefix(['T', ' '])?;
    // A zone after the time (`+02:00`) is dropped.
    let rest = match rest.get(5..).and_then(|r| r.find(['+', '-'])) {
        Some(i) => rest.get(..5 + i)?,
        None => rest,
    };
    let (hms, milli) = match rest.split_once('.') {
        Some((a, b)) => (a, b.get(..b.len().min(3))?.parse::<i64>().ok()?),
        None => (rest, 0),
    };
    let mut parts = hms.split(':');
    let num = |p: Option<&str>| -> Option<i64> {
        let p = p?;
        (p.len() == 2 && p.bytes().all(|c| c.is_ascii_digit())).then(|| p.parse().ok()).flatten()
    };
    let hh = num(parts.next())?;
    let mm = num(parts.next())?;
    let ss = match parts.next() {
        Some(p) => num(Some(p))?,
        None => 0,
    };
    if parts.next().is_some() || hh > 23 || mm > 59 || ss > 59 {
        return None;
    }
    Some((base.saturating_add(hh * MS_HOUR + mm * MS_MINUTE + ss * MS_SECOND + milli), true))
}

/// Now on the wall clock.
pub fn now_ms() -> i64 {
    let t = clock::now();
    from_civil(t.year, t.month, t.day, i64::from(t.hour), i64::from(t.minute), i64::from(t.second), 0)
}

/// A file's time (from the system) on the wall clock.
pub fn system_ms(t: std::time::SystemTime) -> i64 {
    let secs = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    let local = clock::local(secs);
    from_civil(
        local.year,
        local.month,
        local.day,
        i64::from(local.hour),
        i64::from(local.minute),
        i64::from(local.second),
        0,
    )
}

/// A text.
pub fn text(s: impl Into<Arc<str>>) -> Value {
    Value::Str(s.into())
}

/// A list.
pub fn list(items: Vec<Value>) -> Value {
    Value::List(Arc::new(items))
}

impl Value {
    /// Its type's name, as `isType` takes it.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::Str(_) => "string",
            Value::Date { .. } => "date",
            Value::Duration(_) => "duration",
            Value::List(_) => "list",
            Value::Object(_) => "object",
            Value::Link { .. } => "link",
            Value::File(_) => "file",
            Value::Regex(_) => "regexp",
            Value::Image(_) => "image",
            Value::Icon(_) => "icon",
            Value::Html(_) => "html",
        }
    }

    /// Whether a condition holds on it: not null, false, zero, an empty text or list.
    pub fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Number(n) => *n != 0.0 && !n.is_nan(),
            Value::Str(s) => !s.is_empty(),
            Value::List(l) => !l.is_empty(),
            Value::Object(o) => !o.is_empty(),
            _ => true,
        }
    }

    /// How many values this is: 1, and a list's or an object's own, however deep.
    pub fn size(&self) -> usize {
        let mut n = 0usize;
        let mut todo = vec![self];
        while let Some(v) = todo.pop() {
            n = n.saturating_add(1);
            match v {
                Value::List(items) => todo.extend(items.iter()),
                Value::Object(fields) => todo.extend(fields.iter().map(|(_, f)| f)),
                _ => {}
            }
        }
        n
    }

    /// No value: null, an empty text, list or object.
    pub fn is_empty(&self) -> bool {
        match self {
            Value::Null => true,
            Value::Str(s) => s.trim().is_empty(),
            Value::List(l) => l.is_empty(),
            Value::Object(o) => o.is_empty(),
            _ => false,
        }
    }

    /// The number it is or reads as; a date's is its milliseconds.
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Value::Str(s) => s.trim().parse().ok().filter(|n: &f64| n.is_finite()),
            Value::Date { ms, .. } => Some(*ms as f64),
            Value::Duration(d) => Some(d.approx_ms() as f64),
            _ => None,
        }
    }

    /// A date, or a text that reads as one.
    pub fn as_date(&self) -> Option<(i64, bool)> {
        match self {
            Value::Date { ms, time } => Some((*ms, *time)),
            Value::Str(s) => parse_date(s),
            _ => None,
        }
    }

    /// The duration it is or reads as (`"2 weeks"`).
    pub fn as_duration(&self) -> Option<Duration> {
        match self {
            Value::Duration(d) => Some(*d),
            Value::Str(s) => Duration::parse(s),
            _ => None,
        }
    }

    /// Its text, when it is one.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) | Value::Html(s) => Some(s),
            _ => None,
        }
    }

    /// The items of a list; any other value is a list of itself, null an empty one.
    pub fn items(&self) -> Vec<Value> {
        match self {
            Value::List(l) => l.as_ref().clone(),
            Value::Null => Vec::new(),
            v => vec![v.clone()],
        }
    }

    /// The text it shows as.
    pub fn display(&self) -> String {
        match self {
            Value::Null => String::new(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => number_text(*n),
            Value::Str(s) | Value::Image(s) | Value::Icon(s) | Value::Html(s) => s.to_string(),
            Value::Date { ms, time } => date_text(*ms, *time),
            Value::Duration(d) => duration_text(*d),
            Value::List(l) => l.iter().map(Value::display).collect::<Vec<_>>().join(", "),
            Value::Object(o) => {
                let parts: Vec<String> = o.iter().map(|(k, v)| format!("{k}: {}", v.display())).collect();
                format!("{{{}}}", parts.join(", "))
            }
            Value::Link { target, display } => match display {
                Some(d) => d.to_string(),
                None => link_name(target),
            },
            Value::File(path) => file_basename(path).to_string(),
            Value::Regex(r) => format!("/{}/{}", r.source, r.flags),
        }
    }

    /// As JSON, for agents and the clipboard.
    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            Value::Null => serde_json::Value::Null,
            Value::Bool(b) => json!(b),
            Value::Number(n) => {
                serde_json::Number::from_f64(*n).map_or(serde_json::Value::Null, serde_json::Value::Number)
            }
            Value::List(l) => serde_json::Value::Array(l.iter().map(Value::to_json).collect()),
            Value::Object(o) => serde_json::Value::Object(o.iter().map(|(k, v)| (k.clone(), v.to_json())).collect()),
            Value::Link { target, .. } => json!(format!("[[{target}]]")),
            Value::File(p) => json!(p.as_ref()),
            v => json!(v.display()),
        }
    }
}

/// A link target's name: what follows its last `/`, without `.md` or a `#heading`.
pub fn link_name(target: &str) -> String {
    let t = target.split(['#', '|']).next().unwrap_or(target);
    let t = t.rsplit('/').next().unwrap_or(t);
    t.strip_suffix(".md").unwrap_or(t).to_string()
}

/// A path's name without its extension.
pub fn file_basename(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rfind('.') {
        Some(i) if i > 0 => name.get(..i).unwrap_or(name),
        _ => name,
    }
}

/// A number as a cell shows it, and as JavaScript names what isn't one.
pub fn number_text(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if n.fract() == 0.0 && n.abs() < 1e15 {
        return format!("{}", n as i64);
    }
    // At most 10 decimals, without the zeros after the last digit.
    let t = format!("{n:.10}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A date as a cell shows it, with its hour when it has one.
pub fn date_text(ms: i64, time: bool) -> String {
    let t = civil(ms);
    if time {
        format!("{:04}-{:02}-{:02} {:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute)
    } else {
        format!("{:04}-{:02}-{:02}", t.year, t.month, t.day)
    }
}

/// A duration in its largest whole unit: `3 days`, `2 hours`, `1 month`.
pub fn duration_text(d: Duration) -> String {
    let neg = d.approx_ms() < 0;
    let d = if neg { d.negated() } else { d };
    let (n, unit) = if d.months != 0 && d.ms == 0 {
        if d.months % 12 == 0 { (d.months / 12, "year") } else { (d.months, "month") }
    } else {
        let ms = d.approx_ms();
        [(MS_WEEK * 52, "year"), (MS_DAY, "day"), (MS_HOUR, "hour"), (MS_MINUTE, "minute"), (MS_SECOND, "second")]
            .into_iter()
            .find(|(per, _)| ms >= *per)
            .map_or((ms, "millisecond"), |(per, u)| (ms / per, u))
    };
    let s = if n == 1 { "" } else { "s" };
    format!("{}{n} {unit}{s}", if neg { "-" } else { "" })
}

/// `3 days ago`, `in 2 hours`: a moment from now.
pub fn relative_text(ms: i64, now: i64) -> String {
    let diff = now.saturating_sub(ms);
    let abs = diff.saturating_abs();
    let (n, unit) =
        [(365 * MS_DAY, "year"), (30 * MS_DAY, "month"), (MS_DAY, "day"), (MS_HOUR, "hour"), (MS_MINUTE, "minute")]
            .into_iter()
            .find(|(per, _)| abs >= *per)
            .map_or((0, "minute"), |(per, u)| (abs / per, u));
    if n == 0 {
        return "just now".into();
    }
    let s = if n == 1 { "" } else { "s" };
    if diff >= 0 { format!("{n} {unit}{s} ago") } else { format!("in {n} {unit}{s}") }
}

/// The order of two values in a sort: empty values last, numbers by value, dates by time,
/// texts by their letters (case aside, then digits as numbers), other kinds by their text.
pub fn compare(a: &Value, b: &Value) -> Ordering {
    match (a.is_empty(), b.is_empty()) {
        (true, true) => return Ordering::Equal,
        (true, false) => return Ordering::Greater,
        (false, true) => return Ordering::Less,
        _ => {}
    }
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Date { ms: x, .. }, Value::Date { ms: y, .. }) => x.cmp(y),
        (Value::Duration(x), Value::Duration(y)) => x.approx_ms().cmp(&y.approx_ms()),
        (Value::List(x), Value::List(y)) => {
            for (i, j) in x.iter().zip(y.iter()) {
                let o = compare(i, j);
                if o != Ordering::Equal {
                    return o;
                }
            }
            x.len().cmp(&y.len())
        }
        _ => natural(&a.display(), &b.display()),
    }
}

/// Texts in a person's order: case aside, a run of digits by its number (`2` before `10`).
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (m, n) = (take(&mut x), take(&mut y));
                let (m, n) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let o = m.len().cmp(&n.len()).then_with(|| m.cmp(n));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// A latitude and a longitude that are on the Earth.
pub fn checked_place(lat: f64, lng: f64) -> Option<(f64, f64)> {
    (lat.is_finite() && lng.is_finite() && lat.abs() <= 90.0 && lng.abs() <= 180.0).then_some((lat, lng))
}

/// A place written as text: `"48.85, 2.35"` (a space works as well as a comma).
pub fn place_of_text(t: &str) -> Option<(f64, f64)> {
    let t = t.trim().trim_start_matches('[').trim_end_matches(']');
    let mut parts = t.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty());
    let lat = parts.next()?.parse().ok()?;
    let lng = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    checked_place(lat, lng)
}

impl Value {
    /// The place a property holds: a list of two numbers, or their text.
    pub fn place(&self) -> Option<(f64, f64)> {
        match self {
            Value::List(l) => {
                let n = |v: Option<&Value>| match v? {
                    Value::Number(n) => Some(*n),
                    Value::Str(s) => s.trim().parse().ok(),
                    _ => None,
                };
                if l.len() != 2 {
                    return None;
                }
                checked_place(n(l.first())?, n(l.get(1))?)
            }
            Value::Str(s) => place_of_text(s),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_durations() {
        let (d, time) = parse_date("2024-12-01").unwrap();
        assert!(!time);
        let later = add_duration(
            add_duration(add_duration(d, Duration::parse("1M").unwrap()), Duration::parse("4h").unwrap()),
            Duration::parse("3m").unwrap(),
        );
        assert_eq!(date_text(later, true), "2025-01-01 04:03");
        let jan31 = parse_date("2025-01-31").unwrap().0;
        assert_eq!(date_text(add_duration(jan31, Duration::parse("1 month").unwrap()), false), "2025-02-28");
        assert_eq!(Duration::parse("2w").unwrap().ms, 2 * MS_WEEK);
        assert_eq!(Duration::parse("1 day").unwrap().ms, MS_DAY);
        assert_eq!(Duration::parse("-3d").unwrap().ms, -3 * MS_DAY);
        assert_eq!(Duration::parse("1y").unwrap().months, 12);
        assert!(
            Duration::parse("soon").is_none()
                && Duration::parse("").is_none()
                && Duration::parse("3 parsecs").is_none()
        );
        assert_eq!(
            parse_date("2025-03-04T10:30:15.250Z").map(|(ms, t)| (date_text(ms, t), ms.rem_euclid(1000))),
            Some(("2025-03-04 10:30".into(), 250))
        );
        assert_eq!(
            parse_date("2025-03-04 10:30+02:00").map(|(ms, t)| date_text(ms, t)),
            Some("2025-03-04 10:30".into())
        );
        assert!(
            parse_date("2025-02-30").is_none()
                && parse_date("tomorrow").is_none()
                && parse_date("2025-03-04T99:00").is_none()
        );
        assert_eq!(duration_text(Duration { months: 0, ms: 3 * MS_DAY }), "3 days");
        assert_eq!(relative_text(0, 3 * MS_DAY), "3 days ago");
        assert_eq!(relative_text(2 * MS_HOUR, 0), "in 2 hours");
    }

    #[test]
    fn values_sort_and_show() {
        assert_eq!(natural("Note 2", "note 10"), Ordering::Less);
        assert_eq!(compare(&Value::Null, &Value::Number(1.0)), Ordering::Greater);
        assert_eq!(compare(&Value::Number(2.0), &Value::Number(10.0)), Ordering::Less);
        assert_eq!(number_text(0.1 + 0.2), "0.3");
        assert_eq!(number_text(3.0), "3");
        assert_eq!(link_name("folder/My note.md#Part"), "My note");
        assert_eq!(file_basename("a/b.c.png"), "b.c");
        assert!(!text("").truthy() && list(vec![]).is_empty() && !Value::Number(f64::NAN).truthy());
    }
}
