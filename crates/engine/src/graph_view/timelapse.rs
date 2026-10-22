//! The time-lapse (`graph.timelapse`): the vault growing note after note, in the order the notes
//! were made (their `created` or `date` property, else the file's date).

use std::collections::VecDeque;

use super::GraphData;

/// When each dot of a graph appears in a time-lapse of the vault's growth.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timeline {
    /// When each dot appears, 0 (the first note) to 1 (the last), by index.
    pub appear: Vec<f32>,
    /// The linked dot each one grows out of (the latest-born neighbour before it), if any.
    pub parent: Vec<Option<u32>>,
    /// Each dot's date (seconds since 1970): a note's own, a tag's or a missing note's the
    /// date of the first note that names it.
    pub born: Vec<Option<i64>>,
    /// The dots in the order they appear.
    pub order: Vec<u32>,
}

/// The time-lapse of `data`, from each note's date (`born`, by index; `None` for a dot that is
/// no note or has no date). Notes appear in date order; equal dates (a copied vault) grow out
/// from the most linked note, breadth first, so the picture still unfolds. Pacing is half by
/// rank, half by date: bursts of writing show, long pauses don't stall the film.
pub fn timeline(data: &GraphData, born: &[Option<i64>]) -> Timeline {
    let n = data.nodes.len();
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); n];
    for &(a, b) in &data.links {
        if let Some(v) = adj.get_mut(a as usize) {
            v.push(b);
        }
        if let Some(v) = adj.get_mut(b as usize) {
            v.push(a);
        }
    }
    // Dots without a date take their earliest neighbour's (tags, missing notes).
    let mut date: Vec<Option<i64>> = (0..n).map(|i| born.get(i).copied().flatten()).collect();
    let latest = date.iter().flatten().copied().max();
    for i in 0..n {
        if date.get(i).copied().flatten().is_none() {
            let from = adj.get(i).into_iter().flatten().filter_map(|&j| born.get(j as usize).copied().flatten()).min();
            if let Some(d) = date.get_mut(i) {
                *d = from.or(latest);
            }
        }
    }
    // Breadth-first rank from the most linked dot (ties and undated vaults).
    let mut rank = vec![usize::MAX; n];
    let mut by_degree: Vec<usize> = (0..n).collect();
    by_degree.sort_by(|a, b| {
        let d = |i: &usize| data.nodes.get(*i).map_or(0, |n| n.degree);
        d(b).cmp(&d(a)).then(a.cmp(b))
    });
    let mut next = 0usize;
    for &start in &by_degree {
        if rank.get(start).copied() != Some(usize::MAX) {
            continue;
        }
        let mut queue = VecDeque::from([start]);
        if let Some(r) = rank.get_mut(start) {
            *r = next;
            next += 1;
        }
        while let Some(i) = queue.pop_front() {
            let mut around: Vec<u32> = adj.get(i).cloned().unwrap_or_default();
            around.sort_by_key(|&j| std::cmp::Reverse(data.nodes.get(j as usize).map_or(0, |n| n.degree)));
            for j in around {
                if let Some(r) = rank.get_mut(j as usize)
                    && *r == usize::MAX
                {
                    *r = next;
                    next += 1;
                    queue.push_back(j as usize);
                }
            }
        }
    }
    let mut order: Vec<u32> = (0..n).filter_map(|i| u32::try_from(i).ok()).collect();
    order
        .sort_by_key(|&i| (date.get(i as usize).copied().flatten().unwrap_or(i64::MAX), rank.get(i as usize).copied()));
    let (lo, hi) = (date.iter().flatten().copied().min(), date.iter().flatten().copied().max());
    let span = match (lo, hi) {
        (Some(lo), Some(hi)) if hi > lo => Some((lo, (hi - lo) as f64)),
        _ => None,
    };
    let mut appear = vec![0.0f32; n];
    let last = n.saturating_sub(1).max(1) as f32;
    for (k, &i) in order.iter().enumerate() {
        let by_rank = k as f32 / last;
        let at = match (span, date.get(i as usize).copied().flatten()) {
            (Some((lo, width)), Some(d)) => 0.5 * by_rank + 0.5 * ((d - lo) as f64 / width) as f32,
            _ => by_rank,
        };
        if let Some(a) = appear.get_mut(i as usize) {
            *a = at.clamp(0.0, 1.0);
        }
    }
    let parent = (0..n)
        .map(|i| {
            let me = appear.get(i).copied().unwrap_or(0.0);
            adj.get(i)?.iter().copied().filter(|&j| appear.get(j as usize).is_some_and(|&a| a < me)).max_by(|&a, &b| {
                let at = |j: u32| appear.get(j as usize).copied().unwrap_or(0.0);
                at(a).total_cmp(&at(b))
            })
        })
        .collect();
    Timeline { appear, parent, born: date, order }
}

/// A note's date from its text: the frontmatter's `created` (else `date`) property, as
/// `YYYY-MM-DD` with an optional time; in seconds since 1970.
pub fn date_from_frontmatter(text: &str) -> Option<i64> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let mut found: [Option<i64>; 2] = [None, None];
    for line in lines.take(200) {
        if line.trim_end() == "---" {
            break;
        }
        let Some((key, value)) = line.split_once(':') else { continue };
        let slot = match key.trim() {
            "created" => 0,
            "date" => 1,
            _ => continue,
        };
        let v = value.trim().trim_matches(['"', '\'']);
        let v = v.get(..19.min(v.len())).unwrap_or(v);
        let parsed = crate::clock::DateTime::parse(v).or_else(|| crate::clock::DateTime::parse(v.get(..10)?))?;
        let days = crate::clock::days_from_civil(parsed.year, parsed.month, parsed.day);
        let secs = days
            .saturating_mul(86_400)
            .saturating_add(i64::from(parsed.hour) * 3600 + i64::from(parsed.minute) * 60 + i64::from(parsed.second));
        if let Some(f) = found.get_mut(slot) {
            *f = Some(secs);
        }
    }
    let [created, date] = found;
    created.or(date)
}
