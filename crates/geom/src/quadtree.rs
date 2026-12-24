//! Many dots at once: a Barnes–Hut quadtree. Each cell knows how many dots it holds and their middle, so
//! that a crowd seen from far enough counts as one dot, and what every dot does to every other takes
//! a few steps down the tree for each instead of one for every pair. The graph's forces and the
//! map's placing both walk it.

/// Deepest cell (coincident dots stay in one cell).
const MAX_QUAD_DEPTH: u8 = 24;

/// A tiny deterministic push for dots in the same place.
pub fn jiggle(seed: usize) -> f32 {
    let h = seed.wrapping_mul(2_654_435_761) % 1000;
    (h as f32 / 1000.0 - 0.5) * 1e-3
}

/// The tree over some dots.
pub struct Quadtree {
    cells: Vec<Cell>,
}

#[derive(Clone, Copy)]
struct Cell {
    x0: f32,
    y0: f32,
    size: f32,
    mass: f32,
    cx: f32,
    cy: f32,
    /// The single dot of a leaf (`usize::MAX`: none, or several coincident ones).
    body: usize,
    /// Children (0: none; the root is never a child).
    kids: [u32; 4],
    depth: u8,
}

impl Quadtree {
    /// The tree of these dots.
    pub fn build(xs: &[f32], ys: &[f32]) -> Self {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in xs.iter().zip(ys) {
            (x0, y0, x1, y1) = (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y));
        }
        let size = (x1 - x0).max(y1 - y0).max(1.0) * 1.001;
        let root = Cell { x0, y0, size, mass: 0.0, cx: 0.0, cy: 0.0, body: usize::MAX, kids: [0; 4], depth: 0 };
        let mut t = Quadtree { cells: Vec::with_capacity(xs.len().saturating_mul(2).saturating_add(1)) };
        t.cells.push(root);
        for (i, (x, y)) in xs.iter().zip(ys).enumerate() {
            t.insert(i, *x, *y);
        }
        t
    }

    fn insert(&mut self, i: usize, x: f32, y: f32) {
        let mut at = 0usize;
        loop {
            let Some(c) = self.cells.get_mut(at) else { return };
            let before = *c;
            // Running centre of mass.
            let m = c.mass + 1.0;
            c.cx = (c.cx * c.mass + x) / m;
            c.cy = (c.cy * c.mass + y) / m;
            c.mass = m;
            let is_leaf = before.kids == [0; 4];
            if is_leaf && before.mass == 0.0 {
                c.body = i;
                return;
            }
            if is_leaf && before.depth >= MAX_QUAD_DEPTH {
                // Coincident dots share the cell.
                c.body = usize::MAX;
                return;
            }
            if is_leaf {
                // Split: the dot already here moves down first.
                c.body = usize::MAX;
                let q = self.child(at, before.cx, before.cy);
                if let Some(c) = self.cells.get_mut(q) {
                    c.mass = 1.0;
                    c.cx = before.cx;
                    c.cy = before.cy;
                    c.body = before.body;
                }
            }
            at = self.child(at, x, y);
        }
    }

    /// The child of `at` containing `(x, y)`, created if needed.
    fn child(&mut self, at: usize, x: f32, y: f32) -> usize {
        let Some(c) = self.cells.get(at).copied() else { return 0 };
        let half = c.size / 2.0;
        let right = x >= c.x0 + half;
        let down = y >= c.y0 + half;
        let k = usize::from(right) + 2 * usize::from(down);
        let existing = c.kids.get(k).copied().unwrap_or(0);
        if existing != 0 {
            return existing as usize;
        }
        let Ok(new) = u32::try_from(self.cells.len()) else { return 0 };
        self.cells.push(Cell {
            x0: if right { c.x0 + half } else { c.x0 },
            y0: if down { c.y0 + half } else { c.y0 },
            size: half,
            mass: 0.0,
            cx: 0.0,
            cy: 0.0,
            body: usize::MAX,
            kids: [0; 4],
            depth: c.depth.saturating_add(1),
        });
        if let Some(slot) = self.cells.get_mut(at).and_then(|c| c.kids.get_mut(k)) {
            *slot = new;
        }
        new as usize
    }

    /// Tell `each` what dot `i`, at `(x, y)`, sees of every other: how far across, how far down, that
    /// distance squared, and how many dots are there. A cell counts as one body when its size
    /// squared is under `theta2` times its distance squared. `stack` is scratch space, kept between
    /// calls so that a whole pass allocates once per thread.
    #[inline]
    pub fn visit(
        &self,
        (i, x, y): (usize, f32, f32),
        theta2: f32,
        stack: &mut Vec<usize>,
        mut each: impl FnMut(f32, f32, f32, f32),
    ) {
        stack.clear();
        stack.push(0);
        while let Some(at) = stack.pop() {
            let Some(c) = self.cells.get(at) else { continue };
            if c.mass == 0.0 {
                continue;
            }
            let is_leaf = c.kids == [0; 4];
            if is_leaf && c.body == i {
                continue;
            }
            let (mut dx, mut dy) = (c.cx - x, c.cy - y);
            let mut d2 = dx * dx + dy * dy;
            if is_leaf || c.size * c.size < theta2 * d2 {
                let mut mass = c.mass;
                if is_leaf && c.body == usize::MAX && d2 < 1e-6 {
                    // A shared cell holding `i` too: the others push it a little, deterministically.
                    mass -= 1.0;
                    dx = jiggle(i);
                    dy = jiggle(i.wrapping_mul(7));
                    d2 = dx * dx + dy * dy;
                }
                each(dx, dy, d2, mass);
                continue;
            }
            stack.extend(c.kids.iter().filter(|&&k| k != 0).map(|&k| k as usize));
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
        let mut stack = Vec::new();
        for theta2 in [0.0, 0.81] {
            for i in [0, 250, 500, 501] {
                let mut seen = 0.0;
                tree.visit((i, xs[i], ys[i]), theta2, &mut stack, |_, _, _, mass| seen += mass);
                assert_eq!(seen, 501.0);
            }
        }
        Quadtree::build(&[], &[]).visit((0, 0.0, 0.0), 0.5, &mut stack, |_, _, _, _| panic!("no dot"));
    }
}
