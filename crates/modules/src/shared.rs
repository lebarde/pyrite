//! What several modules need: a field's text as a value, a link written in Markdown, a month's days,
//! a line of a note changed.

use std::sync::Arc;

use pyrite_extend::{Action, Cell, Host, Note, Refused, Tone, Widget};
use pyrite_value::date::{civil_from_days, days_from_civil};
use pyrite_value::{Duration, MS_DAY, MS_HOUR, MS_MINUTE, MS_SECOND, Value, civil, from_civil, parse_date};
use serde_json::{Value as Json, json};

/// The month names, the days' names: as the window shows them.
pub fn month_name(month: u32) -> &'static str {
    use pyrite_i18n::tr;
    match month {
        1 => tr("January"),
        2 => tr("February"),
        3 => tr("March"),
        4 => tr("April"),
        5 => tr("May"),
        6 => tr("June"),
        7 => tr("July"),
        8 => tr("August"),
        9 => tr("September"),
        10 => tr("October"),
        11 => tr("November"),
        _ => tr("December"),
    }
}

/// A weekday's name (0: Sunday).
pub fn weekday_name(day: u32) -> &'static str {
    use pyrite_i18n::tr;
    match day % 7 {
        0 => tr("Sunday"),
        1 => tr("Monday"),
        2 => tr("Tuesday"),
        3 => tr("Wednesday"),
        4 => tr("Thursday"),
        5 => tr("Friday"),
        _ => tr("Saturday"),
    }
}

/// A weekday's name, cut to two letters (0: Sunday).
pub fn weekday_short(day: u32) -> String {
    let name = weekday_name(day);
    // Chinese and Japanese name a day by the last character of its name.
    match pyrite_i18n::language().code() {
        "ja" => name.chars().next().map(String::from).unwrap_or_default(),
        "zh-Hans" | "zh-Hant" => name.chars().last().map(String::from).unwrap_or_default(),
        _ => name.chars().take(2).collect(),
    }
}

/// The day a moment is in, from midnight.
pub fn day_of(ms: i64) -> i64 {
    ms.div_euclid(MS_DAY).saturating_mul(MS_DAY)
}

/// A day, by its civil date.
pub fn day(y: i64, m: u32, d: u32) -> i64 {
    from_civil(y, m, d, 0, 0, 0, 0)
}

/// The Monday of the week a moment is in.
pub fn monday(ms: i64) -> i64 {
    let days = ms.div_euclid(MS_DAY);
    // 1970-01-01 was a Thursday.
    days.saturating_sub((days.saturating_add(3)).rem_euclid(7)).saturating_mul(MS_DAY)
}

/// The ISO week a moment is in: its year and its number.
pub fn iso_week(ms: i64) -> (i64, i64) {
    let thursday = monday(ms).saturating_add(3 * MS_DAY);
    let year = civil(thursday).year;
    let first = monday(day(year, 1, 4));
    (year, (monday(ms).saturating_sub(first)) / (7 * MS_DAY) + 1)
}

/// The days of a month.
pub fn month_length(year: i64, month: u32) -> u32 {
    let (y, m) = if month >= 12 { (year.saturating_add(1), 1) } else { (year, month.saturating_add(1)) };
    let last = days_from_civil(y, m, 1).saturating_sub(1);
    civil_from_days(last).2
}

/// A month `by` months from another.
pub fn months_from(year: i64, month: u32, by: i64) -> (i64, u32) {
    let n = year.saturating_mul(12).saturating_add(i64::from(month)).saturating_sub(1).saturating_add(by);
    (n.div_euclid(12), u32::try_from(n.rem_euclid(12)).unwrap_or(0).saturating_add(1))
}

/// A month's days as a grid, a week a row, its days' names on top. `cell` says what a day shows
/// besides its number.
pub fn month_grid(year: i64, month: u32, today: i64, monday_first: bool, cell: impl Fn(i64, &mut Cell)) -> Widget {
    let first = day(year, month, 1);
    let weekday = i64::from(civil(first).weekday);
    let lead = if monday_first { (weekday + 6) % 7 } else { weekday };
    let start = first.saturating_sub(lead.saturating_mul(MS_DAY));
    let names = (0..7u32).map(|i| Cell {
        text: weekday_short(if monday_first { i + 1 } else { i }),
        tone: Tone::Strong,
        ..Cell::default()
    });
    let mut cells: Vec<Cell> = names.collect();
    let weeks = (lead + i64::from(month_length(year, month)) + 6) / 7;
    for i in 0..weeks * 7 {
        let at = start.saturating_add(i.saturating_mul(MS_DAY));
        let d = civil(at);
        let tone = if d.month == month { Tone::Plain } else { Tone::Faint };
        let mut c = Cell { text: d.day.to_string(), tone, current: at == today, ..Cell::default() };
        cell(at, &mut c);
        cells.push(c);
    }
    Widget::Grid { columns: 7, cells }
}

/// A month's name and year, with what goes to the month before, to this one and to the next.
pub fn month_head(year: i64, month: u32, go: impl Fn(i64) -> Action) -> Widget {
    use pyrite_i18n::tr;
    let button = |label: &str, icon: &str, by: i64| Widget::Button {
        label: label.into(),
        icon: icon.into(),
        active: false,
        action: go(by),
    };
    Widget::row(vec![
        button(tr("Previous month"), "chevron-left", -1),
        Widget::Text { text: month_title(month, year), tone: Tone::Strong },
        button(tr("Next month"), "chevron-right", 1),
        button(tr("Today"), "", 0),
    ])
}

/// A month and its year, in the order the language has them.
pub fn month_title(month: u32, year: i64) -> String {
    use pyrite_i18n::{fill, tr};
    let (name, number) = (month_name(month).to_string(), year.to_string());
    let title = fill(tr("{month} {year}"), &[("month", &name), ("year", &number)]);
    let mut rest = title.chars();
    rest.next().map_or(String::new(), |c| c.to_uppercase().chain(rest).collect())
}

/// What a field says: a link, yes or no, a number, a date, a length of time, a list of those (its
/// texts between quotes), else its text.
pub fn field_value(text: &str) -> Value {
    let t = text.trim();
    if t.is_empty() {
        return Value::Null;
    }
    let parts = split_commas(t);
    if parts.len() > 1 {
        let items: Vec<Option<Value>> = parts.iter().map(|p| precise(p.trim())).collect();
        if items.iter().all(Option::is_some) {
            return pyrite_value::list(items.into_iter().flatten().collect());
        }
    }
    precise(t).unwrap_or_else(|| pyrite_value::text(t))
}

/// A value that isn't a plain text: `None` for one.
fn precise(t: &str) -> Option<Value> {
    if let Some(inner) = t.strip_prefix('"').and_then(|r| r.strip_suffix('"')).filter(|i| !i.contains('"')) {
        return Some(pyrite_value::text(inner));
    }
    match t {
        "true" => return Some(Value::Bool(true)),
        "false" => return Some(Value::Bool(false)),
        _ => {}
    }
    if let Some(l) = link(t) {
        return Some(l);
    }
    if t.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.')
        && let Ok(n) = t.parse::<f64>()
        && n.is_finite()
    {
        return Some(Value::Number(n));
    }
    date(t).or_else(|| duration(t).map(Value::Duration))
}

/// A date as a field writes it: a day, a moment, or a month (its first day).
pub fn date(t: &str) -> Option<Value> {
    if let Some((ms, time)) = parse_date(t) {
        return Some(Value::Date { ms, time });
    }
    let month = t.len() == 7 && t.as_bytes().get(4) == Some(&b'-');
    let (ms, _) = parse_date(&format!("{t}-01")).filter(|_| month)?;
    Some(Value::Date { ms, time: false })
}

/// `[[target|text]]`, an embed too.
pub fn link(t: &str) -> Option<Value> {
    let t = t.strip_prefix('!').unwrap_or(t);
    let inner = t.strip_prefix("[[")?.strip_suffix("]]")?;
    if inner.contains("[[") || inner.contains("]]") {
        return None;
    }
    let (target, display) = match inner.split_once('|') {
        Some((a, b)) => (a.trim_end_matches('\\'), Some(Arc::from(b))),
        None => (inner, None),
    };
    Some(Value::Link { target: target.trim().into(), display })
}

/// A text cut at the commas that are outside its quotes and its brackets.
fn split_commas(t: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut quoted, mut start) = (0i32, false, 0usize);
    for (i, c) in t.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '[' | '(' | '{' if !quoted => depth += 1,
            ']' | ')' | '}' if !quoted => depth -= 1,
            ',' if !quoted && depth <= 0 => {
                out.push(t.get(start..i).unwrap_or(""));
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(t.get(start..).unwrap_or(""));
    out
}

/// A length of time as the documentation writes it: `7 hours`, `16days`, `6hr7min`,
/// `9 years, 8 months`, and the short units.
pub fn duration(t: &str) -> Option<Duration> {
    let mut rest = t.trim();
    let mut out = Duration::default();
    let mut any = false;
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).filter(|n| *n > 0)?;
        let amount: f64 = rest.get(..digits)?.parse().ok()?;
        rest = rest.get(digits..)?.trim_start();
        let letters = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
        let unit = rest.get(..letters)?;
        let part = match unit {
            "y" | "yr" | "yrs" | "year" | "years" => Duration { months: 12, ms: 0 },
            "mo" | "month" | "months" => Duration { months: 1, ms: 0 },
            "w" | "wk" | "wks" | "week" | "weeks" => Duration { months: 0, ms: 7 * MS_DAY },
            "d" | "day" | "days" => Duration { months: 0, ms: MS_DAY },
            "h" | "hr" | "hrs" | "hour" | "hours" => Duration { months: 0, ms: MS_HOUR },
            "m" | "min" | "mins" | "minute" | "minutes" => Duration { months: 0, ms: MS_MINUTE },
            "s" | "sec" | "secs" | "second" | "seconds" => Duration { months: 0, ms: MS_SECOND },
            _ => return None,
        };
        out = out.plus(part.scale(amount));
        rest = rest.get(letters..)?.trim_start_matches([' ', ',']);
        any = true;
    }
    any.then_some(out)
}

/// A length of time in words, its largest unit first: `9 years, 8 months, 4 days`.
pub fn duration_words(d: Duration) -> String {
    let neg = d.approx_ms() < 0;
    let d = if neg { d.negated() } else { d };
    let mut ms = d.ms.max(0);
    let mut take = |unit: i64| {
        let n = ms / unit;
        ms %= unit;
        n
    };
    let weeks = take(7 * MS_DAY);
    let (days, hours, minutes, seconds) = (take(MS_DAY), take(MS_HOUR), take(MS_MINUTE), take(MS_SECOND));
    let counted = [
        (d.months / 12, "year"),
        (d.months % 12, "month"),
        (weeks, "week"),
        (days, "day"),
        (hours, "hour"),
        (minutes, "minute"),
        (seconds, "second"),
    ];
    let said: Vec<String> = counted
        .iter()
        .filter(|(n, _)| *n != 0)
        .map(|(n, unit)| format!("{n} {unit}{}", if *n == 1 { "" } else { "s" }))
        .collect();
    if said.is_empty() { "0 seconds".into() } else { format!("{}{}", if neg { "-" } else { "" }, said.join(", ")) }
}

/// A note's link in Markdown, shown by its name.
pub fn note_link(note: &Note) -> String {
    let target = note.path.strip_suffix(".md").unwrap_or(&note.path);
    format!("[[{target}|{}]]", note.name())
}

/// What following a link runs.
pub fn follow(target: &str) -> Action {
    Action::new("link.followLink", json!({"target": target}))
}

/// Change line `line` (from 0) of the note at `path` with `change`, given the line and the lines
/// around it: `None` leaves the note as it is. The line must still be `was` when that is given: a
/// drawing may be older than the note.
pub fn change_line(
    host: &mut dyn Host,
    path: &str,
    line: usize,
    was: Option<&str>,
    change: impl FnOnce(&str) -> Option<Vec<String>>,
) -> Result<bool, Refused> {
    let text = host.read(path)?;
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.split('\n').map(|l| l.trim_end_matches('\r').to_string()).collect();
    let at = match was {
        // It moved: the nearest line that says the same.
        Some(was) if lines.get(line).is_none_or(|l| !l.contains(was)) => lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.contains(was))
            .min_by_key(|(i, _)| i.abs_diff(line))
            .map(|(i, _)| i)
            .ok_or_else(|| Refused::new("this line isn't in the note any more"))?,
        _ => line,
    };
    let current = lines.get(at).ok_or_else(|| Refused::new("no such line in the note"))?;
    let Some(new) = change(current) else { return Ok(false) };
    lines.splice(at..at + 1, new);
    host.call("note.write", json!({"path": path, "text": lines.join(end)}))?;
    Ok(true)
}

/// A text parameter.
pub fn text_param<'a>(params: &'a Json, name: &str) -> &'a str {
    params.get(name).and_then(Json::as_str).unwrap_or("")
}

/// A whole number parameter.
pub fn number_param(params: &Json, name: &str) -> Option<i64> {
    params.get(name).and_then(Json::as_i64)
}

/// Whether a text shows as something else than itself in Markdown.
pub fn has_markdown(text: &str) -> bool {
    text.contains(['[', '*', '`', '_', '=', '$', '<', '#', '~', '\\', '%', '^']) || text.contains("://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_read_as_the_documentation_says() {
        let shown = |t: &str| {
            let v = field_value(t);
            format!("{} {}", v.type_name(), v.display())
        };
        assert_eq!(shown("This is some normal text."), "string This is some normal text.");
        assert_eq!(shown("-80"), "number -80");
        assert_eq!(shown("2.4"), "number 2.4");
        assert_eq!(shown("true"), "boolean true");
        assert_eq!(shown("2021-04"), "date 2021-04-01");
        assert_eq!(shown("2021-04-18T04:19:35.000+06:30"), "date 2021-04-18 04:19");
        assert_eq!(shown("[[A Page|Render]]"), "link Render");
        assert_eq!(shown("1, 2, 3"), "list 1, 2, 3");
        assert_eq!(shown("\"yes\", \"or\", \"no\""), "list yes, or, no");
        assert_eq!(shown("yes, or, no"), "string yes, or, no", "unquoted, a sentence");
        assert_eq!(shown("[[A]], [[B]]"), "list A, B");
        for (t, words) in [
            ("7 hours", "7 hours"),
            ("16days", "2 weeks, 2 days"),
            ("6hr7min", "6 hours, 7 minutes"),
            ("9 years, 8 months, 4 days, 16 hours, 2 minutes", "9 years, 8 months, 4 days, 16 hours, 2 minutes"),
            ("9 yrs 8 min", "9 years, 8 minutes"),
        ] {
            assert_eq!(duration(t).map(duration_words).as_deref(), Some(words), "{t}");
        }
        assert!(duration("4 apples").is_none() && duration("").is_none() && duration("days").is_none());
    }

    #[test]
    fn weeks_and_months() {
        assert_eq!(iso_week(day(2026, 12, 24)), (2026, 52));
        assert_eq!(iso_week(day(2027, 1, 1)), (2026, 53));
        assert_eq!(iso_week(day(2024, 12, 30)), (2025, 1));
        assert_eq!((month_length(2024, 2), month_length(2026, 2), month_length(2026, 12)), (29, 28, 31));
        assert_eq!((months_from(2026, 1, -1), months_from(2026, 12, 1)), ((2025, 12), (2027, 1)));
        let Widget::Grid { cells, .. } = month_grid(2026, 12, day(2026, 12, 24), true, |_, _| {}) else { panic!() };
        assert_eq!(cells.len(), 7 + 35);
        assert_eq!(cells.get(7).map(|c| (c.text.as_str(), c.tone)), Some(("30", Tone::Faint)), "a Monday of November");
        assert_eq!(cells.iter().filter(|c| c.current).map(|c| c.text.as_str()).collect::<Vec<_>>(), ["24"]);
    }
}
