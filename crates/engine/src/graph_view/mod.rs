//! The graph view: the vault's notes as dots and their links as lines, laid out by a force
//! simulation. Everything here is headless: `graph.data` returns the laid-out graph as JSON,
//! `graph.exportSvg` draws it with the theme's colours, and the desktop app animates the same
//! [`Layout`] frame by frame.
//!
//! The simulation follows the classic force-directed model (published by Fruchterman and
//! Reingold, 1991; velocity Verlet with a cooling `alpha`): every pair of dots repels (Barnes–Hut
//! quadtree, O(n log n)), links pull like springs, a weak gravity keeps islands on screen.

mod forces;
pub mod settings;
mod svg;
#[cfg(test)]
mod tests;
mod timelapse;

pub use forces::{ALPHA_MIN, Forces, Layout};
pub use svg::{GraphLook, NODE_CLASSES, graph_look, node_look, svg, svg_animated};
pub use timelapse::{Timeline, date_from_frontmatter, timeline};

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
    /// The vault's excluded files ([`crate::excluded`]), left out.
    #[serde(skip)]
    pub excluded: Vec<String>,
}

impl Default for GraphQuery {
    fn default() -> Self {
        GraphQuery {
            center: None,
            depth: 1,
            tags: false,
            unresolved: true,
            orphans: true,
            search: String::new(),
            excluded: Vec::new(),
        }
    }
}

/// What a dot stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    /// A note.
    Note,
    /// A link target with no note.
    Unresolved,
    /// A tag.
    Tag,
}

/// A dot.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GraphNode {
    /// A note's vault path, an unresolved link's target, or `#tag`.
    pub id: String,
    /// What is written under it.
    pub label: String,
    /// What it stands for.
    pub kind: NodeKind,
    /// The colour group (1 to [`GROUPS`]) of a note in a top-level folder; 0 at the root.
    pub group: u8,
    /// Lines touching it.
    pub degree: u32,
    /// The colour of the group that found it, red, green, blue.
    pub color: Option<[u8; 3]>,
}

/// A line goes from its first dot to its second.
pub const FORWARD: u8 = 1;
/// A line goes from its second dot to its first.
pub const BACKWARD: u8 = 2;

/// The dots and lines of a graph; a line joins two indices of `nodes`, lower first (no
/// duplicates, no loops).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GraphData {
    /// The dots.
    pub nodes: Vec<GraphNode>,
    /// The lines.
    pub links: Vec<(u32, u32)>,
    /// Which way each line goes: [`FORWARD`], [`BACKWARD`], or both.
    pub ways: Vec<u8>,
    /// Dots or lines left out over [`MAX_NODES`] / [`MAX_LINKS`].
    pub truncated: bool,
}

impl GraphData {
    /// Where the dot `id` is in `nodes`.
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
        data.nodes.push(GraphNode { id: id.to_string(), label, kind, group, degree: 0, color: None });
        index.insert(id.to_string(), i);
        Some(i)
    };
    let excluded = crate::excluded::Filter::new(&q.excluded);
    let shown = |path: &str| !excluded.hides(path) && (search.is_empty() || path.to_lowercase().contains(&search));
    for note in graph.notes().filter(|n| shown(n.as_str())) {
        add(&mut data, &mut index, note.as_str(), NodeKind::Note);
    }
    let mut pairs: BTreeMap<(u32, u32), u8> = BTreeMap::new();
    let mut link = |data: &mut GraphData, a: u32, b: u32| {
        if a == b {
            return;
        }
        let key = (a.min(b), a.max(b));
        if pairs.len() >= MAX_LINKS && !pairs.contains_key(&key) {
            data.truncated = true;
            return;
        }
        *pairs.entry(key).or_insert(0) |= if a < b { FORWARD } else { BACKWARD };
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
    (data.links, data.ways) = pairs.into_iter().unzip();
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
    let (links, ways) = data
        .links
        .into_iter()
        .zip(data.ways)
        .filter_map(|((a, b), way)| Some(((*renumber.get(&(a as usize))?, *renumber.get(&(b as usize))?), way)))
        .unzip();
    GraphData { nodes, links, ways, truncated: data.truncated }
}

// ---------------------------------------------------------------------------------------------
// The time-lapse: the vault growing, note after note

// ---------------------------------------------------------------------------------------------
// The force simulation

// ---------------------------------------------------------------------------------------------
// SVG
