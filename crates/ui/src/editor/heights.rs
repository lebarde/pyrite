//! Where each line of a note sits, without laying them all out: the height map.
//!
//! A frame lays out only the lines in view (and those around the caret). To know which lines
//! those are, and how tall the whole note is, every line needs a height. A line laid out once
//! has its measured height; the others have an estimate from their length. As the reader
//! scrolls, the estimates in view become measures. This is how the editor stays as fast on a
//! note of 200,000 lines as on a page.
//!
//! The heights follow the note through its versions: when it changes, the lines it shares
//! with the last version (the same blocks before and after the change) keep their heights,
//! and only the changed ones are estimated again. When what every height depends on changes
//! (the view mode, the width, the theme, the fonts), they are all estimated again.

/// The heights of a note's lines, in the order they show.
#[derive(Default)]
pub(super) struct Heights {
    /// Each line's identity (see `Structure::ids`), to follow the note through changes.
    ids: Vec<usize>,
    /// Each line's height, its margins included (0: hidden).
    pub(super) h: Vec<f32>,
    /// Measured (`true`) or estimated.
    known: Vec<bool>,
    /// What the heights were measured under: view mode, width, theme and fonts.
    key: u64,
    /// The top of each line from the first one's (`tops[k]`), and the total at the end.
    tops: Vec<f32>,
}

impl Heights {
    /// Follow the note to its new version (`changed`: it may have changed since the last
    /// call): `ids` gives its lines; `key` is what heights depend on; `estimate(k)` a guess
    /// for line `k`. Returns whether anything changed.
    pub(super) fn sync(
        &mut self,
        changed: bool,
        ids: impl FnOnce() -> Vec<usize>,
        key: u64,
        mut estimate: impl FnMut(usize) -> f32,
    ) -> bool {
        if key == self.key && !changed {
            return false;
        }
        let ids = ids();
        if key != self.key {
            self.key = key;
            self.h = (0..ids.len()).map(&mut estimate).collect();
            self.known = vec![false; ids.len()];
            self.ids = ids;
            return true;
        }
        if ids == self.ids {
            return false;
        }
        // The lines before and after the change are the same blocks: they keep their heights.
        let same_start = self.ids.iter().zip(&ids).take_while(|(a, b)| a == b).count();
        let room = self.ids.len().min(ids.len()) - same_start;
        let same_end = self.ids.iter().rev().zip(ids.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
        let old_mid = same_start..self.ids.len() - same_end;
        let new_mid = same_start..ids.len() - same_end;
        let guesses: Vec<f32> = new_mid.clone().map(&mut estimate).collect();
        self.h.splice(old_mid.clone(), guesses);
        self.known.splice(old_mid, new_mid.map(|_| false));
        self.ids = ids;
        true
    }

    /// Line `k` was laid out: its real height.
    pub(super) fn measured(&mut self, k: usize, h: f32) {
        if let (Some(slot), Some(known)) = (self.h.get_mut(k), self.known.get_mut(k)) {
            *slot = h;
            *known = true;
        }
    }

    pub(super) fn known(&self, k: usize) -> bool {
        self.known.get(k).copied().unwrap_or(false)
    }

    /// Add up the heights (once a frame, before placing): `extra` adds room above a line
    /// (the footnotes' rule).
    pub(super) fn add_up(&mut self, extra: Option<(usize, f32)>) {
        self.tops.clear();
        let mut y = 0.0f32;
        for (k, h) in self.h.iter().enumerate() {
            if let Some((at, room)) = extra
                && at == k
            {
                y += room;
            }
            self.tops.push(y);
            y += h;
        }
        self.tops.push(y);
    }

    /// The top of line `k` from the first line's (the total height for `k` = the count).
    pub(super) fn top(&self, k: usize) -> f32 {
        self.tops.get(k).or(self.tops.last()).copied().unwrap_or(0.0)
    }

    /// The total height.
    pub(super) fn total(&self) -> f32 {
        self.tops.last().copied().unwrap_or(0.0)
    }

    /// The line at height `y` from the first line's top (the last line past the end).
    pub(super) fn at(&self, y: f32) -> usize {
        let n = self.h.len();
        if n == 0 {
            return 0;
        }
        let tops = self.tops.get(..n).unwrap_or(&[]);
        tops.partition_point(|t| *t <= y).saturating_sub(1).min(n - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_keeps_the_heights_around_it() {
        let mut h = Heights::default();
        assert!(h.sync(true, || vec![10, 20, 30, 40], 1, |_| 5.0));
        for (k, v) in [11.0, 22.0, 33.0, 44.0].into_iter().enumerate() {
            h.measured(k, v);
        }
        // Line 20 edited (a new block), line 25 inserted after it.
        assert!(h.sync(true, || vec![10, 21, 25, 30, 40], 1, |_| 5.0));
        assert_eq!(h.h, vec![11.0, 5.0, 5.0, 33.0, 44.0]);
        assert_eq!((h.known(0), h.known(1), h.known(3)), (true, false, true));
        // Lines removed at the end, then nothing changed.
        assert!(h.sync(true, || vec![10, 21], 1, |_| 5.0));
        assert_eq!(h.h, vec![11.0, 5.0]);
        assert!(!h.sync(true, || vec![10, 21], 1, |_| 5.0));
        assert!(!h.sync(false, || vec![99], 1, |_| 5.0), "unchanged: the ids aren't even asked");
        // Another width: every height is a guess again.
        assert!(h.sync(false, || vec![10, 21], 2, |_| 7.0));
        assert_eq!(h.h, vec![7.0, 7.0]);
        assert!(!h.known(0));
    }

    #[test]
    fn tops_find_lines() {
        let mut h = Heights::default();
        h.sync(true, || vec![1, 2, 3], 1, |k| [10.0, 0.0, 20.0][k]);
        h.add_up(Some((2, 5.0)));
        assert_eq!((h.top(0), h.top(1), h.top(2), h.total()), (0.0, 10.0, 15.0, 35.0));
        assert_eq!((h.at(-3.0), h.at(0.0), h.at(9.9), h.at(10.0), h.at(16.0), h.at(99.0)), (0, 0, 0, 1, 2, 2));
    }
}
