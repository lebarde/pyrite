//! Gantt charts (`gantt`): `dateFormat`, `axisFormat`, `excludes`, `section`, and tasks with
//! their tags (`done`, `active`, `crit`, `milestone`), ids, starts (a date, `after a b`, or the
//! end of the task before) and ends (a date or a length). A task's bar sits on a time axis; its
//! name goes in the bar when it fits, beside it otherwise.
//!
//! Times are seconds in a calendar without time zones, so a chart is the same everywhere; ticks
//! fall at round multiples of a length, not on calendar months. There is no "today" line:
//! the layout depends on the source alone. `todayMarker`, `tickInterval`, `weekday`, `includes`
//! and the like are read and ignored; excluded days lengthen a task and aren't shaded.

use std::collections::HashMap;

use super::{
    Anchor, Error, Geometry, Item, Line, MAX_LABEL_CHARS, Metrics, Outline, Role, SLICE_COLORS, Shape, Text, clip, pt,
};

/// The most tasks of a chart.
pub const MAX_TASKS: usize = 300;
/// The most excluded dates read.
const MAX_EXCLUDED: usize = 400;
/// The longest walk over a task's days looking for excluded ones (about 27 years).
const MAX_DAYS_WALKED: i64 = 10_000;
/// The years a date may have; a length may not reach past them.
const YEARS: std::ops::RangeInclusive<i64> = 1..=9999;
const MAX_LENGTH_SECONDS: f64 = 1e12;

const MINUTE: i64 = 60;
const HOUR: i64 = 3600;
const DAY: i64 = 86_400;

/// The time axis's width, in font sizes.
const PLOT_WIDTH: f32 = 34.0;
/// A row's height and a bar's, in line heights.
const ROW_HEIGHT: f32 = 1.5;
const BAR_HEIGHT: f32 = 1.15;
/// A bar's corners and the room around a name, in font sizes.
const BAR_ROUND: f32 = 0.2;
const NAME_PAD: f32 = 0.5;
/// The most ticks wanted on the axis.
const MAX_TICKS: i64 = 8;
/// Lengths between ticks, the shortest that gives at most [`MAX_TICKS`] is taken.
const TICK_STEPS: [i64; 17] = [
    MINUTE,
    5 * MINUTE,
    15 * MINUTE,
    30 * MINUTE,
    HOUR,
    3 * HOUR,
    6 * HOUR,
    12 * HOUR,
    DAY,
    2 * DAY,
    7 * DAY,
    14 * DAY,
    30 * DAY,
    91 * DAY,
    182 * DAY,
    365 * DAY,
    3650 * DAY,
];

const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
/// Which of [`WEEKDAYS`] `weekends` means.
const WEEKEND: [bool; 7] = [false, false, false, false, false, true, true];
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tags {
    pub done: bool,
    pub active: bool,
    pub crit: bool,
    pub milestone: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub name: String,
    pub section: Option<usize>,
    pub tags: Tags,
    /// Seconds.
    pub start: i64,
    pub end: i64,
}

#[derive(Clone, Debug, PartialEq)]
/// A `gantt` chart.
pub struct Gantt {
    /// Its `title`.
    pub title: Option<String>,
    /// `axisFormat`: how the axis writes its dates.
    pub axis_format: String,
    /// Its sections, in order.
    pub sections: Vec<String>,
    /// Its tasks, in order.
    pub tasks: Vec<Task>,
}

// ---------------------------------------------------------------------------------------------
// The calendar

/// Days since 1970-01-01 of a date of the proleptic Gregorian calendar (Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// (year, month, day) of a number of days since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// Monday is 0.
fn weekday(days: i64) -> usize {
    // 1970-01-01 was a Thursday.
    (days + 3).rem_euclid(7) as usize
}

fn days_in_month(year: i64, month: i64) -> i64 {
    let next = if month == 12 { days_from_civil(year + 1, 1, 1) } else { days_from_civil(year, month + 1, 1) };
    next - days_from_civil(year, month, 1)
}

/// `text` read by a `dateFormat` of `YYYY`, `YY`, `MM`, `DD`, `HH`, `mm`, `ss` and literal
/// characters, as seconds; `None` if it doesn't match.
fn parse_date(text: &str, format: &str) -> Option<i64> {
    const FIELDS: [(&str, usize); 7] = [("YYYY", 0), ("YY", 1), ("MM", 2), ("DD", 3), ("HH", 4), ("mm", 5), ("ss", 6)];
    let mut fields = [1970, -1, 1, 1, 0, 0, 0];
    let (mut f, mut t) = (format, text);
    while !f.is_empty() {
        if let Some((token, k)) = FIELDS.iter().find(|(token, _)| f.starts_with(token)) {
            let width = token.len();
            let digits = t.get(..width)?;
            if !digits.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            *fields.get_mut(*k)? = digits.parse().ok()?;
            f = f.get(width..)?;
            t = t.get(width..)?;
            continue;
        }
        let c = f.chars().next()?;
        t = t.strip_prefix(c)?;
        f = f.get(c.len_utf8()..)?;
    }
    if !t.is_empty() {
        return None;
    }
    let [mut year, short, month, day, hour, minute, second] = fields;
    if short >= 0 {
        year = 2000 + short;
    }
    let valid = YEARS.contains(&year)
        && (1..=12).contains(&month)
        && (1..=days_in_month(year, month)).contains(&day)
        && (0..24).contains(&hour)
        && (0..60).contains(&minute)
        && (0..60).contains(&second);
    valid.then(|| days_from_civil(year, month, day) * DAY + hour * HOUR + minute * MINUTE + second)
}

/// `5d`, `1.5h`, `2w`, `3M`, `1y` as seconds (a month is 30 days, a year 365).
fn parse_length(text: &str) -> Option<i64> {
    let split = text.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let (number, unit) = (text.get(..split)?, text.get(split..)?);
    let number: f64 = number.parse().ok()?;
    let unit = match unit {
        "ms" => 0.001,
        "s" => 1.0,
        "m" => MINUTE as f64,
        "h" => HOUR as f64,
        "d" => DAY as f64,
        "w" => (7 * DAY) as f64,
        "M" => (30 * DAY) as f64,
        "y" => (365 * DAY) as f64,
        _ => return None,
    };
    let seconds = number * unit;
    (seconds.is_finite() && seconds <= MAX_LENGTH_SECONDS).then_some(seconds as i64)
}

/// A time as an `axisFormat` writes it: `%Y %y %m %d %e %H %M %S %b %B %a %A %j %%`, in English
/// as Mermaid's are by default.
fn format_time(at: i64, format: &str) -> String {
    let days = at.div_euclid(DAY);
    let second_of_day = at.rem_euclid(DAY);
    let (year, month, day) = civil_from_days(days);
    let month_name = MONTHS.get((month - 1) as usize).copied().unwrap_or("");
    let weekday_name = WEEKDAYS.get(weekday(days)).copied().unwrap_or("");
    let short = |name: &str| name.chars().take(3).collect::<String>();
    let mut out = String::new();
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('Y') => out.push_str(&format!("{year:04}")),
            Some('y') => out.push_str(&format!("{:02}", year.rem_euclid(100))),
            Some('m') => out.push_str(&format!("{month:02}")),
            Some('d') => out.push_str(&format!("{day:02}")),
            Some('e') => out.push_str(&format!("{day}")),
            Some('H') => out.push_str(&format!("{:02}", second_of_day / HOUR)),
            Some('M') => out.push_str(&format!("{:02}", second_of_day % HOUR / MINUTE)),
            Some('S') => out.push_str(&format!("{:02}", second_of_day % MINUTE)),
            Some('b') => out.push_str(&short(month_name)),
            Some('B') => out.push_str(month_name),
            Some('a') => out.push_str(&short(weekday_name)),
            Some('A') => out.push_str(weekday_name),
            Some('j') => out.push_str(&format!("{:03}", days - days_from_civil(year, 1, 1) + 1)),
            Some('%') => out.push('%'),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Parsing

/// Days a chart leaves out.
#[derive(Default)]
struct Excluded {
    weekdays: [bool; 7],
    dates: Vec<i64>,
}

impl Excluded {
    fn add(&mut self, list: &str, format: &str) {
        for item in list.split([',', ' ']).map(str::trim).filter(|i| !i.is_empty()) {
            if item.eq_ignore_ascii_case("weekends") {
                for (slot, weekend) in self.weekdays.iter_mut().zip(WEEKEND) {
                    *slot |= weekend;
                }
            } else if let Some(k) = WEEKDAYS.iter().position(|d| d.eq_ignore_ascii_case(item)) {
                if let Some(slot) = self.weekdays.get_mut(k) {
                    *slot = true;
                }
            } else if let Some(at) = parse_date(item, format)
                && self.dates.len() < MAX_EXCLUDED
            {
                self.dates.push(at.div_euclid(DAY));
            }
        }
    }

    fn contains(&self, day: i64) -> bool {
        self.weekdays.get(weekday(day)).copied().unwrap_or(false) || self.dates.contains(&day)
    }

    fn any(&self) -> bool {
        self.weekdays.contains(&true) || !self.dates.is_empty()
    }

    /// The end of a task once each excluded day it crosses has pushed it one day on.
    fn stretch(&self, start: i64, end: i64) -> i64 {
        if !self.any() {
            return end;
        }
        let (mut day, mut end) = (start.div_euclid(DAY), end);
        for _ in 0..MAX_DAYS_WALKED {
            if day.saturating_mul(DAY) >= end {
                break;
            }
            if self.contains(day) {
                end = end.saturating_add(DAY);
            }
            day += 1;
        }
        end
    }
}

/// A task's start, until the tasks it follows are placed.
#[derive(Clone, Debug)]
enum Start {
    At(i64),
    /// The latest end of these ids.
    After(Vec<String>),
    /// The end of the task before.
    Previous,
}

#[derive(Clone, Debug)]
enum End {
    At(i64),
    Length(i64),
}

#[derive(Clone, Debug)]
struct RawTask {
    name: String,
    id: Option<String>,
    section: Option<usize>,
    tags: Tags,
    start: Start,
    end: End,
    line: usize,
}

struct Parser {
    gantt: Gantt,
    date_format: String,
    excluded: Excluded,
    raw: Vec<RawTask>,
}

/// A task's `:` part split at commas, with its leading tags off.
fn split_tags(meta: &str) -> (Tags, Vec<&str>) {
    let mut tags = Tags::default();
    let mut rest: Vec<&str> = meta.split(',').map(str::trim).collect();
    while let Some(first) = rest.first() {
        match *first {
            "done" => tags.done = true,
            "active" => tags.active = true,
            "crit" => tags.crit = true,
            "milestone" => tags.milestone = true,
            _ => break,
        }
        rest.remove(0);
    }
    (tags, rest)
}

impl Parser {
    fn start_of(&self, text: &str, line: usize) -> Result<Start, Error> {
        if let Some(ids) = text.strip_prefix("after ") {
            return Ok(Start::After(ids.split_whitespace().map(str::to_string).take(MAX_TASKS).collect()));
        }
        parse_date(text, &self.date_format).map(Start::At).ok_or_else(|| {
            Error::new(line, format!("`{}` is not a date as `{}`", clip(text, 40), clip(&self.date_format, 40)))
        })
    }

    fn end_of(&self, text: &str, line: usize) -> Result<End, Error> {
        if let Some(at) = parse_date(text, &self.date_format) {
            return Ok(End::At(at));
        }
        parse_length(text)
            .map(End::Length)
            .ok_or_else(|| Error::new(line, format!("`{}` is neither a date nor a length", clip(text, 40))))
    }

    /// `Name : tags, id, start, end`, the parts before the end being optional.
    fn task(&mut self, name: &str, meta: &str, line: usize) -> Result<(), Error> {
        if self.raw.len() >= MAX_TASKS {
            return Err(Error::new(line, format!("more than {MAX_TASKS} tasks")));
        }
        let (tags, parts) = split_tags(meta);
        let (id, start, end) = match parts.as_slice() {
            [id, start, end] => (Some(*id), self.start_of(start, line)?, *end),
            [first, end] => match self.start_of(first, line) {
                Ok(start) => (None, start, *end),
                // Not a start: an id, the task following the one before. A digit first is a date
                // written wrong.
                Err(_) if !first.starts_with(|c: char| c.is_ascii_digit()) => (Some(*first), Start::Previous, *end),
                Err(e) => return Err(e),
            },
            [end] if !end.is_empty() => (None, Start::Previous, *end),
            _ => return Err(Error::new(line, "a task is `Name : id, start, end or length`")),
        };
        let end = self.end_of(end, line)?;
        self.raw.push(RawTask {
            name: clip(name, MAX_LABEL_CHARS),
            id: id.map(str::to_string),
            section: self.gantt.sections.len().checked_sub(1),
            tags,
            start,
            end,
            line,
        });
        Ok(())
    }

    fn statement(&mut self, st: &str, line: usize) -> Result<(), Error> {
        let (word, rest) = st.split_once(char::is_whitespace).unwrap_or((st, ""));
        let rest = rest.trim();
        match word {
            "title" => self.gantt.title = Some(clip(rest, 200)),
            "dateFormat" => self.date_format = clip(rest, 40),
            "axisFormat" => self.gantt.axis_format = clip(rest, 40),
            "excludes" => {
                let format = self.date_format.clone();
                self.excluded.add(rest, &format);
            }
            "section" => {
                if self.gantt.sections.len() >= MAX_TASKS {
                    return Err(Error::new(line, format!("more than {MAX_TASKS} sections")));
                }
                self.gantt.sections.push(clip(rest, MAX_LABEL_CHARS));
            }
            "includes" | "todayMarker" | "tickInterval" | "weekday" | "weekend" | "inclusiveEndDates" | "topAxis"
            | "accTitle" | "accTitle:" | "accDescr" | "accDescr:" => {}
            _ => match st.split_once(':') {
                Some((name, meta)) => self.task(name.trim(), meta, line)?,
                None => return Err(Error::new(line, "a task is `Name : id, start, end or length`")),
            },
        }
        Ok(())
    }

    /// When `k` can start, if what it follows is placed. `None`: not yet.
    fn start_time(&self, k: usize, ends: &[Option<i64>], ids: &HashMap<&str, usize>) -> Result<Option<i64>, Error> {
        let Some(task) = self.raw.get(k) else { return Ok(None) };
        match &task.start {
            Start::At(at) => Ok(Some(*at)),
            // The first task without a start: the chart's beginning, as good as any.
            Start::Previous if k == 0 => Ok(Some(0)),
            Start::Previous => Ok(ends.get(k - 1).copied().flatten()),
            Start::After(names) => {
                let mut latest = None;
                for name in names {
                    let Some(other) = ids.get(name.as_str()) else {
                        return Err(Error::new(task.line, format!("no task has the id `{}`", clip(name, 40))));
                    };
                    match ends.get(*other).copied().flatten() {
                        Some(end) => latest = Some(latest.map_or(end, |l: i64| l.max(end))),
                        None => return Ok(None),
                    }
                }
                Ok(latest)
            }
        }
    }

    /// Place every task; each pass places what the last one made possible (a task may follow
    /// one written after it), so a pass placing nothing means a cycle.
    fn place(self) -> Result<Gantt, Error> {
        let ids: HashMap<&str, usize> =
            self.raw.iter().enumerate().filter_map(|(k, t)| t.id.as_deref().map(|id| (id, k))).collect();
        let mut starts: Vec<Option<i64>> = vec![None; self.raw.len()];
        let mut ends: Vec<Option<i64>> = vec![None; self.raw.len()];
        loop {
            let mut progress = false;
            for (k, task) in self.raw.iter().enumerate() {
                if ends.get(k).copied().flatten().is_some() {
                    continue;
                }
                let Some(start) = self.start_time(k, &ends, &ids)? else { continue };
                let end = match task.end {
                    End::At(at) => at,
                    End::Length(length) => start.saturating_add(length),
                };
                if let (Some(s), Some(e)) = (starts.get_mut(k), ends.get_mut(k)) {
                    *s = Some(start);
                    *e = Some(self.excluded.stretch(start, end.max(start)));
                    progress = true;
                }
            }
            if !progress {
                break;
            }
        }
        if let Some(stuck) = self.raw.iter().zip(&ends).find(|(_, e)| e.is_none()) {
            return Err(Error::new(stuck.0.line, format!("the task `{}` waits for itself", clip(&stuck.0.name, 40))));
        }
        let mut gantt = self.gantt;
        for ((task, start), end) in self.raw.into_iter().zip(starts).zip(ends) {
            let (start, end) = (start.unwrap_or(0), end.unwrap_or(0));
            gantt.tasks.push(Task { name: task.name, section: task.section, tags: task.tags, start, end });
        }
        Ok(gantt)
    }
}

pub fn parse(lines: &[(usize, String)]) -> Result<Gantt, Error> {
    let mut p = Parser {
        gantt: Gantt { title: None, axis_format: "%Y-%m-%d".into(), sections: Vec::new(), tasks: Vec::new() },
        date_format: "YYYY-MM-DD".into(),
        excluded: Excluded::default(),
        raw: Vec::new(),
    };
    let mut header = true;
    let mut last = 1;
    for (n, text) in lines {
        last = *n;
        if text.is_empty() {
            continue;
        }
        if std::mem::take(&mut header) {
            continue;
        }
        p.statement(text, *n)?;
    }
    if p.raw.is_empty() {
        return Err(Error::new(last, "the chart has no tasks"));
    }
    p.place()
}

// ---------------------------------------------------------------------------------------------
// Layout

/// The length between ticks over `span` seconds.
fn tick_step(span: i64) -> i64 {
    TICK_STEPS.iter().copied().find(|s| span / s < MAX_TICKS).unwrap_or(span.max(1))
}

/// A task's colours: what its tags say, else its section's.
fn task_role(task: &Task) -> Role {
    if task.tags.crit {
        Role::TaskCrit
    } else if task.tags.done {
        Role::TaskDone
    } else {
        let colour = task.section.unwrap_or(0) % usize::from(SLICE_COLORS);
        Role::Slice(colour as u8)
    }
}

fn text(at: super::Point, line: String, role: Role, anchor: Anchor, bold: bool) -> Item {
    Item::Text(Text { at, lines: vec![line], role, anchor, size: 1.0, bold, width: 0.0 })
}

/// The chart's frame: where time starts and ends, and where it is drawn.
struct Scale {
    from: i64,
    span: f32,
    x: f32,
    width: f32,
}

impl Scale {
    fn x_of(&self, at: i64) -> f32 {
        self.x + (at.saturating_sub(self.from)) as f32 / self.span * self.width
    }
}

/// The band and name of each section, over its rows (a section's tasks are adjacent: rows are
/// in the source's order).
fn section_items(g: &Gantt, top: f32, row: f32, right: f32, items: &mut Vec<Item>) {
    let mut first = 0;
    while let Some(task) = g.tasks.get(first) {
        let count = g.tasks.iter().skip(first).take_while(|t| t.section == task.section).count().max(1);
        let y = top + first as f32 * row;
        if let Some(name) = task.section.and_then(|s| g.sections.get(s)) {
            let h = count as f32 * row;
            if task.section.is_some_and(|s| s % 2 == 0) {
                let outline = Outline::Rect { round: 0.0 };
                items.push(Item::Shape(Shape { x: 0.0, y, w: right, h, outline, role: Role::Band }));
            }
            items.push(text(pt(row / 3.0, y + h / 2.0), name.clone(), Role::Title, Anchor::Start, false));
        }
        first += count;
    }
}

/// The grid and its dates, under the rows.
fn axis_items(g: &Gantt, scale: &Scale, top: f32, bottom: f32, lh: f32, items: &mut Vec<Item>) {
    let step = tick_step(scale.span as i64);
    let mut tick = scale.from.div_euclid(step).saturating_add(1).saturating_mul(step);
    let to = scale.from.saturating_add(scale.span as i64);
    for _ in 0..=MAX_TICKS {
        if tick > to {
            break;
        }
        let x = scale.x_of(tick);
        let points = vec![pt(x, top), pt(x, bottom)];
        items.push(Item::Line(Line { points, role: Role::Lifeline, dashed: false }));
        let at = pt(x, bottom + lh * 0.7);
        items.push(text(at, format_time(tick, &g.axis_format), Role::Title, Anchor::Middle, false));
        tick = tick.saturating_add(step);
    }
}

/// A task's bar (a diamond for a milestone) and its name, in the bar when it fits.
fn task_items(task: &Task, scale: &Scale, y: f32, m: &Metrics<'_>, items: &mut Vec<Item>) {
    let fs = m.fs();
    let h = m.line_h() * BAR_HEIGHT;
    let role = task_role(task);
    let (x0, x1) = (scale.x_of(task.start), scale.x_of(task.end));
    let (x, w, outline) = if task.tags.milestone {
        let middle = (x0 + x1) / 2.0;
        (middle - h / 2.0, h, Outline::Diamond)
    } else {
        (x0, (x1 - x0).max(fs * 0.2), Outline::Rect { round: BAR_ROUND * fs })
    };
    items.push(Item::Shape(Shape { x, y: y - h / 2.0, w, h, outline, role }));
    let width = m.text_size(std::slice::from_ref(&task.name), 1.0).0;
    if !task.tags.milestone && width + 2.0 * fs * NAME_PAD <= w {
        items.push(text(pt(x + w / 2.0, y), task.name.clone(), role, Anchor::Middle, false));
    } else if x + w + fs * NAME_PAD + width <= scale.x + scale.width {
        items.push(text(pt(x + w + fs * NAME_PAD, y), task.name.clone(), Role::Title, Anchor::Start, false));
    } else {
        // Past the chart's right edge: on the left of the bar.
        items.push(text(pt(x - fs * NAME_PAD - width, y), task.name.clone(), Role::Title, Anchor::Start, false));
    }
}

pub fn layout(g: &Gantt, m: &Metrics<'_>) -> Geometry {
    let fs = m.fs();
    let lh = m.line_h();
    let row = lh * ROW_HEIGHT;
    let mut items = Vec::new();
    let names_w = g.sections.iter().map(|s| m.text_size(std::slice::from_ref(s), 1.0).0).fold(0.0, f32::max);
    let names_w = if names_w > 0.0 { names_w + 2.0 * row / 3.0 } else { 0.0 };
    let plot = fs * PLOT_WIDTH;
    let right = names_w + plot;
    let mut top = 0.0;
    if let Some(title) = &g.title {
        items.push(Item::Text(Text {
            at: pt(right / 2.0, lh * 0.6),
            lines: vec![title.clone()],
            role: Role::Title,
            anchor: Anchor::Middle,
            size: 1.2,
            bold: true,
            width: 0.0,
        }));
        top = lh * 1.8;
    }
    let from = g.tasks.iter().map(|t| t.start).min().unwrap_or(0);
    let to = g.tasks.iter().map(|t| t.end).max().unwrap_or(from);
    let span = to.saturating_sub(from).max(DAY);
    let scale = Scale { from, span: span as f32, x: names_w, width: plot };
    let bottom = top + g.tasks.len() as f32 * row;
    section_items(g, top, row, right, &mut items);
    axis_items(g, &scale, top, bottom, lh, &mut items);
    for (k, task) in g.tasks.iter().enumerate() {
        task_items(task, &scale, top + (k as f32 + 0.5) * row, m, &mut items);
    }
    Geometry { items, ..Geometry::default() }
}
