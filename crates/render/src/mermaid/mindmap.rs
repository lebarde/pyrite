//! Mind maps (`mindmap`): a tree by indentation, each line a label or an id with a shape
//! (`id[square]`, `id(round)`, `id((circle))`, `id))bang((`, `id)cloud(`, `id{{hexagon}}`);
//! `::icon(…)` and `:::class` lines or suffixes are left out. The root sits in the middle, its
//! branches right and left of it, each in its own colour.

use super::draw::{block, curve, series, slice};
use super::{Error, Geometry, Item, MAX_LINES, MAX_NODES, Metrics, Outline, Point, Role, Shape, clip, label_lines, pt};

/// Between levels and between siblings, in font sizes.
const LEVEL_GAP: f32 = 3.0;
const SIBLING_GAP: f32 = 0.8;
/// A node's room around its text, in font sizes.
const PAD: (f32, f32) = (1.0, 0.5);
/// Pieces of a link's curve.
const CURVE_STEPS: usize = 12;

#[derive(Clone, Debug, PartialEq)]
pub struct Topic {
    pub label: Vec<String>,
    pub outline: Outline,
    pub parent: Option<usize>,
}

/// A map's topics, each after its parent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mindmap {
    /// The topics.
    pub topics: Vec<Topic>,
}

/// A topic's label and shape from its text.
fn topic(t: &str) -> (Vec<String>, Outline) {
    let shapes: [(&str, &str, Outline); 6] = [
        ("((", "))", Outline::Circle),
        ("))", "((", Outline::Hexagon),
        ("{{", "}}", Outline::Hexagon),
        (")", "(", Outline::Stadium),
        ("(", ")", Outline::Rect { round: 8.0 }),
        ("[", "]", Outline::Rect { round: 0.0 }),
    ];
    let t = t.split("::icon(").next().unwrap_or(t);
    let t = t.split(":::").next().unwrap_or(t).trim();
    for (open, close, outline) in shapes {
        if let Some(inner) = t.strip_suffix(close).and_then(|r| r.split_once(open)).map(|(_, l)| l) {
            return (label_lines(inner), outline);
        }
    }
    (label_lines(t), Outline::Rect { round: 8.0 })
}

/// Read the map from the raw source: the shared lines have lost their indentation.
pub fn parse(src: &str) -> Result<Mindmap, Error> {
    let mut map = Mindmap::default();
    // The topics open at each depth: (its indentation, its index).
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut header = true;
    for (i, raw) in src.lines().enumerate().take(MAX_LINES) {
        let n = i.saturating_add(1);
        let t = raw.trim();
        if t.is_empty() || t.starts_with("%%") || t.starts_with("::icon(") || t.starts_with(":::") {
            continue;
        }
        if header {
            header = t != "mindmap";
            continue;
        }
        let indent = raw.chars().take_while(|c| c.is_whitespace()).count();
        while open.last().is_some_and(|(at, _)| *at >= indent) {
            open.pop();
        }
        let parent = open.last().map(|(_, k)| *k);
        if parent.is_none() && !map.topics.is_empty() {
            return Err(Error::new(n, "a mind map has one root: indent this line under it"));
        }
        if map.topics.len() >= MAX_NODES {
            return Err(Error::new(n, format!("more than {MAX_NODES} topics")));
        }
        let (label, outline) = topic(&clip(t, super::MAX_LABEL_CHARS));
        open.push((indent, map.topics.len()));
        map.topics.push(Topic { label, outline, parent });
    }
    if map.topics.is_empty() {
        return Err(Error::new(1, "the mind map has no root"));
    }
    Ok(map)
}

/// What the layout works out for a topic.
#[derive(Clone, Copy, Default)]
struct Placed {
    size: (f32, f32),
    /// The height its subtree takes.
    span: f32,
    /// Its centre.
    at: Point,
    /// Which way it grows, and its top branch.
    left: bool,
    branch: usize,
}

pub fn layout(map: &Mindmap, m: &Metrics<'_>) -> Geometry {
    let fs = m.fs();
    let n = map.topics.len();
    let mut placed = vec![Placed::default(); n];
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, t) in map.topics.iter().enumerate() {
        if let Some(c) = t.parent.and_then(|p| children.get_mut(p)) {
            c.push(i);
        }
    }
    // Children come after their parents: going backwards, each subtree is done before its root.
    for i in (0..n).rev() {
        let (w, h) = map.topics.get(i).map_or((0.0, 0.0), |t| m.text_size(&t.label, 1.0));
        let kids = children.get(i).map_or(0.0, |c| {
            let sum: f32 = c.iter().filter_map(|k| placed.get(*k)).map(|p| p.span).sum();
            sum + c.len().saturating_sub(1) as f32 * SIBLING_GAP * fs
        });
        let size = (w + 2.0 * PAD.0 * fs, h + 2.0 * PAD.1 * fs);
        if let Some(p) = placed.get_mut(i) {
            *p = Placed { size, span: size.1.max(kids), ..Placed::default() };
        }
    }
    // The root's branches, on the side with less so far.
    let roots = children.first().cloned().unwrap_or_default();
    let (mut sides, mut heights) = ([Vec::new(), Vec::new()], [0.0f32, 0.0]);
    for &k in &roots {
        let side = usize::from(heights[0] > heights[1]);
        let span = placed.get(k).map_or(0.0, |p| p.span);
        if let (Some(s), Some(h)) = (sides.get_mut(side), heights.get_mut(side)) {
            s.push(k);
            *h += span + SIBLING_GAP * fs;
        }
    }
    let root_w = placed.first().map_or(0.0, |p| p.size.0);
    let mut stack: Vec<(usize, f32, f32, bool, usize)> = Vec::new();
    for (s, (kids, height)) in sides.iter().zip(heights).enumerate() {
        let mut y = -height / 2.0;
        for &k in kids {
            let span = placed.get(k).map_or(0.0, |p| p.span);
            let branch = roots.iter().position(|r| *r == k).unwrap_or(0);
            stack.push((k, root_w / 2.0, y + span / 2.0, s == 1, branch));
            y += span + SIBLING_GAP * fs;
        }
    }
    // Top down, each topic beyond its parent's edge, its children spread over its span.
    while let Some((i, edge, y, left, branch)) = stack.pop() {
        let Some(p) = placed.get_mut(i) else { continue };
        let w = p.size.0;
        p.at = pt(if left { -(edge + LEVEL_GAP * fs + w / 2.0) } else { edge + LEVEL_GAP * fs + w / 2.0 }, y);
        (p.left, p.branch) = (left, branch);
        let kids = children.get(i).map_or(&[][..], Vec::as_slice);
        let spans: Vec<f32> = kids.iter().filter_map(|k| placed.get(*k)).map(|p| p.span).collect();
        let total = spans.iter().sum::<f32>() + spans.len().saturating_sub(1) as f32 * SIBLING_GAP * fs;
        let next = edge + LEVEL_GAP * fs + w;
        let mut top = y - total / 2.0;
        for (&k, span) in kids.iter().zip(spans) {
            stack.push((k, next, top + span / 2.0, left, branch));
            top += span + SIBLING_GAP * fs;
        }
    }
    let mut items = Vec::with_capacity(n * 3);
    let edge_of =
        |p: &Placed, towards_left: bool| pt(p.at.x + if towards_left { -1.0 } else { 1.0 } * p.size.0 / 2.0, p.at.y);
    for (i, t) in map.topics.iter().enumerate() {
        let (Some(p), Some(parent)) = (placed.get(i), t.parent.and_then(|k| placed.get(k))) else { continue };
        let points = curve(edge_of(parent, p.left), edge_of(p, !p.left), CURVE_STEPS);
        items.push(super::draw::line(points, series(p.branch), false));
    }
    for (i, t) in map.topics.iter().enumerate() {
        let Some(p) = placed.get(i) else { continue };
        let role = if i == 0 { Role::Node } else { slice(p.branch) };
        items.push(Item::Shape(Shape {
            x: p.at.x - p.size.0 / 2.0,
            y: p.at.y - p.size.1 / 2.0,
            w: p.size.0,
            h: p.size.1,
            outline: t.outline,
            role,
        }));
        items.push(block(p.at, t.label.clone(), role));
    }
    Geometry { items, ..Geometry::default() }
}
