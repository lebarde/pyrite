//! Entity-relationship diagrams (`erDiagram`) read into a [`Graph`]: entities with their
//! attributes (`CUSTOMER { string name PK "comment" }`), aliases (`p[Person]`), and relations
//! with crow's feet (`CUSTOMER ||--o{ ORDER : places`); `..` is a non-identifying relation.
//! Cardinalities are read as symbols; Mermaid's words (`one or more`, `to`) are not.

use std::collections::HashMap;

use super::graph::{Dir, Edge, End, Graph, Node, ROOMY_RANK_GAP, Stroke, Table, Tip};
use super::{Error, MAX_EDGES, MAX_NODES, Outline, clip, label_lines, relation_line};

/// The most attributes of an entity shown (the source's lines already bound the total).
const MAX_ATTRIBUTES: usize = 200;

struct Parser {
    graph: Graph,
    ids: HashMap<String, usize>,
    /// The entity whose `{ … }` is being read.
    body: Option<usize>,
    line: usize,
}

fn err<T>(line: usize, m: impl Into<String>) -> Result<T, Error> {
    Err(Error::new(line, m))
}

/// The crow's foot of a cardinality written on the left of the line.
fn left_foot(mark: &str) -> Option<Tip> {
    match mark {
        "||" => Some(Tip::One),
        "|o" => Some(Tip::ZeroOrOne),
        "}|" => Some(Tip::OneOrMore),
        "}o" => Some(Tip::ZeroOrMore),
        _ => None,
    }
}

/// The crow's foot of a cardinality written on the right of the line.
fn right_foot(mark: &str) -> Option<Tip> {
    match mark {
        "||" => Some(Tip::One),
        "o|" => Some(Tip::ZeroOrOne),
        "|{" => Some(Tip::OneOrMore),
        "o{" => Some(Tip::ZeroOrMore),
        _ => None,
    }
}

/// `type name PK, FK "comment"` as four cells.
fn attribute(st: &str) -> Vec<String> {
    let (words, comment) = match st.split_once('"') {
        Some((words, comment)) => (words, comment.trim_end().trim_end_matches('"')),
        None => (st, ""),
    };
    let mut words = words.split_whitespace();
    let (kind, name) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let keys = words.collect::<Vec<_>>().join(" ");
    [kind, name, &keys, comment].into_iter().map(|c| clip(c, super::MAX_LABEL_CHARS)).collect()
}

pub fn parse(lines: &[(usize, String)]) -> Result<Graph, Error> {
    let mut p = Parser { graph: Graph::new(ROOMY_RANK_GAP), ids: HashMap::new(), body: None, line: 1 };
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
    if let Some(e) = p.body.and_then(|e| p.graph.nodes.get(e)) {
        return err(p.line, format!("the entity `{}` has no `}}`", e.id));
    }
    Ok(p.graph)
}

impl Parser {
    fn statement(&mut self, st: &str) -> Result<(), Error> {
        if let Some(entity) = self.body {
            if st == "}" {
                self.body = None;
                return Ok(());
            }
            self.attribute(entity, st);
            return Ok(());
        }
        let first = st.split_whitespace().next().unwrap_or("");
        match first {
            "direction" => {
                let rest = st.get(first.len()..).unwrap_or("").trim();
                match Dir::named(rest) {
                    Some(dir) => {
                        self.graph.dir = dir;
                        Ok(())
                    }
                    None => err(self.line, format!("unknown direction `{}` (TB, BT, LR or RL)", clip(rest, 20))),
                }
            }
            "style" | "classDef" | "class" | "accTitle" | "accTitle:" | "accDescr" | "accDescr:" => Ok(()),
            _ if relation_line(st).is_some() => self.relation(st),
            _ => self.entity(st),
        }
    }

    fn attribute(&mut self, entity: usize, st: &str) {
        let Some(node) = self.graph.nodes.get_mut(entity) else { return };
        let table = node.table.get_or_insert_with(|| Table { sections: vec![Vec::new()] });
        if let Some(rows) = table.sections.first_mut()
            && rows.len() < MAX_ATTRIBUTES
        {
            rows.push(attribute(st));
        }
    }

    /// `NAME`, `NAME {`, `name[Alias] {`.
    fn entity(&mut self, st: &str) -> Result<(), Error> {
        let (head, body) = match st.strip_suffix('{') {
            Some(h) => (h.trim(), true),
            None => (st, false),
        };
        if head.contains(char::is_whitespace) && !head.contains('"') {
            return err(self.line, "a relation is `A ||--o{ B : label`");
        }
        let n = self.entity_named(head)?;
        if body {
            self.body = Some(n);
        }
        Ok(())
    }

    /// An entity by its name, made the first time it is named.
    fn entity_named(&mut self, name: &str) -> Result<usize, Error> {
        let (id, alias) = match name.split_once('[') {
            Some((id, alias)) => (id.trim(), Some(alias.trim_end_matches(']'))),
            None => (name, None),
        };
        let id = clip(id.trim_matches('"'), 200);
        if id.is_empty() {
            return err(self.line, "an entity needs a name");
        }
        let n = match self.ids.get(&id) {
            Some(n) => *n,
            None => {
                if self.graph.nodes.len() >= MAX_NODES {
                    return err(self.line, format!("more than {MAX_NODES} entities"));
                }
                let n = self.graph.nodes.len();
                self.ids.insert(id.clone(), n);
                let label = vec![id.clone()];
                self.graph.nodes.push(Node::new(id, label, Outline::Rect { round: 0.0 }, None));
                n
            }
        };
        if let (Some(alias), Some(node)) = (alias, self.graph.nodes.get_mut(n)) {
            node.label = label_lines(alias);
        }
        Ok(n)
    }

    /// `A ||--o{ B : label`.
    fn relation(&mut self, st: &str) -> Result<(), Error> {
        const MISTAKE: &str = "a relation is `A ||--o{ B : label`";
        let Some((k, dotted)) = relation_line(st) else { return err(self.line, MISTAKE) };
        let mark_at = k.saturating_sub(2);
        let after = k.saturating_add(2);
        let marks = (st.get(mark_at..k), st.get(after..after.saturating_add(2)));
        let (Some(start), Some(end)) = (marks.0.and_then(left_foot), marks.1.and_then(right_foot)) else {
            return err(self.line, MISTAKE);
        };
        let a = st.get(..mark_at).unwrap_or("").trim();
        let rest = st.get(after.saturating_add(2)..).unwrap_or("");
        let (b, label) = rest.split_once(':').unwrap_or((rest, ""));
        let (from, to) = (self.entity_named(a)?, self.entity_named(b.trim())?);
        if self.graph.edges.len() >= MAX_EDGES {
            return err(self.line, format!("more than {MAX_EDGES} relations"));
        }
        let stroke = if dotted { Stroke::Dotted } else { Stroke::Solid };
        let label = if label.trim().is_empty() { Vec::new() } else { label_lines(label) };
        self.graph.edges.push(Edge { label, stroke, start, end, ..Edge::between(End::Node(from), End::Node(to)) });
        Ok(())
    }
}
