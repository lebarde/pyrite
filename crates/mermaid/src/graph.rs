//! A graph of boxes and lines, the common ground of flowcharts and of state, class and entity
//! diagrams, and laying it out: nodes with their shapes and tables, edges with their strokes,
//! tips and labels, and subgraphs. Laid out in layers ([`super::layered`]); a subgraph is laid
//! out first, then placed as one box in its parent.

use super::layered::{self, LEdge};
pub use super::tips::Tip;
use super::tips::{beside_end, tip};
use super::{Anchor, Error, Geometry, Item, Line, MAX_DEPTH, Metrics, Outline, Point, Role, Shape, Text, pt};

/// In a table, in font sizes: between columns, around a title, around a section's rows, the
/// height of a section without rows.
const COLUMN_GAP: f32 = 1.0;
const TITLE_PAD: f32 = 1.0;
const SECTION_PAD: f32 = 0.5;
const EMPTY_SECTION: f32 = 0.6;
/// Where an end's label sits, in font sizes: back along the line, and to its side.
const END_LABEL_ALONG: f32 = 1.1;
const END_LABEL_SIDE: f32 = 0.5;
/// An end's label's text, as a multiple of the font size.
const END_LABEL_SCALE: f32 = 0.9;

/// Between layers, in font sizes: of a plain graph, and of one whose edges carry a mark and a
/// multiplicity at each end, with a label between them. A layout with labels halves it.
pub const RANK_GAP: f32 = 3.0;
pub const ROOMY_RANK_GAP: f32 = 6.0;

/// A routed edge: its points, and its label's centre.
type Routed = (Vec<Point>, Option<Point>);

/// Which way the layers go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    TopDown,
    BottomUp,
    LeftRight,
    RightLeft,
}

impl Dir {
    /// `TB`, `TD`, `BT`, `LR` or `RL`, in either case.
    pub fn named(name: &str) -> Option<Dir> {
        match name.to_ascii_uppercase().as_str() {
            "TB" | "TD" => Some(Dir::TopDown),
            "BT" => Some(Dir::BottomUp),
            "LR" => Some(Dir::LeftRight),
            "RL" => Some(Dir::RightLeft),
            _ => None,
        }
    }

    pub fn horizontal(self) -> bool {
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
    /// Rows under its label, which is then its title.
    pub table: Option<Table>,
}

/// What a box holds under its title: a class's attributes and methods, an entity's attributes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// Sections ruled off from each other; each holds rows of cells, aligned in columns.
    pub sections: Vec<Vec<Vec<String>>>,
}

impl Node {
    /// A node sized by its label, in `group`.
    pub fn new(id: String, label: Vec<String>, outline: Outline, group: Option<usize>) -> Node {
        Node { id, label, outline, group, role: Role::Node, size: None, table: None }
    }

    /// A note: a plain box in the notes' colours.
    pub fn note(id: String, label: Vec<String>, group: Option<usize>) -> Node {
        Node { role: Role::Note, ..Node::new(id, label, Outline::Rect { round: 0.0 }, group) }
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
    /// Written beside the line near each end: a multiplicity.
    pub start_label: Option<String>,
    pub end_label: Option<String>,
}

impl Edge {
    /// A plain solid line.
    pub fn between(from: End, to: End) -> Edge {
        Edge {
            from,
            to,
            label: Vec::new(),
            stroke: Stroke::Solid,
            start: Tip::None,
            end: Tip::None,
            start_label: None,
            end_label: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub label: Vec<String>,
    pub parent: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
/// What flowcharts, state, class, ER, requirement and C4 diagrams all are: boxes joined by lines,
/// laid out in layers.
pub struct Graph {
    /// Which way the layers go.
    pub dir: Dir,
    /// Between layers, in font sizes (see [`Graph::new`]).
    pub rank_gap: f32,
    /// The boxes.
    pub nodes: Vec<Node>,
    /// The lines between them.
    pub edges: Vec<Edge>,
    /// The subgraphs.
    pub groups: Vec<Group>,
}

impl Graph {
    /// An empty graph flowing top-down. `rank_gap`: `RANK_GAP`, or `ROOMY_RANK_GAP` when edges
    /// carry marks at their ends.
    pub fn new(rank_gap: f32) -> Graph {
        Graph { dir: Dir::TopDown, rank_gap, nodes: Vec::new(), edges: Vec::new(), groups: Vec::new() }
    }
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
    let out = layered::layout(&boxes, &ledges, graph.dir, fs * 2.6, fs * graph.rank_gap, fs * 0.8)
        .map_err(|e| Error::new(1, e))?;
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
    edges: Vec<Option<Routed>>,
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

/// A table's columns' widths, and the widest row's width.
fn columns(table: &Table, m: &Metrics<'_>) -> (Vec<f32>, f32) {
    let mut widths: Vec<f32> = Vec::new();
    for cells in table.sections.iter().flatten() {
        for (k, cell) in cells.iter().enumerate() {
            if widths.len() <= k {
                widths.resize(k.saturating_add(1), 0.0);
            }
            let w = m.text_size(std::slice::from_ref(cell), 1.0).0;
            if let Some(slot) = widths.get_mut(k) {
                *slot = slot.max(w);
            }
        }
    }
    let used = widths.iter().filter(|w| **w > 0.0).count();
    let gaps = used.saturating_sub(1) as f32 * m.fs() * COLUMN_GAP;
    let total = widths.iter().sum::<f32>() + gaps;
    (widths, total)
}

/// A section's height: its rows, or a sliver when it has none.
fn section_height(rows: usize, m: &Metrics<'_>) -> f32 {
    if rows == 0 { m.fs() * EMPTY_SECTION } else { rows as f32 * m.line_h() + m.fs() * SECTION_PAD }
}

/// The size of a box holding `table` under its title of size `title`.
fn table_size(table: &Table, title: (f32, f32), m: &Metrics<'_>) -> (f32, f32) {
    let fs = m.fs();
    let (_, rows_w) = columns(table, m);
    let body: f32 = table.sections.iter().map(|s| section_height(s.len(), m)).sum();
    (title.0.max(rows_w) + 2.0 * fs, title.1 + fs * TITLE_PAD + body)
}

/// A table's title, rules and cells, in its box `s`.
fn table_items(table: &Table, title: &[String], s: &Shape, m: &Metrics<'_>, out: &mut Vec<Item>) {
    let fs = m.fs();
    let th = m.text_size(title, 1.0).1;
    let text = |at, lines: Vec<String>, anchor, bold| {
        Item::Text(Text { at, lines, role: Role::Node, anchor, size: 1.0, bold, width: 0.0 })
    };
    out.push(text(pt(s.x + s.w / 2.0, s.y + fs * TITLE_PAD / 2.0 + th / 2.0), title.to_vec(), Anchor::Middle, true));
    let (widths, _) = columns(table, m);
    let mut y = s.y + th + fs * TITLE_PAD;
    for section in &table.sections {
        out.push(Item::Line(Line { points: vec![pt(s.x, y), pt(s.x + s.w, y)], role: Role::Node, dashed: false }));
        let mut row_y = y + fs * SECTION_PAD / 2.0 + m.line_h() / 2.0;
        for cells in section {
            let mut x = s.x + fs;
            for (cell, w) in cells.iter().zip(&widths) {
                if !cell.is_empty() {
                    out.push(text(pt(x, row_y), vec![cell.clone()], Anchor::Start, false));
                }
                if *w > 0.0 {
                    x += w + fs * COLUMN_GAP;
                }
            }
            row_y += m.line_h();
        }
        y += section_height(section.len(), m);
    }
}

/// A node over the edges: its shape and what it writes.
fn node_items(n: &Node, s: &Shape, m: &Metrics<'_>, out: &mut Vec<Item>) {
    let fs = m.fs();
    let at = s.center();
    let at = if n.outline == Outline::Cylinder { pt(at.x, at.y + fs * 0.3) } else { at };
    out.push(Item::Shape(s.clone()));
    if n.outline == Outline::Bullseye {
        let (w, h) = (s.w * 0.6, s.h * 0.6);
        let (x, y) = (at.x - w / 2.0, at.y - h / 2.0);
        out.push(Item::Shape(Shape { x, y, w, h, outline: Outline::Circle, role: Role::Terminal }));
    }
    if let Some(table) = &n.table {
        table_items(table, &n.label, s, m, out);
    } else if !n.label.iter().all(String::is_empty) {
        out.push(Item::Text(Text {
            at,
            lines: n.label.clone(),
            role: n.role,
            anchor: Anchor::Middle,
            size: 1.0,
            bold: false,
            width: 0.0,
        }));
    }
}

/// A subgraph: its box and its title.
fn group_items(g: &Group, s: &Shape, title_h: f32, fs: f32, out: &mut Vec<Item>) {
    out.push(Item::Shape(s.clone()));
    out.push(Item::Text(Text {
        at: pt(s.x + s.w / 2.0, s.y + fs * 0.8 * 0.6 + title_h / 2.0),
        lines: g.label.clone(),
        role: Role::Cluster,
        anchor: Anchor::Middle,
        size: 1.0,
        bold: false,
        width: 0.0,
    }));
}

/// An edge's points from box to box, and its label's place: a loop on a node's far side, or
/// the routed path cut at both boxes.
fn edge_path(graph: &Graph, a: &Shape, b: &Shape, same: bool, routed: Option<&Routed>, fs: f32) -> Routed {
    if same {
        let (r, cy, h) = (a.x + a.w, a.y + a.h / 2.0, a.h);
        let pts = vec![
            pt(r - a.w * 0.1, a.y),
            pt(r + fs * 1.5, a.y - h * 0.3),
            pt(r + fs * 2.0, cy),
            pt(r + fs * 1.5, a.y + h * 1.3),
            pt(r - a.w * 0.1, a.y + h),
        ];
        return (pts, Some(pt(r + fs * 2.0, cy)));
    }
    let (path, label) = routed.cloned().unwrap_or_default();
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
}

/// An end's label (a multiplicity), beside the line near that end.
fn end_label(text: &Option<String>, pts: &[Point], m: &Metrics<'_>, out: &mut Vec<Item>) {
    let Some(text) = text else { return };
    let fs = m.fs();
    // Centred on its point: half its width keeps a long one off the line.
    let half = m.text_size(std::slice::from_ref(text), END_LABEL_SCALE).0 / 2.0;
    let Some(at) = beside_end(pts, fs * END_LABEL_ALONG, fs * END_LABEL_SIDE + half) else { return };
    out.push(Item::Text(Text {
        at,
        lines: vec![text.clone()],
        role: Role::Label,
        anchor: Anchor::Middle,
        size: END_LABEL_SCALE,
        bold: false,
        width: 0.0,
    }));
}

/// An edge's label: a box that hides the line behind it, and its text.
fn label_items(lines: &[String], at: Point, (w, h): (f32, f32), out: &mut Vec<Item>) {
    out.push(Item::Shape(Shape {
        x: at.x - w / 2.0,
        y: at.y - h / 2.0,
        w,
        h,
        outline: Outline::Rect { round: 0.0 },
        role: Role::Label,
    }));
    out.push(Item::Text(Text {
        at,
        lines: lines.to_vec(),
        role: Role::Label,
        anchor: Anchor::Middle,
        size: 1.0,
        bold: false,
        width: 0.0,
    }));
}

/// An edge: its line and tips in `items`, what is written at its ends in `ends`, painted later.
fn edge_items(e: &Edge, mut pts: Vec<Point>, m: &Metrics<'_>, items: &mut Vec<Item>, ends: &mut Vec<Item>) {
    let role = match e.stroke {
        Stroke::Solid | Stroke::Invisible => Role::Edge,
        Stroke::Dotted => Role::Dotted,
        Stroke::Thick => Role::Thick,
    };
    end_label(&e.end_label, &pts, m, ends);
    let size = m.fs() * if e.stroke == Stroke::Thick { 0.8 } else { 0.65 };
    let mut heads = tip(&mut pts, e.end, size, role);
    pts.reverse();
    end_label(&e.start_label, &pts, m, ends);
    heads.extend(tip(&mut pts, e.start, size, role));
    pts.reverse();
    items.push(Item::Line(Line { points: pts, role, dashed: e.stroke == Stroke::Dotted }));
    items.extend(heads);
}

pub fn layout(graph: &Graph, m: &Metrics<'_>) -> Result<Geometry, Error> {
    let fs = m.fs();
    let mut sizes = Sizes { node: Vec::new(), title: Vec::new(), label: Vec::new() };
    for n in &graph.nodes {
        let (tw, th) = m.text_size(&n.label, 1.0);
        let size = match (&n.table, n.size) {
            (Some(table), _) => table_size(table, (tw, th), m),
            (None, Some((w, h))) => (w * fs, h * fs),
            (None, None) => node_size(n.outline, tw, th, fs),
        };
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
    for k in order {
        let (Some(Some(s)), Some(g)) = (placed.group.get(k), graph.groups.get(k)) else { continue };
        group_items(g, s, sizes.title.get(k).map_or(0.0, |t| t.1), fs, &mut items);
    }
    // Edges, then their labels, then the nodes over them.
    let shape_of = |e: End| -> Option<Shape> {
        match e {
            End::Node(n) => placed.node.get(n).cloned().flatten(),
            End::Group(g) => placed.group.get(g).cloned().flatten(),
        }
    };
    let (mut labels, mut ends) = (Vec::new(), Vec::new());
    for (ei, e) in graph.edges.iter().enumerate() {
        let (Some(a), Some(b)) = (shape_of(e.from), shape_of(e.to)) else { continue };
        let routed = placed.edges.get(ei).and_then(Option::as_ref);
        let (pts, label_at) = edge_path(graph, &a, &b, e.from == e.to, routed, fs);
        if e.stroke == Stroke::Invisible {
            continue;
        }
        edge_items(e, pts, m, &mut items, &mut ends);
        if let (Some(at), Some(Some(size))) = (label_at, sizes.label.get(ei)) {
            label_items(&e.label, at, *size, &mut labels);
        }
    }
    for (k, n) in graph.nodes.iter().enumerate() {
        if let Some(Some(s)) = placed.node.get(k) {
            node_items(n, s, m, &mut items);
        }
    }
    items.extend(labels);
    // Last: a label's box must not hide a multiplicity.
    items.extend(ends);
    Ok(Geometry { items, ..Geometry::default() })
}
