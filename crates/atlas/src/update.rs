//! The map kept up with a few changes: the notes edited are read again, the new ones placed, the ones gone
//! taken away, and nothing else moves (`an_edit_moves_no_other_note`).

use pyrite_geom::parallel;

use crate::atlas::{Atlas, Note, Reader};
use crate::given::Given;
use crate::near;
use crate::place::{Place, ROOM, far, spiral};
use crate::weigh::{DIMS, Vector};

/// The map is drawn again once this share of its notes has changed since it was.
const WORN: f32 = 0.2;
/// Neighbours that say where a text belongs.
pub(crate) const WITNESSES: usize = 8;
/// A note edited stays where it is when it belongs this near, in [`ROOM`]s.
const STAYS: f32 = 6.0;
/// How far a free place is looked for, and how far from the others it is, in [`ROOM`]s.
const SEARCHED: f32 = 8.0;
const CLEAR: f32 = 0.7;
/// Two notes this alike, one gone and one new, are one note renamed.
const RENAMED: f32 = 0.9;
/// Where a note is before it has a place.
const NOWHERE: Place = (f32::NAN, f32::NAN);

impl Atlas {
    /// Whether too much changed for the map to be kept up note by note.
    pub(crate) fn is_worn_by(&self, list: &[(String, u64)]) -> bool {
        let known = list.iter().filter_map(|(id, stamp)| {
            let note = self.find(id).and_then(|i| self.notes.get(i))?;
            Some(!note.changed && note.stamp == *stamp)
        });
        let (mut same, mut there) = (0usize, 0usize);
        for as_drawn in known {
            there += 1;
            same += usize::from(as_drawn);
        }
        let changed = list.len() - same + self.notes.len().saturating_sub(there) + self.gone;
        self.space.basis.is_empty() || changed as f32 > WORN * self.notes.len() as f32
    }

    /// The map with the notes that changed read again, the new ones placed, the ones gone taken away.
    /// No other note moves.
    pub(crate) fn updated(&self, list: &[(String, u64)], read: Reader, given: Option<&Given>) -> Atlas {
        let kept: Vec<Option<usize>> = list.iter().map(|(id, _)| self.find(id)).collect();
        let is_same = |(old, (_, stamp)): (&Option<usize>, &(String, u64))| {
            old.and_then(|j| self.notes.get(j)).is_some_and(|n| n.stamp == *stamp)
        };
        let changed: Vec<usize> =
            kept.iter().zip(list).enumerate().filter(|(_, pair)| !is_same(*pair)).map(|(i, _)| i).collect();
        let left = self.left(&kept);
        if changed.is_empty() && left.is_empty() {
            return self.clone();
        }
        let mut out = self.with(list, &kept);
        out.gone += left.len();
        let fresh = parallel::map_from(&changed, 16, &|i: &usize| {
            let words = read(*i).map(|r| self.directions_of(&r.text()));
            let own = given.and_then(|g| (g.of)(*i)).and_then(|v| self.space.reduced(&v));
            (own.or(words.map(|w| w.0)), words.map(|w| w.1))
        });
        for (i, (own, words)) in changed.iter().zip(fresh) {
            // One that can't be read now keeps what it was.
            if let Some((v, slot)) = own.zip(out.vectors.own.get_mut(*i)) {
                *slot = v;
            }
            if let Some((v, slot)) = words.zip(out.vectors.words.get_mut(*i)) {
                *slot = v;
            }
        }
        for i in changed {
            if out.takes_over(i, &left, self) {
                out.gone = out.gone.saturating_sub(1);
            } else {
                out.put(i);
            }
            if let (Some(n), Some((_, stamp))) = (out.notes.get_mut(i), list.get(i)) {
                (n.stamp, n.changed) = (*stamp, true);
            }
        }
        out.measure();
        out
    }

    /// The notes that are no longer in the list, once those `kept` are taken.
    fn left(&self, kept: &[Option<usize>]) -> Vec<usize> {
        let mut there = vec![false; self.notes.len()];
        for j in kept.iter().flatten() {
            if let Some(t) = there.get_mut(*j) {
                *t = true;
            }
        }
        there.iter().enumerate().filter(|(_, t)| !**t).map(|(j, _)| j).collect()
    }

    /// The notes of a list as they were on this map (`kept`: where); the new ones nowhere yet.
    fn with(&self, list: &[(String, u64)], kept: &[Option<usize>]) -> Atlas {
        let mut out =
            Atlas { regions: self.regions.clone(), space: self.space.clone(), gone: self.gone, ..Atlas::default() };
        let of = |all: &[Vector], j: Option<usize>| j.and_then(|j| all.get(j)).copied().unwrap_or([0.0; DIMS]);
        for ((id, stamp), old) in list.iter().zip(kept) {
            let new = || Note { id: id.clone(), stamp: *stamp, at: NOWHERE, region: None, part: None, changed: true };
            out.notes.push(old.and_then(|j| self.notes.get(j)).cloned().unwrap_or_else(new));
            out.vectors.own.push(of(&self.vectors.own, *old));
            if !self.vectors.words.is_empty() {
                out.vectors.words.push(of(&self.vectors.words, *old));
            }
        }
        out
    }

    /// A new note that says what one gone said is that one renamed: it takes its place. Whether it did.
    fn takes_over(&mut self, i: usize, left: &[usize], before: &Atlas) -> bool {
        let (Some(note), Some(v)) = (self.notes.get(i), self.vectors.own.get(i)) else { return false };
        if note.at.0.is_finite() || near::is_blank(v) {
            return false;
        }
        let said = |j: &usize| before.vectors.own.get(*j).map_or(0.0, |w| near::alike(v, w));
        let best = left.iter().map(|j| (*j, said(j))).filter(|(_, s)| *s >= RENAMED);
        let best = best.reduce(|a, b| if b.1 > a.1 { b } else { a });
        let Some(old) = best.and_then(|(j, _)| before.notes.get(j)) else { return false };
        if self.notes.iter().any(|n| n.at == old.at) {
            return false;
        }
        if let Some(n) = self.notes.get_mut(i) {
            (n.at, n.region, n.part) = (old.at, old.region, old.part);
        }
        true
    }

    /// Give note `i`, whose text changed, its place and its region among the others.
    fn put(&mut self, i: usize) {
        let Some(v) = self.vectors.own.get(i) else { return };
        let old = self.notes.get(i).map_or(NOWHERE, |n| n.at);
        // (Notes not placed yet are nobody's neighbours.)
        let near = near::nearest(&self.vectors.own, v, WITNESSES, |j| {
            j != i && self.notes.get(j).is_some_and(|n| n.at.0.is_finite())
        });
        let known = old.0.is_finite();
        let (at, region, part) = match self.among(&near) {
            Some(spot) => {
                let near_enough = known && far(old, spot.at) <= spot.around.max(STAYS * ROOM);
                (if near_enough { old } else { self.free(spot.at, i) }, spot.region, spot.part)
            }
            None if known => (old, None, None),
            None => (self.free(self.edge(), i), None, None),
        };
        if let Some(n) = self.notes.get_mut(i) {
            (n.at, n.region, n.part) = (at, region, part);
        }
    }

    /// The nearest place to `at` where note `i` covers no other.
    fn free(&self, at: Place, i: usize) -> Place {
        let around: Vec<Place> = self
            .notes
            .iter()
            .enumerate()
            .filter(|(j, n)| *j != i && far(n.at, at) < SEARCHED * ROOM * 2.0)
            .map(|(_, n)| n.at)
            .collect();
        let is_free = |p: &Place| around.iter().all(|q| far(*q, *p) >= CLEAR * ROOM);
        (0..400).map(|k| spiral(at, k)).find(is_free).unwrap_or(at)
    }

    /// A place off the map's shore, for the notes that say nothing.
    fn edge(&self) -> Place {
        let known = || self.notes.iter().map(|n| n.at).filter(|p| p.0.is_finite());
        let bottom = known().map(|p| p.1).fold(0.0f32, f32::max);
        let blank = self
            .notes
            .iter()
            .zip(&self.vectors.own)
            .filter(|(n, v)| n.at.0.is_finite() && near::is_blank(v))
            .map(|(n, _)| n.at.1);
        // Beside the others of their kind, else under everything.
        (0.0, blank.reduce(f32::max).unwrap_or(bottom + 6.0 * ROOM))
    }
}
