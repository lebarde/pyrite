//! The force simulation: repulsion between every pair of dots (a Barnes–Hut quadtree), links as
//! springs, a weak gravity, velocity Verlet with a cooling `alpha`.
//!
//! The quadtree is what makes it possible: ten thousand dots are fifty million pairs, for each frame.
//! Seen from far enough (`THETA2`), a crowd of dots pushes as one dot in its middle, and the pairs
//! become a few steps down a tree for each dot. The cooling is what ends it: forces alone would
//! have the dots tremble for ever.

use std::collections::HashMap;

use super::GraphData;

/// The forces' settings. Distances are in graph units (pixels at zoom 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Forces {
    /// How hard dots push each other away (the charge).
    pub repel: f32,
    /// A link's rest length.
    pub link_distance: f32,
    /// How hard links pull, 0 to 1 (scaled down for dots with many links).
    pub link_strength: f32,
    /// The pull toward the centre, 0 to 1.
    pub gravity: f32,
    /// Speed kept from one tick to the next, 0 to 1.
    pub damping: f32,
}

impl Default for Forces {
    fn default() -> Self {
        Forces { repel: 140.0, link_distance: 55.0, link_strength: 1.0, gravity: 0.05, damping: 0.6 }
    }
}

/// Below this `alpha` the layout has settled.
pub const ALPHA_MIN: f32 = 0.001;
/// How much `alpha` cools per tick (it reaches `ALPHA_MIN` in about 300 ticks).
const ALPHA_DECAY: f32 = 0.0228;
/// Barnes–Hut accuracy: a cell this small for its distance counts as one body.
const THETA2: f32 = 0.81;
/// Deepest quadtree cell (coincident dots stay in one cell).
const MAX_QUAD_DEPTH: u8 = 24;
/// No position grows past this (hostile settings can't make infinities).
const FAR: f32 = 1.0e6;

/// Positions and speeds of a graph's dots, advanced by [`Layout::tick`].
#[derive(Clone, Debug, Default)]
pub struct Layout {
    /// Each dot's place across, in the order of the graph's nodes.
    pub x: Vec<f32>,
    /// Each dot's place down.
    pub y: Vec<f32>,
    pub(super) vx: Vec<f32>,
    pub(super) vy: Vec<f32>,
    /// A dot held in place (dragged with the mouse): its index and position.
    pub pinned: Option<(usize, f32, f32)>,
    /// The simulation's temperature, 1 when it starts, settled under [`ALPHA_MIN`].
    pub alpha: f32,
    /// What `alpha` heads for: 0 to cool down, higher to keep moving (while dragging).
    pub alpha_target: f32,
    /// How strong each force is.
    pub forces: Forces,
}

/// The `i`th point of a sunflower spiral: an even disc of starting positions that unfolds
/// nicely when the simulation starts.
fn spiral(i: usize) -> (f32, f32) {
    let r = 10.0 * (0.5 + i as f32).sqrt();
    let a = i as f32 * std::f32::consts::PI * (3.0 - 5.0f32.sqrt());
    (r * a.cos(), r * a.sin())
}

impl Layout {
    /// Every dot on the starting spiral, hot.
    pub fn new(n: usize) -> Self {
        let (x, y) = (0..n).map(spiral).unzip();
        Layout { x, y, vx: vec![0.0; n], vy: vec![0.0; n], alpha: 1.0, ..Layout::default() }
    }

    /// A layout for `data` that keeps the dots `old` already placed (by id) where they were;
    /// new dots start next to a placed neighbour. It is warmed up just enough to make room.
    pub fn carry(old: &Layout, old_data: &GraphData, data: &GraphData) -> Self {
        let mut l = Layout::new(data.nodes.len());
        l.forces = old.forces;
        let before: HashMap<&str, usize> = old_data.nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
        let mut placed = vec![false; data.nodes.len()];
        let mut any_new = false;
        for (i, n) in data.nodes.iter().enumerate() {
            if let Some(&j) = before.get(n.id.as_str())
                && let (Some(x), Some(y)) = (old.x.get(j), old.y.get(j))
            {
                l.set(i, *x, *y);
                if let Some(p) = placed.get_mut(i) {
                    *p = true;
                }
            } else {
                any_new = true;
            }
        }
        for i in 0..data.nodes.len() {
            if placed.get(i) == Some(&true) {
                continue;
            }
            let near = data.neighbours(i).find(|j| placed.get(*j) == Some(&true));
            let (sx, sy) = spiral(i);
            let (x, y) = match near {
                Some(j) => {
                    (l.x.get(j).copied().unwrap_or(0.0) + sx * 0.3, l.y.get(j).copied().unwrap_or(0.0) + sy * 0.3)
                }
                None => (sx, sy),
            };
            l.set(i, x, y);
            if let Some(p) = placed.get_mut(i) {
                *p = true;
            }
        }
        l.alpha = if any_new || data.links != old_data.links { 0.3 } else { old.alpha };
        l
    }

    pub(super) fn set(&mut self, i: usize, x: f32, y: f32) {
        if let (Some(px), Some(py)) = (self.x.get_mut(i), self.y.get_mut(i)) {
            *px = x;
            *py = y;
        }
    }

    /// How many dots.
    pub fn len(&self) -> usize {
        self.x.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.x.is_empty()
    }

    /// Whether the dots have stopped moving.
    pub fn settled(&self) -> bool {
        self.alpha < ALPHA_MIN && self.alpha_target < ALPHA_MIN
    }

    /// Warm the simulation up again (after a drag or a change).
    pub fn reheat(&mut self, alpha: f32) {
        self.alpha = self.alpha.max(alpha.clamp(0.0, 1.0));
    }

    /// Advance the simulation one step. Nothing moves once it has settled.
    pub fn tick(&mut self, data: &GraphData) {
        if self.settled() {
            return;
        }
        let n = self.len();
        self.alpha += (self.alpha_target - self.alpha) * ALPHA_DECAY;
        let alpha = self.alpha;
        let f = self.forces;
        // Links pull (strength shared out by degree, like a spring per pair).
        for &(a, b) in &data.links {
            let (a, b) = (a as usize, b as usize);
            let (Some(da), Some(db)) = (data.nodes.get(a), data.nodes.get(b)) else { continue };
            let (ca, cb) = (da.degree.max(1) as f32, db.degree.max(1) as f32);
            let strength = f.link_strength.clamp(0.0, 1.0) / ca.min(cb);
            let bias = ca / (ca + cb);
            let (Some(&xa), Some(&ya), Some(&xb), Some(&yb)) =
                (self.x.get(a), self.y.get(a), self.x.get(b), self.y.get(b))
            else {
                continue;
            };
            let (vxa, vya) = (self.vx.get(a).copied().unwrap_or(0.0), self.vy.get(a).copied().unwrap_or(0.0));
            let (vxb, vyb) = (self.vx.get(b).copied().unwrap_or(0.0), self.vy.get(b).copied().unwrap_or(0.0));
            let mut dx = xb + vxb - xa - vxa;
            let mut dy = yb + vyb - ya - vya;
            if dx == 0.0 && dy == 0.0 {
                dx = jiggle(a.wrapping_add(b));
                dy = jiggle(a.wrapping_mul(31).wrapping_add(b));
            }
            let l = (dx * dx + dy * dy).sqrt();
            let k = (l - f.link_distance) / l * alpha * strength;
            let (dx, dy) = (dx * k, dy * k);
            add(&mut self.vx, b, -dx * bias);
            add(&mut self.vy, b, -dy * bias);
            add(&mut self.vx, a, dx * (1.0 - bias));
            add(&mut self.vy, a, dy * (1.0 - bias));
        }
        // Every dot repels every other (far groups count as one body).
        let tree = Quadtree::build(&self.x, &self.y);
        let k = -f.repel.clamp(0.0, 10_000.0) * alpha;
        let pushes = repulsion(&tree, &self.x, &self.y, k);
        for (i, (fx, fy)) in pushes.into_iter().enumerate() {
            add(&mut self.vx, i, fx);
            add(&mut self.vy, i, fy);
        }
        // Gravity (stronger on dots without links, which nothing else holds), then move.
        let g = f.gravity.clamp(0.0, 1.0) * alpha;
        let keep = f.damping.clamp(0.0, 1.0);
        for i in 0..n {
            let alone = data.nodes.get(i).is_some_and(|d| d.degree == 0);
            let g = if alone { g * 3.0 } else { g };
            let (Some(x), Some(y), Some(vx), Some(vy)) =
                (self.x.get_mut(i), self.y.get_mut(i), self.vx.get_mut(i), self.vy.get_mut(i))
            else {
                continue;
            };
            if let Some((p, px, py)) = self.pinned
                && p == i
            {
                *x = px.clamp(-FAR, FAR);
                *y = py.clamp(-FAR, FAR);
                *vx = 0.0;
                *vy = 0.0;
                continue;
            }
            *vx = (*vx - *x * g) * keep;
            *vy = (*vy - *y * g) * keep;
            if !vx.is_finite() || !vy.is_finite() {
                *vx = 0.0;
                *vy = 0.0;
            }
            *x = (*x + *vx).clamp(-FAR, FAR);
            *y = (*y + *vy).clamp(-FAR, FAR);
        }
    }

    /// Tick until settled (or `max` ticks).
    pub fn settle(&mut self, data: &GraphData, max: usize) {
        for _ in 0..max {
            if self.settled() {
                break;
            }
            self.tick(data);
        }
    }

    /// The smallest box around every dot: `(min_x, min_y, max_x, max_y)`.
    pub fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        if self.is_empty() {
            return None;
        }
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in self.x.iter().zip(&self.y) {
            b = (b.0.min(*x), b.1.min(*y), b.2.max(*x), b.3.max(*y));
        }
        Some(b)
    }
}

/// Dots from which the repulsion is shared out between threads: below, starting them costs
/// more than it saves.
const PARALLEL_DOTS: usize = 2000;

/// The push on every dot from all the others. Each dot's push depends only on the tree and its
/// own position, so the dots are cut into one run per core (`crate::parallel`) and the result
/// is the same, to the bit, whatever the number of threads.
fn repulsion(tree: &Quadtree, xs: &[f32], ys: &[f32], k: f32) -> Vec<(f32, f32)> {
    let mut out = vec![(0.0, 0.0); xs.len()];
    crate::parallel::fill(&mut out, PARALLEL_DOTS, &|from: usize, part: &mut [(f32, f32)]| {
        let mut stack = Vec::with_capacity(64);
        for (j, push) in part.iter_mut().enumerate() {
            let i = from + j;
            if let (Some(&x), Some(&y)) = (xs.get(i), ys.get(i)) {
                *push = tree.force(i, x, y, k, &mut stack);
            }
        }
    });
    out
}

pub(super) fn add(v: &mut [f32], i: usize, d: f32) {
    if let Some(x) = v.get_mut(i) {
        *x += d;
    }
}

/// A tiny deterministic push for dots in the same place.
fn jiggle(seed: usize) -> f32 {
    let h = seed.wrapping_mul(2_654_435_761) % 1000;
    (h as f32 / 1000.0 - 0.5) * 1e-3
}

/// A Barnes–Hut quadtree over the dots: each cell knows its total mass (number of dots) and
/// their centre.
struct Quadtree {
    pub(super) cells: Vec<Cell>,
}

#[derive(Clone, Copy)]
struct Cell {
    pub(super) x0: f32,
    pub(super) y0: f32,
    pub(super) size: f32,
    pub(super) mass: f32,
    pub(super) cx: f32,
    pub(super) cy: f32,
    /// The single dot of a leaf (`usize::MAX`: none, or several coincident ones).
    pub(super) body: usize,
    /// Children (0: none; the root is never a child).
    pub(super) kids: [u32; 4],
    pub(super) depth: u8,
}

impl Quadtree {
    pub(super) fn build(xs: &[f32], ys: &[f32]) -> Self {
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

    pub(super) fn insert(&mut self, i: usize, x: f32, y: f32) {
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

    /// The push on dot `i` at `(x, y)` from every other dot; `k` < 0 repels.
    /// `stack` is scratch space, kept between calls so a tick allocates once per thread.
    fn force(&self, i: usize, x: f32, y: f32, k: f32, stack: &mut Vec<usize>) -> (f32, f32) {
        let (mut fx, mut fy) = (0.0f32, 0.0f32);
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
            if is_leaf || c.size * c.size < THETA2 * d2 {
                let mut mass = c.mass;
                if is_leaf && c.body == usize::MAX && d2 < 1e-6 {
                    // A shared cell holding `i` too: the others push it a little, deterministically.
                    mass -= 1.0;
                    dx = jiggle(i);
                    dy = jiggle(i.wrapping_mul(7));
                    d2 = dx * dx + dy * dy;
                }
                let d2 = d2.max(1.0);
                let w = k * mass / d2;
                fx += dx * w;
                fy += dy * w;
                continue;
            }
            stack.extend(c.kids.iter().filter(|&&k| k != 0).map(|&k| k as usize));
        }
        (fx, fy)
    }
}
