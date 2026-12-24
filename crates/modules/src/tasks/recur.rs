//! When a task that recurs comes next: `every 3 days`, `every week on Tuesday, Friday`,
//! `every month on the last Friday`, `every January on the 15th`. The rules of the Tasks plugin's
//! reference; one that isn't understood makes no task, and says so.

use pyrite_value::{MS_DAY, civil};

use crate::shared::{day, monday, month_length, months_from};

/// How often, and on which days.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    every: i64,
    unit: Unit,
    /// Counted from the day it is done, not from the day it was for.
    pub when_done: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Unit {
    Days,
    /// Monday to Friday.
    Weekdays,
    /// These days of the week, from Monday (0); none: the same day.
    Weeks(Vec<i64>),
    Months(Vec<OnDay>),
    /// These months, on these days; none: the same.
    Years(Vec<u32>, Vec<OnDay>),
}

/// A day of a month.
#[derive(Clone, Copy, Debug, PartialEq)]
enum OnDay {
    /// The 1st, the 24th.
    Date(u32),
    /// The last one, the second to last.
    FromEnd(u32),
    /// The 2nd Wednesday (weekday from Monday).
    Nth(u32, i64),
    /// The last Friday, the second to last.
    NthFromEnd(u32, i64),
}

const WEEKDAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
/// The furthest a rule is looked for, in periods: a rule that never falls ends there.
const MAX_LOOK: i64 = 1000;
/// The longest a period is.
const MAX_EVERY: i64 = 10_000;

fn weekday(word: &str) -> Option<i64> {
    let at = |full: bool| WEEKDAYS.iter().position(|d| if full { *d == word } else { d.get(..3) == Some(word) });
    at(true).or_else(|| at(false)).and_then(|i| i64::try_from(i).ok())
}

fn month(word: &str) -> Option<u32> {
    let i = MONTHS.iter().position(|m| *m == word || m.get(..3) == Some(word))?;
    u32::try_from(i + 1).ok()
}

/// `1st`, `24th`, `2`.
fn ordinal(word: &str) -> Option<u32> {
    let digits = word.bytes().take_while(u8::is_ascii_digit).count();
    let (n, rest) = (word.get(..digits)?, word.get(digits..)?);
    let n: u32 = n.parse().ok()?;
    (matches!(rest, "" | "st" | "nd" | "rd" | "th") && (1..=31).contains(&n)).then_some(n)
}

/// `the 1st and 24th`, `the last Friday`, `the 2nd last Friday`, `the 2nd Wednesday`, `the last`.
fn on_days(words: &[&str]) -> Option<Vec<OnDay>> {
    let mut out = Vec::new();
    let mut at = 0usize;
    let word = |i: usize| words.get(i).copied().unwrap_or("");
    while at < words.len() {
        if matches!(word(at), "the" | "and") {
            at += 1;
            continue;
        }
        let nth = ordinal(word(at));
        let mut next = at + usize::from(nth.is_some());
        let last = word(next) == "last";
        next += usize::from(last);
        if nth.is_none() && !last {
            return None;
        }
        let n = nth.unwrap_or(1);
        let day = weekday(word(next));
        next += usize::from(day.is_some());
        out.push(match (day, last) {
            (Some(d), true) => OnDay::NthFromEnd(n, d),
            (Some(d), false) => OnDay::Nth(n, d),
            (None, true) => OnDay::FromEnd(n),
            (None, false) => OnDay::Date(n),
        });
        at = next;
    }
    (!out.is_empty()).then_some(out)
}

impl Rule {
    /// Read a rule.
    pub fn parse(text: &str) -> Option<Rule> {
        let text = text.trim().to_lowercase().replace(',', " and ");
        let (text, when_done) = match text.strip_suffix("when done") {
            Some(t) => (t.trim().to_string(), true),
            None => (text, false),
        };
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut rest = words.strip_prefix(&["every"])?;
        let mut every = 1i64;
        if let Some((n, after)) = rest.split_first()
            && let Ok(n) = n.parse::<i64>()
        {
            every = n.clamp(1, MAX_EVERY);
            rest = after;
        }
        let on = rest.iter().position(|w| *w == "on");
        let (what, days) = rest.split_at(on.unwrap_or(rest.len()));
        let days = days.get(1..).unwrap_or_default();
        let listed = |words: &[&str]| -> Option<Vec<i64>> {
            words.iter().filter(|w| **w != "and").map(|w| weekday(w)).collect()
        };
        let unit = match what {
            ["day" | "days"] => Unit::Days,
            ["weekday" | "weekdays"] => Unit::Weekdays,
            ["week" | "weeks"] => Unit::Weeks(listed(days)?),
            ["month" | "months"] if days.is_empty() => Unit::Months(Vec::new()),
            ["month" | "months"] => Unit::Months(on_days(days)?),
            ["year" | "years"] if days.is_empty() => Unit::Years(Vec::new(), Vec::new()),
            other => match listed(other).filter(|l| !l.is_empty() && days.is_empty()) {
                Some(days) => Unit::Weeks(days),
                None => {
                    let months: Option<Vec<u32>> = other.iter().filter(|w| **w != "and").map(|w| month(w)).collect();
                    let months = months.filter(|m| !m.is_empty())?;
                    Unit::Years(months, if days.is_empty() { Vec::new() } else { on_days(days)? })
                }
            },
        };
        Some(Rule { every, unit, when_done })
    }

    /// The first day after `from` the rule falls on.
    pub fn after(&self, from: i64) -> Option<i64> {
        let d = civil(from);
        match &self.unit {
            Unit::Days => from.checked_add(self.every.checked_mul(MS_DAY)?),
            Unit::Weekdays => {
                let next = (1..=7).map(|n| from + n * MS_DAY).filter(|t| (from_monday(*t)) < 5);
                next.take(usize::try_from(self.every).ok()?.min(5)).last()
            }
            Unit::Weeks(days) if days.is_empty() => from.checked_add(self.every.checked_mul(7 * MS_DAY)?),
            Unit::Weeks(days) => {
                let this = monday(from);
                let later = days.iter().map(|d| this + d * MS_DAY).filter(|t| *t > from).min();
                later.or_else(|| Some(this + self.every * 7 * MS_DAY + days.iter().min()? * MS_DAY))
            }
            // The same day; earlier when that month is shorter.
            Unit::Months(on) if on.is_empty() => {
                let (y, m) = months_from(d.year, d.month, self.every);
                Some(day(y, m, d.day.min(month_length(y, m))))
            }
            Unit::Months(on) => (0..MAX_LOOK).find_map(|k| {
                let (y, m) = months_from(d.year, d.month, k * self.every);
                falls(on, y, m).filter(|t| *t > from).min()
            }),
            Unit::Years(months, _) if months.is_empty() => {
                let y = d.year + self.every;
                Some(day(y, d.month, d.day.min(month_length(y, d.month))))
            }
            Unit::Years(months, on) => (0..MAX_LOOK).find_map(|k| {
                let y = d.year + k * self.every;
                let same = [OnDay::Date(d.day)];
                let on = if on.is_empty() { &same[..] } else { on };
                months.iter().flat_map(|m| falls(on, y, *m)).filter(|t| *t > from).min()
            }),
        }
    }
}

/// How far from Monday a day is.
fn from_monday(ms: i64) -> i64 {
    (ms - monday(ms)) / MS_DAY
}

/// The days of a month `on` names, those it has.
fn falls(on: &[OnDay], y: i64, m: u32) -> impl Iterator<Item = i64> {
    let (first, length) = (day(y, m, 1), i64::from(month_length(y, m)));
    on.iter().filter_map(move |o| {
        let of_month = match *o {
            OnDay::Date(d) => i64::from(d),
            OnDay::FromEnd(n) => length + 1 - i64::from(n),
            OnDay::Nth(n, wd) => (wd - from_monday(first)).rem_euclid(7) + 1 + 7 * (i64::from(n) - 1),
            OnDay::NthFromEnd(n, wd) => {
                let last = first + (length - 1) * MS_DAY;
                length - (from_monday(last) - wd).rem_euclid(7) - 7 * (i64::from(n) - 1)
            }
        };
        (1..=length).contains(&of_month).then(|| first + (of_month - 1) * MS_DAY)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyrite_value::date_text;

    fn next(rule: &str, from: (i64, u32, u32)) -> String {
        let from = day(from.0, from.1, from.2);
        Rule::parse(rule).and_then(|r| r.after(from)).map_or("none".into(), |d| date_text(d, false))
    }

    /// Every rule the reference gives, from Thursday 24 December 2026.
    #[test]
    fn the_reference_s_rules() {
        let from = (2026, 12, 24);
        for (rule, on) in [
            ("every day", "2026-12-25"),
            ("every 3 days", "2026-12-27"),
            ("every weekday", "2026-12-25"),
            ("every Sunday", "2026-12-27"),
            ("every week on Tuesday, Friday", "2026-12-25"),
            ("every 2 weeks", "2027-01-07"),
            ("every 3 weeks on Friday", "2026-12-25"),
            ("every 2 months", "2027-02-24"),
            ("every month on the 1st", "2027-01-01"),
            ("every month on the last", "2026-12-31"),
            ("every month on the last Friday", "2026-12-25"),
            ("every month on the 2nd last Friday", "2027-01-22"),
            ("every 6 months on the 2nd Wednesday", "2027-06-09"),
            ("every January on the 15th", "2027-01-15"),
            ("every April and December on the 1st and 24th", "2027-04-01"),
            ("every year", "2027-12-24"),
        ] {
            assert_eq!(next(rule, from), on, "{rule}");
        }
        assert!(Rule::parse("every week when done").is_some_and(|r| r.when_done));
    }

    #[test]
    fn the_end_of_a_month() {
        assert_eq!(next("every month", (2026, 1, 31)), "2026-02-28", "earlier in a shorter month");
        assert_eq!(next("every month on the 31st", (2026, 1, 31)), "2026-03-31", "a month without one is skipped");
        assert_eq!(next("every month on the last", (2026, 1, 31)), "2026-02-28");
        assert_eq!(next("every weekday", (2026, 12, 25)), "2026-12-28", "after a Friday, Monday");
        assert_eq!(next("every year", (2024, 2, 29)), "2025-02-28");
    }

    #[test]
    fn what_is_no_rule() {
        for bad in ["", "every", "daily", "every fortnight", "every month on the moon", "every 5", "every week on 3"] {
            assert_eq!(Rule::parse(bad), None, "{bad}");
        }
        assert_eq!(next("every February on the 30th", (2026, 1, 1)), "none", "a day that never comes");
        assert_ne!(next("every 99999999999 years", (2026, 1, 1)), "");
    }
}
