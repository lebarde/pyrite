//! C4 diagrams (`C4Context`, `C4Container`, `C4Component`, `C4Dynamic`, `C4Deployment`) read
//! into a [`Graph`]: elements, `Person(id, "Name", "Description")`, `System…`, `Container(id,
//! "Name", "Technology", "Description")`, `Component…`; boundaries, `System_Boundary(id,
//! "Name") { … }`; relations, `Rel(a, b, "Label", "Technology")`. A `_Ext` element takes the
//! subgraphs' colours. Laid out by the graph's layers: `Rel_U` and the like only say which way
//! an arrow looks, which Pyrite doesn't follow.

use std::collections::HashMap;

use super::draw::unquote;
use super::graph::{Edge, End, Graph, Group, Node, RANK_GAP, Tip};
use super::{Error, MAX_EDGES, MAX_GROUPS, MAX_NODES, Outline, Role, clip};

/// A description's width, in characters, before it wraps.
const WRAP: usize = 30;
/// The most lines of a description.
const LINES: usize = 5;

/// The arguments between a statement's parentheses, split at commas outside quotes; `$name=…`
/// ones (styling) left out.
fn arguments(st: &str) -> Vec<String> {
    let Some((_, rest)) = st.split_once('(') else { return Vec::new() };
    let inner = rest.rsplit_once(')').map_or(rest, |(a, _)| a);
    let (mut out, mut part, mut quoted) = (Vec::new(), String::new(), false);
    for c in inner.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                part.push(c);
            }
            ',' if !quoted => out.push(std::mem::take(&mut part)),
            _ => part.push(c),
        }
    }
    out.push(part);
    out.iter().map(|p| clip(unquote(p), super::MAX_LABEL_CHARS)).filter(|p| !p.starts_with('$')).collect()
}

/// A description in short lines.
fn wrapped(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in text.split_whitespace() {
        let full = out.last().is_some_and(|l| l.chars().count().saturating_add(word.chars().count()) > WRAP);
        if full && out.len() >= LINES {
            break;
        }
        if full {
            out.push(String::new());
        }
        if let Some(l) = out.last_mut() {
            if !l.is_empty() {
                l.push(' ');
            }
            l.push_str(word);
        }
    }
    out
}

/// An element's kind: its name without `_Ext`, whether it has a technology argument, the shape.
fn element(word: &str) -> Option<(&'static str, bool, Outline, bool)> {
    let (base, external) = word.strip_suffix("_Ext").map_or((word, false), |b| (b, true));
    let round = Outline::Rect { round: 0.2 };
    let (kind, technology, outline) = match base {
        "Person" => ("Person", false, Outline::Rect { round: 0.6 }),
        "System" => ("System", false, round),
        "SystemDb" => ("System", false, Outline::Cylinder),
        "SystemQueue" => ("System", false, Outline::Stadium),
        "Container" => ("Container", true, round),
        "ContainerDb" => ("Container", true, Outline::Cylinder),
        "ContainerQueue" => ("Container", true, Outline::Stadium),
        "Component" => ("Component", true, round),
        "ComponentDb" => ("Component", true, Outline::Cylinder),
        "ComponentQueue" => ("Component", true, Outline::Stadium),
        _ => return None,
    };
    Some((kind, technology, outline, external))
}

/// Whether a word opens a boundary.
fn boundary(word: &str) -> bool {
    word.ends_with("Boundary") || matches!(word, "Node" | "Node_L" | "Node_R" | "Deployment_Node")
}

struct Parser {
    graph: Graph,
    ids: HashMap<String, usize>,
    /// The boundaries open.
    open: Vec<usize>,
    relations: Vec<(usize, String, String, Vec<String>, bool)>,
}

impl Parser {
    fn element(&mut self, word: &str, args: &[String], n: usize) -> Result<(), Error> {
        let Some((kind, technology, outline, external)) = element(word) else { return Ok(()) };
        let mut args = args.iter().map(String::as_str);
        let (id, name) = (args.next().unwrap_or(""), args.next().unwrap_or(""));
        if id.is_empty() {
            return Err(Error::new(n, format!("`{word}` needs an id")));
        }
        if self.graph.nodes.len() >= MAX_NODES {
            return Err(Error::new(n, format!("more than {MAX_NODES} elements")));
        }
        let technique = if technology { args.next().unwrap_or("") } else { "" };
        let tag = if technique.is_empty() { format!("[{kind}]") } else { format!("[{kind}: {technique}]") };
        let mut label = vec![name.to_string(), tag];
        if let Some(d) = args.next().filter(|d| !d.is_empty()) {
            label.extend(wrapped(d));
        }
        self.ids.insert(id.to_string(), self.graph.nodes.len());
        let role = if external { Role::Cluster } else { Role::Node };
        let node = Node { role, ..Node::new(id.to_string(), label, outline, self.open.last().copied()) };
        self.graph.nodes.push(node);
        Ok(())
    }

    fn statement(&mut self, t: &str, n: usize) -> Result<(), Error> {
        if t == "}" {
            self.open.pop();
            return Ok(());
        }
        let word = t.split(['(', ' ']).next().unwrap_or("");
        let args = arguments(t);
        if boundary(word) {
            if self.graph.groups.len() >= MAX_GROUPS || self.open.len() >= super::MAX_DEPTH {
                return Err(Error::new(n, format!("more than {MAX_GROUPS} boundaries, or too deep")));
            }
            let id = args.first().cloned().unwrap_or_default();
            let label = vec![args.get(1).cloned().unwrap_or_else(|| id.clone())];
            let parent = self.open.last().copied();
            self.open.push(self.graph.groups.len());
            self.graph.groups.push(Group { id, label, parent });
        } else if word.starts_with("Rel") || word == "BiRel" {
            let (Some(a), Some(b)) = (args.first(), args.get(1)) else {
                return Err(Error::new(n, "a relation is `Rel(a, b, \"Label\")`"));
            };
            let (a, b) = if word == "Rel_Back" { (b.clone(), a.clone()) } else { (a.clone(), b.clone()) };
            let mut label: Vec<String> = args.iter().skip(2).take(1).cloned().collect();
            label.extend(args.get(3).map(|tech| format!("[{tech}]")));
            self.relations.push((n, a, b, label, word == "BiRel"));
        } else {
            self.element(word, &args, n)?;
        }
        Ok(())
    }
}

pub fn parse(lines: &[(usize, String)]) -> Result<(Graph, Option<String>), Error> {
    let mut p = Parser { graph: Graph::new(RANK_GAP), ids: HashMap::new(), open: Vec::new(), relations: Vec::new() };
    let mut title = None;
    for (n, t) in lines.iter().filter(|(_, t)| !t.is_empty()).skip(1) {
        if let Some(r) = super::draw::after(t, "title") {
            title = Some(clip(r, 200));
        } else if !t.starts_with("Update") && !t.starts_with("acc") {
            p.statement(t, *n)?;
        }
    }
    for (n, a, b, label, both) in std::mem::take(&mut p.relations) {
        let end = |id: &str| {
            p.ids.get(id).map(|k| End::Node(*k)).ok_or_else(|| Error::new(n, format!("no element `{}`", clip(id, 40))))
        };
        if p.graph.edges.len() >= MAX_EDGES {
            return Err(Error::new(n, format!("more than {MAX_EDGES} relations")));
        }
        let start = if both { Tip::Arrow } else { Tip::None };
        let edge = Edge { label, start, end: Tip::Arrow, ..Edge::between(end(&a)?, end(&b)?) };
        p.graph.edges.push(edge);
    }
    if p.graph.nodes.is_empty() {
        return Err(Error::new(1, "the diagram has no elements"));
    }
    Ok((p.graph, title))
}
