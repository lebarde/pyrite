//! Flowcharts (`flowchart TD`, `graph LR`): nodes with their shapes, edges with their
//! strokes, heads and labels, chains (`A --> B --> C`, `A & B --> C`) and subgraphs.
//! `classDef`, `class`, `style`, `linkStyle` and `click` are read and ignored (the theme
//! colours diagrams). Laid out in layers ([`super::layered`]); a subgraph is laid out first,
//! then placed as one box in its parent.

use std::collections::HashMap;

use super::layered::{self, LEdge};
use super::{
    Anchor, Error, Geometry, Head, Item, Line, MAX_DEPTH, MAX_EDGES, MAX_GROUPS, MAX_NODES, Metrics, Outline, Point,
    Role, Shape, Text, label_lines, pt,
};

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
pub struct Flowchart {
    pub dir: Dir,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub groups: Vec<Group>,
}

// ---------------------------------------------------------------------------------------------
// Parsing

struct Parser {
    fc: Flowchart,
    ids: HashMap<String, usize>,
    /// Ends as parsed, by node index (subgraph ids are resolved at the end).
    raw_edges: Vec<(usize, usize, Edge)>,
    /// Nodes given a shape or a label (not only named by an edge).
    defined: Vec<bool>,
    stack: Vec<usize>,
    line: usize,
}

fn err<T>(line: usize, m: impl Into<String>) -> Result<T, Error> {
    Err(Error::new(line, m))
}

fn is_id_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The statements of a line: split at `;` outside quotes and brackets.
fn statements(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quote, mut depth) = (false, 0i32);
    for c in line.chars() {
        match c {
            '"' => quote = !quote,
            '[' | '(' | '{' if !quote => depth = depth.saturating_add(1),
            ']' | ')' | '}' if !quote => depth = depth.saturating_sub(1),
            ';' if !quote && depth <= 0 => {
                out.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out.push(cur);
    out.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

pub fn parse(lines: &[(usize, String)]) -> Result<Flowchart, Error> {
    let mut p = Parser {
        fc: Flowchart { dir: Dir::TopDown, nodes: Vec::new(), edges: Vec::new(), groups: Vec::new() },
        ids: HashMap::new(),
        raw_edges: Vec::new(),
        defined: Vec::new(),
        stack: Vec::new(),
        line: 1,
    };
    let mut header = true;
    for (n, text) in lines {
        p.line = *n;
        if text.is_empty() {
            continue;
        }
        for st in statements(text) {
            if header {
                header = false;
                let mut words = st.split_whitespace();
                words.next();
                p.fc.dir = match words.next().map(str::to_ascii_uppercase).as_deref() {
                    None | Some("TB" | "TD") => Dir::TopDown,
                    Some("BT") => Dir::BottomUp,
                    Some("LR") => Dir::LeftRight,
                    Some("RL") => Dir::RightLeft,
                    Some(d) => {
                        return err(
                            p.line,
                            format!("unknown direction `{}` (TB, TD, BT, LR or RL)", super::clip(d, 20)),
                        );
                    }
                };
                continue;
            }
            p.statement(&st)?;
        }
    }
    if let Some(g) = p.stack.last().and_then(|g| p.fc.groups.get(*g)) {
        return err(p.line, format!("the subgraph `{}` has no `end`", g.id));
    }
    p.finish()
}

impl Parser {
    fn statement(&mut self, st: &str) -> Result<(), Error> {
        let first = st.split_whitespace().next().unwrap_or("");
        match first {
            "end" if st == "end" => {
                if self.stack.pop().is_none() {
                    return err(self.line, "`end` without a `subgraph`");
                }
                Ok(())
            }
            "subgraph" => self.subgraph(st.get("subgraph".len()..).unwrap_or("").trim()),
            // Styling and interaction: the theme colours diagrams, clicks do nothing.
            "classDef" | "class" | "style" | "linkStyle" | "click" | "direction" | "accTitle" | "accDescr"
            | "accTitle:" | "accDescr:" => Ok(()),
            _ => self.chain(st),
        }
    }

    fn subgraph(&mut self, rest: &str) -> Result<(), Error> {
        if self.fc.groups.len() >= MAX_GROUPS {
            return err(self.line, format!("more than {MAX_GROUPS} subgraphs"));
        }
        if self.stack.len() >= MAX_DEPTH {
            return err(self.line, format!("subgraphs nest deeper than {MAX_DEPTH}"));
        }
        let (id, label) = match rest.find('[') {
            Some(k) if rest.ends_with(']') => {
                let id = rest.get(..k).unwrap_or("").trim();
                let inner = rest.get(k.saturating_add(1)..rest.len().saturating_sub(1)).unwrap_or("");
                (id.to_string(), label_lines(inner))
            }
            _ => {
                let id = rest.trim_matches('"').to_string();
                (id.clone(), label_lines(rest))
            }
        };
        let id = if id.is_empty() { format!("subgraph{}", self.fc.groups.len()) } else { id };
        let parent = self.stack.last().copied();
        self.fc.groups.push(Group { id, label, parent });
        self.stack.push(self.fc.groups.len().saturating_sub(1));
        Ok(())
    }

    /// `A & B --> C -- text --> D`…
    fn chain(&mut self, st: &str) -> Result<(), Error> {
        let s: Vec<char> = st.chars().collect();
        let mut i = 0usize;
        let mut left = self.node_list(&s, &mut i)?;
        loop {
            skip_ws(&s, &mut i);
            if i >= s.len() {
                return Ok(());
            }
            let edge = self.link(&s, &mut i)?;
            let right = self.node_list(&s, &mut i)?;
            for a in &left {
                for b in &right {
                    if self.raw_edges.len() >= MAX_EDGES {
                        return err(self.line, format!("more than {MAX_EDGES} edges"));
                    }
                    self.raw_edges.push((*a, *b, edge.clone()));
                }
            }
            left = right;
        }
    }

    fn node_list(&mut self, s: &[char], i: &mut usize) -> Result<Vec<usize>, Error> {
        let mut out = vec![self.node(s, i)?];
        loop {
            let mut j = *i;
            skip_ws(s, &mut j);
            if s.get(j) != Some(&'&') {
                return Ok(out);
            }
            *i = j.saturating_add(1);
            if out.len() >= MAX_NODES {
                return err(self.line, format!("more than {MAX_NODES} nodes"));
            }
            out.push(self.node(s, i)?);
        }
    }

    fn node(&mut self, s: &[char], i: &mut usize) -> Result<usize, Error> {
        skip_ws(s, i);
        let start = *i;
        while s.get(*i).is_some_and(|c| is_id_char(*c)) {
            *i = i.saturating_add(1);
        }
        if *i == start {
            let found: String = s.iter().skip(start).take(12).collect();
            return err(
                self.line,
                if found.is_empty() {
                    "a node is missing here".to_string()
                } else {
                    format!("expected a node, found `{found}`")
                },
            );
        }
        let id: String = s.iter().skip(start).take(i.saturating_sub(start)).collect();
        // `:::className`
        if starts_at(s, *i, ":::") {
            *i = i.saturating_add(3);
            while s.get(*i).is_some_and(|c| is_id_char(*c) || *c == '-') {
                *i = i.saturating_add(1);
            }
        }
        let shape = self.shape(s, i)?;
        let k = match self.ids.get(&id) {
            Some(k) => *k,
            None => {
                if self.fc.nodes.len() >= MAX_NODES {
                    return err(self.line, format!("more than {MAX_NODES} nodes"));
                }
                self.fc.nodes.push(Node {
                    id: id.clone(),
                    label: vec![id.clone()],
                    outline: Outline::Rect { round: 0.0 },
                    group: None,
                });
                self.defined.push(false);
                self.ids.insert(id, self.fc.nodes.len().saturating_sub(1));
                self.fc.nodes.len().saturating_sub(1)
            }
        };
        let group = self.stack.last().copied();
        if let Some(n) = self.fc.nodes.get_mut(k) {
            if n.group.is_none() {
                n.group = group;
            }
            if let Some((outline, label)) = shape {
                n.outline = outline;
                n.label = label;
                if let Some(d) = self.defined.get_mut(k) {
                    *d = true;
                }
            }
        }
        // `:::className` after the shape.
        if starts_at(s, *i, ":::") {
            *i = i.saturating_add(3);
            while s.get(*i).is_some_and(|c| is_id_char(*c) || *c == '-') {
                *i = i.saturating_add(1);
            }
        }
        Ok(k)
    }

    /// A shape right after a node's id: its outline and label.
    fn shape(&self, s: &[char], i: &mut usize) -> Result<Option<(Outline, Vec<String>)>, Error> {
        const OPENERS: &[(&str, &[(&str, Outline)])] = &[
            ("(((", &[(")))", Outline::DoubleCircle)]),
            ("((", &[("))", Outline::Circle)]),
            ("([", &[("])", Outline::Stadium)]),
            ("(", &[(")", Outline::Rect { round: 0.5 })]),
            ("[[", &[("]]", Outline::Subroutine)]),
            ("[(", &[(")]", Outline::Cylinder)]),
            ("[/", &[("/]", Outline::Lean { right: true }), ("\\]", Outline::Trapezoid { top: false })]),
            ("[\\", &[("\\]", Outline::Lean { right: false }), ("/]", Outline::Trapezoid { top: true })]),
            ("[", &[("]", Outline::Rect { round: 0.0 })]),
            ("{{", &[("}}", Outline::Hexagon)]),
            ("{", &[("}", Outline::Diamond)]),
            (">", &[("]", Outline::Flag)]),
        ];
        let Some((open, closers)) = OPENERS.iter().find(|(o, _)| starts_at(s, *i, o)) else { return Ok(None) };
        let text_start = i.saturating_add(open.chars().count());
        let mut j = text_start;
        // A quoted label may hold the closing brackets.
        let mut k = j;
        skip_ws(s, &mut k);
        if s.get(k) == Some(&'"') {
            k = k.saturating_add(1);
            while s.get(k).is_some_and(|c| *c != '"') {
                k = k.saturating_add(1);
            }
            if k >= s.len() {
                return err(self.line, "a quoted label has no closing `\"`");
            }
            j = k.saturating_add(1);
        }
        while j < s.len() {
            for (close, outline) in closers.iter() {
                if starts_at(s, j, close) {
                    let raw: String = s.iter().skip(text_start).take(j.saturating_sub(text_start)).collect();
                    *i = j.saturating_add(close.chars().count());
                    return Ok(Some((*outline, label_lines(&raw))));
                }
            }
            j = j.saturating_add(1);
        }
        let want = closers.first().map_or("", |c| c.0);
        err(self.line, format!("`{open}` is not closed by `{want}`"))
    }

    /// A link: `-->`, `---`, `-.->`, `==>`, `--o`, `--x`, `<-->`, `~~~`, `-- text -->`,
    /// `-->|text|`.
    fn link(&self, s: &[char], i: &mut usize) -> Result<Edge, Error> {
        skip_ws(s, i);
        let at = *i;
        let mut e = Edge {
            from: End::Node(0),
            to: End::Node(0),
            label: Vec::new(),
            stroke: Stroke::Solid,
            start: Tip::None,
            end: Tip::None,
        };
        // Invisible: `~~~`.
        let tildes = s.iter().skip(at).take_while(|c| **c == '~').count();
        if tildes >= 3 {
            *i = at.saturating_add(tildes);
            e.stroke = Stroke::Invisible;
            self.pipe_label(s, i, &mut e)?;
            return Ok(e);
        }
        let body_char = |c: Option<&char>| c.is_some_and(|c| matches!(c, '-' | '=' | '.'));
        let mut j = at;
        match s.get(j) {
            Some('<') => {
                e.start = Tip::Arrow;
                j = j.saturating_add(1);
            }
            Some('o') if body_char(s.get(j.saturating_add(1))) && body_char(s.get(j.saturating_add(2))) => {
                e.start = Tip::Circle;
                j = j.saturating_add(1);
            }
            Some('x') if body_char(s.get(j.saturating_add(1))) && body_char(s.get(j.saturating_add(2))) => {
                e.start = Tip::Cross;
                j = j.saturating_add(1);
            }
            _ => {}
        }
        let body_start = j;
        while body_char(s.get(j)) {
            j = j.saturating_add(1);
        }
        let body: String = s.iter().skip(body_start).take(j.saturating_sub(body_start)).collect();
        if body.len() < 2 {
            let found: String = s.iter().skip(at).take(12).collect();
            return err(self.line, format!("expected a link such as `-->`, found `{found}`"));
        }
        e.stroke = stroke_of(&body);
        let tip = tip_at(s, j);
        // `-- text -->`, `-. text .->`, `== text ==>`: the opening has no head and is followed
        // by text.
        let open_form = matches!(body.as_str(), "--" | "-." | "==") && tip == Tip::None;
        if open_form && s.get(j) != Some(&'|') {
            let closing = match body.as_str() {
                "==" => "==",
                "-." => ".-",
                _ => "--",
            };
            let mut k = j;
            while k < s.len() && !starts_at(s, k, closing) {
                k = k.saturating_add(1);
            }
            if k >= s.len() {
                return err(self.line, format!("the link's text has no closing `{closing}`…"));
            }
            let raw: String = s.iter().skip(j).take(k.saturating_sub(j)).collect();
            e.label = label_lines(&raw);
            let mut m = k;
            while body_char(s.get(m)) {
                m = m.saturating_add(1);
            }
            let close_body: String = s.iter().skip(k).take(m.saturating_sub(k)).collect();
            if close_body.contains('.') {
                e.stroke = Stroke::Dotted;
            }
            e.end = tip_at(s, m);
            *i = if e.end == Tip::None { m } else { m.saturating_add(1) };
            return Ok(e);
        }
        e.end = tip;
        *i = if tip == Tip::None { j } else { j.saturating_add(1) };
        self.pipe_label(s, i, &mut e)?;
        Ok(e)
    }

    /// `|text|` after a link.
    fn pipe_label(&self, s: &[char], i: &mut usize, e: &mut Edge) -> Result<(), Error> {
        let mut j = *i;
        skip_ws(s, &mut j);
        if s.get(j) != Some(&'|') {
            return Ok(());
        }
        let start = j.saturating_add(1);
        let mut k = start;
        while s.get(k).is_some_and(|c| *c != '|') {
            k = k.saturating_add(1);
        }
        if k >= s.len() {
            return err(self.line, "the link's `|text|` is not closed");
        }
        let raw: String = s.iter().skip(start).take(k.saturating_sub(start)).collect();
        e.label = label_lines(&raw);
        *i = k.saturating_add(1);
        Ok(())
    }

    /// Resolve edges to subgraphs: a name that is a subgraph's and was never given a shape is
    /// the subgraph.
    fn finish(self) -> Result<Flowchart, Error> {
        let Parser { mut fc, raw_edges, defined, .. } = self;
        let group_of: HashMap<&str, usize> = fc.groups.iter().enumerate().map(|(i, g)| (g.id.as_str(), i)).collect();
        let mut keep = vec![true; fc.nodes.len()];
        let mut as_group: Vec<Option<usize>> = vec![None; fc.nodes.len()];
        for (k, n) in fc.nodes.iter().enumerate() {
            if let Some(g) = group_of.get(n.id.as_str())
                && !defined.get(k).copied().unwrap_or(false)
            {
                if let Some(slot) = keep.get_mut(k) {
                    *slot = false;
                }
                if let Some(slot) = as_group.get_mut(k) {
                    *slot = Some(*g);
                }
            }
        }
        let mut new_index = vec![0usize; fc.nodes.len()];
        let mut nodes = Vec::with_capacity(fc.nodes.len());
        for (k, n) in fc.nodes.drain(..).enumerate() {
            if keep.get(k).copied().unwrap_or(true) {
                if let Some(slot) = new_index.get_mut(k) {
                    *slot = nodes.len();
                }
                nodes.push(n);
            }
        }
        fc.nodes = nodes;
        let end = |k: usize| match as_group.get(k).copied().flatten() {
            Some(g) => End::Group(g),
            None => End::Node(new_index.get(k).copied().unwrap_or(0)),
        };
        for (a, b, mut e) in raw_edges {
            e.from = end(a);
            e.to = end(b);
            fc.edges.push(e);
        }
        Ok(fc)
    }
}

fn skip_ws(s: &[char], i: &mut usize) {
    while s.get(*i).is_some_and(|c| c.is_whitespace()) {
        *i = i.saturating_add(1);
    }
}

fn starts_at(s: &[char], i: usize, pat: &str) -> bool {
    pat.chars().enumerate().all(|(k, c)| s.get(i.saturating_add(k)) == Some(&c))
}

fn stroke_of(body: &str) -> Stroke {
    if body.contains('=') {
        Stroke::Thick
    } else if body.contains('.') {
        Stroke::Dotted
    } else {
        Stroke::Solid
    }
}

fn tip_at(s: &[char], j: usize) -> Tip {
    match s.get(j) {
        Some('>') => Tip::Arrow,
        Some('o') => Tip::Circle,
        Some('x') => Tip::Cross,
        _ => Tip::None,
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
fn ancestors(fc: &Flowchart, mut g: Option<usize>) -> Vec<usize> {
    let mut out = Vec::new();
    while let Some(k) = g {
        if out.len() > MAX_DEPTH || out.contains(&k) {
            break;
        }
        out.push(k);
        g = fc.groups.get(k).and_then(|x| x.parent);
    }
    out.reverse();
    out
}

/// The path of levels to an end: the groups that hold it, then the end itself.
fn path_of(fc: &Flowchart, e: End) -> (Vec<usize>, Member) {
    match e {
        End::Node(n) => (ancestors(fc, fc.nodes.get(n).and_then(|x| x.group)), Member::Node(n)),
        End::Group(g) => (ancestors(fc, fc.groups.get(g).and_then(|x| x.parent)), Member::Group(g)),
    }
}

/// The level an edge is routed at and the members it joins there; `None` when both ends are
/// the same member (or one holds the other).
fn edge_level(fc: &Flowchart, e: &Edge) -> Option<(Option<usize>, Member, Member)> {
    let (pa, ma) = path_of(fc, e.from);
    let (pb, mb) = path_of(fc, e.to);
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
    fc: &Flowchart,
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
    for (k, g) in fc.groups.iter().enumerate() {
        if g.parent == group && Some(k) != group && depth < MAX_DEPTH {
            let inner = layout_level(fc, Some(k), sizes, routes, m, depth.saturating_add(1))?;
            let (tw, th) = sizes.title.get(k).copied().unwrap_or((0.0, 0.0));
            let pad = fs * 0.8;
            let w = inner.w.max(tw + 2.0 * pad) + 2.0 * pad;
            let h = inner.h + th + 2.0 * pad + fs * 0.3;
            members.push(Member::Group(k));
            boxes.push((w, h));
            subs.push((k, inner));
        }
    }
    for (k, n) in fc.nodes.iter().enumerate() {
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
    let out = layered::layout(&boxes, &ledges, fc.dir, fs * 2.6, fs * 3.0, fs * 0.8).map_err(|e| Error::new(1, e))?;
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

fn place(level: &Level, origin: Point, sizes: &Sizes, fs: f32, out: &mut Placed, fc: &Flowchart) {
    for (mem, c) in &level.members {
        let c = pt(origin.x + c.x, origin.y + c.y);
        match mem {
            Member::Node(n) => {
                let (w, h) = sizes.node.get(*n).copied().unwrap_or((fs, fs));
                let outline = match fc.nodes.get(*n).map_or(Outline::Rect { round: 0.0 }, |x| x.outline) {
                    // `( )`: corners rounded by half the font size.
                    Outline::Rect { round } => Outline::Rect { round: round * fs },
                    o => o,
                };
                if let Some(slot) = out.node.get_mut(*n) {
                    *slot = Some(Shape { x: c.x - w / 2.0, y: c.y - h / 2.0, w, h, outline, role: Role::Node });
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
                place(inner, inner_origin, sizes, fs, out, fc);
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

pub fn layout(fc: &Flowchart, m: &Metrics<'_>) -> Result<Geometry, Error> {
    let fs = m.fs();
    let mut sizes = Sizes { node: Vec::new(), title: Vec::new(), label: Vec::new() };
    for n in &fc.nodes {
        let (tw, th) = m.text_size(&n.label, 1.0);
        sizes.node.push(node_size(n.outline, tw, th, fs));
    }
    for g in &fc.groups {
        sizes.title.push(m.text_size(&g.label, 1.0));
    }
    for e in &fc.edges {
        let has = e.label.iter().any(|l| !l.is_empty());
        sizes.label.push(has.then(|| {
            let (w, h) = m.text_size(&e.label, 1.0);
            (w + fs * 0.6, h + fs * 0.2)
        }));
    }
    let routes: Vec<_> = fc.edges.iter().map(|e| edge_level(fc, e)).collect();
    let top = layout_level(fc, None, &sizes, &routes, m, 0)?;
    let mut placed = Placed {
        node: vec![None; fc.nodes.len()],
        group: vec![None; fc.groups.len()],
        edges: vec![None; fc.edges.len()],
    };
    place(&top, pt(0.0, 0.0), &sizes, fs, &mut placed, fc);

    let mut items = Vec::new();
    // Subgraphs, outermost first, with their titles.
    let mut order: Vec<usize> = (0..fc.groups.len()).collect();
    order.sort_by_key(|g| ancestors(fc, Some(*g)).len());
    for g in order {
        let (Some(Some(s)), Some(grp)) = (placed.group.get(g), fc.groups.get(g)) else { continue };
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
    for (ei, e) in fc.edges.iter().enumerate() {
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
            (smooth(&pts, fc.dir.horizontal()), label)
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
    for (k, n) in fc.nodes.iter().enumerate() {
        let Some(Some(s)) = placed.node.get(k) else { continue };
        let at = s.center();
        let at = if n.outline == Outline::Cylinder { pt(at.x, at.y + fs * 0.3) } else { at };
        items.push(Item::Shape(s.clone()));
        items.push(Item::Text(Text {
            at,
            lines: n.label.clone(),
            role: Role::Node,
            anchor: Anchor::Middle,
            size: 1.0,
            bold: false,
            width: 0.0,
        }));
    }
    items.extend(labels);
    Ok(Geometry { items, ..Geometry::default() })
}
