//! What to call a region: the words its notes say and the others don't, as people wrote them.
//!
//! A word is worth how much the region says it, times how much more than the rest of the map does: *oven*
//! names a kitchen's region where *good* names none, however often it comes. The titles, tags and
//! headings weigh the more here because they do in the notes' words ([`crate::weigh::Bag`]).

use std::collections::{BTreeMap, HashMap};

use crate::weigh::{Bag, Basis};
use crate::words::Key;

/// Words in a region's name.
pub const WORDS: usize = 3;
/// A word fewer of a region's notes than this say isn't the region's.
const LEAST_SHARE: f32 = 0.12;
/// First letters two words of a name can't share: `cuisine` and `cuisiner` would say it twice.
const TOLD_APART: usize = 4;

/// How the words of some notes were written, and how many times each way.
#[derive(Clone, Debug, Default)]
pub struct Written(HashMap<Key, Vec<(String, u32)>>);

impl Written {
    /// `key` was written `word` once more.
    pub fn add(&mut self, word: &str, key: Key) {
        let ways = self.0.entry(key).or_default();
        match ways.iter_mut().find(|(w, _)| w == word) {
            Some(w) => w.1 += 1,
            None => ways.push((word.to_string(), 1)),
        }
    }
}

/// How `key` is written the most often. Small and capital letters are counted together, then the way
/// the most used of the two is shown (`Rome`, `levain`).
fn spelled(written: &[Written], key: Key) -> Option<String> {
    let mut small: BTreeMap<String, (u32, BTreeMap<&str, u32>)> = BTreeMap::new();
    for (word, n) in written.iter().filter_map(|w| w.0.get(&key)).flatten() {
        let s = small.entry(word.to_lowercase()).or_default();
        s.0 += n;
        *s.1.entry(word).or_default() += n;
    }
    let (_, (_, ways)) = small.into_iter().max_by(|a, b| a.1.0.cmp(&b.1.0).then(b.0.cmp(&a.0)))?;
    ways.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0))).map(|(w, _)| w.to_string())
}

/// The names of the groups `group` cuts the notes in (`None`: a note of none), as many as `count`: each
/// some words, the most telling first; none when nothing sets a group apart. Only the notes with a
/// group are compared: a region's parts are told from one another, not from the whole map.
pub fn names(
    bags: &[&Bag],
    group: &[Option<u16>],
    count: usize,
    basis: &Basis,
    written: &[Written],
) -> Vec<Vec<String>> {
    // For each group, how much its notes say each word, and how many say it.
    let mut said: Vec<HashMap<Key, (f32, u32)>> = vec![HashMap::new(); count];
    let mut size = vec![0u32; count];
    let mut whole: HashMap<Key, f32> = HashMap::new();
    for (bag, g) in bags.iter().zip(group) {
        let Some(g) = g.map(usize::from) else { continue };
        let (Some(said), Some(size)) = (said.get_mut(g), size.get_mut(g)) else { continue };
        *size += 1;
        for (k, n) in bag.0.iter().filter(|(k, _)| basis.rarity(*k).is_some()) {
            let s = said.entry(*k).or_default();
            *s = (s.0 + n, s.1 + 1);
            *whole.entry(*k).or_default() += n;
        }
    }
    let all: u32 = size.iter().sum();
    said.iter()
        .zip(&size)
        .map(|(said, size)| {
            let own = *size as f32;
            let rest = (all - size) as f32;
            let mut worth: Vec<(f32, Key)> = said
                .iter()
                .filter(|(_, (_, notes))| *notes as f32 >= (own * LEAST_SHARE).max(2.0))
                .map(|(k, (n, _))| {
                    let here = n / own.max(1.0);
                    let elsewhere = (whole.get(k).copied().unwrap_or(0.0) - n).max(0.0) / rest.max(1.0);
                    (here * libm::logf((here + 0.02) / (elsewhere + 0.02)), *k)
                })
                .filter(|(w, _)| *w > 0.0)
                .collect();
            worth.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            told_apart(worth.into_iter().filter_map(|(_, k)| spelled(written, k)))
        })
        .collect()
}

/// The first [`WORDS`] words that don't repeat each other.
fn told_apart(words: impl Iterator<Item = String>) -> Vec<String> {
    let start = |w: &str| -> String { w.to_lowercase().chars().take(TOLD_APART).collect() };
    let mut out: Vec<String> = Vec::new();
    for w in words {
        if out.iter().all(|o| start(o) != start(&w)) {
            out.push(w);
        }
        if out.len() == WORDS {
            break;
        }
    }
    out
}
