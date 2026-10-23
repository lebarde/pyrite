//! A layered (Sugiyama-style) graph layout, deterministic: cycles broken by a depth-first
//! search, layers by longest path (sources pulled down next to what they point at), long
//! edges cut by dummy points, crossings reduced by barycentre sweeps (the best order kept),
//! and coordinates by repeated median placement under minimum separations (pool adjacent
//! violators). Labelled edges get a dummy their label's size, in a layer of their own.
//! Everything is bounded: [`MAX_POINTS`] dummies, [`SWEEPS`] and [`PASSES`] iterations.

use super::flowchart::Dir;
use super::{Point, pt};

/// The most nodes and dummies of one layout.
pub const MAX_POINTS: usize = 20_000;
/// Crossing-reduction sweeps.
const SWEEPS: usize = 16;
/// Coordinate passes.
const PASSES: usize = 12;

pub struct LEdge {
    pub a: usize,
    pub b: usize,
    /// The label's size (width, height), in the final orientation.
    pub label: Option<(f32, f32)>,
}

pub struct LOut {
    pub width: f32,
    pub height: f32,
    /// Each node's centre.
    pub centers: Vec<Point>,
    /// Each edge's points between its ends, from `a` to `b`.
    pub paths: Vec<Vec<Point>>,
    /// Each edge's label centre.
    pub labels: Vec<Option<Point>>,
}

/// Lay out `sizes` (width, height in the final orientation) joined by `edges`.
/// `node_gap`: between neighbours of a layer; `rank_gap`: between layers; `edge_gap`: between
/// dummies.
///
/// The work is done top-down whatever the direction (sizes along a layer `w`, across it `h`)
/// and turned to `dir` at the end. The steps: [`break_cycles`], [`ranks`], [`add_dummies`],
/// [`order_layers`], [`across`] (coordinates along the layers), then the layers' heights and
/// the final orientation.
pub fn layout(
    sizes: &[(f32, f32)],
    edges: &[LEdge],
    dir: Dir,
    node_gap: f32,
    rank_gap: f32,
    edge_gap: f32,
) -> Result<LOut, String> {
    let n = sizes.len();
    let horizontal = matches!(dir, Dir::LeftRight | Dir::RightLeft);
    let flip = |(w, h): (f32, f32)| if horizontal { (h, w) } else { (w, h) };
    let (mut w, mut h): (Vec<f32>, Vec<f32>) = sizes.iter().map(|s| flip(*s)).unzip();
    let any_label = edges.iter().any(|e| e.label.is_some());
    // A labelled edge's label takes a layer of its own: every edge spans two layers, half as
    // far apart.
    let minlen: usize = if any_label { 2 } else { 1 };
    let rank_gap = if any_label { rank_gap / 2.0 } else { rank_gap };
    let real: Vec<usize> =
        (0..edges.len()).filter(|&k| edges.get(k).is_some_and(|e| e.a != e.b && e.a < n && e.b < n)).collect();
    let reversed = break_cycles(edges, n, &real);
    let oriented = |k: usize| -> (usize, usize) {
        let (a, b) = edges.get(k).map_or((0, 0), |e| (e.a, e.b));
        if reversed.get(k).copied().unwrap_or(false) { (b, a) } else { (a, b) }
    };
    let layer = ranks(n, &real, &oriented, minlen);
    let layers_n = layer.iter().copied().max().map_or(0, |m| m.saturating_add(1));
    let g = add_dummies(edges, &real, &oriented, layer, &flip, &mut w, &mut h)?;
    let order = order_layers(n, layers_n, &g);
    let gaps = Gaps { node: node_gap, edge: edge_gap };
    let (x, width_tb) = across(&order, &g, &w, gaps, layers_n);

    // The layers' heights and places (an empty layer, between label layers, keeps a smaller
    // gap).
    let mut layer_h = vec![0.0f32; layers_n];
    for (l, hv) in g.lay.iter().zip(&h) {
        if let Some(lh) = layer_h.get_mut(*l) {
            *lh = lh.max(*hv);
        }
    }
    let mut layer_y = Vec::with_capacity(layers_n);
    let mut yy = 0.0f32;
    for (l, lh) in layer_h.iter().enumerate() {
        let empty = order.get(l).is_none_or(|o| {
            o.iter().all(|v| g.is_dummy.get(*v).copied().unwrap_or(false) && w.get(*v).copied().unwrap_or(0.0) == 0.0)
        });
        layer_y.push(yy + lh / 2.0);
        yy += lh + if empty { rank_gap * 0.6 } else { rank_gap };
    }
    let extent = (yy - rank_gap).max(0.0);

    // Back to the final orientation.
    let to_final = |px: f32, py: f32| -> Point {
        match dir {
            Dir::TopDown => pt(px, py),
            Dir::BottomUp => pt(px, extent - py),
            Dir::LeftRight => pt(py, px),
            Dir::RightLeft => pt(extent - py, px),
        }
    };
    let point = |v: usize| {
        let px = x.get(v).copied().unwrap_or(0.0);
        let py = g.lay.get(v).and_then(|l| layer_y.get(*l)).copied().unwrap_or(0.0);
        to_final(px, py)
    };
    let centers = (0..n).map(point).collect();
    let mut paths = Vec::with_capacity(edges.len());
    let mut labels = Vec::with_capacity(edges.len());
    for k in 0..edges.len() {
        let c = g.chain.get(k).map(Vec::as_slice).unwrap_or(&[]);
        let mut inner: Vec<Point> = c.iter().skip(1).take(c.len().saturating_sub(2)).map(|v| point(*v)).collect();
        if reversed.get(k).copied().unwrap_or(false) {
            inner.reverse();
        }
        paths.push(inner);
        labels.push(g.label_node.get(k).copied().flatten().map(point));
    }
    let (width, height) = if horizontal { (extent, width_tb) } else { (width_tb, extent) };
    Ok(LOut { width, height, centers, paths, labels })
}

/// Step 1: cycles broken. A depth-first search from each node in index order; an edge going
/// back to a node still on the stack is reversed. Returns which edges are.
fn break_cycles(edges: &[LEdge], n: usize, real: &[usize]) -> Vec<bool> {
    let mut out_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &k in real {
        if let Some(e) = edges.get(k)
            && let Some(o) = out_of.get_mut(e.a)
        {
            o.push(k);
        }
    }
    let mut reversed = vec![false; edges.len()];
    // 0: not seen, 1: on the stack, 2: done.
    let mut state = vec![0u8; n];
    for root in 0..n {
        if state.get(root).copied() != Some(0) {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(root, 0)];
        if let Some(s) = state.get_mut(root) {
            *s = 1;
        }
        while let Some((v, i)) = stack.last().copied() {
            let next = out_of.get(v).and_then(|o| o.get(i)).copied();
            match next {
                None => {
                    stack.pop();
                    if let Some(s) = state.get_mut(v) {
                        *s = 2;
                    }
                }
                Some(k) => {
                    if let Some(top) = stack.last_mut() {
                        top.1 = i.saturating_add(1);
                    }
                    let t = edges.get(k).map_or(v, |e| e.b);
                    match state.get(t).copied() {
                        Some(0) => {
                            if let Some(s) = state.get_mut(t) {
                                *s = 1;
                            }
                            stack.push((t, 0));
                        }
                        Some(1) => {
                            if let Some(r) = reversed.get_mut(k) {
                                *r = true;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    reversed
}

/// Step 2: each node's layer, the longest path from the sources (`minlen` layers an edge),
/// in topological order (Kahn, by index); then each source sits just above the first thing
/// it points at.
fn ranks(n: usize, real: &[usize], oriented: &impl Fn(usize) -> (usize, usize), minlen: usize) -> Vec<usize> {
    let mut indeg = vec![0usize; n];
    let mut succ: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &k in real {
        let (a, b) = oriented(k);
        if let Some(d) = indeg.get_mut(b) {
            *d = d.saturating_add(1);
        }
        if let Some(s) = succ.get_mut(a) {
            s.push(b);
        }
    }
    let mut layer = vec![0usize; n];
    let mut queue: std::collections::VecDeque<usize> = (0..n).filter(|v| indeg.get(*v) == Some(&0)).collect();
    let mut topo = Vec::with_capacity(n);
    let mut left = indeg.clone();
    while let Some(v) = queue.pop_front() {
        topo.push(v);
        let lv = layer.get(v).copied().unwrap_or(0);
        for &t in succ.get(v).map(Vec::as_slice).unwrap_or(&[]) {
            if let Some(l) = layer.get_mut(t) {
                *l = (*l).max(lv.saturating_add(minlen));
            }
            if let Some(d) = left.get_mut(t) {
                *d = d.saturating_sub(1);
                if *d == 0 {
                    queue.push_back(t);
                }
            }
        }
    }
    for &v in topo.iter().rev() {
        if indeg.get(v) == Some(&0)
            && let Some(min) = succ.get(v).and_then(|s| s.iter().filter_map(|t| layer.get(*t).copied()).min())
            && let Some(l) = layer.get_mut(v)
        {
            *l = (*l).max(min.saturating_sub(minlen));
        }
    }
    layer
}

/// The layered graph: every point (the nodes, then the dummies cutting long edges), its layer,
/// and the segments between adjacent layers.
struct Layered {
    /// Each point's layer.
    lay: Vec<usize>,
    is_dummy: Vec<bool>,
    /// Each edge's points from its (oriented) start to its end.
    chain: Vec<Vec<usize>>,
    /// The dummy that holds each labelled edge's label.
    label_node: Vec<Option<usize>>,
    /// Each point's neighbours in the layer above and below.
    up: Vec<Vec<usize>>,
    down: Vec<Vec<usize>>,
}

/// Step 3: a dummy point on every layer a long edge crosses, so every segment joins adjacent
/// layers; a labelled edge's middle dummy is its label, with the label's size (`w`, `h` grow
/// with the dummies). At most [`MAX_POINTS`] points.
fn add_dummies(
    edges: &[LEdge],
    real: &[usize],
    oriented: &impl Fn(usize) -> (usize, usize),
    layer: Vec<usize>,
    flip: &impl Fn((f32, f32)) -> (f32, f32),
    w: &mut Vec<f32>,
    h: &mut Vec<f32>,
) -> Result<Layered, String> {
    let n = layer.len();
    let mut lay: Vec<usize> = layer.clone();
    let mut chain: Vec<Vec<usize>> = vec![Vec::new(); edges.len()];
    let mut label_node: Vec<Option<usize>> = vec![None; edges.len()];
    let mut is_dummy = vec![false; n];
    for &k in real {
        let (a, b) = oriented(k);
        let (la, lb) = (layer.get(a).copied().unwrap_or(0), layer.get(b).copied().unwrap_or(0));
        let mut c = vec![a];
        let mid = la.saturating_add(lb) / 2;
        for l in la.saturating_add(1)..lb {
            if lay.len() >= MAX_POINTS {
                return Err(format!("the diagram needs more than {MAX_POINTS} points to lay out"));
            }
            let d = lay.len();
            lay.push(l);
            is_dummy.push(true);
            let lab = edges.get(k).and_then(|e| e.label).filter(|_| l == mid);
            match lab {
                Some(s) => {
                    let (a, b) = flip(s);
                    w.push(a);
                    h.push(b);
                    if let Some(slot) = label_node.get_mut(k) {
                        *slot = Some(d);
                    }
                }
                None => {
                    w.push(0.0);
                    h.push(0.0);
                }
            }
            c.push(d);
        }
        c.push(b);
        if let Some(slot) = chain.get_mut(k) {
            *slot = c;
        }
    }
    let total = lay.len();
    let mut up: Vec<Vec<usize>> = vec![Vec::new(); total];
    let mut down: Vec<Vec<usize>> = vec![Vec::new(); total];
    for c in &chain {
        for wn in c.windows(2) {
            let (Some(&u), Some(&v)) = (wn.first(), wn.get(1)) else { continue };
            if let Some(d) = down.get_mut(u) {
                d.push(v);
            }
            if let Some(x) = up.get_mut(v) {
                x.push(u);
            }
        }
    }
    Ok(Layered { lay, is_dummy, chain, label_node, up, down })
}

/// Each point's place in its layer.
fn positions(order: &[Vec<usize>], total: usize) -> Vec<usize> {
    let mut pos = vec![0usize; total];
    for o in order {
        for (i, v) in o.iter().enumerate() {
            if let Some(p) = pos.get_mut(*v) {
                *p = i;
            }
        }
    }
    pos
}

/// Step 4: the order within each layer. First as seen depth-first from each node in index
/// order (a readable start), then [`SWEEPS`] barycentre sweeps, down and up in turn; the order
/// with the fewest crossings is kept.
fn order_layers(n: usize, layers_n: usize, g: &Layered) -> Vec<Vec<usize>> {
    let total = g.lay.len();
    let mut order: Vec<Vec<usize>> = vec![Vec::new(); layers_n];
    let mut seen = vec![false; total];
    for root in 0..n {
        let mut stack = vec![root];
        while let Some(v) = stack.pop() {
            if seen.get(v).copied().unwrap_or(true) {
                continue;
            }
            if let Some(s) = seen.get_mut(v) {
                *s = true;
            }
            if let Some(o) = g.lay.get(v).and_then(|l| order.get_mut(*l)) {
                o.push(v);
            }
            if let Some(d) = g.down.get(v) {
                stack.extend(d.iter().rev().copied());
            }
        }
    }
    let mut pos = positions(&order, total);
    let mut best = order.clone();
    let mut best_x = crossings(&order, &g.down, &pos);
    for sweep in 0..SWEEPS {
        if best_x == 0 {
            break;
        }
        let downward = sweep % 2 == 0;
        let ls: Vec<usize> =
            if downward { (1..layers_n).collect() } else { (0..layers_n.saturating_sub(1)).rev().collect() };
        for l in ls {
            let Some(o) = order.get_mut(l) else { continue };
            // Each point goes to the mean place of its neighbours in the layer swept from.
            let mut keyed: Vec<(f32, usize, usize)> = o
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let nb = if downward { g.up.get(*v) } else { g.down.get(*v) };
                    let nb = nb.map(Vec::as_slice).unwrap_or(&[]);
                    let key = if nb.is_empty() {
                        i as f32
                    } else {
                        nb.iter().map(|u| pos.get(*u).copied().unwrap_or(0) as f32).sum::<f32>() / nb.len() as f32
                    };
                    (key, i, *v)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            *o = keyed.into_iter().map(|k| k.2).collect();
            for (i, v) in o.iter().enumerate() {
                if let Some(p) = pos.get_mut(*v) {
                    *p = i;
                }
            }
        }
        let x = crossings(&order, &g.down, &pos);
        if x < best_x {
            best_x = x;
            best = order.clone();
        }
    }
    best
}

/// The room between neighbours of a layer: two nodes, two dummies (edges), or one of each.
#[derive(Clone, Copy)]
struct Gaps {
    node: f32,
    edge: f32,
}

/// Step 5: each point's coordinate along its layer (from 0), and the drawing's width. Packed
/// first, then [`PASSES`] passes down and up in turn where each layer moves toward the
/// medians of its neighbours (dummies hold harder, so edges stay straight) under the minimum
/// separations ([`isotonic`]); the last two passes look both ways.
fn across(order: &[Vec<usize>], g: &Layered, w: &[f32], gaps: Gaps, layers_n: usize) -> (Vec<f32>, f32) {
    let total = g.lay.len();
    let dummy = |v: usize| g.is_dummy.get(v).copied().unwrap_or(false);
    let sep = |a: usize, b: usize| -> f32 {
        let wa = w.get(a).copied().unwrap_or(0.0);
        let wb = w.get(b).copied().unwrap_or(0.0);
        let gap = match (dummy(a), dummy(b)) {
            (false, false) => gaps.node,
            (true, true) => gaps.edge,
            _ => (gaps.node + gaps.edge) / 2.0,
        };
        (wa + wb) / 2.0 + gap
    };
    // Each point's offset from its layer's first, packed.
    let packed = |o: &[usize]| {
        let mut offs = Vec::with_capacity(o.len());
        let mut acc = 0.0f32;
        for (i, v) in o.iter().enumerate() {
            if i > 0
                && let Some(prev) = o.get(i.saturating_sub(1))
            {
                acc += sep(*prev, *v);
            }
            offs.push(acc);
        }
        offs
    };
    let mut x = vec![0.0f32; total];
    for o in order {
        for (v, at) in o.iter().zip(packed(o)) {
            if let Some(xv) = x.get_mut(*v) {
                *xv = at;
            }
        }
    }
    for pass in 0..PASSES {
        let downward = pass % 2 == 0;
        let both = pass >= PASSES.saturating_sub(2);
        let ls: Vec<usize> = if downward { (0..layers_n).collect() } else { (0..layers_n).rev().collect() };
        for l in ls {
            let Some(o) = order.get(l) else { continue };
            if o.is_empty() {
                continue;
            }
            let mut want = Vec::with_capacity(o.len());
            let mut weight = Vec::with_capacity(o.len());
            for v in o {
                let mut nb: Vec<f32> = Vec::new();
                if downward || both {
                    nb.extend(g.up.get(*v).into_iter().flatten().filter_map(|u| x.get(*u).copied()));
                }
                if !downward || both {
                    nb.extend(g.down.get(*v).into_iter().flatten().filter_map(|u| x.get(*u).copied()));
                }
                let cur = x.get(*v).copied().unwrap_or(0.0);
                if nb.is_empty() {
                    want.push(cur);
                    weight.push(0.1);
                } else {
                    nb.sort_by(f32::total_cmp);
                    let m = nb.len();
                    let med = if m % 2 == 1 {
                        nb.get(m / 2).copied().unwrap_or(cur)
                    } else {
                        (nb.get(m / 2 - 1).copied().unwrap_or(cur) + nb.get(m / 2).copied().unwrap_or(cur)) / 2.0
                    };
                    want.push(med);
                    weight.push(if dummy(*v) { 8.0 } else { 1.0 + m as f32 * 0.5 });
                }
            }
            let offs = packed(o);
            let targets: Vec<f32> = want.iter().zip(&offs).map(|(d, f)| d - f).collect();
            let fitted = isotonic(&targets, &weight);
            for ((v, y), f) in o.iter().zip(fitted).zip(&offs) {
                if let Some(xv) = x.get_mut(*v) {
                    *xv = y + f;
                }
            }
        }
    }
    // From the leftmost edge.
    let min_x = (0..total)
        .map(|v| x.get(v).copied().unwrap_or(0.0) - w.get(v).copied().unwrap_or(0.0) / 2.0)
        .fold(f32::MAX, f32::min);
    let max_x = (0..total)
        .map(|v| x.get(v).copied().unwrap_or(0.0) + w.get(v).copied().unwrap_or(0.0) / 2.0)
        .fold(f32::MIN, f32::max);
    let (min_x, max_x) =
        if total == 0 || !min_x.is_finite() || !max_x.is_finite() { (0.0, 0.0) } else { (min_x, max_x) };
    for xv in &mut x {
        *xv -= min_x;
    }
    (x, (max_x - min_x).max(0.0))
}

/// Crossings between adjacent layers (inversions, counted with a Fenwick tree).
fn crossings(order: &[Vec<usize>], down: &[Vec<usize>], pos: &[usize]) -> usize {
    let mut total = 0usize;
    for (l, o) in order.iter().enumerate() {
        let size = order.get(l.saturating_add(1)).map_or(0, Vec::len);
        if size == 0 {
            continue;
        }
        let mut segs: Vec<(usize, usize)> = Vec::new();
        for u in o {
            let pu = pos.get(*u).copied().unwrap_or(0);
            for v in down.get(*u).map(Vec::as_slice).unwrap_or(&[]) {
                segs.push((pu, pos.get(*v).copied().unwrap_or(0)));
            }
        }
        segs.sort_unstable();
        let mut tree = vec![0usize; size.saturating_add(1)];
        for (k, (_, pv)) in segs.iter().enumerate() {
            // Earlier segments ending after pv cross this one.
            let mut i = pv.saturating_add(1);
            let mut not_after = 0usize;
            while i > 0 {
                not_after = not_after.saturating_add(tree.get(i).copied().unwrap_or(0));
                i &= i - 1;
            }
            total = total.saturating_add(k.saturating_sub(not_after));
            let mut i = pv.saturating_add(1);
            while i <= size {
                if let Some(t) = tree.get_mut(i) {
                    *t = t.saturating_add(1);
                }
                i = i.saturating_add(i.isolate_lowest_one());
            }
        }
    }
    total
}

/// The non-decreasing sequence closest to `t` (weighted least squares): pool adjacent
/// violators.
fn isotonic(t: &[f32], wt: &[f32]) -> Vec<f32> {
    // Blocks: (mean, weight, count).
    let mut blocks: Vec<(f32, f32, usize)> = Vec::with_capacity(t.len());
    for (i, v) in t.iter().enumerate() {
        let wv = wt.get(i).copied().unwrap_or(1.0).max(1e-3);
        blocks.push((*v, wv, 1));
        while blocks.len() >= 2 {
            let k = blocks.len();
            let (Some(b), Some(a)) = (blocks.get(k - 1).copied(), blocks.get(k - 2).copied()) else { break };
            if a.0 <= b.0 {
                break;
            }
            let wsum = a.1 + b.1;
            let merged = ((a.0 * a.1 + b.0 * b.1) / wsum, wsum, a.2.saturating_add(b.2));
            blocks.pop();
            if let Some(last) = blocks.last_mut() {
                *last = merged;
            }
        }
    }
    let mut out = Vec::with_capacity(t.len());
    for (m, _, c) in blocks {
        out.extend(std::iter::repeat_n(if m.is_finite() { m } else { 0.0 }, c));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isotonic_pools_violators() {
        let r = isotonic(&[1.0, 3.0, 2.0, 4.0], &[1.0; 4]);
        assert_eq!(r, vec![1.0, 2.5, 2.5, 4.0]);
    }

    #[test]
    fn crossings_are_counted() {
        // Layer 0: a(0) b(1); layer 1: c(2) d(3); a→d, b→c cross once.
        let order = vec![vec![0, 1], vec![2, 3]];
        let down = vec![vec![3], vec![2], vec![], vec![]];
        assert_eq!(crossings(&order, &down, &[0, 1, 0, 1]), 1);
    }
}
