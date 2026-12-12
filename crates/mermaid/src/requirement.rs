//! Requirement diagrams (`requirementDiagram`) read into a [`Graph`]: `requirement name { id: 1
//! … }` and its kinds, `element name { type: … }`, and relations, `a - satisfies -> b`,
//! `a <- copies - b`.

use std::collections::HashMap;

use super::graph::{Edge, End, Graph, Node, ROOMY_RANK_GAP, Stroke, Table, Tip};
use super::{Error, MAX_EDGES, MAX_NODES, Outline, clip};

/// The kinds of box, and how each is titled.
const KINDS: [(&str, &str); 7] = [
    ("requirement", "Requirement"),
    ("functionalRequirement", "Functional Requirement"),
    ("interfaceRequirement", "Interface Requirement"),
    ("performanceRequirement", "Performance Requirement"),
    ("physicalRequirement", "Physical Requirement"),
    ("designConstraint", "Design Constraint"),
    ("element", "Element"),
];

/// A relation's ends and name, from `a - name -> b` or `a <- name - b`.
fn relation(st: &str) -> Option<(&str, &str, &str)> {
    if let Some((a, rest)) = st.split_once("<-") {
        let (name, b) = rest.split_once(" - ")?;
        return Some((b.trim(), a.trim(), name.trim()));
    }
    let (a, rest) = st.split_once(" - ")?;
    let (name, b) = rest.split_once("->")?;
    Some((a.trim(), b.trim(), name.trim()))
}

pub fn parse(lines: &[(usize, String)]) -> Result<Graph, Error> {
    let mut graph = Graph::new(ROOMY_RANK_GAP);
    let mut ids: HashMap<String, usize> = HashMap::new();
    let mut body: Option<usize> = None;
    let mut relations = Vec::new();
    for (n, t) in lines.iter().filter(|(_, t)| !t.is_empty()).skip(1) {
        if let Some(node) = body {
            if t == "}" {
                body = None;
            } else if let (Some(node), Some((key, value))) = (graph.nodes.get_mut(node), t.split_once(':')) {
                let table = node.table.get_or_insert_with(|| Table { sections: vec![Vec::new()] });
                if let Some(rows) = table.sections.first_mut() {
                    rows.push(vec![clip(key.trim(), 40), clip(value.trim().trim_matches('"'), 120)]);
                }
            }
            continue;
        }
        let word = t.split_whitespace().next().unwrap_or("");
        if let Some((_, title)) = KINDS.iter().find(|(k, _)| *k == word) {
            let name = t.get(word.len()..).unwrap_or("").trim().trim_end_matches('{').trim();
            let id = clip(name.trim_matches('"'), 200);
            if id.is_empty() || !t.ends_with('{') {
                return Err(Error::new(*n, format!("a box is `{word} name {{`")));
            }
            if graph.nodes.len() >= MAX_NODES {
                return Err(Error::new(*n, format!("more than {MAX_NODES} boxes")));
            }
            let label = vec![format!("«{title}»"), id.clone()];
            ids.insert(id.clone(), graph.nodes.len());
            body = Some(graph.nodes.len());
            graph.nodes.push(Node::new(id, label, Outline::Rect { round: 0.0 }, None));
        } else if !word.starts_with("acc") && word != "direction" {
            let r = relation(t).ok_or_else(|| Error::new(*n, "a relation is `a - satisfies -> b`"))?;
            relations.push((*n, r));
        }
    }
    for (n, (a, b, name)) in relations {
        let end = |id: &str| {
            ids.get(id).map(|k| End::Node(*k)).ok_or_else(|| Error::new(n, format!("no box `{}`", clip(id, 40))))
        };
        if graph.edges.len() >= MAX_EDGES {
            return Err(Error::new(n, format!("more than {MAX_EDGES} relations")));
        }
        let label = vec![format!("«{}»", clip(name, 60))];
        let edge = Edge { label, stroke: Stroke::Dotted, end: Tip::Arrow, ..Edge::between(end(a)?, end(b)?) };
        graph.edges.push(edge);
    }
    if graph.nodes.is_empty() {
        return Err(Error::new(1, "the diagram has no requirements"));
    }
    Ok(graph)
}
