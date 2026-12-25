//! Many dots at once: a Barnes–Hut quadtree. Each cell knows how many dots it holds and their middle, so
//! that a crowd seen from far enough counts as one dot, and what every dot does to every other takes
//! a few steps down the tree for each instead of one for every pair. The graph's forces and the
//! map's placing both walk it.
//!
//! The dots are first put in the order of a curve that goes from quarter to quarter: a cell's dots are
//! then side by side, the tree is built by cutting that list, once from top to bottom, and its cells lie in the
//! order a walk reads them. Putting the dots in one by one, wherever they fell, had a step of the graph's
//! forces take 6.8 ms on 20,000 dots, against 3.7: the time went waiting for the memory.

/// Deepest cell (dots that share one stay in it): as many halvings as a side of the curve has bits.
const DEEPEST: u32 = 24;

/// A tiny deterministic push for dots in the same place.
pub fn jiggle(seed: usize) -> f32 {
    let h = seed.wrapping_mul(2_654_435_761) % 1000;
    (h as f32 / 1000.0 - 0.5) * 1e-3
}

/// No single dot: several share the cell, or it has cells of its own.
const MANY: u32 = u32::MAX;

/// The tree over some dots.
pub struct Quadtree {
    /// Each cell, then those inside it.
    cells: Vec<Cell>,
}

#[derive(Clone, Copy)]
struct Cell {
    size: f32,
    mass: f32,
    /// The middle of its dots.
    x: f32,
    y: f32,
    /// Its single dot, or [`MANY`].
    body: u32,
    /// The cell to go on with once this one is done, those inside it left out.
    next: u32,
}

/// A dot, and its place on the curve.
#[derive(Clone, Copy)]
struct Dot {
    key: u64,
    body: u32,
    x: f32,
    y: f32,
}

/// The bits of `v` (24 of them), one place left empty between two.
fn spread(v: u32) -> u64 {
    let mut v = u64::from(v);
    for (by, mask) in [(16, 0x0000_ffff_0000_ffff), (8, 0x00ff_00ff_00ff_00ff), (4, 0x0f0f_0f0f_0f0f_0f0f)] {
        v = (v | (v << by)) & mask;
    }
    v = (v | (v << 2)) & 0x3333_3333_3333_3333;
    (v | (v << 1)) & 0x5555_5555_5555_5555
}

impl Quadtree {
    /// The tree of these dots.
    pub fn build(xs: &[f32], ys: &[f32]) -> Self {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in xs.iter().zip(ys) {
            (x0, y0, x1, y1) = (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y));
        }
        let size = (x1 - x0).max(y1 - y0).max(1.0) * 1.001;
        let side = (1u32 << DEEPEST) as f32;
        let along = |v: f32, from: f32| spread((((v - from) / size * side) as u32).min((1 << DEEPEST) - 1));
        let place =
            |((x, y), body): ((&f32, &f32), u32)| Dot { key: along(*x, x0) | (along(*y, y0) << 1), body, x: *x, y: *y };
        let mut dots: Vec<Dot> = xs.iter().zip(ys).zip(0..MANY).map(place).collect();
        dots.sort_unstable_by_key(|d| (d.key, d.body));
        let mut t = Quadtree { cells: Vec::with_capacity(dots.len().saturating_mul(2)) };
        if !dots.is_empty() {
            t.cell(&dots, size, DEEPEST);
        }
        t
    }

    /// Add the cell of these dots, and those inside it: its mass, and its middle.
    fn cell(&mut self, dots: &[Dot], size: f32, left: u32) -> (f32, f32, f32) {
        let at = self.cells.len();
        let mut own = Cell { size, mass: 0.0, x: 0.0, y: 0.0, body: MANY, next: 0 };
        self.cells.push(own);
        if let [d] = dots {
            (own.mass, own.x, own.y, own.body) = (1.0, d.x, d.y, d.body);
        } else if left == 0 {
            let mass = dots.len() as f32;
            let sum = |of: fn(&Dot) -> f32| dots.iter().map(of).sum::<f32>() / mass;
            (own.mass, own.x, own.y) = (mass, sum(|d| d.x), sum(|d| d.y));
        } else {
            let mut rest = dots;
            for quarter in 0..4 {
                let (inside, after) =
                    rest.split_at(rest.partition_point(|d| (d.key >> (2 * (left - 1))) & 3 <= quarter));
                rest = after;
                if !inside.is_empty() {
                    let (mass, x, y) = self.cell(inside, size / 2.0, left - 1);
                    own.x += x * mass;
                    own.y += y * mass;
                    own.mass += mass;
                }
            }
            own.x /= own.mass;
            own.y /= own.mass;
        }
        own.next = u32::try_from(self.cells.len()).unwrap_or(MANY);
        if let Some(c) = self.cells.get_mut(at) {
            *c = own;
        }
        (own.mass, own.x, own.y)
    }

    /// Tell `each` what dot `i`, at `(x, y)`, sees of every other: how far across, how far down, that
    /// distance squared, and how many dots are there. A cell counts as one body when its size
    /// squared is under `theta2` times its distance squared.
    #[inline]
    pub fn visit(&self, (i, x, y): (usize, f32, f32), theta2: f32, mut each: impl FnMut(f32, f32, f32, f32)) {
        let own = u32::try_from(i).unwrap_or(MANY);
        let mut at = 0usize;
        while let Some(c) = self.cells.get(at) {
            let is_leaf = c.next as usize == at + 1;
            let (mut dx, mut dy) = (c.x - x, c.y - y);
            let mut d2 = dx * dx + dy * dy;
            if !is_leaf && c.size * c.size >= theta2 * d2 {
                at += 1;
                continue;
            }
            at = c.next as usize;
            if is_leaf && c.body == own {
                continue;
            }
            let mut mass = c.mass;
            if is_leaf && c.body == MANY && d2 < 1e-6 {
                // A shared cell holding `i` too: the others push it a little, deterministically.
                mass -= 1.0;
                dx = jiggle(i);
                dy = jiggle(i.wrapping_mul(7));
                d2 = dx * dx + dy * dy;
            }
            each(dx, dy, d2, mass);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the accuracy asked, every dot but oneself is seen once.
    #[test]
    fn every_other_dot_is_seen_once() {
        let xs: Vec<f32> = (0..500).map(|i| jiggle(i) * 1e5).chain([3.0, 3.0]).collect();
        let ys: Vec<f32> = (0..500).map(|i| jiggle(i * 31 + 7) * 1e5).chain([4.0, 4.0]).collect();
        let tree = Quadtree::build(&xs, &ys);
        for theta2 in [0.0, 0.81] {
            for i in [0, 250, 500, 501] {
                let mut seen = 0.0;
                tree.visit((i, xs[i], ys[i]), theta2, |_, _, _, mass| seen += mass);
                assert_eq!(seen, 501.0);
            }
        }
        Quadtree::build(&[], &[]).visit((0, 0.0, 0.0), 0.5, |_, _, _, _| panic!("no dot"));
    }
}
