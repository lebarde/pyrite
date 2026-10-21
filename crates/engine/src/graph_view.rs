//! The graph view: the vault's notes as dots and their links as lines, laid out by a force
//! simulation. Everything here is headless: `graph.data` returns the laid-out graph as JSON,
//! `graph.exportSvg` draws it with the theme's colours, and the desktop app animates the same
//! [`Layout`] frame by frame.
//!
//! The simulation follows the classic force-directed model (published by Fruchterman and
//! Reingold, 1991; velocity Verlet with a cooling `alpha`): every pair of dots repels (Barnes–Hut
//! quadtree, O(n log n)), links pull like springs, a weak gravity keeps islands on screen.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use serde::Serialize;

use crate::graph::LinkGraph;

/// Most dots in one graph (the rest are left out; the answer says so).
pub const MAX_NODES: usize = 20_000;
/// Most lines in one graph.
pub const MAX_LINKS: usize = 200_000;
/// Deepest local graph.
pub const MAX_DEPTH: usize = 5;
/// Colour groups of the theme (`node.group-1` … `node.group-6`), by top-level folder.
pub const GROUPS: u8 = 6;
/// Ticks for a layout computed in one go (`graph.data`, `graph.exportSvg`): about the time
/// `alpha` takes to cool down.
pub const SETTLE_TICKS: usize = 300;

/// What a graph shows: the whole vault or the neighbourhood of a note, and its filters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GraphQuery {
    /// The note at the centre of a local graph (a vault path); `None`: the whole vault.
    pub center: Option<String>,
    /// How many links away from `center` a local graph reaches (1 to [`MAX_DEPTH`]).
    pub depth: usize,
    /// Tags as dots, linked to their notes.
    pub tags: bool,
    /// Links to notes that don't exist, as faint dots.
    pub unresolved: bool,
    /// Notes without any link.
    pub orphans: bool,
    /// Only notes whose path contains this (case-insensitive); empty: every note.
    pub search: String,
}

impl Default for GraphQuery {
    fn default() -> Self {
        GraphQuery { center: None, depth: 1, tags: false, unresolved: true, orphans: true, search: String::new() }
    }
}

/// What a dot stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    Note,
    /// A link target with no note.
    Unresolved,
    Tag,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GraphNode {
    /// A note's vault path, an unresolved link's target, or `#tag`.
    pub id: String,
    pub label: String,
    pub kind: NodeKind,
    /// The colour group (1 to [`GROUPS`]) of a note in a top-level folder; 0 at the root.
    pub group: u8,
    /// Lines touching it.
    pub degree: u32,
}

/// The dots and lines of a graph; a line joins two indices of `nodes` (no direction, no
/// duplicates, no loops).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GraphData {
    pub nodes: Vec<GraphNode>,
    pub links: Vec<(u32, u32)>,
    /// Dots or lines left out over [`MAX_NODES`] / [`MAX_LINKS`].
    pub truncated: bool,
}

impl GraphData {
    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    /// The indices linked to `i`.
    pub fn neighbours(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.links.iter().filter_map(move |&(a, b)| {
            let (a, b) = (a as usize, b as usize);
            if a == i {
                Some(b)
            } else if b == i {
                Some(a)
            } else {
                None
            }
        })
    }
}

fn label_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name).to_string()
}

/// Build the graph `q` asks for from the vault's link index.
pub fn build(graph: &LinkGraph, q: &GraphQuery) -> GraphData {
    let mut data = GraphData::default();
    let mut index: HashMap<String, u32> = HashMap::new();
    let search = q.search.trim().to_lowercase();
    // Top-level folders in order: their colour group.
    let folders: BTreeSet<&str> = graph.notes().filter_map(|n| n.as_str().split_once('/').map(|(f, _)| f)).collect();
    let group_of = |path: &str| -> u8 {
        let Some((top, _)) = path.split_once('/') else { return 0 };
        let i = folders.iter().position(|f| *f == top).unwrap_or(0);
        u8::try_from(i % usize::from(GROUPS)).unwrap_or(0).saturating_add(1)
    };
    let add = |data: &mut GraphData, index: &mut HashMap<String, u32>, id: &str, kind: NodeKind| -> Option<u32> {
        if let Some(i) = index.get(id) {
            return Some(*i);
        }
        if data.nodes.len() >= MAX_NODES {
            data.truncated = true;
            return None;
        }
        let i = u32::try_from(data.nodes.len()).ok()?;
        let (label, group) = match kind {
            NodeKind::Note => (label_of(id), group_of(id)),
            NodeKind::Unresolved => (label_of(id), 0),
            NodeKind::Tag => (id.to_string(), 0),
        };
        data.nodes.push(GraphNode { id: id.to_string(), label, kind, group, degree: 0 });
        index.insert(id.to_string(), i);
        Some(i)
    };
    let shown = |path: &str| search.is_empty() || path.to_lowercase().contains(&search);
    for note in graph.notes().filter(|n| shown(n.as_str())) {
        add(&mut data, &mut index, note.as_str(), NodeKind::Note);
    }
    let mut pairs: BTreeSet<(u32, u32)> = BTreeSet::new();
    let mut link = |data: &mut GraphData, a: u32, b: u32| {
        if a == b {
            return;
        }
        if pairs.len() >= MAX_LINKS {
            data.truncated = true;
            return;
        }
        pairs.insert((a.min(b), a.max(b)));
    };
    for (source, links) in &graph.outgoing {
        let Some(&from) = index.get(source.as_str()) else { continue };
        for l in links {
            let target = match graph.resolve(&l.target) {
                Some(note) if shown(note.as_str()) => index.get(note.as_str()).copied(),
                Some(_) => None,
                None if q.unresolved => {
                    let t = l.target.trim();
                    let t = t.strip_suffix(".md").unwrap_or(t);
                    if t.is_empty() { None } else { add(&mut data, &mut index, t, NodeKind::Unresolved) }
                }
                None => None,
            };
            if let Some(to) = target {
                link(&mut data, from, to);
            }
        }
    }
    if q.tags {
        for (tag, notes) in &graph.tags {
            let notes: Vec<u32> = notes.iter().filter_map(|n| index.get(n.as_str()).copied()).collect();
            if notes.is_empty() {
                continue;
            }
            let Some(t) = add(&mut data, &mut index, &format!("#{tag}"), NodeKind::Tag) else { continue };
            for n in notes {
                link(&mut data, n, t);
            }
        }
    }
    data.links = pairs.into_iter().collect();
    if let Some(center) = &q.center {
        let keep = neighbourhood(&data, center, q.depth.clamp(1, MAX_DEPTH));
        data = keep_only(data, &keep);
    }
    for &(a, b) in &data.links {
        for i in [a, b] {
            if let Some(n) = data.nodes.get_mut(i as usize) {
                n.degree = n.degree.saturating_add(1);
            }
        }
    }
    if !q.orphans {
        let keep: BTreeSet<usize> =
            data.nodes.iter().enumerate().filter(|(_, n)| n.degree > 0).map(|(i, _)| i).collect();
        data = keep_only(data, &keep);
    }
    data
}

/// The dots at most `depth` links from `center` (none if it isn't in the graph).
fn neighbourhood(data: &GraphData, center: &str, depth: usize) -> BTreeSet<usize> {
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); data.nodes.len()];
    for &(a, b) in &data.links {
        if let Some(v) = adj.get_mut(a as usize) {
            v.push(b as usize);
        }
        if let Some(v) = adj.get_mut(b as usize) {
            v.push(a as usize);
        }
    }
    let mut seen = BTreeSet::new();
    let Some(start) = data.index_of(center) else { return seen };
    seen.insert(start);
    let mut queue = VecDeque::from([(start, 0usize)]);
    while let Some((i, d)) = queue.pop_front() {
        if d >= depth {
            continue;
        }
        for &j in adj.get(i).into_iter().flatten() {
            if seen.insert(j) {
                queue.push_back((j, d.saturating_add(1)));
            }
        }
    }
    seen
}

/// `data` with only the dots in `keep` (lines between them follow, renumbered).
fn keep_only(data: GraphData, keep: &BTreeSet<usize>) -> GraphData {
    let mut renumber: BTreeMap<usize, u32> = BTreeMap::new();
    let mut nodes = Vec::with_capacity(keep.len());
    for (i, n) in data.nodes.into_iter().enumerate() {
        if keep.contains(&i)
            && let Ok(new) = u32::try_from(nodes.len())
        {
            renumber.insert(i, new);
            nodes.push(n);
        }
    }
    let links = data
        .links
        .into_iter()
        .filter_map(|(a, b)| Some((*renumber.get(&(a as usize))?, *renumber.get(&(b as usize))?)))
        .collect();
    GraphData { nodes, links, truncated: data.truncated }
}

// ---------------------------------------------------------------------------------------------
// The time-lapse: the vault growing, note after note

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

// ---------------------------------------------------------------------------------------------
// The force simulation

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
    pub x: Vec<f32>,
    pub y: Vec<f32>,
    vx: Vec<f32>,
    vy: Vec<f32>,
    /// A dot held in place (dragged with the mouse): its index and position.
    pub pinned: Option<(usize, f32, f32)>,
    /// The simulation's temperature, 1 when it starts, settled under [`ALPHA_MIN`].
    pub alpha: f32,
    /// What `alpha` heads for: 0 to cool down, higher to keep moving (while dragging).
    pub alpha_target: f32,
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

    fn set(&mut self, i: usize, x: f32, y: f32) {
        if let (Some(px), Some(py)) = (self.x.get_mut(i), self.y.get_mut(i)) {
            *px = x;
            *py = y;
        }
    }

    pub fn len(&self) -> usize {
        self.x.len()
    }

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
        let strength = -f.repel.clamp(0.0, 10_000.0);
        for i in 0..n {
            let (Some(&x), Some(&y)) = (self.x.get(i), self.y.get(i)) else { continue };
            let (fx, fy) = tree.force(i, x, y, strength * alpha);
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

fn add(v: &mut [f32], i: usize, d: f32) {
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
    fn build(xs: &[f32], ys: &[f32]) -> Self {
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

    /// The push on dot `i` at `(x, y)` from every other dot; `k` < 0 repels.
    fn force(&self, i: usize, x: f32, y: f32, k: f32) -> (f32, f32) {
        let (mut fx, mut fy) = (0.0f32, 0.0f32);
        let mut stack: Vec<usize> = vec![0];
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

// ---------------------------------------------------------------------------------------------
// SVG

/// The colours and sizes of the graph, read from the theme (`graph`, `node`, `link`).
pub struct GraphLook {
    pub background: pyrite_style::Rgba,
    pub label: pyrite_style::Rgba,
    pub font_size: f32,
    pub font_family: String,
    /// Fill, ring colour, ring width and radius for each kind of dot: `[note, unresolved, tag,
    /// current, group-1 … group-6]`.
    pub nodes: Vec<(pyrite_style::Rgba, pyrite_style::Rgba, f32, f32)>,
    pub link: (pyrite_style::Rgba, f32),
}

/// The classes of a dot in the style tree.
pub fn node_classes(n: &GraphNode, current: bool) -> &'static [&'static str] {
    const GROUP: [&str; 6] = ["group-1", "group-2", "group-3", "group-4", "group-5", "group-6"];
    if current {
        return &["is-active"];
    }
    match n.kind {
        NodeKind::Unresolved => &["unresolved"],
        NodeKind::Tag => &["tag"],
        NodeKind::Note => match GROUP.get(usize::from(n.group).wrapping_sub(1)) {
            Some(g) => std::slice::from_ref(g),
            None => &[],
        },
    }
}

/// The theme's look for the graph.
pub fn graph_look(theme: &pyrite_style::Theme) -> GraphLook {
    use pyrite_style::Node;
    let scheme = [theme.scheme_class()];
    let root = Node::with("app", &scheme);
    let graph = theme.compute(&[root, Node::new("graph")]);
    let link = theme.compute(&[root, Node::new("graph"), Node::new("link")]);
    let classes: [&[&str]; 10] = [
        &[],
        &["unresolved"],
        &["tag"],
        &["is-active"],
        &["group-1"],
        &["group-2"],
        &["group-3"],
        &["group-4"],
        &["group-5"],
        &["group-6"],
    ];
    let nodes = classes
        .iter()
        .map(|c| {
            let s = theme.compute(&[root, Node::new("graph"), Node::with("node", c)]);
            (s.background, s.border_color.top, s.border_width.top, s.padding.top.max(1.0))
        })
        .collect();
    GraphLook {
        background: graph.background,
        label: graph.color,
        font_size: graph.font_size,
        font_family: graph.font_family.join(", "),
        nodes,
        link: (link.border_color.top, link.border_width.top),
    }
}

impl GraphLook {
    /// Fill, ring, ring width and radius of a dot.
    pub fn node(&self, n: &GraphNode, current: bool) -> (pyrite_style::Rgba, pyrite_style::Rgba, f32, f32) {
        let i = if current {
            3
        } else {
            match n.kind {
                NodeKind::Unresolved => 1,
                NodeKind::Tag => 2,
                NodeKind::Note if n.group > 0 => 3usize.saturating_add(usize::from(n.group)),
                NodeKind::Note => 0,
            }
        };
        self.nodes.get(i).or(self.nodes.first()).copied().unwrap_or_default()
    }

    /// A dot's radius: the theme's, growing with its links.
    pub fn radius(base: f32, degree: u32) -> f32 {
        base * (1.0 + (degree as f32).sqrt() * 0.35).min(4.0)
    }
}

fn xml_escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

fn svg_color(c: pyrite_style::Rgba) -> String {
    format!("rgb({},{},{})", c.r, c.g, c.b)
}

/// An SVG picture of a laid-out graph, `width` pixels wide (labels on every dot with links,
/// or on all when there are few).
pub fn svg(data: &GraphData, layout: &Layout, look: &GraphLook, current: Option<&str>, width: f32) -> String {
    svg_animated(data, layout, look, current, width, None)
}

/// [`svg`], and with a time-lapse: every dot and line fades in when the vault grew it, over
/// `seconds` (SMIL animation: any browser plays it, then the picture stays).
pub fn svg_animated(
    data: &GraphData,
    layout: &Layout,
    look: &GraphLook,
    current: Option<&str>,
    width: f32,
    film: Option<(&Timeline, f32)>,
) -> String {
    use std::fmt::Write;
    let at = |i: usize| film.map(|(t, secs)| t.appear.get(i).copied().unwrap_or(0.0) * secs);
    let fade = |out: &mut String, begin: Option<f32>, dur: f32| {
        if let Some(b) = begin {
            let _ = write!(
                out,
                r#"<animate attributeName="opacity" from="0" to="1" begin="{b:.2}s" dur="{dur:.2}s" fill="freeze"/>"#
            );
        }
    };
    let hidden = if film.is_some() { r#" opacity="0""# } else { "" };
    let width = width.clamp(64.0, 16_384.0);
    let (x0, y0, x1, y1) = layout.bounds().unwrap_or((-100.0, -100.0, 100.0, 100.0));
    let margin = 40.0;
    let gw = (x1 - x0).max(1.0) + 2.0 * margin;
    let gh = (y1 - y0).max(1.0) + 2.0 * margin;
    let scale = width / gw;
    let height = (gh * scale).clamp(64.0, 16_384.0);
    let px = |x: f32| (x - x0 + margin) * scale;
    let py = |y: f32| (y - y0 + margin) * scale;
    let opacity = |c: pyrite_style::Rgba| f32::from(c.a) / 255.0;
    let mut out = String::new();
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width:.0}" height="{height:.0}" viewBox="0 0 {width:.0} {height:.0}">"#
    );
    let _ = writeln!(
        out,
        r#"<rect width="100%" height="100%" fill="{}" fill-opacity="{:.3}"/>"#,
        svg_color(look.background),
        opacity(look.background)
    );
    let (lc, lw) = look.link;
    let _ = writeln!(
        out,
        r#"<g stroke="{}" stroke-opacity="{:.3}" stroke-width="{:.2}">"#,
        svg_color(lc),
        opacity(lc),
        lw.max(0.1)
    );
    for &(a, b) in &data.links {
        let (a, b) = (a as usize, b as usize);
        let (Some(xa), Some(ya), Some(xb), Some(yb)) =
            (layout.x.get(a), layout.y.get(a), layout.x.get(b), layout.y.get(b))
        else {
            continue;
        };
        let _ = write!(
            out,
            r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}"{hidden}>"#,
            px(*xa),
            py(*ya),
            px(*xb),
            py(*yb)
        );
        let begin = at(a).zip(at(b)).map(|(p, q)| p.max(q));
        fade(&mut out, begin, 0.6);
        let _ = writeln!(out, "</line>");
    }
    let _ = writeln!(out, "</g>");
    let font = (look.font_size * 0.85 * scale.clamp(0.6, 2.0)).max(6.0);
    let labels = data.nodes.len() <= 60;
    let _ = writeln!(
        out,
        r#"<g font-family="{}" font-size="{font:.1}" text-anchor="middle" fill="{}" fill-opacity="{:.3}">"#,
        xml_escape(&look.font_family),
        svg_color(look.label),
        opacity(look.label)
    );
    for (i, n) in data.nodes.iter().enumerate() {
        let (Some(x), Some(y)) = (layout.x.get(i), layout.y.get(i)) else { continue };
        let is_current = current == Some(n.id.as_str());
        let (fill, ring, ring_w, base) = look.node(n, is_current);
        let r = GraphLook::radius(base, n.degree) * scale.clamp(0.5, 2.0);
        let _ = write!(out, "<g{hidden}>");
        fade(&mut out, at(i), 0.4);
        let _ = write!(
            out,
            r#"<circle cx="{:.1}" cy="{:.1}" r="{r:.1}" fill="{}" fill-opacity="{:.3}""#,
            px(*x),
            py(*y),
            svg_color(fill),
            opacity(fill)
        );
        if ring_w > 0.0 {
            let _ = write!(
                out,
                r#" stroke="{}" stroke-opacity="{:.3}" stroke-width="{ring_w:.1}""#,
                svg_color(ring),
                opacity(ring)
            );
        }
        let _ = writeln!(out, "><title>{}</title></circle>", xml_escape(&n.id));
        if labels || n.degree > 0 || is_current {
            let _ = writeln!(
                out,
                r#"<text x="{:.1}" y="{:.1}">{}</text>"#,
                px(*x),
                py(*y) + r + font,
                xml_escape(&n.label)
            );
        }
        let _ = writeln!(out, "</g>");
    }
    let _ = writeln!(out, "</g>\n</svg>");
    out
}

#[cfg(test)]
mod tests {
    use pyrite_model::VaultPath;

    use super::*;

    fn vault() -> LinkGraph {
        let mut g = LinkGraph::new();
        let notes = [
            ("Home.md", "See [[Ideas]], [[work/Plan]] and [[Nowhere]] #start"),
            ("Ideas.md", "Back [[Home]] #start"),
            ("work/Plan.md", "[[work/Tasks]]"),
            ("work/Tasks.md", ""),
            ("Lonely.md", "nothing"),
            ("life/Trip.md", "[[Home]]"),
        ];
        for (p, t) in notes {
            g.index_note(&VaultPath::new(p).unwrap(), t);
        }
        g
    }

    fn ids(d: &GraphData) -> Vec<&str> {
        let mut v: Vec<&str> = d.nodes.iter().map(|n| n.id.as_str()).collect();
        v.sort();
        v
    }

    #[test]
    fn the_global_graph_has_notes_links_and_unresolved_targets() {
        let d = build(&vault(), &GraphQuery::default());
        assert_eq!(
            ids(&d),
            ["Home.md", "Ideas.md", "Lonely.md", "Nowhere", "life/Trip.md", "work/Plan.md", "work/Tasks.md"]
        );
        // Home–Ideas counts once though both link to each other.
        assert_eq!(d.links.len(), 5);
        let home = d.index_of("Home.md").unwrap();
        assert_eq!(d.nodes[home].degree, 4);
        assert_eq!(d.nodes[d.index_of("Nowhere").unwrap()].kind, NodeKind::Unresolved);
        // Top-level folders in order: life = group 1, work = group 2; the root has none.
        assert_eq!(d.nodes[d.index_of("life/Trip.md").unwrap()].group, 1);
        assert_eq!(d.nodes[d.index_of("work/Plan.md").unwrap()].group, 2);
        assert_eq!(d.nodes[home].group, 0);
    }

    #[test]
    fn filters_tags_orphans_unresolved_and_search() {
        let q = GraphQuery { tags: true, unresolved: false, orphans: false, ..GraphQuery::default() };
        let d = build(&vault(), &q);
        assert!(d.index_of("#start").is_some());
        assert!(d.index_of("Nowhere").is_none());
        assert!(d.index_of("Lonely.md").is_none(), "orphans hidden");
        let tag = d.index_of("#start").unwrap();
        assert_eq!(d.neighbours(tag).count(), 2);
        let q = GraphQuery { search: "WORK".into(), ..GraphQuery::default() };
        assert_eq!(ids(&build(&vault(), &q)), ["work/Plan.md", "work/Tasks.md"]);
    }

    #[test]
    fn a_local_graph_reaches_its_depth() {
        let q = GraphQuery { center: Some("work/Tasks.md".into()), depth: 1, ..GraphQuery::default() };
        assert_eq!(ids(&build(&vault(), &q)), ["work/Plan.md", "work/Tasks.md"]);
        let q = GraphQuery { depth: 2, ..q };
        assert_eq!(ids(&build(&vault(), &q)), ["Home.md", "work/Plan.md", "work/Tasks.md"]);
        let q = GraphQuery { center: Some("Missing.md".into()), ..q };
        assert!(build(&vault(), &q).nodes.is_empty());
    }

    #[test]
    fn the_layout_settles_with_linked_dots_closer_than_strangers() {
        let d = build(&vault(), &GraphQuery::default());
        let mut l = Layout::new(d.nodes.len());
        l.settle(&d, 1000);
        assert!(l.settled());
        let dist = |a: &str, b: &str| {
            let (i, j) = (d.index_of(a).unwrap(), d.index_of(b).unwrap());
            ((l.x[i] - l.x[j]).powi(2) + (l.y[i] - l.y[j]).powi(2)).sqrt()
        };
        assert!(dist("Home.md", "Ideas.md") < dist("Lonely.md", "work/Tasks.md"));
        assert!(dist("Home.md", "Ideas.md") > 5.0, "dots don't collapse");
        // Deterministic: the same graph gives the same picture.
        let mut again = Layout::new(d.nodes.len());
        again.settle(&d, 1000);
        assert_eq!(l.x, again.x);
    }

    #[test]
    fn coincident_dots_and_hostile_forces_stay_finite() {
        let d = build(&vault(), &GraphQuery::default());
        let mut l = Layout::new(d.nodes.len());
        for i in 0..l.len() {
            l.set(i, 5.0, 5.0);
        }
        l.forces = Forces { repel: f32::MAX, link_distance: f32::NAN, link_strength: 9.0, gravity: -3.0, damping: 7.0 };
        for _ in 0..50 {
            l.tick(&d);
        }
        assert!(l.x.iter().chain(&l.y).all(|v| v.is_finite()));
        // Many dots: the quadtree handles them all.
        let big = GraphData {
            nodes: (0..3000)
                .map(|i| GraphNode {
                    id: i.to_string(),
                    label: String::new(),
                    kind: NodeKind::Note,
                    group: 0,
                    degree: 0,
                })
                .collect(),
            links: Vec::new(),
            truncated: false,
        };
        let mut l = Layout::new(3000);
        l.tick(&big);
        assert!(l.x.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn carrying_a_layout_keeps_the_dots_in_place() {
        let g = vault();
        let d = build(&g, &GraphQuery::default());
        let mut l = Layout::new(d.nodes.len());
        l.settle(&d, 1000);
        let mut g2 = g.clone();
        g2.index_note(&VaultPath::new("New.md").unwrap(), "[[Home]]");
        let d2 = build(&g2, &GraphQuery::default());
        let l2 = Layout::carry(&l, &d, &d2);
        let (i, j) = (d.index_of("Ideas.md").unwrap(), d2.index_of("Ideas.md").unwrap());
        assert_eq!((l.x[i], l.y[i]), (l2.x[j], l2.y[j]));
        assert!(!l2.settled(), "a new dot warms it up");
        let home = d2.index_of("Home.md").unwrap();
        let new = d2.index_of("New.md").unwrap();
        assert!((l2.x[new] - l2.x[home]).abs() < 20.0, "the new dot starts by its neighbour");
    }

    #[test]
    fn the_svg_draws_every_dot_and_line() {
        let d = build(&vault(), &GraphQuery::default());
        let mut l = Layout::new(d.nodes.len());
        l.settle(&d, 400);
        let appearance = crate::appearance::Appearance::default();
        let svg = svg(&d, &l, &graph_look(appearance.theme()), Some("Home.md"), 800.0);
        assert!(svg.starts_with("<svg"));
        assert_eq!(svg.matches("<circle").count(), d.nodes.len());
        assert_eq!(svg.matches("<line").count(), d.links.len());
        assert!(svg.contains(">work/Plan.md</title>"));
    }
}

/// The `graph.*` commands on a vault on disk (command modules never touch files themselves).
#[cfg(test)]
mod commands {
    use serde_json::json;

    use crate::{Session, model};

    fn vault(name: &str) -> (std::path::PathBuf, Session) {
        let dir = std::env::temp_dir().join(format!("pyrite-graph-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("work")).unwrap();
        std::fs::write(dir.join("Home.md"), "Go to [[Plan]] and [[Ghost]]\n#hub\n").unwrap();
        std::fs::write(dir.join("work/Plan.md"), "Back [[Home]]\n").unwrap();
        std::fs::write(dir.join("Alone.md"), "nothing\n").unwrap();
        let mut s = Session::new(model::Document::new());
        s.run("vault.open", &json!({"path": dir})).unwrap();
        (dir, s)
    }

    #[test]
    fn the_graph_view_opens_with_its_filters_and_closes() {
        let (dir, mut s) = vault("view");
        assert!(s.run("graph.close", &json!({})).is_err(), "nothing to close");
        let r = s.run("graph.openGlobal", &json!({})).unwrap();
        assert_eq!((r["nodes"].as_u64(), r["links"].as_u64()), (Some(4), Some(2)));
        let r = s.run("graph.openGlobal", &json!({"tags": true, "orphans": false})).unwrap();
        assert_eq!(r["nodes"], 4, "the tag joins, the orphan leaves");
        // Filters stay; a local graph needs an open note.
        assert!(s.run("graph.openLocal", &json!({})).is_err());
        s.run("file.open", &json!({"path": dir.join("work/Plan.md")})).unwrap();
        let r = s.run("graph.openLocal", &json!({"depth": 1})).unwrap();
        assert_eq!(r["view"]["query"]["tags"], true);
        assert_eq!(r["nodes"], 2, "Plan and Home");
        assert!(s.run("graph.openLocal", &json!({"depth": 9})).is_err());
        s.run("graph.close", &json!({})).unwrap();
        assert!(s.tab.graph_view.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn agents_get_the_laid_out_graph_and_an_svg() {
        let (dir, mut s) = vault("data");
        let r = s.run("graph.data", &json!({"note": "Plan", "depth": 2})).unwrap();
        let ids: Vec<&str> = r["nodes"].as_array().unwrap().iter().filter_map(|n| n["id"].as_str()).collect();
        assert_eq!(ids, ["Home.md", "work/Plan.md", "Ghost"]);
        assert!(r["nodes"][0]["x"].is_number());
        let r = s.run("graph.data", &json!({"layout": false})).unwrap();
        assert!(r["nodes"][0].get("x").is_none());
        assert!(s.run("graph.data", &json!({"note": "Nope"})).is_err());

        let r = s.run("graph.exportSvg", &json!({"path": "graph.svg", "width": 600})).unwrap();
        let svg = std::fs::read_to_string(dir.join("graph.svg")).unwrap();
        assert!(svg.starts_with("<svg") && svg.contains("<circle"), "{r}");
        assert!(s.run("graph.exportSvg", &json!({"path": "../out.svg"})).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
