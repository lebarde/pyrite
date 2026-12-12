//! Sankey diagrams (`sankey-beta`): one `source,target,value` a line, as CSV (`"a, b"` quoted,
//! `""` a quote inside). Each node sits in the column of the longest path to it, as tall as
//! what goes through it; flows are ribbons of that thickness. A flow can't go round in a circle.

use std::collections::HashMap;

use super::draw::{curve, flow, rect, slice, text};
use super::pie::number;
use super::{Anchor, Error, Geometry, Head, Item, MAX_EDGES, MAX_NODES, Metrics, Role, clip, pt};

/// Between columns, a node's width, the tallest column and the gap between nodes, in font sizes.
const COLUMN_GAP: f32 = 12.0;
const NODE_W: f32 = 1.0;
const HEIGHT: f32 = 22.0;
const NODE_GAP: f32 = 1.0;
/// Pieces of a ribbon.
const RIBBON_STEPS: usize = 16;

#[derive(Clone, Debug, Default, PartialEq)]
/// A `sankey-beta` diagram.
pub struct Sankey {
    /// The names, each once: flows point to them.
    pub nodes: Vec<String>,
    /// (source, target, value)
    pub flows: Vec<(usize, usize, f64)>,
}

/// A CSV line's fields.
fn fields(line: &str) -> Vec<String> {
    let (mut out, mut part, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                part.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut part)),
            _ => part.push(c),
        }
    }
    out.push(part);
    out
}

pub fn parse(lines: &[(usize, String)]) -> Result<Sankey, Error> {
    let mut s = Sankey::default();
    let mut ids: HashMap<String, usize> = HashMap::new();
    let mut last = 1;
    for (n, t) in lines.iter().filter(|(_, t)| !t.is_empty()).skip(1) {
        last = *n;
        let f = fields(t);
        let ([a, b, v], true) =
            (f.as_slice().first_chunk::<3>().map_or([""; 3], |[a, b, v]| [a.as_str(), b, v]), f.len() == 3)
        else {
            return Err(Error::new(*n, "a flow is `source,target,value`"));
        };
        let value: f64 = v.trim().parse().map_err(|_| Error::new(*n, format!("`{}` is not a number", clip(v, 30))))?;
        if !value.is_finite() || value < 0.0 {
            return Err(Error::new(*n, "a flow's value is a positive number"));
        }
        if s.flows.len() >= MAX_EDGES {
            return Err(Error::new(*n, format!("more than {MAX_EDGES} flows")));
        }
        let mut node = |name: &str| -> Result<usize, Error> {
            let name = clip(name.trim(), 120);
            if let Some(k) = ids.get(&name) {
                return Ok(*k);
            }
            if s.nodes.len() >= MAX_NODES {
                return Err(Error::new(*n, format!("more than {MAX_NODES} nodes")));
            }
            ids.insert(name.clone(), s.nodes.len());
            s.nodes.push(name);
            Ok(s.nodes.len().saturating_sub(1))
        };
        let (from, to) = (node(a)?, node(b)?);
        if from == to {
            return Err(Error::new(*n, "a flow goes to another node"));
        }
        s.flows.push((from, to, value));
    }
    if s.flows.is_empty() {
        return Err(Error::new(last, "the diagram has no flows"));
    }
    if columns(&s).is_none() {
        return Err(Error::new(last, "the flows go round in a circle"));
    }
    Ok(s)
}

/// Each node's column: the longest path to it. `None`: the flows hold a cycle.
fn columns(s: &Sankey) -> Option<Vec<usize>> {
    let mut column = vec![0usize; s.nodes.len()];
    // A path visits each node once: more rounds than nodes mean a cycle.
    for _ in 0..=s.nodes.len() {
        let mut changed = false;
        for &(a, b, _) in &s.flows {
            let next = column.get(a)?.saturating_add(1);
            if column.get(b).is_some_and(|c| *c < next) {
                *column.get_mut(b)? = next;
                changed = true;
            }
        }
        if !changed {
            return Some(column);
        }
    }
    None
}

pub fn layout(s: &Sankey, m: &Metrics<'_>) -> Geometry {
    let fs = m.fs();
    let n = s.nodes.len();
    let column = columns(s).unwrap_or_else(|| vec![0; n]);
    let total = |of: fn(&(usize, usize, f64)) -> usize, k: usize| -> f64 {
        s.flows.iter().filter(|f| of(f) == k).map(|f| f.2).sum()
    };
    let through: Vec<f64> = (0..n).map(|k| total(|f| f.0, k).max(total(|f| f.1, k))).collect();
    let last = column.iter().copied().max().unwrap_or(0);
    let columns_of = &column;
    let of_column = |c: usize| (0..n).filter(move |k| columns_of.get(*k) == Some(&c));
    let tallest = (0..=last).map(|c| of_column(c).filter_map(|k| through.get(k)).sum::<f64>()).fold(0.0, f64::max);
    let scale = if tallest > 0.0 { f64::from(HEIGHT * fs) / tallest } else { 0.0 };
    let mut top = vec![0.0f32; n];
    let height = |k: usize| (through.get(k).copied().unwrap_or(0.0) * scale) as f32;
    for c in 0..=last {
        let mut y = 0.0;
        for k in of_column(c) {
            if let Some(t) = top.get_mut(k) {
                *t = y;
            }
            y += height(k) + NODE_GAP * fs;
        }
    }
    let x_of = |k: usize| column.get(k).copied().unwrap_or(0) as f32 * (COLUMN_GAP + NODE_W) * fs;
    // Each node's flows start and end one under the other.
    let (mut out_y, mut in_y) = (top.clone(), top.clone());
    let mut items: Vec<Item> = Vec::with_capacity(s.flows.len().saturating_mul(RIBBON_STEPS).saturating_add(n * 3));
    for &(a, b, v) in &s.flows {
        let thick = (v * scale) as f32;
        let (Some(y0), Some(y1)) = (out_y.get_mut(a), in_y.get_mut(b)) else { continue };
        let (from, to) = (pt(x_of(a) + NODE_W * fs, *y0 + thick / 2.0), pt(x_of(b), *y1 + thick / 2.0));
        *y0 += thick;
        *y1 += thick;
        let mid = curve(from, to, RIBBON_STEPS);
        for pair in mid.windows(2) {
            let (Some(p), Some(q)) = (pair.first(), pair.get(1)) else { continue };
            let half = thick / 2.0;
            let points = vec![pt(p.x, p.y - half), pt(q.x, q.y - half), pt(q.x, q.y + half), pt(p.x, p.y + half)];
            items.push(Item::Head(Head { points, role: flow(a) }));
        }
    }
    for (k, name) in s.nodes.iter().enumerate() {
        let y = top.get(k).copied().unwrap_or(0.0);
        items.push(rect(x_of(k), y, NODE_W * fs, height(k).max(1.0), slice(k), 0.0));
        let label = format!("{name} {}", number(through.get(k).copied().unwrap_or(0.0)));
        let at = pt(x_of(k) + (NODE_W + 0.4) * fs, y + height(k) / 2.0);
        items.push(text(at, label, Role::Title, Anchor::Start, 0.9, false));
    }
    Geometry { items, ..Geometry::default() }
}
