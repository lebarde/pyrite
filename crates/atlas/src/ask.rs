//! Asking the map: which notes are near one, what brings two together, where a question belongs.

use std::collections::BTreeMap;

use crate::atlas::{Atlas, Note};
use crate::near::{self, Near};
use crate::place::{Place, ROOM, far};
use crate::update::WITNESSES;
use crate::weigh::{Text, Vector, bag};
use crate::words::Key;

/// Neighbours this near one another agree on where a text belongs, in [`ROOM`]s.
const TOGETHER: f32 = 8.0;

/// Where a text belongs on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// The place.
    pub at: Place,
    /// How far around it the notes that say so are.
    pub around: f32,
    /// Their region.
    pub region: Option<u16>,
    /// Their part of it.
    pub part: Option<u16>,
}

impl Atlas {
    /// The `count` notes nearest to note `i`, the nearest first, among those `wanted` (told their place in
    /// [`Atlas::notes`]).
    pub fn nearest(&self, i: usize, count: usize, wanted: impl Fn(usize) -> bool) -> Vec<Near> {
        let own = self.vectors.own.get(i);
        own.map(|v| near::nearest(&self.vectors.own, v, count, |j| j != i && wanted(j))).unwrap_or_default()
    }

    /// The notes nearest to a question, or to any text; none when it says nothing the vault says.
    pub fn nearest_to(&self, text: &Text, count: usize) -> Vec<Near> {
        near::nearest(&self.vectors.own, &self.vector_of(text), count, |_| true)
    }

    /// The notes nearest to a vector of the model the map is drawn from.
    pub fn nearest_to_given(&self, vector: &[f32], count: usize) -> Vec<Near> {
        self.space.reduced(vector).map(|v| near::nearest(&self.vectors.own, &v, count, |_| true)).unwrap_or_default()
    }

    /// Which way a text points among the notes. When their vectors come from elsewhere, its own isn't
    /// known: it is that of the notes whose words are the nearest.
    fn vector_of(&self, text: &Text) -> Vector {
        self.directions_of(text).0
    }

    /// [`Atlas::vector_of`], and which way its words alone point.
    pub(crate) fn directions_of(&self, text: &Text) -> (Vector, Vector) {
        let words = self.space.basis.vector(&bag(text, |_, _| {}));
        (self.space.among(&words, &self.vectors), words)
    }

    /// The words that bring two texts together, the most telling first, as the first writes them.
    pub fn shared(&self, a: &Text, b: &Text, count: usize) -> Vec<String> {
        let mut written: BTreeMap<Key, &str> = BTreeMap::new();
        let mine = bag(a, |w, k| {
            written.entry(k).or_insert(w);
        });
        let theirs = bag(b, |_, _| {});
        let mut both: Vec<(f32, Key)> = Vec::new();
        for (k, n) in &mine.0 {
            let other = theirs.0.binary_search_by_key(k, |(k, _)| *k).ok().and_then(|i| theirs.0.get(i));
            if let Some(((_, m), rare)) = other.zip(self.space.basis.rarity(*k)) {
                both.push((n * m * rare * rare, *k));
            }
        }
        both.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        both.iter().filter_map(|(_, k)| written.get(k)).take(count).map(|w| w.to_string()).collect()
    }

    /// Where the notes nearest to a text say it belongs.
    pub fn spot(&self, near: &[Near]) -> Option<Spot> {
        self.among(near.get(..WITNESSES.min(near.len())).unwrap_or(near))
    }

    /// Where a text belongs, from the notes nearest to it: the place most of them agree on, not the middle
    /// of two continents.
    pub(crate) fn among(&self, near: &[Near]) -> Option<Spot> {
        let seen: Vec<(&Note, f32)> = near
            .iter()
            .filter_map(|(j, w)| Some((self.notes.get(*j as usize)?, *w)))
            .filter(|(n, _)| n.at.0.is_finite())
            .collect();
        let agree = |p: Place| -> f32 {
            seen.iter().filter(|(n, _)| far(n.at, p) <= TOGETHER * ROOM).map(|(_, w)| w * w).sum()
        };
        let (best, _) = seen.iter().map(|(n, _)| (n.at, agree(n.at))).reduce(|a, b| if b.1 > a.1 { b } else { a })?;
        let there: Vec<&(&Note, f32)> = seen.iter().filter(|(n, _)| far(n.at, best) <= TOGETHER * ROOM).collect();
        let weight: f32 = there.iter().map(|(_, w)| w * w).sum::<f32>().max(1e-9);
        let sum = |axis: fn(Place) -> f32| there.iter().map(|(n, w)| axis(n.at) * w * w).sum::<f32>() / weight;
        let at = (sum(|p| p.0), sum(|p| p.1));
        let around = (there.iter().map(|(n, w)| far(n.at, at).powi(2) * w * w).sum::<f32>() / weight).sqrt();
        let most = |of: fn(&Note) -> Option<u16>| {
            let mut votes: BTreeMap<Option<u16>, f32> = BTreeMap::new();
            there.iter().for_each(|(n, w)| *votes.entry(of(n)).or_default() += w);
            votes.into_iter().reduce(|a, b| if b.1 > a.1 { b } else { a }).and_then(|v| v.0)
        };
        let region = most(|n| n.region);
        let part = there.iter().filter(|(n, _)| n.region == region).find_map(|(n, _)| n.part);
        Some(Spot { at, around, region, part })
    }
}
