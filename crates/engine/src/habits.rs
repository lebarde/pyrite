//! What the command palette learns: which commands the person runs from it, how often and how
//! lately, so that the ones they mean come first.
//!
//! The weight of a command adds up three things, as Firefox's address bar or zoxide's folders do
//! (« frecency », from frequency and recency):
//!
//! - **habit**: how many times it ran, each time counting half as much every
//!   90 days. By its logarithm: from 1 time to 10 matters as much as from 10 to 100;
//! - **the moment**: a command just run is likely to be run again, for a few minutes
//!   (half as much after 12);
//! - **order**: the last few commands run, each half as much as the one after it.
//!
//! So a command run twice in the last two minutes comes before one run a hundred times this
//! month; an hour later the hundred times win again (the owner's example, 2026-12-21).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Commands remembered: more than anyone uses.
const MAX_COMMANDS: usize = 500;
/// Seconds after which a use counts half: a season, so that habits are kept over holidays.
const HABIT_HALVES: f64 = 90.0 * 86_400.0;
/// What « just now » is worth: more than any habit (a thousand uses are worth 10).
const MOMENT: f64 = 12.0;
/// Seconds after which it is worth half.
const MOMENT_HALVES: f64 = 12.0 * 60.0;

/// One command's uses.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Uses {
    /// How many, each counting less as it ages: as of `last`.
    times: f64,
    /// When the last one was, in seconds since 1970.
    last: u64,
}

/// The commands run from the palette. Its file keeps the shape it had when it held only the
/// last commands' ids.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habits {
    /// Most recent first.
    commands: Vec<String>,
    uses: BTreeMap<String, Uses>,
}

/// What is left of 1 after `seconds`, halving every `half`.
fn left(seconds: u64, half: f64) -> f64 {
    0.5f64.powf(seconds as f64 / half)
}

impl Habits {
    /// `id` ran at `now` (seconds since 1970).
    pub fn ran(&mut self, id: &str, now: u64) {
        let before = self.uses.get(id).filter(|u| u.times.is_finite() && u.times > 0.0);
        let times = before.map_or(0.0, |u| u.times * left(now.saturating_sub(u.last), HABIT_HALVES));
        self.uses.insert(id.to_string(), Uses { times: times + 1.0, last: now });
        self.commands.retain(|c| c != id);
        self.commands.insert(0, id.to_string());
        self.trim();
    }

    /// The commands run, most recent first.
    pub fn recent(&self) -> &[String] {
        &self.commands
    }

    /// How likely `id` is to be the one meant at `now`; `None` when it never ran.
    pub fn weight(&self, id: &str, now: u64) -> Option<f64> {
        let place = self.commands.iter().position(|c| c == id)?;
        // Known from a file of before the uses were counted: once, long ago.
        let uses = self.uses.get(id).copied().unwrap_or(Uses { times: 1.0, last: 0 });
        let since = now.saturating_sub(uses.last);
        let habit = (1.0 + uses.times.clamp(0.0, 1e9) * left(since, HABIT_HALVES)).log2();
        let order = 0.5f64.powi(i32::try_from(place).unwrap_or(i32::MAX));
        Some(habit + MOMENT * left(since, MOMENT_HALVES) + order)
    }

    /// Forget what `known` doesn't know (a file from another version, or edited by hand).
    pub fn keep(&mut self, known: impl Fn(&str) -> bool) {
        self.commands.retain(|c| known(c));
        self.trim();
    }

    fn trim(&mut self) {
        self.commands.truncate(MAX_COMMANDS);
        let commands = &self.commands;
        self.uses.retain(|id, _| commands.iter().any(|c| c == id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: u64 = 60;
    const DAY: u64 = 86_400;

    /// `open` ran a hundred times over a month, `rename` twice in the last two minutes.
    fn the_owners() -> (Habits, u64) {
        let mut h = Habits::default();
        let now = 2_000_000_000;
        for i in 0..100 {
            h.ran("open", now - 30 * DAY + i * DAY / 4);
        }
        h.ran("rename", now - 2 * MINUTE);
        h.ran("rename", now - MINUTE);
        (h, now)
    }

    #[test]
    fn what_just_ran_comes_before_a_habit_for_a_while() {
        let (h, now) = the_owners();
        let first = |now| if h.weight("rename", now) > h.weight("open", now) { "rename" } else { "open" };
        assert_eq!(first(now), "rename");
        assert_eq!(first(now + 5 * MINUTE), "rename");
        assert_eq!(first(now + 60 * MINUTE), "open", "an hour later, the habit");
        assert!(h.weight("rename", now + 60 * MINUTE) > Some(2.0), "still raised");
        assert_eq!(h.weight("never", now), None);
    }

    #[test]
    fn habits_fade_and_a_file_of_before_is_read() {
        let mut h = Habits::default();
        for _ in 0..20 {
            h.ran("old", 0);
        }
        for i in 0..5 {
            h.ran("new", 720 * DAY + i);
        }
        assert!(h.weight("new", 730 * DAY) > h.weight("old", 730 * DAY), "two years ago counts little");

        let mut h: Habits = serde_json::from_str(r#"{"commands": ["b", "a", "gone"]}"#).unwrap();
        h.keep(|id| id != "gone");
        assert_eq!(h.recent(), ["b", "a"]);
        assert!(h.weight("b", 9 * DAY) > h.weight("a", 9 * DAY));
        let hostile: Habits = serde_json::from_str(
            r#"{"commands": ["a"], "uses": {"a": {"times": -1e300, "last": 18446744073709551615}}}"#,
        )
        .unwrap();
        assert!(hostile.weight("a", 0).is_some_and(f64::is_finite));
    }
}
