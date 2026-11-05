//! A graph of boxes and lines, the common ground of flowcharts and state diagrams, and laying
//! it out: nodes with their shapes, edges with their strokes, heads and labels, and subgraphs. Laid out in layers
//! ([`super::layered`]); a subgraph is laid out first, then placed as one box in its parent.

use super::layered::{self, LEdge};
use super::{Anchor, Error, Geometry, Head, Item, Line, MAX_DEPTH, Metrics, Outline, Point, Role, Shape, Text, pt};

/// Which way the layers go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    TopDown,
    BottomUp,
    LeftRight,
    RightLeft,
}

impl Dir {
    fn horizontal(self) -> bool {
        matches!(self, Dir::LeftRight | Dir::RightLeft)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    Solid,
    Dotted,
    Thick,
    Invisible,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tip {
    None,
    Arrow,
    Circle,
    Cross,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    pub label: Vec<String>,
    pub outline: Outline,
    pub group: Option<usize>,
    /// Who paints it: [`Role::Node`], or a state diagram's marks and notes.
    pub role: Role,
    /// A size of its own (width, height, in font sizes) instead of its label's.
    pub size: Option<(f32, f32)>,
}

impl Node {
    /// A node sized by its label, in `group`.
    pub fn new(id: String, label: Vec<String>, outline: Outline, group: Option<usize>) -> Node {
        Node { id, label, outline, group, role: Role::Node, size: None }
    }
}

/// An edge's end: a node or a subgraph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Node(usize),
    Group(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub from: End,
    pub to: End,
    pub label: Vec<String>,
    pub stroke: Stroke,
    pub start: Tip,
    pub end: Tip,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub label: Vec<String>,
    pub parent: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    pub dir: Dir,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub groups: Vec<Group>,
}

// ---------------------------------------------------------------------------------------------
// Layout

/// What a level of the graph (the whole chart, or a subgraph) holds: nodes and subgraphs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Member {
    Node(usize),
    Group(usize),
}

/// A laid-out level, relative to its top left.
struct Level {
    w: f32,
    h: f32,
    /// Each member's centre.
    members: Vec<(Member, Point)>,
    /// Each edge routed at this level: its index, the points between its ends, its label's
    /// centre.
    edges: Vec<(usize, Vec<Point>, Option<Point>)>,
    /// The subgraphs' own levels, by group.
    subs: Vec<(usize, Level)>,
}

struct Sizes {
    node: Vec<(f32, f32)>,
    /// A subgraph's title's size.
    title: Vec<(f32, f32)>,
    /// Each edge's label size, if it has one.
    label: Vec<Option<(f32, f32)>>,
}

/// The size of a node's shape around its label.
fn node_size(outline: Outline, tw: f32, th: f32, fs: f32) -> (f32, f32) {
    let (px, py) = (fs * 1.0, fs * 0.6);
    let (w, h) = (tw + 2.0 * px, th + 2.0 * py);
    match outline {
        Outline::Circle | Outline::DoubleCircle => {
            let d = tw.max(th) + 2.0 * py + if outline == Outline::DoubleCircle { 8.0 } else { 0.0 };
            (d, d)
        }
        Outline::Diamond => {
            let d = tw + th + 2.0 * py;
            (d.max(h), d.max(h))
        }
        Outline::Hexagon | Outline::Stadium | Outline::Lean { .. } | Outline::Trapezoid { .. } => (w + h / 2.0, h),
        Outline::Flag => (w + h / 4.0, h),
        Outline::Subroutine => (w + 12.0, h),
        Outline::Cylinder => (w, h + fs * 0.6),
        _ => (w, h),
    }
}

/// The ancestors of a group or node's group, from the top level down (the group itself
/// included).
fn ancestors(graph: &Graph, mut g: Option<usize>) -> Vec<usize> {
    let mut out = Vec::new();
    while let Some(k) = g {
        if out.len() > MAX_DEPTH || out.contains(&k) {
            break;
        }
        out.push(k);
        g = graph.groups.get(k).and_then(|x| x.parent);
    }
    out.reverse();
    out
}

/// The path of levels to an end: the groups that hold it, then the end itself.
fn path_of(graph: &Graph, e: End) -> (Vec<usize>, Member) {
    match e {
        End::Node(n) => (ancestors(graph, graph.nodes.get(n).and_then(|x| x.group)), Member::Node(n)),
        End::Group(g) => (ancestors(graph, graph.groups.get(g).and_then(|x| x.parent)), Member::Group(g)),
    }
}

/// The level an edge is routed at and the members it joins there; `None` when both ends are
/// the same member (or one holds the other).
fn edge_level(graph: &Graph, e: &Edge) -> Option<(Option<usize>, Member, Member)> {
    let (pa, ma) = path_of(graph, e.from);
    let (pb, mb) = path_of(graph, e.to);
    let common = pa.iter().zip(&pb).take_while(|(x, y)| x == y).count();
    let level = common.checked_sub(1).and_then(|k| pa.get(k).copied());
    let member = |p: &[usize], m: Member| p.get(common).map_or(m, |g| Member::Group(*g));
    let (a, b) = (member(&pa, ma), member(&pb, mb));
    // A group joined to something inside it.
    if let End::Group(g) = e.from
        && pb.contains(&g)
    {
        return None;
    }
    if let End::Group(g) = e.to
        && pa.contains(&g)
    {
        return None;
    }
    if a == b && a != ma {
        return None;
    }
    Some((level, a, b))
}

fn layout_level(
    graph: &Graph,
    group: Option<usize>,
    sizes: &Sizes,
    routes: &[Option<(Option<usize>, Member, Member)>],
    m: &Metrics<'_>,
    depth: usize,
) -> Result<Level, Error> {
    let fs = m.fs();
    let mut members: Vec<Member> = Vec::new();
    let mut subs = Vec::new();
    let mut boxes: Vec<(f32, f32)> = Vec::new();
    for (k, g) in graph.groups.iter().enumerate() {
        if g.parent == group && Some(k) != group && depth < MAX_DEPTH {
            let inner = layout_level(graph, Some(k), sizes, routes, m, depth.saturating_add(1))?;
            let (tw, th) = sizes.title.get(k).copied().unwrap_or((0.0, 0.0));
            let pad = fs * 0.8;
            let w = inner.w.max(tw + 2.0 * pad) + 2.0 * pad;
            let h = inner.h + th + 2.0 * pad + fs * 0.3;
            members.push(Member::Group(k));
            boxes.push((w, h));
            subs.push((k, inner));
        }
    }
    for (k, n) in graph.nodes.iter().enumerate() {
        if n.group == group {
            members.push(Member::Node(k));
            boxes.push(sizes.node.get(k).copied().unwrap_or((fs, fs)));
        }
    }
    // Members first, subgraphs in source order with nodes: order by first appearance is not
    // known for groups, so groups come first (deterministic).
    let index = |mm: Member| members.iter().position(|x| *x == mm);
    let mut ledges = Vec::new();
    let mut which = Vec::new();
    for (ei, r) in routes.iter().enumerate() {
        if let Some((lv, a, b)) = r
            && *lv == group
            && let (Some(ia), Some(ib)) = (index(*a), index(*b))
        {
            ledges.push(LEdge { a: ia, b: ib, label: sizes.label.get(ei).copied().flatten() });
            which.push(ei);
        }
    }
    let out =
        layered::layout(&boxes, &ledges, graph.dir, fs * 2.6, fs * 3.0, fs * 0.8).map_err(|e| Error::new(1, e))?;
    let members = members.into_iter().zip(out.centers).collect();
    let edges = which
        .into_iter()
        .zip(out.paths.into_iter().zip(out.labels))
        .map(|(ei, (path, label))| (ei, path, label))
        .collect();
    Ok(Level { w: out.width, h: out.height, members, edges, subs })
}

/// Absolute positions.
#[derive(Default)]
struct Placed {
    node: Vec<Option<Shape>>,
    group: Vec<Option<Shape>>,
    edges: Vec<Option<(Vec<Point>, Option<Point>)>>,
}

fn place(level: &Level, origin: Point, sizes: &Sizes, fs: f32, out: &mut Placed, graph: &Graph) {
    for (mem, c) in &level.members {
        let c = pt(origin.x + c.x, origin.y + c.y);
        match mem {
            Member::Node(n) => {
                let (w, h) = sizes.node.get(*n).copied().unwrap_or((fs, fs));
                let outline = match graph.nodes.get(*n).map_or(Outline::Rect { round: 0.0 }, |x| x.outline) {
                    // `( )`: corners rounded by half the font size.
                    Outline::Rect { round } => Outline::Rect { round: round * fs },
                    o => o,
                };
                if let Some(slot) = out.node.get_mut(*n) {
                    let role = graph.nodes.get(*n).map_or(Role::Node, |x| x.role);
                    *slot = Some(Shape { x: c.x - w / 2.0, y: c.y - h / 2.0, w, h, outline, role });
                }
            }
            Member::Group(g) => {
                let Some((_, inner)) = level.subs.iter().find(|(k, _)| k == g) else { continue };
                let (_, th) = sizes.title.get(*g).copied().unwrap_or((0.0, 0.0));
                let pad = fs * 0.8;
                let tw = sizes.title.get(*g).map_or(0.0, |t| t.0);
                let w = inner.w.max(tw + 2.0 * pad) + 2.0 * pad;
                let h = inner.h + th + 2.0 * pad + fs * 0.3;
                let (x, y) = (c.x - w / 2.0, c.y - h / 2.0);
                if let Some(slot) = out.group.get_mut(*g) {
                    *slot = Some(Shape { x, y, w, h, outline: Outline::Rect { round: 0.0 }, role: Role::Cluster });
                }
                let inner_origin = pt(x + (w - inner.w) / 2.0, y + pad + th + fs * 0.3);
                place(inner, inner_origin, sizes, fs, out, graph);
            }
        }
    }
    for (ei, path, label) in &level.edges {
        let shift = |p: &Point| pt(origin.x + p.x, origin.y + p.y);
        if let Some(slot) = out.edges.get_mut(*ei) {
            *slot = Some((path.iter().map(shift).collect(), label.as_ref().map(shift)));
        }
    }
}

/// Where the ray from `c` towards `to` leaves the polygon (or `c` itself).
fn boundary(poly: &[Point], c: Point, to: Point) -> Point {
    let (dx, dy) = (to.x - c.x, to.y - c.y);
    if dx.abs() < 1e-3 && dy.abs() < 1e-3 {
        return c;
    }
    let mut best: Option<f32> = None;
    for k in 0..poly.len() {
        let (Some(p), Some(q)) = (poly.get(k), poly.get((k + 1) % poly.len())) else { continue };
        let (ex, ey) = (q.x - p.x, q.y - p.y);
        let den = dx * ey - dy * ex;
        if den.abs() < 1e-9 {
            continue;
        }
        let t = ((p.x - c.x) * ey - (p.y - c.y) * ex) / den;
        let u = ((p.x - c.x) * dy - (p.y - c.y) * dx) / den;
        if t >= 0.0 && (-1e-4..=1.0001).contains(&u) {
            best = Some(best.map_or(t, |b: f32| b.min(t)).max(0.0));
        }
    }
    match best {
        Some(t) if t.is_finite() => pt(c.x + dx * t.min(1.0), c.y + dy * t.min(1.0)),
        _ => c,
    }
}

/// A smooth curve through `pts`, flattened: each piece leaves and enters along the layers'
/// axis (vertical for top-down charts), as Mermaid's curves do.
fn smooth(pts: &[Point], horizontal: bool) -> Vec<Point> {
    let mut out = Vec::new();
    let Some(first) = pts.first() else { return out };
    out.push(*first);
    for w in pts.windows(2) {
        let (Some(a), Some(b)) = (w.first(), w.get(1)) else { continue };
        let d = if horizontal { b.x - a.x } else { b.y - a.y };
        if d.abs() < 1.0 {
            out.push(*b);
            continue;
        }
        let k = d * 0.5;
        let (c1, c2) =
            if horizontal { (pt(a.x + k, a.y), pt(b.x - k, b.y)) } else { (pt(a.x, a.y + k), pt(b.x, b.y - k)) };
        const STEPS: usize = 12;
        for s in 1..=STEPS {
            let t = s as f32 / STEPS as f32;
            let u = 1.0 - t;
            let x = u * u * u * a.x + 3.0 * u * u * t * c1.x + 3.0 * u * t * t * c2.x + t * t * t * b.x;
            let y = u * u * u * a.y + 3.0 * u * u * t * c1.y + 3.0 * u * t * t * c2.y + t * t * t * b.y;
            out.push(pt(x, y));
        }
    }
    out
}

/// Cut a tip's room off the end of a line, and the tip's items: (head polygons, extra lines).
fn tip(points: &mut Vec<Point>, tip: Tip, size: f32, role: Role) -> Vec<Item> {
    if tip == Tip::None || points.len() < 2 {
        return Vec::new();
    }
    let Some(end) = points.last().copied() else { return Vec::new() };
    // The direction the line arrives from, over the last `size` of it.
    let mut from = end;
    for p in points.iter().rev().skip(1) {
        from = *p;
        if ((p.x - end.x).powi(2) + (p.y - end.y).powi(2)).sqrt() >= size {
            break;
        }
    }
    let (dx, dy) = (end.x - from.x, end.y - from.y);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-3 {
        return Vec::new();
    }
    let (ux, uy) = (dx / len, dy / len);
    let back = match tip {
        Tip::Arrow => size,
        Tip::Circle => size * 0.8,
        _ => size * 0.5,
    };
    let base = pt(end.x - ux * back, end.y - uy * back);
    while points.len() > 1 && points.last().is_some_and(|p| (p.x - end.x) * ux + (p.y - end.y) * uy > -back) {
        points.pop();
    }
    points.push(base);
    let (nx, ny) = (-uy, ux);
    match tip {
        Tip::Arrow => {
            let w = size * 0.45;
            vec![Item::Head(Head {
                points: vec![end, pt(base.x + nx * w, base.y + ny * w), pt(base.x - nx * w, base.y - ny * w)],
                role,
            })]
        }
        Tip::Circle => {
            let r = size * 0.4;
            let c = pt(end.x - ux * r, end.y - uy * r);
            let mut ring = Vec::new();
            super::arc(&mut ring, c, r, r, 0.0, std::f32::consts::TAU, 16);
            ring.pop();
            vec![Item::Head(Head { points: ring, role })]
        }
        Tip::Cross => {
            let r = size * 0.4;
            let c = pt(end.x - ux * r, end.y - uy * r);
            let (ax, ay) = ((ux + nx) * r * 0.7, (uy + ny) * r * 0.7);
            let (bx, by) = ((ux - nx) * r * 0.7, (uy - ny) * r * 0.7);
            vec![
                Item::Line(Line { points: vec![pt(c.x - ax, c.y - ay), pt(c.x + ax, c.y + ay)], role, dashed: false }),
                Item::Line(Line { points: vec![pt(c.x - bx, c.y - by), pt(c.x + bx, c.y + by)], role, dashed: false }),
            ]
        }
        Tip::None => Vec::new(),
    }
}

pub fn layout(graph: &Graph, m: &Metrics<'_>) -> Result<Geometry, Error> {
    let fs = m.fs();
    let mut sizes = Sizes { node: Vec::new(), title: Vec::new(), label: Vec::new() };
    for n in &graph.nodes {
        let (tw, th) = m.text_size(&n.label, 1.0);
        let size = n.size.map_or_else(|| node_size(n.outline, tw, th, fs), |(w, h)| (w * fs, h * fs));
        sizes.node.push(size);
    }
    for g in &graph.groups {
        // A region of a state has no title, and takes no room for one.
        sizes.title.push(if g.label.is_empty() { (0.0, 0.0) } else { m.text_size(&g.label, 1.0) });
    }
    for e in &graph.edges {
        let has = e.label.iter().any(|l| !l.is_empty());
        sizes.label.push(has.then(|| {
            let (w, h) = m.text_size(&e.label, 1.0);
            (w + fs * 0.6, h + fs * 0.2)
        }));
    }
    let routes: Vec<_> = graph.edges.iter().map(|e| edge_level(graph, e)).collect();
    let top = layout_level(graph, None, &sizes, &routes, m, 0)?;
    let mut placed = Placed {
        node: vec![None; graph.nodes.len()],
        group: vec![None; graph.groups.len()],
        edges: vec![None; graph.edges.len()],
    };
    place(&top, pt(0.0, 0.0), &sizes, fs, &mut placed, graph);

    let mut items = Vec::new();
    // Subgraphs, outermost first, with their titles.
    let mut order: Vec<usize> = (0..graph.groups.len()).collect();
    order.sort_by_key(|g| ancestors(graph, Some(*g)).len());
    for g in order {
        let (Some(Some(s)), Some(grp)) = (placed.group.get(g), graph.groups.get(g)) else { continue };
        let th = sizes.title.get(g).map_or(0.0, |t| t.1);
        let at = pt(s.x + s.w / 2.0, s.y + fs * 0.8 * 0.6 + th / 2.0);
        items.push(Item::Shape(s.clone()));
        items.push(Item::Text(Text {
            at,
            lines: grp.label.clone(),
            role: Role::Cluster,
            anchor: Anchor::Middle,
            size: 1.0,
            bold: false,
            width: 0.0,
        }));
    }
    // Edges, then their labels, then the nodes over them.
    let shape_of = |e: End| -> Option<Shape> {
        match e {
            End::Node(n) => placed.node.get(n).cloned().flatten(),
            End::Group(g) => placed.group.get(g).cloned().flatten(),
        }
    };
    let mut labels = Vec::new();
    for (ei, e) in graph.edges.iter().enumerate() {
        let (Some(a), Some(b)) = (shape_of(e.from), shape_of(e.to)) else { continue };
        let role = match e.stroke {
            Stroke::Solid | Stroke::Invisible => Role::Edge,
            Stroke::Dotted => Role::Dotted,
            Stroke::Thick => Role::Thick,
        };
        let (mut pts, label_at) = if e.from == e.to {
            // A loop on the node's far side.
            let (r, cy, h) = (a.x + a.w, a.y + a.h / 2.0, a.h);
            let pts = vec![
                pt(r - a.w * 0.1, a.y),
                pt(r + fs * 1.5, a.y - h * 0.3),
                pt(r + fs * 2.0, cy),
                pt(r + fs * 1.5, a.y + h * 1.3),
                pt(r - a.w * 0.1, a.y + h),
            ];
            (pts, Some(pt(r + fs * 2.0, cy)))
        } else {
            let (path, label) = placed.edges.get(ei).cloned().flatten().unwrap_or_default();
            let (ca, cb) = (a.center(), b.center());
            let next = path.first().copied().unwrap_or(cb);
            let prev = path.last().copied().unwrap_or(ca);
            let mut pts = vec![boundary(&a.polygon(), ca, next)];
            pts.extend(path);
            pts.push(boundary(&b.polygon(), cb, prev));
            let label = label.or_else(|| {
                let (p, q) = (pts.first().copied().unwrap_or(ca), pts.last().copied().unwrap_or(cb));
                Some(pt((p.x + q.x) / 2.0, (p.y + q.y) / 2.0))
            });
            (smooth(&pts, graph.dir.horizontal()), label)
        };
        if e.stroke == Stroke::Invisible {
            continue;
        }
        let size = fs * if e.stroke == Stroke::Thick { 0.8 } else { 0.65 };
        let mut heads = tip(&mut pts, e.end, size, role);
        pts.reverse();
        heads.extend(tip(&mut pts, e.start, size, role));
        pts.reverse();
        items.push(Item::Line(Line { points: pts, role, dashed: e.stroke == Stroke::Dotted }));
        items.extend(heads);
        if let (Some(at), Some(Some((w, h)))) = (label_at, sizes.label.get(ei)) {
            labels.push(Item::Shape(Shape {
                x: at.x - w / 2.0,
                y: at.y - h / 2.0,
                w: *w,
                h: *h,
                outline: Outline::Rect { round: 0.0 },
                role: Role::Label,
            }));
            labels.push(Item::Text(Text {
                at,
                lines: e.label.clone(),
                role: Role::Label,
                anchor: Anchor::Middle,
                size: 1.0,
                bold: false,
                width: 0.0,
            }));
        }
    }
    for (k, n) in graph.nodes.iter().enumerate() {
        let Some(Some(s)) = placed.node.get(k) else { continue };
        let at = s.center();
        let at = if n.outline == Outline::Cylinder { pt(at.x, at.y + fs * 0.3) } else { at };
        items.push(Item::Shape(s.clone()));
        if n.outline == Outline::Bullseye {
            let (w, h) = (s.w * 0.6, s.h * 0.6);
            let (x, y) = (at.x - w / 2.0, at.y - h / 2.0);
            items.push(Item::Shape(Shape { x, y, w, h, outline: Outline::Circle, role: Role::Terminal }));
        }
        if n.label.iter().all(String::is_empty) {
            continue;
        }
        items.push(Item::Text(Text {
            at,
            lines: n.label.clone(),
            role: n.role,
            anchor: Anchor::Middle,
            size: 1.0,
            bold: false,
            width: 0.0,
        }));
    }
    items.extend(labels);
    Ok(Geometry { items, ..Geometry::default() })
}
