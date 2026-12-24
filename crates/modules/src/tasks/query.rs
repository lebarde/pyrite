//! A `tasks` block: a line an instruction, each filter one more condition. Written from the Tasks
//! plugin's published reference. An instruction that runs JavaScript (`filter by function`) is not
//! run, and is said to be; one that isn't known is an error, for a list that silently showed too
//! much would be trusted.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::Arc;

use pyrite_extend::{Item, Note};
use pyrite_value::{MS_DAY, civil, natural};

use super::format::{Day, Parts, Priority, StatusType, When, parts};
use crate::shared::{day, iso_week, monday, month_length, months_from};

/// How deep conditions are nested.
const MAX_DEPTH: usize = 32;
/// Most instructions of a block.
const MAX_LINES: usize = 500;

/// A task of the vault.
#[derive(Clone, Debug)]
pub struct Task {
    /// The note it is in.
    pub note: Arc<Note>,
    /// Its place among the note's items.
    pub at: usize,
    /// What it says.
    pub parts: Parts,
    /// What its box says.
    pub status: char,
}

impl Task {
    /// Every task of a note.
    pub fn of(note: &Arc<Note>) -> impl Iterator<Item = Task> {
        let tasks = note.read.items.iter().enumerate();
        tasks.filter_map(|(at, i)| Some(Task { note: Arc::clone(note), at, parts: parts(i), status: i.status? }))
    }

    /// Its line and what is nested in it.
    pub fn item(&self) -> Option<&Item> {
        self.note.read.items.get(self.at)
    }

    /// What its status amounts to.
    pub fn kind(&self) -> StatusType {
        StatusType::of(self.status)
    }

    fn heading(&self) -> &str {
        self.item().and_then(|i| i.heading.as_deref()).unwrap_or("")
    }

    /// The day it is of this kind: `happens` when there is none.
    fn when(&self, w: Option<When>) -> Option<Day> {
        match w {
            Some(w) => self.parts.date(w),
            None => self.parts.happens().map(Day::On),
        }
    }

    /// How urgent it is, as the plugin counts it.
    fn urgency(&self, today: i64) -> f64 {
        let days = |d: i64| (d - today) / MS_DAY;
        let on = |w: When| self.parts.date(w).and_then(Day::day);
        let due = on(When::Due).map_or(0.0, |d| 8.8 - 3.2 / 7.0 * days(d).clamp(-7, 14) as f64);
        let priority = match self.parts.priority {
            Priority::Highest => 9.0,
            Priority::High => 6.0,
            Priority::Medium => 3.9,
            Priority::None => 1.95,
            Priority::Low => 0.0,
            Priority::Lowest => -1.8,
        };
        let scheduled = if on(When::Scheduled).is_some_and(|d| d <= today) { 5.0 } else { 0.0 };
        let start = if on(When::Start).is_some_and(|d| d > today) { -3.0 } else { 0.0 };
        due + priority + scheduled + start
    }
}

/// What the conditions are asked with.
pub struct Around {
    /// Today, at midnight.
    pub today: i64,
    /// The note the block is in.
    pub note: Option<Arc<str>>,
    /// The ids of the tasks still to do.
    pub open: HashSet<String>,
    /// The ids tasks still to do wait for.
    pub awaited: HashSet<String>,
}

type Test = Box<dyn Fn(&Task, &Around) -> bool + Send + Sync>;

/// What tasks are put in order or in groups by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Status,
    StatusName,
    StatusType,
    Id,
    Date(Option<When>),
    Description,
    Priority,
    Urgency,
    Recurring,
    Recurrence,
    Tags(usize),
    Path,
    Root,
    Folder,
    Filename,
    Heading,
    Backlink,
}

/// A block read.
#[derive(Default)]
pub struct Query {
    tests: Vec<Test>,
    sorts: Vec<(Key, bool)>,
    /// What the tasks are grouped by, the outermost first; `true`: from the last.
    pub groups: Vec<(Key, bool)>,
    limit: Option<usize>,
    group_limit: Option<usize>,
    /// What isn't shown (`backlink`, `tags`, `task count`…).
    pub hidden: HashSet<String>,
    /// What is nested in the tasks shows too.
    pub tree: bool,
    /// What the block does is said above it.
    pub explain: bool,
    /// Instructions left out: they run JavaScript.
    pub scripts: Vec<String>,
}

/// Days from the first to the last.
type Range = (i64, i64);

/// The days a phrase of a query names, seen from `today`.
fn days_of(text: &str, today: i64) -> Option<Range> {
    let t = text.trim().to_lowercase();
    let one = |d: i64| Some((d, d));
    if let Some((a, b)) = t.split_once(' ')
        && let (Some(a), Some(b)) = (absolute(a), absolute(b))
    {
        return Some((a.min(b), a.max(b)));
    }
    if let Some(d) = absolute(&t) {
        return one(d);
    }
    match t.as_str() {
        "today" => return one(today),
        "tomorrow" => return one(today + MS_DAY),
        "yesterday" => return one(today - MS_DAY),
        _ => {}
    }
    numbered(&t).or_else(|| relative(&t, today))
}

/// `2026-12-24`.
fn absolute(t: &str) -> Option<i64> {
    pyrite_value::parse_date(t).filter(|(_, time)| !time).map(|(d, _)| d)
}

fn month_range(y: i64, m: u32) -> Range {
    (day(y, m, 1), day(y, m, month_length(y, m)))
}

/// `2026-W52`, `2026-12`, `2026-Q4`, `2026`.
fn numbered(t: &str) -> Option<Range> {
    let (year, part) = t.split_once('-').map_or((t, None), |(y, p)| (y, Some(p)));
    let y: i64 = (year.len() == 4).then(|| year.parse().ok()).flatten()?;
    let Some(part) = part else { return Some((day(y, 1, 1), day(y, 12, 31))) };
    if let Some(w) = part.strip_prefix('w') {
        let w: i64 = w.parse().ok()?;
        let start = monday(day(y, 1, 4)) + (w - 1) * 7 * MS_DAY;
        return (w >= 1 && iso_week(start) == (y, w)).then_some((start, start + 6 * MS_DAY));
    }
    if let Some(q) = part.strip_prefix('q') {
        let q: u32 = q.parse().ok().filter(|q| (1..=4).contains(q))?;
        return Some((day(y, q * 3 - 2, 1), month_range(y, q * 3).1));
    }
    let m: u32 = part.parse().ok().filter(|m| (1..=12).contains(m))?;
    (part.len() == 2).then(|| month_range(y, m))
}

/// `last week`, `next monday`, `14 days ago`, `in two weeks`, `friday`.
fn relative(t: &str, today: i64) -> Option<Range> {
    const WEEKDAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
    const NUMBERS: [&str; 13] =
        ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    let words: Vec<&str> = t.split_whitespace().collect();
    let weekday = |w: &str| WEEKDAYS.iter().position(|d| *d == w).and_then(|i| i64::try_from(i).ok());
    let now = (today - monday(today)) / MS_DAY;
    let count = |w: &str| match w {
        "a" | "an" => Some(1),
        w => w.parse::<i64>().ok().or_else(|| NUMBERS.iter().position(|n| *n == w).and_then(|i| i64::try_from(i).ok())),
    };
    let moved = |n: i64, unit: &str| {
        let n = n.clamp(-100_000, 100_000);
        let d = civil(today);
        let by_months = |n: i64| {
            let (y, m) = months_from(d.year, d.month, n);
            day(y, m, d.day.min(month_length(y, m)))
        };
        Some(match unit.trim_end_matches('s') {
            "day" => today + n * MS_DAY,
            "week" => today + n * 7 * MS_DAY,
            "month" => by_months(n),
            "year" => by_months(n * 12),
            _ => return None,
        })
    };
    let one = |d: i64| Some((d, d));
    match words.as_slice() {
        // The closest one gone by, as the reference says.
        [w] if weekday(w).is_some() => {
            let back = weekday(w).map(|d| (now - d).rem_euclid(7)).map(|n| if n == 0 { 7 } else { n })?;
            one(today - back * MS_DAY)
        }
        [which @ ("last" | "this" | "next"), what] => {
            let by = match *which {
                "last" => -1,
                "next" => 1,
                _ => 0,
            };
            let d = civil(today);
            if let Some(w) = weekday(what) {
                let ahead = (w - now).rem_euclid(7);
                return one(match by {
                    1 => today + if ahead == 0 { 7 } else { ahead } * MS_DAY,
                    -1 => today - if ahead == 0 { 7 } else { 7 - ahead } * MS_DAY,
                    _ => monday(today) + w * MS_DAY,
                });
            }
            Some(match *what {
                "week" => (monday(today) + by * 7 * MS_DAY, monday(today) + (by * 7 + 6) * MS_DAY),
                "month" => {
                    let (y, m) = months_from(d.year, d.month, by);
                    month_range(y, m)
                }
                "quarter" => {
                    let (y, m) = months_from(d.year, (d.month - 1) / 3 * 3 + 1, by * 3);
                    (day(y, m, 1), month_range(y, m + 2).1)
                }
                "year" => (day(d.year + by, 1, 1), day(d.year + by, 12, 31)),
                _ => return None,
            })
        }
        [n, unit, "ago"] => one(moved(-count(n)?, unit)?),
        ["in", n, unit] => one(moved(count(n)?, unit)?),
        [n, unit, "from", "now"] => one(moved(count(n)?, unit)?),
        _ => None,
    }
}

/// `includes x`, `does not include x`, `regex matches /x/i`, on what `field` says of a task.
fn on_text(rest: &str, field: impl Fn(&Task) -> Vec<String> + Send + Sync + 'static) -> Result<Test, String> {
    let rest = rest.trim();
    for (word, wanted) in
        [("includes", true), ("include", true), ("does not include", false), ("do not include", false)]
    {
        if let Some(what) = after_word(rest, word) {
            let what = what.to_lowercase();
            return Ok(Box::new(move |t, _| field(t).iter().any(|x| x.to_lowercase().contains(&what)) == wanted));
        }
    }
    for (word, wanted) in [("regex matches", true), ("regex does not match", false)] {
        if let Some(what) = after_word(rest, word) {
            let re = pattern(what)?;
            return Ok(Box::new(move |t, _| field(t).iter().any(|x| re.is_match(x)) == wanted));
        }
    }
    Err("`includes`, `does not include`, `regex matches` or `regex does not match` was expected".into())
}

/// `/x/i`.
fn pattern(text: &str) -> Result<regex::Regex, String> {
    let body = text.trim().strip_prefix('/').and_then(|r| r.rsplit_once('/'));
    let Some((body, flags)) = body else { return Err("a pattern is written /like this/".into()) };
    regex::RegexBuilder::new(body)
        .case_insensitive(flags.contains('i'))
        .size_limit(1 << 20)
        .build()
        .map_err(|_| format!("`{body}` isn't a pattern"))
}

/// What follows `word` at the start of `text`, whatever its case.
fn after_word<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let head = text.get(..word.len())?;
    let rest = text.get(word.len()..)?;
    let whole = rest.is_empty() || rest.starts_with(char::is_whitespace);
    (whole && head.eq_ignore_ascii_case(word)).then(|| rest.trim())
}

/// The kinds of dates by their names in a query; `None`: `happens`.
fn date_named(word: &str) -> Option<Option<When>> {
    Some(match word {
        "due" => Some(When::Due),
        "scheduled" => Some(When::Scheduled),
        "start" | "starts" => Some(When::Start),
        "created" => Some(When::Created),
        "done" => Some(When::Done),
        "cancelled" => Some(When::Cancelled),
        "happens" => None,
        _ => return None,
    })
}

/// `before tomorrow`, `in this week`, `2026-12-24`: after a date's name.
fn on_date(which: Option<When>, rest: &str, today: i64) -> Result<Test, String> {
    let (how, phrase) = ["on or before", "on or after", "in or before", "in or after", "before", "after", "on", "in"]
        .iter()
        .find_map(|w| after_word(rest, w).map(|r| (*w, r)))
        .unwrap_or(("on", rest));
    let (from, to) = days_of(phrase, today).ok_or_else(|| format!("`{phrase}` names no day"))?;
    let holds = move |d: i64| match how {
        "before" => d < from,
        "after" => d > to,
        "on or before" | "in or before" => d <= to,
        "on or after" | "in or after" => d >= from,
        _ => (from..=to).contains(&d),
    };
    // A task that starts no day has started: the reference's rule for `starts`.
    let absent = which == Some(When::Start);
    Ok(Box::new(move |t, _| {
        if which.is_none() {
            let days = [When::Due, When::Scheduled, When::Start].into_iter().filter_map(|w| t.parts.date(w)?.day());
            return days.into_iter().any(holds);
        }
        t.when(which).map_or(absent, |d| d.day().is_some_and(holds))
    }))
}

/// A condition of one line, without the words that join several.
fn plain(line: &str, around: &Around) -> Result<Test, String> {
    let lower = line.to_lowercase();
    let test = |f: fn(&Task, &Around) -> bool| -> Result<Test, String> { Ok(Box::new(f)) };
    match lower.as_str() {
        "done" => return test(|t, _| t.kind().is_over()),
        "not done" => return test(|t, _| !t.kind().is_over()),
        "is recurring" => return test(|t, _| t.parts.repeat.is_some()),
        "is not recurring" => return test(|t, _| t.parts.repeat.is_none()),
        "exclude sub-items" => return test(|t, _| t.item().is_none_or(|i| i.parent.is_none())),
        "has tags" => return test(|t, _| !t.parts.tags.is_empty()),
        "no tags" => return test(|t, _| t.parts.tags.is_empty()),
        "has id" => return test(|t, _| t.parts.id.is_some()),
        "no id" => return test(|t, _| t.parts.id.is_none()),
        "has depends on" => return test(|t, _| !t.parts.depends_on.is_empty()),
        "no depends on" => return test(|t, _| t.parts.depends_on.is_empty()),
        "is blocked" => return test(blocked),
        "is not blocked" => return test(|t, a| !blocked(t, a)),
        "is blocking" => return test(blocking),
        "is not blocking" => return test(|t, a| !blocking(t, a)),
        _ => {}
    }
    if let Some(rest) = after_word(line, "priority is") {
        return on_priority(rest);
    }
    if let Some(rest) = after_word(line, "status.type") {
        let (wanted, name) = match after_word(rest, "is not") {
            Some(n) => (false, n),
            None => (true, after_word(rest, "is").ok_or("`status.type is` was expected")?),
        };
        let name = name.to_uppercase();
        return Ok(Box::new(move |t, _| (t.kind().name() == name) == wanted));
    }
    let (word, rest) = lower.split_once(' ').map_or((lower.as_str(), ""), |(w, r)| (w, r));
    // `has due date`, `no due date`, `due date is invalid`.
    if let ("has" | "no", Some(name)) = (word, rest.strip_suffix(" date"))
        && let Some(which) = date_named(name)
    {
        let wanted = word == "has";
        return Ok(Box::new(move |t, _| t.when(which).is_some() == wanted));
    }
    if let Some(which) = date_named(word) {
        if rest == "date is invalid" {
            return Ok(Box::new(move |t, _| t.when(which) == Some(Day::Invalid)));
        }
        return on_date(which, rest, around.today);
    }
    let rest = line.get(word.len()..).unwrap_or("");
    let path = |f: fn(&Note) -> String| on_text(rest, move |t| vec![f(&t.note)]);
    match word {
        "path" => path(|n| n.path.to_string()),
        "root" => path(root),
        "folder" => path(folder),
        "filename" => path(|n| n.path.rsplit('/').next().unwrap_or("").to_string()),
        "heading" => on_text(rest, |t| vec![t.heading().to_string()]),
        "description" => on_text(rest, |t| vec![t.parts.description.clone()]),
        "tag" | "tags" => on_text(rest, |t| t.parts.tags.clone()),
        "recurrence" => on_text(rest, |t| vec![t.parts.repeat.clone().unwrap_or_default()]),
        "id" => on_text(rest, |t| vec![t.parts.id.clone().unwrap_or_default()]),
        "status.name" => on_text(rest, |t| vec![status_name(t.status).to_string()]),
        _ => Err(format!("`{line}` isn't an instruction Pyrite knows")),
    }
}

fn on_priority(rest: &str) -> Result<Test, String> {
    let (how, name) =
        ["above", "below", "not"].iter().find_map(|w| after_word(rest, w).map(|r| (*w, r))).unwrap_or(("", rest));
    let p = Priority::named(name).ok_or_else(|| format!("`{name}` isn't a priority"))?;
    Ok(Box::new(move |t, _| match how {
        // The most pressing comes first.
        "above" => t.parts.priority < p,
        "below" => t.parts.priority > p,
        "not" => t.parts.priority != p,
        _ => t.parts.priority == p,
    }))
}

/// Something it waits for isn't done.
fn blocked(t: &Task, a: &Around) -> bool {
    !t.kind().is_over() && t.parts.depends_on.iter().any(|id| a.open.contains(id))
}

/// Something waits for it.
fn blocking(t: &Task, a: &Around) -> bool {
    !t.kind().is_over() && t.parts.id.as_ref().is_some_and(|id| a.awaited.contains(id))
}

fn root(n: &Note) -> String {
    n.path.split_once('/').map_or("/".into(), |(r, _)| format!("{r}/"))
}

fn folder(n: &Note) -> String {
    format!("{}/", n.folder())
}

/// A status's name, as the plugin first has it.
pub fn status_name(c: char) -> &'static str {
    match StatusType::of(c) {
        StatusType::Done => "Done",
        StatusType::InProgress => "In Progress",
        StatusType::Cancelled => "Cancelled",
        _ if c == ' ' => "Todo",
        _ => "Unknown",
    }
}

/// A condition: one, or several between parentheses joined by AND, OR, XOR, NOT.
fn condition(line: &str, around: &Around, depth: usize) -> Result<Test, String> {
    if depth > MAX_DEPTH {
        return Err("conditions nested too deep".into());
    }
    let line = line.trim();
    let negated = after_word(line, "NOT").or_else(|| line.strip_prefix("NOT(").map(|_| line.get(3..).unwrap_or("")));
    if !line.starts_with('(') && negated.is_none_or(|r| !r.trim_start().starts_with('(')) {
        return plain(line, around);
    }
    // Pieces: a word that joins, or what a parenthesis holds.
    let mut rest = line;
    let mut left: Option<Test> = None;
    let mut join: Option<&str> = None;
    let mut not = false;
    while !rest.is_empty() {
        if rest.starts_with('(') {
            let end = closing(rest).ok_or("a `)` is missing")?;
            let inner = rest.get(1..end).unwrap_or("");
            rest = rest.get(end + 1..).unwrap_or("").trim_start();
            let one = condition(inner, around, depth + 1)?;
            let one: Test = if std::mem::take(&mut not) { Box::new(move |t, a| !one(t, a)) } else { one };
            left = Some(match (left, join.take()) {
                (None, _) => one,
                (Some(l), Some("OR")) => Box::new(move |t, a| l(t, a) || one(t, a)),
                (Some(l), Some("XOR")) => Box::new(move |t, a| l(t, a) != one(t, a)),
                (Some(l), Some(_)) => Box::new(move |t, a| l(t, a) && one(t, a)),
                (Some(_), None) => return Err("AND, OR or XOR was expected between two conditions".into()),
            });
            continue;
        }
        let end = rest.find(|c: char| c.is_whitespace() || c == '(').unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        match word.to_ascii_uppercase().as_str() {
            "AND" => join = Some("AND"),
            "OR" => join = Some("OR"),
            "XOR" => join = Some("XOR"),
            "NOT" => not = !not,
            _ => return Err(format!("AND, OR, XOR or NOT was expected, not `{word}`")),
        }
        rest = after.trim_start();
    }
    if join.is_some() || not {
        return Err("a condition was expected at the end".into());
    }
    left.ok_or_else(|| "a condition was expected".into())
}

/// Where the parenthesis `text` starts with closes.
fn closing(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    text.char_indices().find_map(|(i, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        (c == ')' && depth == 0).then_some(i)
    })
}

/// What `sort by` and `group by` name, `true`: in reverse.
fn key(text: &str) -> Result<(Key, bool), String> {
    let lower = text.trim().to_lowercase();
    let (name, reverse) = match lower.strip_suffix(" reverse") {
        Some(n) => (n.trim(), true),
        None => (lower.as_str(), false),
    };
    let (word, more) = name.split_once(' ').unwrap_or((name, ""));
    let key = match word {
        "status" => Key::Status,
        "status.name" => Key::StatusName,
        "status.type" => Key::StatusType,
        "id" => Key::Id,
        "description" => Key::Description,
        "priority" => Key::Priority,
        "urgency" => Key::Urgency,
        "recurring" => Key::Recurring,
        "recurrence" => Key::Recurrence,
        "tag" | "tags" => Key::Tags(more.parse::<usize>().unwrap_or(1).max(1)),
        "path" => Key::Path,
        "root" => Key::Root,
        "folder" => Key::Folder,
        "filename" => Key::Filename,
        "heading" => Key::Heading,
        "backlink" => Key::Backlink,
        w => Key::Date(date_named(w).ok_or_else(|| format!("tasks can't be put in order by `{name}`"))?),
    };
    Ok((key, reverse))
}

/// The number at the end of `limit to 5 tasks`.
fn number(text: &str) -> Result<usize, String> {
    let word = text.split_whitespace().find(|w| !matches!(*w, "to" | "groups"));
    word.and_then(|w| w.parse().ok()).ok_or_else(|| "a number was expected after `limit`".into())
}

impl Query {
    /// Read a block, asked in the note `around` says.
    pub fn parse(source: &str, around: &Around) -> Result<Query, String> {
        let mut q = Query::default();
        let path = around.note.as_deref().unwrap_or("");
        let name = path.rsplit('/').next().unwrap_or("");
        let places = [
            ("{{query.file.pathWithoutExtension}}", path.trim_end_matches(".md").to_string()),
            ("{{query.file.filenameWithoutExtension}}", name.trim_end_matches(".md").to_string()),
            ("{{query.file.path}}", path.to_string()),
            ("{{query.file.folder}}", path.rsplit_once('/').map_or("/".into(), |(f, _)| format!("{f}/"))),
            ("{{query.file.root}}", path.split_once('/').map_or("/".into(), |(r, _)| format!("{r}/"))),
            ("{{query.file.filename}}", name.to_string()),
        ];
        for line in source.lines().take(MAX_LINES) {
            let mut line = line.trim().to_string();
            for (place, with) in &places {
                line = line.replace(place, with);
            }
            if !line.is_empty() && !line.starts_with('#') {
                q.instruction(&line, around).map_err(|e| format!("{line}\n{e}"))?;
            }
        }
        // The plugin's own order comes after the block's.
        q.sorts.extend(
            [Key::StatusType, Key::Urgency, Key::Date(Some(When::Due)), Key::Priority, Key::Path].map(|k| (k, false)),
        );
        Ok(q)
    }

    fn instruction(&mut self, line: &str, around: &Around) -> Result<(), String> {
        let lower = line.to_lowercase();
        if ["filter by function", "sort by function", "group by function"].iter().any(|f| lower.starts_with(f)) {
            self.scripts.push(line.to_string());
            return Ok(());
        }
        if let Some(k) = after_word(line, "sort by") {
            self.sorts.push(key(k)?);
        } else if let Some(k) = after_word(line, "group by") {
            self.groups.push(key(k)?);
        } else if let Some(n) = after_word(line, "limit groups") {
            self.group_limit = Some(number(n)?);
        } else if let Some(n) = after_word(line, "limit") {
            self.limit = Some(number(n)?);
        } else if let Some(what) = after_word(line, "hide") {
            self.hidden.insert(what.to_lowercase());
        } else if let Some(what) = after_word(line, "show") {
            self.tree |= what.eq_ignore_ascii_case("tree");
            self.hidden.remove(&what.to_lowercase());
        } else if lower == "short mode" || lower == "short" {
            self.hidden.extend(["dates".to_string(), "backlink".to_string()]);
        } else if lower == "explain" {
            self.explain = true;
        } else if !matches!(lower.as_str(), "full mode" | "full" | "ignore global query" | "view list") {
            self.tests.push(condition(line, around, 0)?);
        }
        Ok(())
    }

    /// The tasks among `all` that meet every condition, in order; and how many there were before the
    /// limit.
    pub fn found(&self, all: Vec<Task>, around: &Around) -> (Vec<Task>, usize) {
        let mut kept: Vec<Task> = all.into_iter().filter(|t| self.tests.iter().all(|f| f(t, around))).collect();
        kept.sort_by(|a, b| {
            let each = self.sorts.iter().map(|(k, reverse)| {
                let o = compare(a, b, *k, around.today);
                if *reverse { o.reverse() } else { o }
            });
            each.into_iter().find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
        });
        let count = kept.len();
        kept.truncate(self.limit.unwrap_or(usize::MAX));
        (kept, count)
    }

    /// The tasks under their groups' headings, the outermost first: a heading a level that changed.
    pub fn grouped(&self, tasks: Vec<Task>, around: &Around) -> Vec<(Vec<String>, Vec<Task>)> {
        if self.groups.is_empty() {
            return vec![(Vec::new(), tasks)];
        }
        let mut keyed: Vec<(Vec<(String, String)>, Task)> = Vec::new();
        for t in tasks {
            // A task with two tags is under each.
            let mut paths: Vec<Vec<(String, String)>> = vec![Vec::new()];
            for (k, _) in &self.groups {
                let names = names(&t, *k, around.today);
                paths =
                    paths.iter().flat_map(|p| names.iter().map(|n| [p.clone(), vec![n.clone()]].concat())).collect();
            }
            keyed.extend(paths.into_iter().take(100).map(|p| (p, t.clone())));
        }
        let reverse: Vec<bool> = self.groups.iter().map(|(_, r)| *r).collect();
        keyed.sort_by(|(a, _), (b, _)| {
            let each = a.iter().zip(b).zip(&reverse).map(|((x, y), r)| {
                let o = x.0.cmp(&y.0);
                if *r { o.reverse() } else { o }
            });
            each.into_iter().find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
        });
        let mut out: Vec<(Vec<String>, Vec<Task>)> = Vec::new();
        for (path, t) in keyed {
            let names: Vec<String> = path.into_iter().map(|(_, n)| n).collect();
            match out.last_mut() {
                Some((n, tasks)) if *n == names => {
                    if tasks.len() < self.group_limit.unwrap_or(usize::MAX) {
                        tasks.push(t);
                    }
                }
                _ => out.push((names, vec![t])),
            }
        }
        out
    }
}

fn compare(a: &Task, b: &Task, k: Key, today: i64) -> Ordering {
    let text = |x: String, y: String| natural(&x, &y);
    match k {
        Key::Status => a.kind().is_over().cmp(&b.kind().is_over()),
        Key::StatusName => status_name(a.status).cmp(status_name(b.status)),
        Key::StatusType => a.kind().cmp(&b.kind()),
        Key::Id => a.parts.id.cmp(&b.parts.id),
        // Dates that are none first, then the earliest, then those without.
        Key::Date(w) => {
            let place = |t: &Task| match t.when(w) {
                Some(Day::Invalid) => (0, 0),
                Some(Day::On(d)) => (1, d),
                None => (2, 0),
            };
            place(a).cmp(&place(b))
        }
        Key::Description => natural(&a.parts.description, &b.parts.description),
        Key::Priority => a.parts.priority.cmp(&b.parts.priority),
        // The most urgent first.
        Key::Urgency => b.urgency(today).total_cmp(&a.urgency(today)),
        Key::Recurring | Key::Recurrence => b.parts.repeat.is_some().cmp(&a.parts.repeat.is_some()),
        Key::Tags(n) => match (a.parts.tags.get(n - 1), b.parts.tags.get(n - 1)) {
            (Some(x), Some(y)) => natural(x, y),
            (x, y) => y.is_some().cmp(&x.is_some()),
        },
        Key::Path => a.note.path.cmp(&b.note.path).then(a.at.cmp(&b.at)),
        Key::Root => text(root(&a.note), root(&b.note)),
        Key::Folder => text(folder(&a.note), folder(&b.note)),
        Key::Filename | Key::Backlink => natural(a.note.name(), b.note.name()),
        Key::Heading => a.heading().cmp(b.heading()),
    }
}

/// The groups a task is in by `k`: what puts each in order, and its heading.
fn names(t: &Task, k: Key, today: i64) -> Vec<(String, String)> {
    let same = |s: String| vec![(s.clone(), s)];
    match k {
        Key::Status => same(if t.kind().is_over() { "Done" } else { "Todo" }.into()),
        Key::StatusName => same(status_name(t.status).into()),
        Key::StatusType => vec![(format!("{}", t.kind() as u8), t.kind().name().into())],
        Key::Id => same(t.parts.id.clone().unwrap_or_default()),
        Key::Date(w) => vec![match t.when(w) {
            Some(Day::On(d)) => {
                let date = pyrite_value::date_text(d, false);
                (date.clone(), format!("{date} {}", crate::shared::weekday_name(civil(d).weekday)))
            }
            Some(Day::Invalid) => ("0".into(), pyrite_i18n::tr("Invalid date").into()),
            None => ("~".into(), pyrite_i18n::tr("No date").into()),
        }],
        Key::Description => same(t.parts.description.clone()),
        Key::Priority => vec![(format!("{}", t.parts.priority as u8), priority_name(t.parts.priority).into())],
        Key::Urgency => {
            let u = t.urgency(today);
            vec![(format!("{:08.2}", 1000.0 - u), format!("{u:.2}"))]
        }
        Key::Recurring => vec![match t.parts.repeat {
            Some(_) => ("0".into(), pyrite_i18n::tr("Recurring").into()),
            None => ("1".into(), pyrite_i18n::tr("Not recurring").into()),
        }],
        Key::Recurrence => same(t.parts.repeat.clone().unwrap_or_else(|| pyrite_i18n::tr("Not recurring").into())),
        Key::Tags(_) if t.parts.tags.is_empty() => vec![(String::new(), pyrite_i18n::tr("No tags").into())],
        Key::Tags(_) => t.parts.tags.iter().map(|x| (x.clone(), x.clone())).collect(),
        Key::Path => same(t.note.path.trim_end_matches(".md").to_string()),
        Key::Root => same(root(&t.note)),
        Key::Folder => same(folder(&t.note)),
        Key::Filename | Key::Backlink => {
            vec![(t.note.name().to_string(), crate::shared::note_link(&t.note))]
        }
        Key::Heading if t.heading().is_empty() => vec![(String::new(), pyrite_i18n::tr("No headings").into())],
        Key::Heading => same(t.heading().to_string()),
    }
}

/// A priority's name, for a group's heading.
fn priority_name(p: Priority) -> &'static str {
    use pyrite_i18n::tr;
    match p {
        Priority::Highest => tr("Highest priority"),
        Priority::High => tr("High priority"),
        Priority::Medium => tr("Medium priority"),
        Priority::None => tr("Normal priority"),
        Priority::Low => tr("Low priority"),
        Priority::Lowest => tr("Lowest priority"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyrite_value::date_text;

    fn around() -> Around {
        // A Thursday.
        Around {
            today: day(2026, 12, 24),
            note: Some("work/Plan.md".into()),
            open: HashSet::new(),
            awaited: HashSet::new(),
        }
    }

    #[test]
    fn days_are_named_as_the_reference_says() {
        for (phrase, from, to) in [
            ("2026-12-24", "2026-12-24", "2026-12-24"),
            ("2026-12-01 2026-12-10", "2026-12-01", "2026-12-10"),
            ("today", "2026-12-24", "2026-12-24"),
            ("tuesday", "2026-12-22", "2026-12-22"),
            ("next monday", "2026-12-28", "2026-12-28"),
            ("last friday", "2026-12-18", "2026-12-18"),
            ("14 days ago", "2026-12-10", "2026-12-10"),
            ("in two weeks", "2027-01-07", "2027-01-07"),
            ("this week", "2026-12-21", "2026-12-27"),
            ("next month", "2027-01-01", "2027-01-31"),
            ("this quarter", "2026-10-01", "2026-12-31"),
            ("last year", "2025-01-01", "2025-12-31"),
            ("2026-W53", "2026-12-28", "2027-01-03"),
            ("2026-02", "2026-02-01", "2026-02-28"),
            ("2026-Q1", "2026-01-01", "2026-03-31"),
            ("2025", "2025-01-01", "2025-12-31"),
        ] {
            let got = days_of(phrase, day(2026, 12, 24)).map(|(a, b)| (date_text(a, false), date_text(b, false)));
            assert_eq!(got, Some((from.into(), to.into())), "{phrase}");
        }
        for bad in ["", "soon", "2025-W53", "2026-13", "in many days", "2026-02-30"] {
            assert_eq!(days_of(bad, day(2026, 12, 24)), None, "{bad}");
        }
    }

    fn list(query: &str) -> Vec<String> {
        let a = Note::of(
            "work/Plan.md",
            "# Today\n- [ ] paint 📅 2026-12-23 ⏫ #home\n\t- [ ] brushes\n- [x] sweep 📅 2026-12-20 ✅ 2026-12-21\n## Later\n- [ ] garden 🛫 2027-03-01 🔁 every week\n- [/] write 📅 2026-12-24\n",
        );
        let b = Note::of("Inbox.md", "- [ ] call ⏳ 2026-12-24 🔽 #home/phone\n- [-] old\n");
        let around = around();
        let q = Query::parse(query, &around).unwrap_or_else(|e| panic!("{e}"));
        let all = [Arc::new(a), Arc::new(b)].iter().flat_map(|n| Task::of(n).collect::<Vec<_>>()).collect();
        let (found, _) = q.found(all, &around);
        found.into_iter().map(|t| t.parts.description.split(' ').next().unwrap_or("").to_string()).collect()
    }

    #[test]
    fn conditions_choose_the_tasks() {
        assert_eq!(list("not done\nsort by path"), ["call", "paint", "brushes", "garden", "write"]);
        assert_eq!(list("done"), ["sweep", "old"]);
        assert_eq!(list("due before tomorrow\nnot done"), ["write", "paint"], "in progress before to do");
        assert_eq!(list("has due date\nsort by due"), ["sweep", "paint", "write"]);
        assert_eq!(list("tags include home\nsort by priority"), ["paint", "call"]);
        assert_eq!(list("priority is above none"), ["paint"]);
        assert_eq!(list("path includes {{query.file.path}}\nheading includes later"), ["write", "garden"]);
        assert_eq!(list("is recurring"), ["garden"]);
        assert_eq!(
            list("starts before 2027-01-01\nnot done\nexclude sub-items\nsort by path"),
            ["call", "paint", "write"]
        );
        assert_eq!(list("happens today"), ["write", "call"]);
        assert_eq!(list("(done) OR (priority is high)\nsort by path"), ["old", "paint", "sweep"]);
        assert_eq!(
            list("NOT (done) AND ((tags include #home) XOR (due today))\nsort by path"),
            ["call", "paint", "write"]
        );
        assert_eq!(list("description regex matches /^(PAINT|call)$/i\nlimit 1"), Vec::<String>::new());
        assert_eq!(list("description regex matches /^(PAINT|call)/i\nlimit to 1 task"), ["paint"]);
        assert_eq!(list("status.type is IN_PROGRESS"), ["write"]);
    }

    #[test]
    fn what_isn_t_known_is_said() {
        let a = around();
        let error = |q: &str| Query::parse(q, &a).err().unwrap_or_default();
        assert!(error("not done\ndue whenever").contains("due whenever\n`whenever` names no day"));
        assert!(error("frobnicate").contains("isn't an instruction Pyrite knows"));
        assert!(error("(done) (not done)").contains("AND, OR or XOR"));
        assert!(error("(done").contains("missing"));
        assert!(error("path regex matches /(/").contains("isn't a pattern"));
        assert_eq!(Query::parse("filter by function task.due", &a).ok().map(|q| q.scripts.len()), Some(1));
        assert!(error(&format!("{}done{}", "(".repeat(100), ")".repeat(100))).contains("too deep"));
    }

    proptest::proptest! {
        #[test]
        fn no_block_brings_the_reader_down(q in "(not |due |path |sort by |group by |limit |\\(|\\)|AND |OR |NOT |date |in |2026-|w5|q9|next |[a-z0-9 /]){0,12}") {
            let _ = Query::parse(&q, &around());
        }
    }
}
