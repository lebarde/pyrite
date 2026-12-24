//! A task as the Tasks plugin writes it: `📅 2026-12-24 🔁 every week ⏫`, or the same as fields,
//! `[due:: 2026-12-24]`. Written from its published reference.

use std::ops::Range;

use pyrite_extend::{Item, fields_in, inline_tags};
use pyrite_value::Value;

/// How pressing a task is, from the most.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[allow(missing_docs)]
pub enum Priority {
    Highest,
    High,
    Medium,
    #[default]
    None,
    Low,
    Lowest,
}

impl Priority {
    /// The one a query or a field names.
    pub fn named(name: &str) -> Option<Priority> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "highest" => Priority::Highest,
            "high" => Priority::High,
            "medium" => Priority::Medium,
            "none" | "normal" => Priority::None,
            "low" => Priority::Low,
            "lowest" => Priority::Lowest,
            _ => return None,
        })
    }
}

/// What a task's status amounts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[allow(missing_docs)]
pub enum StatusType {
    InProgress,
    Todo,
    Done,
    Cancelled,
}

impl StatusType {
    /// What the character between the brackets means, as the plugin first has it.
    pub fn of(c: char) -> StatusType {
        match c {
            'x' | 'X' => StatusType::Done,
            '/' => StatusType::InProgress,
            '-' => StatusType::Cancelled,
            _ => StatusType::Todo,
        }
    }

    /// Its name in a query.
    pub fn name(self) -> &'static str {
        match self {
            StatusType::InProgress => "IN_PROGRESS",
            StatusType::Todo => "TODO",
            StatusType::Done => "DONE",
            StatusType::Cancelled => "CANCELLED",
        }
    }

    /// Nothing is left to do.
    pub fn is_over(self) -> bool {
        matches!(self, StatusType::Done | StatusType::Cancelled)
    }
}

/// A date a task has: the day, or a date that doesn't exist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    /// Milliseconds at midnight.
    On(i64),
    /// Written, and no day (`2026-02-30`).
    Invalid,
}

impl Day {
    /// The day, when it is one.
    pub fn day(self) -> Option<i64> {
        if let Day::On(d) = self { Some(d) } else { None }
    }
}

/// The kinds of dates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum When {
    Due,
    Scheduled,
    Start,
    Created,
    Done,
    Cancelled,
}

/// A task's parts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parts {
    /// Its text without what follows here.
    pub description: String,
    /// Its dates.
    pub dates: Vec<(When, Day)>,
    /// How pressing it is.
    pub priority: Priority,
    /// Its rule: `every week when done`.
    pub repeat: Option<String>,
    /// Its name for other tasks.
    pub id: Option<String>,
    /// The tasks it waits for.
    pub depends_on: Vec<String>,
    /// It goes once done.
    pub delete_when_done: bool,
    /// Its tags, with their `#`.
    pub tags: Vec<String>,
}

impl Parts {
    /// Its date of this kind.
    pub fn date(&self, when: When) -> Option<Day> {
        self.dates.iter().find(|(w, _)| *w == when).map(|(_, d)| *d)
    }

    /// The first day it is about: due, scheduled or started.
    pub fn happens(&self) -> Option<i64> {
        [When::Due, When::Scheduled, When::Start].iter().filter_map(|w| self.date(*w)?.day()).min()
    }
}

/// The signs, and what each is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sign {
    Date(When),
    Priority(Priority),
    Repeat,
    Id,
    DependsOn,
    OnCompletion,
}

const SIGNS: &[(char, Sign)] = &[
    ('📅', Sign::Date(When::Due)),
    ('📆', Sign::Date(When::Due)),
    ('🗓', Sign::Date(When::Due)),
    ('⏳', Sign::Date(When::Scheduled)),
    ('⌛', Sign::Date(When::Scheduled)),
    ('🛫', Sign::Date(When::Start)),
    ('➕', Sign::Date(When::Created)),
    ('✅', Sign::Date(When::Done)),
    ('❌', Sign::Date(When::Cancelled)),
    ('🔺', Sign::Priority(Priority::Highest)),
    ('⏫', Sign::Priority(Priority::High)),
    ('🔼', Sign::Priority(Priority::Medium)),
    ('🔽', Sign::Priority(Priority::Low)),
    ('⏬', Sign::Priority(Priority::Lowest)),
    ('🔁', Sign::Repeat),
    ('🆔', Sign::Id),
    ('⛔', Sign::DependsOn),
    ('🏁', Sign::OnCompletion),
];

/// The signs a line is looked at for.
pub fn signs() -> Vec<String> {
    SIGNS.iter().map(|(c, _)| c.to_string()).collect()
}

fn sign(c: char) -> Option<Sign> {
    SIGNS.iter().find(|(x, _)| *x == c).map(|(_, s)| *s)
}

/// A sign in a text, with what follows it: its place, what it is, the place of what it says.
struct Found {
    whole: Range<usize>,
    sign: Sign,
    value: Range<usize>,
}

/// The signs of a text, each with its value: a date, a rule up to the next sign, ids.
fn found(text: &str) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for (at, c) in text.char_indices() {
        let Some(sign) = sign(c).filter(|_| out.last().is_none_or(|f| f.whole.end <= at)) else { continue };
        // The variation selector some keyboards write after an emoji is part of it.
        let mut start = at + c.len_utf8();
        let after = |i: usize| text.get(i..).unwrap_or("");
        if after(start).starts_with('\u{fe0f}') {
            start += '\u{fe0f}'.len_utf8();
        }
        let rest = after(start);
        let value = start + (rest.len() - rest.trim_start().len());
        let rest = after(value);
        let words = |ok: fn(char) -> bool| rest.find(|c: char| !ok(c)).unwrap_or(rest.len());
        let len = match sign {
            Sign::Priority(_) => 0,
            Sign::Date(_) => {
                let len = words(|c| c.is_ascii_digit() || c == '-');
                if len == 10 { len } else { 0 }
            }
            Sign::Repeat => {
                let end = rest.char_indices().find(|(_, c)| self::sign(*c).is_some() || matches!(c, '#' | '[' | '^'));
                rest.get(..end.map_or(rest.len(), |(i, _)| i)).map_or(0, |r| r.trim_end().len())
            }
            Sign::Id => words(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')),
            Sign::DependsOn => {
                rest.get(..words(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ',' | ' '))).map_or(0, |r| {
                    // Ids between commas; a space without one ends them.
                    let mut end = 0;
                    for part in r.split(',') {
                        let id = part.trim();
                        end += part.find(id).unwrap_or(0) + id.find(' ').unwrap_or(id.len());
                        if id.is_empty() || id.contains(' ') {
                            break;
                        }
                        end += usize::from(r.get(end..).is_some_and(|x| x.starts_with(',')));
                    }
                    end.min(r.len())
                })
            }
            Sign::OnCompletion => words(|c| c.is_ascii_alphabetic()),
        };
        if len == 0 && !matches!(sign, Sign::Priority(_)) {
            continue;
        }
        let end = if len == 0 { start } else { value + len };
        out.push(Found { whole: at..end, sign, value: if len == 0 { start..start } else { value..value + len } });
    }
    out
}

/// Read a task.
pub fn parts(item: &Item) -> Parts {
    // What it goes on to on other lines says nothing of its own.
    let text = item.text.lines().next().unwrap_or("");
    let mut p = Parts { tags: inline_tags(text), ..Parts::default() };
    let mut cuts: Vec<Range<usize>> = Vec::new();
    for f in found(text) {
        let value = text.get(f.value.clone()).unwrap_or("");
        match f.sign {
            Sign::Date(w) => p.dates.push((w, day(value))),
            Sign::Priority(x) => p.priority = x,
            Sign::Repeat => p.repeat = Some(value.to_string()),
            Sign::Id => p.id = Some(value.to_string()),
            Sign::DependsOn => p.depends_on = ids(value),
            Sign::OnCompletion => p.delete_when_done = value.eq_ignore_ascii_case("delete"),
        }
        cuts.push(f.whole);
    }
    for f in fields_in(text).into_iter().filter(|f| f.open.is_some()) {
        let (key, value) = (text.get(f.key.clone()).unwrap_or(""), text.get(f.value.clone()).unwrap_or(""));
        let when = field_of(key);
        match key {
            _ if when.is_some() => p.dates.extend(when.map(|w| (w, day(value)))),
            "priority" => p.priority = Priority::named(value).unwrap_or_default(),
            "repeat" => p.repeat = Some(value.to_string()),
            "id" => p.id = Some(value.to_string()),
            "dependsOn" => p.depends_on = ids(value),
            "onCompletion" => p.delete_when_done = value.eq_ignore_ascii_case("delete"),
            _ => continue,
        }
        cuts.push(f.whole);
    }
    cuts.sort_by_key(|c| c.start);
    let mut at = 0usize;
    let mut description = String::new();
    for c in cuts {
        description.push_str(text.get(at..c.start.max(at)).unwrap_or(""));
        at = at.max(c.end);
    }
    description.push_str(text.get(at..).unwrap_or(""));
    if let Some(id) = &item.block_id {
        description = description.replace(&format!("^{id}"), "");
    }
    p.description = description.split_whitespace().collect::<Vec<_>>().join(" ");
    p
}

/// The date a field of this name is.
fn field_of(key: &str) -> Option<When> {
    Some(match key {
        "due" => When::Due,
        "scheduled" => When::Scheduled,
        "start" => When::Start,
        "created" => When::Created,
        "completion" => When::Done,
        "cancelled" => When::Cancelled,
        _ => return None,
    })
}

fn ids(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).collect()
}

fn day(text: &str) -> Day {
    match crate::shared::date(text.trim()) {
        Some(Value::Date { ms, .. }) => Day::On(crate::shared::day_of(ms)),
        _ => Day::Invalid,
    }
}

/// What dresses a task's line: its dates and its rule, by their places in the line.
pub fn dressed(line: &str) -> Vec<(Range<usize>, Option<(When, Day)>)> {
    let each = found(line).into_iter().filter(|f| !matches!(f.sign, Sign::Priority(_))).map(|f| {
        let date = match f.sign {
            Sign::Date(w) => Some((w, day(line.get(f.value.clone()).unwrap_or("")))),
            _ => None,
        };
        (f.whole, date)
    });
    each.collect()
}

/// The dates of a task line changed: each written one of `kinds` by what `new` makes of it (`None`:
/// it goes), whichever way it is written.
pub fn with_dates(line: &str, new: impl Fn(When, i64) -> Option<i64>) -> String {
    let mut edits: Vec<(Range<usize>, Range<usize>, When, Day)> = Vec::new();
    for f in found(line) {
        if let Sign::Date(w) = f.sign {
            edits.push((f.whole, f.value.clone(), w, day(line.get(f.value).unwrap_or(""))));
        }
    }
    for f in fields_in(line).into_iter().filter(|f| f.open.is_some()) {
        if let Some(w) = line.get(f.key.clone()).and_then(field_of) {
            edits.push((f.whole, f.value.clone(), w, day(line.get(f.value).unwrap_or(""))));
        }
    }
    edits.sort_by_key(|(w, ..)| std::cmp::Reverse(w.start));
    let mut out = line.to_string();
    for (whole, value, when, d) in edits {
        let Some(d) = d.day() else { continue };
        match new(when, d) {
            Some(to) => out.replace_range(value, &pyrite_value::date_text(to, false)),
            None => {
                // With the space before it.
                let start = out.get(..whole.start).map_or(whole.start, |b| b.trim_end().len());
                out.replace_range(start..whole.end, "");
            }
        }
    }
    out
}

/// Whether a line writes its dates as fields rather than with signs.
pub fn uses_fields(line: &str) -> bool {
    found(line).is_empty()
        && fields_in(line)
            .iter()
            .any(|f| line.get(f.key.clone()).is_some_and(|k| field_of(k).is_some() || k == "repeat"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::day as civil_day;

    fn read(text: &str) -> Parts {
        parts(&Item { text: text.into(), status: Some(' '), ..Item::default() })
    }

    #[test]
    fn a_task_s_signs_are_read_in_any_order() {
        let p = read(
            "take out the trash #home 🔁 every Sunday when done ⏫ 📅 2021-04-25 ⏳2021-04-24 🆔 ab1 ⛔ dcf64c,0h17ye 🏁 delete",
        );
        assert_eq!(p.description, "take out the trash #home");
        assert_eq!(p.date(When::Due), Some(Day::On(civil_day(2021, 4, 25))));
        assert_eq!(p.date(When::Scheduled), Some(Day::On(civil_day(2021, 4, 24))));
        assert_eq!((p.priority, p.repeat.as_deref()), (Priority::High, Some("every Sunday when done")));
        assert_eq!((p.id.as_deref(), p.delete_when_done), (Some("ab1"), true));
        assert_eq!(p.depends_on, ["dcf64c", "0h17ye"]);
        assert_eq!(p.tags, ["#home"]);
        assert_eq!(p.happens(), Some(civil_day(2021, 4, 24)));
    }

    #[test]
    fn a_task_s_fields_are_read_as_its_signs() {
        let p = read("mail [due:: 2023-04-16] (scheduled:: 2023-04-14) [priority:: high] [repeat:: every day] now");
        assert_eq!(p.description, "mail now");
        assert_eq!(p.date(When::Due), Some(Day::On(civil_day(2023, 4, 16))));
        assert_eq!((p.priority, p.repeat.as_deref()), (Priority::High, Some("every day")));
        assert!(uses_fields("- [ ] mail [due:: 2023-04-16]") && !uses_fields("- [ ] a 📅 2023-04-16"));
    }

    #[test]
    fn a_date_that_is_none_is_said() {
        assert_eq!(read("a 📅 2026-02-30").date(When::Due), Some(Day::Invalid));
        assert_eq!(read("a 📅 soon").date(When::Due), None);
        assert_eq!(read("a 📅\u{fe0f} 2026-02-03").date(When::Due), Some(Day::On(civil_day(2026, 2, 3))));
    }

    #[test]
    fn dates_change_where_they_are_written() {
        let later = |w: When, d: i64| (w != When::Done).then_some(d + pyrite_value::MS_DAY);
        assert_eq!(
            with_dates("- [x] a 📅 2026-12-31 é ✅ 2026-12-30 [start:: 2026-01-01]", later),
            "- [x] a 📅 2027-01-01 é [start:: 2026-01-02]"
        );
    }

    proptest::proptest! {
        #[test]
        fn no_line_brings_the_reader_down(line in "[- \\[\\]x📅⏳🔁⏫🆔⛔🏁✅\u{fe0f}a0-9,:()é]{0,60}") {
            let _ = read(&line);
            let _ = with_dates(&line, |_, d| Some(d));
            for (r, _) in dressed(&line) {
                proptest::prop_assert!(line.get(r).is_some());
            }
        }
    }
}
