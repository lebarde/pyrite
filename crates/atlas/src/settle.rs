//! From islands lost in a sea to continents: the empty water is taken out, each note keeping its room.
//!
//! The placing ([`crate::place`]) says who is next to whom, and leaves wide voids that say nothing. Here the
//! whole is drawn in step by step, while two notes too near push each other away: what was a tight
//! cluster becomes a land evenly filled, what was a void a strait. Two regions stand further apart than two
//! notes of one, so that a border shows.

use pyrite_geom::parallel;

use crate::place::{Place, ROOM};

/// How far apart two notes of different regions stand, in [`ROOM`]s.
const BORDER: f32 = 2.4;
/// How wide the map ends, for its notes: 1 would leave no sea at all.
const LOOSE: f32 = 1.45;
/// How much the map is drawn in at each step, and in how many at most.
const DRAWN_IN: f32 = 0.96;
const MOST_STEPS: usize = 160;
/// Steps where the notes only make room for each other, at the end.
const LAST_STEPS: usize = 60;
/// Notes from which the work is shared out.
const PARALLEL_DOTS: usize = 1500;

/// `at` around its middle, the voids taken out. `group`: the region of each note.
pub fn settled(mut at: Vec<Place>, group: &[Option<u16>]) -> Vec<Place> {
    if at.len() < 4 {
        return at;
    }
    let goal = ROOM * LOOSE * (at.len() as f32 / std::f32::consts::TAU).sqrt();
    for _ in 0..MOST_STEPS {
        let wide = (at.iter().map(|p| p.0 * p.0 + p.1 * p.1).sum::<f32>() / at.len() as f32).sqrt();
        if wide <= goal || !wide.is_finite() {
            break;
        }
        // Not past the goal, and never by much: the notes must have time to make room.
        let by = (goal / wide).max(DRAWN_IN);
        at.iter_mut().for_each(|p| *p = (p.0 * by, p.1 * by));
        at = apart(&at, group);
    }
    for _ in 0..LAST_STEPS {
        at = apart(&at, group);
    }
    at
}

/// The notes sorted in squares as wide as the farthest two push each other from.
struct Squares {
    origin: Place,
    side: f32,
    across: usize,
    /// The notes, square after square, and where each square starts.
    notes: Vec<u32>,
    starts: Vec<usize>,
}

/// Squares at most.
const MOST_SQUARES: usize = 1 << 20;

impl Squares {
    fn new(at: &[Place], side: f32) -> Squares {
        let low = at.iter().fold((f32::MAX, f32::MAX), |m, p| (m.0.min(p.0), m.1.min(p.1)));
        let high = at.iter().fold((f32::MIN, f32::MIN), |m, p| (m.0.max(p.0), m.1.max(p.1)));
        let side = side.max(((high.0 - low.0) * (high.1 - low.1) / MOST_SQUARES as f32).sqrt());
        let count = |length: f32| (length / side).clamp(0.0, MOST_SQUARES as f32) as usize + 1;
        let (across, down) = (count(high.0 - low.0), count(high.1 - low.1));
        let mut out =
            Squares { origin: low, side, across, notes: vec![0; at.len()], starts: vec![0; across * down + 1] };
        let of: Vec<usize> = at.iter().map(|p| out.square(*p).1 * across + out.square(*p).0).collect();
        for s in &of {
            if let Some(n) = out.starts.get_mut(s + 1) {
                *n += 1;
            }
        }
        let mut sum = 0;
        for n in &mut out.starts {
            sum += *n;
            *n = sum;
        }
        let mut next = out.starts.clone();
        for (i, s) in (0u32..).zip(&of) {
            if let Some(slot) = next.get_mut(*s) {
                if let Some(n) = out.notes.get_mut(*slot) {
                    *n = i;
                }
                *slot += 1;
            }
        }
        out
    }

    fn square(&self, p: Place) -> (usize, usize) {
        (((p.0 - self.origin.0) / self.side).max(0.0) as usize, ((p.1 - self.origin.1) / self.side).max(0.0) as usize)
    }

    /// The notes of the square `p` is in and of the eight around it.
    fn around(&self, p: Place) -> impl Iterator<Item = u32> + '_ {
        let (i, j) = self.square(p);
        (j.saturating_sub(1)..=j + 1).flat_map(move |j| {
            let from = j * self.across + i.saturating_sub(1);
            let to = j * self.across + (i + 1).min(self.across.saturating_sub(1)) + 1;
            let ends = self.starts.get(from).zip(self.starts.get(to));
            ends.and_then(|(a, b)| self.notes.get(*a..*b)).unwrap_or(&[]).iter().copied()
        })
    }
}

/// Each note pushed away from those too near, all at once.
fn apart(at: &[Place], group: &[Option<u16>]) -> Vec<Place> {
    let squares = Squares::new(at, ROOM * BORDER);
    let mut out = at.to_vec();
    parallel::fill(&mut out, PARALLEL_DOTS, &|from: usize, part: &mut [Place]| {
        for (k, p) in part.iter_mut().enumerate() {
            let i = from + k;
            let own = group.get(i).copied().flatten();
            let (mut push, mut pushed) = ((0.0f32, 0.0f32), 0.0f32);
            for j in squares.around(*p) {
                let j = j as usize;
                let Some(q) = at.get(j).filter(|_| j != i) else { continue };
                let same = own.is_some() && own == group.get(j).copied().flatten();
                let room = if same { ROOM } else { ROOM * BORDER };
                let (mut dx, mut dy) = (p.0 - q.0, p.1 - q.1);
                let mut d = (dx * dx + dy * dy).sqrt();
                if d >= room {
                    continue;
                }
                if d < 1e-3 {
                    // In one place: each goes its own way.
                    let away = pyrite_geom::quadtree::jiggle(i).signum() * if i < j { 1.0 } else { -1.0 };
                    (dx, dy, d) = (away, pyrite_geom::quadtree::jiggle(i.wrapping_mul(7)), 1.0);
                }
                let by = (room - d) / d * 0.5;
                push = (push.0 + dx * by, push.1 + dy * by);
                pushed += 1.0;
            }
            if pushed > 0.0 {
                // Between the mean of the pushes (too shy) and their sum (which would throw it over).
                let by = 1.6 / (pushed + 0.6);
                *p = (p.0 + push.0 * by, p.1 + push.1 * by);
            }
        }
    });
    out
}
