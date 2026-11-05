//! State diagrams (`stateDiagram-v2`) read into a [`Graph`]: states and their descriptions,
//! transitions, `[*]` as the start and the end of the scope it is written in, composite states
//! (`state A { … }`) with regions (`--`), `<<choice>>`, `<<fork>>` and `<<join>>`, and notes.
//!
//! A composite state is a subgraph, and each of its regions a subgraph without a title
//! (Mermaid divides them by a dashed line). A note is a node joined to its state by a dotted
//! line, wherever the layers put it: `right of` and `left of` are read and not followed.

use std::collections::{HashMap, HashSet};

use super::graph::{Dir, Edge, End, Graph, Group, Node, Stroke, Tip};
use super::{Error, MAX_DEPTH, MAX_EDGES, MAX_GROUPS, MAX_NODES, Outline, Role, clip, label_lines};

/// A state's corners: half the font size.
const STATE: Outline = Outline::Rect { round: 0.5 };
/// How big the marks are, in font sizes: `[*]` as a start, as an end, a choice.
const START_SIZE: f32 = 0.9;
const END_SIZE: f32 = 1.1;
const CHOICE_SIZE: f32 = 1.6;
/// A fork's bar, across the way the diagram flows: its length and its thickness.
const BAR_SIZE: (f32, f32) = (4.0, 0.4);

/// A `state …` declaration.
struct Declaration {
    name: String,
    label: Option<Vec<String>>,
    /// `<<choice>>`, `<<fork>>`, `<<join>>`.
    stereotype: Option<String>,
    /// It ends with `{`: a composite state.
    composite: bool,
}

/// `"Long name" as a {`, `a <<fork>>`, `a {`, `a`.
fn declaration(rest: &str) -> Declaration {
    let (rest, composite) = match rest.strip_suffix('{') {
        Some(r) => (r.trim(), true),
        None => (rest, false),
    };
    let (rest, stereotype) = match rest.split_once("<<") {
        Some((before, after)) => {
            let kind = after.split_once(">>").map_or(after, |k| k.0);
            (before.trim(), Some(kind.trim().to_ascii_lowercase()))
        }
        None => (rest, None),
    };
    if let Some((label, name)) = rest.rsplit_once(" as ") {
        return Declaration { name: name.trim().to_string(), label: Some(label_lines(label)), stereotype, composite };
    }
    Declaration { name: rest.trim().to_string(), label: None, stereotype, composite }
}

/// The names of the composite states: an edge may name one before it is declared.
fn composites(lines: &[(usize, String)]) -> HashSet<String> {
    lines
        .iter()
        .filter_map(|(_, l)| l.strip_prefix("state "))
        .map(|rest| declaration(rest.trim()))
        .filter(|d| d.composite)
        .map(|d| d.name)
        .collect()
}

/// One end of a transition, until every state is known.
#[derive(Clone)]
enum Raw {
    Node(usize),
    Composite(String),
}

struct Parser {
    graph: Graph,
    ids: HashMap<String, usize>,
    composites: HashSet<String>,
    groups: HashMap<String, usize>,
    raw_edges: Vec<(Raw, Raw, Edge)>,
    /// The open composite states and regions, outermost first.
    stack: Vec<usize>,
    /// The state a `note` block being read belongs to, and its lines.
    note: Option<(Raw, Vec<String>)>,
    line: usize,
}

fn err<T>(line: usize, m: impl Into<String>) -> Result<T, Error> {
    Err(Error::new(line, m))
}

pub fn parse(lines: &[(usize, String)]) -> Result<Graph, Error> {
    let mut p = Parser {
        graph: Graph { dir: Dir::TopDown, nodes: Vec::new(), edges: Vec::new(), groups: Vec::new() },
        ids: HashMap::new(),
        composites: composites(lines),
        groups: HashMap::new(),
        raw_edges: Vec::new(),
        stack: Vec::new(),
        note: None,
        line: 1,
    };
    let mut header = true;
    for (n, text) in lines {
        p.line = *n;
        if text.is_empty() {
            continue;
        }
        if std::mem::take(&mut header) {
            continue;
        }
        p.statement(text.trim_end_matches(';').trim())?;
    }
    if p.note.is_some() {
        return err(p.line, "the note has no `end note`");
    }
    if let Some(g) = p.stack.last().and_then(|g| p.graph.groups.get(*g)) {
        return err(p.line, format!("the state `{}` has no `}}`", g.id));
    }
    p.finish()
}

impl Parser {
    fn scope(&self) -> Option<usize> {
        self.stack.last().copied()
    }

    fn statement(&mut self, st: &str) -> Result<(), Error> {
        if self.note.is_some() {
            return self.note_line(st);
        }
        let first = st.split_whitespace().next().unwrap_or("");
        match first {
            "}" => self.close(),
            "--" => self.region(),
            "direction" => {
                if self.stack.is_empty() {
                    self.direction(st.get(first.len()..).unwrap_or("").trim())?;
                }
                Ok(())
            }
            "state" => self.state(st.get(first.len()..).unwrap_or("").trim()),
            "note" => self.note(st.get(first.len()..).unwrap_or("").trim()),
            // Styling and accessibility: the theme colours diagrams.
            "hide" | "scale" | "classDef" | "class" | "style" | "accTitle" | "accTitle:" | "accDescr" | "accDescr:" => {
                Ok(())
            }
            _ if st.contains("-->") => self.transition(st),
            _ => self.description(st),
        }
    }

    fn direction(&mut self, d: &str) -> Result<(), Error> {
        self.graph.dir = match d.to_ascii_uppercase().as_str() {
            "TB" | "TD" => Dir::TopDown,
            "BT" => Dir::BottomUp,
            "LR" => Dir::LeftRight,
            "RL" => Dir::RightLeft,
            _ => return err(self.line, format!("unknown direction `{}` (TB, BT, LR or RL)", clip(d, 20))),
        };
        Ok(())
    }

    /// `}`: the regions of the composite state it closes end with it.
    fn close(&mut self) -> Result<(), Error> {
        while let Some(g) = self.stack.pop() {
            if self.graph.groups.get(g).is_some_and(|g| !g.id.is_empty()) {
                return Ok(());
            }
        }
        err(self.line, "`}` without a composite state")
    }

    fn open_group(&mut self, id: String, label: Vec<String>) -> Result<usize, Error> {
        if self.graph.groups.len() >= MAX_GROUPS {
            return err(self.line, format!("more than {MAX_GROUPS} composite states"));
        }
        if self.stack.len() >= MAX_DEPTH {
            return err(self.line, format!("states nest deeper than {MAX_DEPTH}"));
        }
        let g = self.graph.groups.len();
        self.graph.groups.push(Group { id, label, parent: self.scope() });
        self.stack.push(g);
        Ok(g)
    }

    /// `--`: a new region. The first one takes what the composite state holds so far.
    fn region(&mut self) -> Result<(), Error> {
        let Some(top) = self.scope() else {
            return err(self.line, "`--` outside a composite state");
        };
        if self.graph.groups.get(top).is_some_and(|g| g.id.is_empty()) {
            self.stack.pop();
        } else {
            let first = self.open_group(String::new(), Vec::new())?;
            for n in self.graph.nodes.iter_mut().filter(|n| n.group == Some(top)) {
                n.group = Some(first);
            }
            for (k, g) in self.graph.groups.iter_mut().enumerate() {
                if g.parent == Some(top) && k != first {
                    g.parent = Some(first);
                }
            }
            self.stack.pop();
        }
        self.open_group(String::new(), Vec::new()).map(|_| ())
    }

    fn state(&mut self, rest: &str) -> Result<(), Error> {
        let d = declaration(rest);
        if d.name.is_empty() {
            return err(self.line, "a state needs a name");
        }
        if d.composite {
            let label = d.label.unwrap_or_else(|| vec![d.name.clone()]);
            let g = self.open_group(d.name.clone(), label)?;
            self.groups.insert(d.name, g);
            return Ok(());
        }
        let Raw::Node(n) = self.named(&d.name)? else { return Ok(()) };
        if let Some(node) = self.graph.nodes.get_mut(n) {
            if let Some(label) = d.label {
                node.label = label;
            }
            match d.stereotype.as_deref() {
                Some("choice") => {
                    node.label = Vec::new();
                    node.outline = Outline::Diamond;
                    node.size = Some((CHOICE_SIZE, CHOICE_SIZE));
                }
                Some("fork" | "join") => {
                    node.label = Vec::new();
                    node.outline = Outline::Rect { round: 0.0 };
                    node.role = Role::Terminal;
                    node.size = Some(BAR_SIZE);
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn add_node(&mut self, node: Node) -> Result<usize, Error> {
        if self.graph.nodes.len() >= MAX_NODES {
            return err(self.line, format!("more than {MAX_NODES} states"));
        }
        let n = self.graph.nodes.len();
        self.ids.insert(node.id.clone(), n);
        self.graph.nodes.push(node);
        Ok(n)
    }

    /// A state by its name, made in the current scope the first time it is named.
    fn named(&mut self, name: &str) -> Result<Raw, Error> {
        let name = clip(name.split(":::").next().unwrap_or(name).trim(), 200);
        if self.composites.contains(&name) {
            return Ok(Raw::Composite(name));
        }
        if let Some(n) = self.ids.get(&name) {
            return Ok(Raw::Node(*n));
        }
        let label = vec![name.clone()];
        let node = Node::new(name, label, STATE, self.scope());
        self.add_node(node).map(Raw::Node)
    }

    /// `[*]`: the scope's start or end, or a state.
    fn end(&mut self, name: &str, start: bool) -> Result<Raw, Error> {
        if name != "[*]" {
            return self.named(name);
        }
        let side = if start { "start" } else { "end" };
        let id = format!("[*] {side} {:?}", self.scope());
        if let Some(n) = self.ids.get(&id) {
            return Ok(Raw::Node(*n));
        }
        let mut node = Node::new(id, Vec::new(), if start { Outline::Circle } else { Outline::Bullseye }, self.scope());
        let size = if start { START_SIZE } else { END_SIZE };
        node.size = Some((size, size));
        if start {
            node.role = Role::Terminal;
        }
        self.add_node(node).map(Raw::Node)
    }

    fn join(&mut self, from: Raw, to: Raw, label: Vec<String>, stroke: Stroke, tip: Tip) -> Result<(), Error> {
        if self.raw_edges.len() >= MAX_EDGES {
            return err(self.line, format!("more than {MAX_EDGES} transitions"));
        }
        let edge = Edge { from: End::Node(0), to: End::Node(0), label, stroke, start: Tip::None, end: tip };
        self.raw_edges.push((from, to, edge));
        Ok(())
    }

    /// `a --> b`, `[*] --> a : why`.
    fn transition(&mut self, st: &str) -> Result<(), Error> {
        let Some((from, rest)) = st.split_once("-->") else { return Ok(()) };
        let (to, label) = rest.split_once(':').unwrap_or((rest, ""));
        let (from, to) = (from.trim(), to.trim());
        if from.is_empty() || to.is_empty() {
            return err(self.line, "a transition is `a --> b`");
        }
        let (from, to) = (self.end(from, true)?, self.end(to, false)?);
        let label = if label.trim().is_empty() { Vec::new() } else { label_lines(label) };
        self.join(from, to, label, Stroke::Solid, Tip::Arrow)
    }

    /// `a`, `a : what it is` (several lines add up).
    fn description(&mut self, st: &str) -> Result<(), Error> {
        let (name, text) = st.split_once(':').unwrap_or((st, ""));
        if name.trim().is_empty() {
            return err(self.line, "a state needs a name");
        }
        let text = text.trim();
        match self.named(name)? {
            Raw::Node(n) if !text.is_empty() => {
                if let Some(node) = self.graph.nodes.get_mut(n) {
                    if node.label.first().is_some_and(|l| *l == node.id) {
                        node.label.clear();
                    }
                    node.label.extend(label_lines(text));
                }
            }
            Raw::Composite(name) if !text.is_empty() => {
                if let Some(g) = self.groups.get(&name).and_then(|g| self.graph.groups.get_mut(*g)) {
                    g.label = label_lines(text);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// `right of a : text`, or `left of a` and lines up to `end note`.
    fn note(&mut self, rest: &str) -> Result<(), Error> {
        let (place, text) = rest.split_once(':').unwrap_or((rest, ""));
        let Some(name) = place.strip_prefix("right of").or_else(|| place.strip_prefix("left of")) else {
            return err(self.line, "a note is `note right of state`");
        };
        let state = self.named(name.trim())?;
        if rest.contains(':') {
            return self.add_note(state, label_lines(text));
        }
        self.note = Some((state, Vec::new()));
        Ok(())
    }

    fn note_line(&mut self, st: &str) -> Result<(), Error> {
        if st == "end note" {
            return match self.note.take() {
                Some((state, lines)) => self.add_note(state, lines),
                None => Ok(()),
            };
        }
        if let Some((_, lines)) = &mut self.note {
            lines.extend(label_lines(st));
        }
        Ok(())
    }

    fn add_note(&mut self, state: Raw, label: Vec<String>) -> Result<(), Error> {
        let id = format!("note {}", self.graph.nodes.len());
        let mut node = Node::new(id, label, Outline::Rect { round: 0.0 }, self.scope());
        node.role = Role::Note;
        let n = self.add_node(node)?;
        self.join(state, Raw::Node(n), Vec::new(), Stroke::Dotted, Tip::None)
    }

    /// Bars get their direction and transitions their ends, now both are known.
    fn finish(mut self) -> Result<Graph, Error> {
        if matches!(self.graph.dir, Dir::LeftRight | Dir::RightLeft) {
            for bar in self.graph.nodes.iter_mut().filter(|n| n.size == Some(BAR_SIZE)) {
                bar.size = Some((BAR_SIZE.1, BAR_SIZE.0));
            }
        }
        for (from, to, mut edge) in std::mem::take(&mut self.raw_edges) {
            let (Some(from), Some(to)) = (self.resolve(&from), self.resolve(&to)) else { continue };
            edge.from = from;
            edge.to = to;
            self.graph.edges.push(edge);
        }
        Ok(self.graph)
    }

    fn resolve(&self, raw: &Raw) -> Option<End> {
        match raw {
            Raw::Node(n) => Some(End::Node(*n)),
            Raw::Composite(name) => self.groups.get(name).map(|g| End::Group(*g)),
        }
    }
}
