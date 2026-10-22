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
    // Work top-down: sizes along the layer (w) and across (h).
    let flip = |(w, h): (f32, f32)| if horizontal { (h, w) } else { (w, h) };
    let mut w: Vec<f32> = Vec::with_capacity(n);
    let mut h: Vec<f32> = Vec::with_capacity(n);
    for s in sizes {
        let (a, b) = flip(*s);
        w.push(a);
        h.push(b);
    }
    let any_label = edges.iter().any(|e| e.label.is_some());
    let minlen: usize = if any_label { 2 } else { 1 };
    let rank_gap = if any_label { rank_gap / 2.0 } else { rank_gap };

    // 1. Break cycles: edges going back to a node on the DFS stack are reversed.
    let real: Vec<usize> =
        (0..edges.len()).filter(|&k| edges.get(k).is_some_and(|e| e.a != e.b && e.a < n && e.b < n)).collect();
    let mut out_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &k in &real {
        if let Some(e) = edges.get(k)
            && let Some(o) = out_of.get_mut(e.a)
        {
            o.push(k);
        }
    }
    let mut reversed = vec![false; edges.len()];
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
    let oriented = |k: usize| -> (usize, usize) {
        let e = edges.get(k);
        let (a, b) = e.map_or((0, 0), |e| (e.a, e.b));
        if reversed.get(k).copied().unwrap_or(false) { (b, a) } else { (a, b) }
    };

    // 2. Layers: longest path from the sources, in topological order (Kahn, by index).
    let mut indeg = vec![0usize; n];
    let mut succ: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &k in &real {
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
    // Sources sit just above the first thing they point at.
    for &v in topo.iter().rev() {
        if indeg.get(v) == Some(&0)
            && let Some(min) = succ.get(v).and_then(|s| s.iter().filter_map(|t| layer.get(*t).copied()).min())
            && let Some(l) = layer.get_mut(v)
        {
            *l = (*l).max(min.saturating_sub(minlen));
        }
    }
    let layers_n = layer.iter().copied().max().map_or(0, |m| m.saturating_add(1));

    // 3. Dummies along long edges; a labelled edge's label is the middle one.
    let mut lay: Vec<usize> = layer.clone();
    let mut chain: Vec<Vec<usize>> = vec![Vec::new(); edges.len()];
    let mut label_node: Vec<Option<usize>> = vec![None; edges.len()];
    let mut is_dummy = vec![false; n];
    for &k in &real {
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
    // Segments between adjacent layers.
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

    // 4. Order within layers: first seen first (nodes by index, dummies by edge), then
    // barycentre sweeps; keep the order with the fewest crossings.
    let mut order: Vec<Vec<usize>> = vec![Vec::new(); layers_n];
    let mut seen = vec![false; total];
    // Depth-first from each node in index order gives a readable start.
    for root in 0..n {
        let mut stack = vec![root];
        while let Some(v) = stack.pop() {
            if seen.get(v).copied().unwrap_or(true) {
                continue;
            }
            if let Some(s) = seen.get_mut(v) {
                *s = true;
            }
            if let Some(o) = lay.get(v).and_then(|l| order.get_mut(*l)) {
                o.push(v);
            }
            if let Some(d) = down.get(v) {
                stack.extend(d.iter().rev().copied());
            }
        }
    }
    let mut pos = vec![0usize; total];
    let set_pos = |order: &[Vec<usize>], pos: &mut [usize]| {
        for o in order {
            for (i, v) in o.iter().enumerate() {
                if let Some(p) = pos.get_mut(*v) {
                    *p = i;
                }
            }
        }
    };
    set_pos(&order, &mut pos);
    let mut best = order.clone();
    let mut best_x = crossings(&order, &down, &pos);
    for sweep in 0..SWEEPS {
        if best_x == 0 {
            break;
        }
        let downward = sweep % 2 == 0;
        let ls: Vec<usize> =
            if downward { (1..layers_n).collect() } else { (0..layers_n.saturating_sub(1)).rev().collect() };
        for l in ls {
            let Some(o) = order.get_mut(l) else { continue };
            let mut keyed: Vec<(f32, usize, usize)> = o
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let nb = if downward { up.get(*v) } else { down.get(*v) };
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
        let x = crossings(&order, &down, &pos);
        if x < best_x {
            best_x = x;
            best = order.clone();
        }
    }
    let order = best;
    set_pos(&order, &mut pos);

    // 5. Coordinates across the layers (x, top-down).
    let sep = |a: usize, b: usize| -> f32 {
        let wa = w.get(a).copied().unwrap_or(0.0);
        let wb = w.get(b).copied().unwrap_or(0.0);
        let gap = match (is_dummy.get(a).copied().unwrap_or(false), is_dummy.get(b).copied().unwrap_or(false)) {
            (false, false) => node_gap,
            (true, true) => edge_gap,
            _ => (node_gap + edge_gap) / 2.0,
        };
        (wa + wb) / 2.0 + gap
    };
    let mut x = vec![0.0f32; total];
    for o in &order {
        let mut at = 0.0f32;
        for (i, v) in o.iter().enumerate() {
            if i > 0
                && let Some(prev) = o.get(i.saturating_sub(1))
            {
                at += sep(*prev, *v);
            }
            if let Some(xv) = x.get_mut(*v) {
                *xv = at;
            }
        }
    }
    // Wide layers first keep their packing; the others centre on them.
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
                    nb.extend(up.get(*v).into_iter().flatten().filter_map(|u| x.get(*u).copied()));
                }
                if !downward || both {
                    nb.extend(down.get(*v).into_iter().flatten().filter_map(|u| x.get(*u).copied()));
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
                    weight.push(if is_dummy.get(*v).copied().unwrap_or(false) { 8.0 } else { 1.0 + m as f32 * 0.5 });
                }
            }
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
            let targets: Vec<f32> = want.iter().zip(&offs).map(|(d, f)| d - f).collect();
            let fitted = isotonic(&targets, &weight);
            for ((v, y), f) in o.iter().zip(fitted).zip(&offs) {
                if let Some(xv) = x.get_mut(*v) {
                    *xv = y + f;
                }
            }
        }
    }
    // Normalize.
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
    // Layers' heights and positions.
    let mut layer_h = vec![0.0f32; layers_n];
    for v in 0..total {
        if let (Some(l), Some(hv)) = (lay.get(v), h.get(v))
            && let Some(lh) = layer_h.get_mut(*l)
        {
            *lh = lh.max(*hv);
        }
    }
    let mut layer_y = Vec::with_capacity(layers_n);
    let mut yy = 0.0f32;
    for (l, lh) in layer_h.iter().enumerate() {
        // An empty layer (between label layers) still keeps its gap smaller.
        let empty = order.get(l).is_none_or(|o| {
            o.iter().all(|v| is_dummy.get(*v).copied().unwrap_or(false) && w.get(*v).copied().unwrap_or(0.0) == 0.0)
        });
        layer_y.push(yy + lh / 2.0);
        yy += lh + if empty { rank_gap * 0.6 } else { rank_gap };
    }
    let extent = (yy - rank_gap).max(0.0);
    let width_tb = (max_x - min_x).max(0.0);

    // 6. Back to the final orientation.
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
        let py = lay.get(v).and_then(|l| layer_y.get(*l)).copied().unwrap_or(0.0);
        to_final(px, py)
    };
    let centers = (0..n).map(point).collect();
    let mut paths = Vec::with_capacity(edges.len());
    let mut labels = Vec::with_capacity(edges.len());
    for k in 0..edges.len() {
        let c = chain.get(k).map(Vec::as_slice).unwrap_or(&[]);
        let mut inner: Vec<Point> = c.iter().skip(1).take(c.len().saturating_sub(2)).map(|v| point(*v)).collect();
        if reversed.get(k).copied().unwrap_or(false) {
            inner.reverse();
        }
        paths.push(inner);
        labels.push(label_node.get(k).copied().flatten().map(point));
    }
    let (width, height) = if horizontal { (extent, width_tb) } else { (width_tb, extent) };
    Ok(LOut { width, height, centers, paths, labels })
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
