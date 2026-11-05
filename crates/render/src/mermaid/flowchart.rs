//! Flowcharts' syntax (`flowchart TD`, `graph LR`): nodes with their shapes, edges with their
//! strokes, heads and labels, chains (`A --> B --> C`, `A & B --> C`) and subgraphs, read into
//! a [`Graph`]. `classDef`, `class`, `style`, `linkStyle` and `click` are read and ignored
//! (the theme colours diagrams).

use std::collections::HashMap;

use super::graph::{Dir, Edge, End, Graph, Group, Node, Stroke, Tip};
use super::{Error, MAX_DEPTH, MAX_EDGES, MAX_GROUPS, MAX_NODES, Outline, label_lines};

struct Parser {
    fc: Graph,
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

pub fn parse(lines: &[(usize, String)]) -> Result<Graph, Error> {
    let mut p = Parser {
        fc: Graph { dir: Dir::TopDown, nodes: Vec::new(), edges: Vec::new(), groups: Vec::new() },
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
    fn finish(self) -> Result<Graph, Error> {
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
