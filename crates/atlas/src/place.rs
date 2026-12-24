//! From many directions to two: where each note goes on the map, so that near notes are neighbours.
//!
//! **The method** is t-SNE (van der Maaten and Hinton, 2008), its repulsion through a quadtree (2014):
//! each note is drawn to its nearest ones and pushed away by all. Of the ways to flatten a cloud it is
//! the one that best keeps who is next to whom, and it fills its islands evenly, as a country fills
//! its land. What it doesn't keep is the exact distance between two far islands.
//!
//! **The same map each time.** Nothing is drawn at random: the notes start on the two directions the vault
//! spreads in the most (Kobak and Berens, 2019), which also puts related continents near each other
//! from one vault to the next version of it. A map drawn again starts from the places of the one
//! before, and so stays recognisable.

use pyrite_geom::parallel;
use pyrite_geom::quadtree::Quadtree;

use crate::matrix::{self, Row, WIDE};
use crate::near::Near;
use crate::weigh::Vector;

/// How many neighbours count for a note, softly (t-SNE's perplexity): 15 nearest, some 8 of which
/// weigh.
const PERPLEXITY: f64 = 8.0;
/// Steps of a map drawn from nothing: gathering, then spreading.
const GATHER: usize = 250;
const SPREAD: usize = 450;
/// Steps of a map drawn again from the one before.
const SETTLE: usize = 250;
/// How strongly, at each step of a map drawn again, a note whose text is the same is held near the place it had:
/// enough for people to find it, too little to keep a region from making room for new notes.
const HELD: f32 = 0.1;
/// How much harder neighbours pull while gathering, and after: over 1, islands stand further apart.
const GATHER_PULL: f32 = 12.0;
const SPREAD_PULL: f32 = 1.6;
/// The quadtree's accuracy ([`Quadtree::visit`]).
const THETA2: f32 = 0.5;
/// Dots from which the work is shared out.
const PARALLEL_DOTS: usize = 500;
/// The room a dot has on the map, in the graph's units (pixels at zoom 1): the middle distance between a
/// dot and the nearest one.
pub const ROOM: f32 = 16.0;

/// Where notes are on the map.
pub type Place = (f32, f32);

/// How far apart two places are.
pub fn far(a: Place, b: Place) -> f32 {
    ((a.0 - b.0) * (a.0 - b.0) + (a.1 - b.1) * (a.1 - b.1)).sqrt()
}

/// How strongly pairs of notes are drawn together: for each note, those it is tied to. As much one way as
/// the other.
pub type Ties = Vec<Vec<Near>>;

/// The ties from each note's nearest ones: the nearer, the stronger, on the scale of what is near for that
/// note (a note alone in its kind is held as well as one in a crowd).
pub fn ties(near: &[Vec<Near>]) -> Ties {
    let own: Vec<Vec<Near>> = parallel::map(near, &|n: &Vec<Near>| pulls(n));
    let mut both: Ties = own.clone();
    for (i, list) in own.iter().enumerate() {
        let Ok(id) = u32::try_from(i) else { break };
        for (j, p) in list {
            if let Some(l) = both.get_mut(*j as usize) {
                l.push((id, *p));
            }
        }
    }
    let half = 0.5 / near.iter().filter(|n| !n.is_empty()).count().max(1) as f32;
    for list in &mut both {
        list.sort_by_key(|(j, _)| *j);
        // The same pair, seen from both ends, is one tie.
        list.dedup_by(|b, a| {
            let same = a.0 == b.0;
            if same {
                a.1 += b.1;
            }
            same
        });
        list.iter_mut().for_each(|(_, p)| *p *= half);
    }
    both
}

/// How much of a tie is left between two regions: enough to say which are neighbours, too little to draw
/// one to pieces.
const ACROSS: f32 = 0.25;

/// The ties with those between two groups loosened, so that a region is one land.
pub fn held(ties: &Ties, group: &[Option<u16>]) -> Ties {
    let of = |i: usize| group.get(i).copied().flatten();
    let own = |(i, list): (usize, &Vec<Near>)| -> Vec<Near> {
        let same = |j: u32| of(i).is_some() && of(i) == of(j as usize);
        list.iter().map(|(j, p)| (*j, if same(*j) { *p } else { p * ACROSS })).collect()
    };
    let mut out: Ties = ties.iter().enumerate().map(own).collect();
    let whole = out.iter().flatten().map(|t| f64::from(t.1)).sum::<f64>().max(1e-12) as f32;
    out.iter_mut().flatten().for_each(|t| t.1 /= whole);
    out
}

/// The ties between some notes, numbered as they are in `members` (in order).
pub fn among(ties: &Ties, members: &[usize]) -> Ties {
    let number = |j: u32| members.binary_search(&(j as usize)).ok().and_then(|k| u32::try_from(k).ok());
    let own = |i: &usize| ties.get(*i).into_iter().flatten().filter_map(|(j, p)| Some((number(*j)?, *p))).collect();
    members.iter().map(own).collect()
}

/// How much each of a note's nearest ones counts, the whole making 1: a bell curve, as wide as needed for
/// [`PERPLEXITY`] of them to count.
fn pulls(near: &[Near]) -> Vec<Near> {
    let far: Vec<f64> = near.iter().map(|(_, sim)| (2.0 - 2.0 * f64::from(*sim)).max(0.0)).collect();
    let least = far.first().copied().unwrap_or(0.0);
    let goal = libm::log(PERPLEXITY.min(near.len() as f64 / 2.0).max(1.0));
    let (mut low, mut high, mut narrow) = (0.0f64, f64::INFINITY, 1.0f64);
    let mut weights = Vec::new();
    for _ in 0..50 {
        weights = far.iter().map(|d| libm::exp(-(d - least) * narrow)).collect::<Vec<f64>>();
        let sum: f64 = weights.iter().sum();
        let mean: f64 = far.iter().zip(&weights).map(|(d, w)| (d - least) * w).sum::<f64>() / sum.max(1e-300);
        let spread = libm::log(sum.max(1e-300)) + narrow * mean;
        if (spread - goal).abs() < 1e-4 {
            break;
        }
        if spread > goal {
            low = narrow;
            narrow = if high.is_finite() { (low + high) / 2.0 } else { narrow * 2.0 };
        } else {
            high = narrow;
            narrow = (low + high) / 2.0;
        }
    }
    let sum = weights.iter().sum::<f64>().max(1e-300);
    near.iter().zip(weights).map(|((j, _), w)| (*j, (w / sum) as f32)).collect()
}

/// The two directions the notes spread in the most, as places in a small disc.
fn spread_out(vectors: &[Vector]) -> Vec<Place> {
    let count = vectors.len().max(1) as f64;
    let mut mean = [0.0f64; WIDE];
    for v in vectors {
        mean.iter_mut().zip(v).for_each(|(m, x)| *m += f64::from(*x) / count);
    }
    let table: Vec<Row> = vectors
        .iter()
        .map(|v| std::array::from_fn(|j| v.get(j).map_or(0.0, |x| f64::from(*x)) - mean_at(&mean, j)))
        .collect();
    let (ways, sizes) = matrix::stretches(&matrix::gram(&table));
    let on =
        |row: &Row, k: usize| -> f64 { row.iter().zip(&ways).map(|(x, w)| x * w.get(k).copied().unwrap_or(0.0)).sum() };
    // A direction has two ways to be written: the one where the longest part is positive.
    let sign = |k: usize| -> f64 {
        let longest =
            ways.iter().filter_map(|w| w.get(k)).fold(0.0f64, |m, w| if w.abs() > m.abs() + 1e-9 { *w } else { m });
        if longest < 0.0 { -1.0 } else { 1.0 }
    };
    let (sx, sy) = (sign(0), sign(1));
    let scale = 1e-2 / (sizes.first().copied().unwrap_or(0.0) / count).sqrt().max(1e-9);
    table.iter().map(|row| ((on(row, 0) * sx * scale) as f32, (on(row, 1) * sy * scale) as f32)).collect()
}

fn mean_at(mean: &[f64; WIDE], j: usize) -> f64 {
    if j < crate::weigh::DIMS { mean.get(j).copied().unwrap_or(0.0) } else { 0.0 }
}

/// A note's place on the map before, and whether it is to be held near it (its text is the same).
pub type Before = (Place, bool);

/// Where each note goes, the middle of the map at (0, 0). `before`: where they were on the map this
/// one replaces. `go` is asked between steps, told how far along it is (0 to 1): `false` gives up.
pub fn place(
    vectors: &[Vector],
    ties: &Ties,
    before: Option<&[Before]>,
    go: &(dyn Fn(f32) -> bool + Sync),
) -> Option<Vec<Place>> {
    let count = vectors.len();
    if count < 4 {
        return Some(few(count));
    }
    let before = before.filter(|b| b.len() == count);
    let start = match before {
        Some(b) => b.iter().map(|((x, y), _)| (x / ROOM, y / ROOM)).collect(),
        None => spread_out(vectors),
    };
    let home: Vec<Option<Place>> =
        before.map(|b| b.iter().zip(&start).map(|((_, held), at)| held.then_some(*at)).collect()).unwrap_or_default();
    let steps: Vec<(f32, usize)> =
        if before.is_some() { vec![(SPREAD_PULL, SETTLE)] } else { vec![(GATHER_PULL, GATHER), (SPREAD_PULL, SPREAD)] };
    let whole: usize = steps.iter().map(|s| s.1).sum();
    let mut dots = Dots::new(start);
    let mut done = 0;
    for (pull, steps) in steps {
        for step in 0..steps {
            if !go(done as f32 / whole as f32) {
                return None;
            }
            dots.hold(&home);
            dots.step(ties, pull, if step < GATHER && pull == GATHER_PULL { 0.5 } else { 0.8 });
            done += 1;
        }
    }
    Some(spaced(dots.at))
}

/// One, two or three notes need no method: side by side.
fn few(count: usize) -> Vec<Place> {
    let at = [(0.0, 0.0), (ROOM, 0.0), (ROOM / 2.0, ROOM)];
    centred(at.get(..count).unwrap_or(&[]), 1.0)
}

/// `at` around its middle, its distances times `by`.
fn centred(at: &[Place], by: f32) -> Vec<Place> {
    let count = at.len().max(1) as f64;
    let (x, y) = at.iter().fold((0.0f64, 0.0f64), |s, p| (s.0 + f64::from(p.0), s.1 + f64::from(p.1)));
    let (x, y) = ((x / count) as f32, (y / count) as f32);
    at.iter().map(|p| ((p.0 - x) * by, (p.1 - y) * by)).collect()
}

/// The map brought to the scale where dots have [`ROOM`].
fn spaced(at: Vec<Place>) -> Vec<Place> {
    let every: Vec<usize> = (0..at.len()).collect();
    // The nearest of a few hundred notes, against all: enough to know the scale.
    let step = (at.len() / 400).max(1);
    let some: Vec<usize> = every.into_iter().step_by(step).collect();
    let mut nearest: Vec<f32> = parallel::map(&some, &|i: &usize| {
        let Some(p) = at.get(*i) else { return 0.0 };
        let far = |q: &Place| (p.0 - q.0) * (p.0 - q.0) + (p.1 - q.1) * (p.1 - q.1);
        at.iter().enumerate().filter(|(j, _)| j != i).map(|(_, q)| far(q)).fold(f32::INFINITY, f32::min).sqrt()
    });
    nearest.sort_by(f32::total_cmp);
    let middle = nearest.get(nearest.len() / 2).copied().unwrap_or(1.0);
    centred(&at, if middle.is_finite() && middle > 1e-9 { ROOM / middle } else { 1.0 })
}

/// The dots on their way to their places.
struct Dots {
    at: Vec<Place>,
    speed: Vec<Place>,
    /// How far each dares go: more while it keeps its direction, less when it swings.
    gain: Vec<Place>,
    /// How far a step goes.
    rate: f32,
}

impl Dots {
    fn new(at: Vec<Place>) -> Dots {
        let count = at.len();
        let rate = (count as f32 / GATHER_PULL).max(50.0);
        Dots { at, speed: vec![(0.0, 0.0); count], gain: vec![(1.0, 1.0); count], rate }
    }

    /// Bring the dots that have a `home` a little nearer to it.
    fn hold(&mut self, home: &[Option<Place>]) {
        for (at, home) in self.at.iter_mut().zip(home) {
            if let Some(h) = home {
                *at = (at.0 + (h.0 - at.0) * HELD, at.1 + (h.1 - at.1) * HELD);
            }
        }
    }

    /// One step down the slope: each dot drawn by its ties, `pull` times, pushed by all the others.
    fn step(&mut self, ties: &Ties, pull: f32, keep: f32) {
        let (xs, ys): (Vec<f32>, Vec<f32>) = self.at.iter().copied().unzip();
        let tree = Quadtree::build(&xs, &ys);
        // For each dot: the push of the others, its share of the whole they are divided by, its ties' pull.
        let mut forces = vec![Forces::default(); self.at.len()];
        parallel::fill(&mut forces, PARALLEL_DOTS, &|from: usize, part: &mut [Forces]| {
            let mut stack = Vec::with_capacity(64);
            for (j, out) in part.iter_mut().enumerate() {
                let i = from + j;
                let (Some(&(x, y)), Some(tied)) = (self.at.get(i), ties.get(i)) else { continue };
                tree.visit((i, x, y), THETA2, &mut stack, |dx, dy, d2, mass| {
                    let near = 1.0 / (1.0 + d2);
                    out.share += f64::from(mass * near);
                    out.push.0 += dx * mass * near * near;
                    out.push.1 += dy * mass * near * near;
                });
                for (k, p) in tied {
                    let Some(&(kx, ky)) = self.at.get(*k as usize) else { continue };
                    let (dx, dy) = (kx - x, ky - y);
                    let by = p / (1.0 + dx * dx + dy * dy);
                    out.pull.0 += dx * by;
                    out.pull.1 += dy * by;
                }
            }
        });
        let whole = forces.iter().map(|f| f.share).sum::<f64>().max(1e-12) as f32;
        for (((at, speed), gain), f) in self.at.iter_mut().zip(&mut self.speed).zip(&mut self.gain).zip(&forces) {
            let slope = |pulled: f32, pushed: f32| 4.0 * (pulled * pull - pushed / whole);
            go(&mut at.0, &mut speed.0, &mut gain.0, slope(f.pull.0, f.push.0) * self.rate, keep);
            go(&mut at.1, &mut speed.1, &mut gain.1, slope(f.pull.1, f.push.1) * self.rate, keep);
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Forces {
    push: Place,
    pull: Place,
    share: f64,
}

/// Farthest a dot goes in one step: nothing flies off, whatever the numbers.
const LONGEST_STEP: f32 = 5.0;

/// One dot along one axis: `force` changes its `speed`, which moves it.
fn go(at: &mut f32, speed: &mut f32, gain: &mut f32, force: f32, keep: f32) {
    *gain = if (force > 0.0) == (*speed > 0.0) { *gain + 0.2 } else { (*gain * 0.8).max(0.01) };
    let next = *speed * keep + force * *gain;
    *speed = if next.is_finite() { next.clamp(-LONGEST_STEP, LONGEST_STEP) } else { 0.0 };
    *at += *speed;
}

/// The `k`th point of a spiral around `at`, a few to a [`ROOM`].
pub(crate) fn spiral(at: Place, k: usize) -> Place {
    let r = 0.385 * ROOM * (k as f32).sqrt();
    let a = k as f32 * std::f32::consts::PI * (3.0 - 5.0f32.sqrt());
    (at.0 + r * libm::cosf(a), at.1 + r * libm::sinf(a))
}

/// A place beside `at`, another for each `i`.
pub(crate) fn aside(at: Place, i: usize) -> Place {
    spiral(at, 1 + i % 7)
}
