//! Class diagrams (`classDiagram`) read into a [`Graph`]: classes with their attributes and
//! methods (`class A { … }`, `A : member`), annotations (`<<interface>>`), generics (`~T~`),
//! relations with their multiplicities and labels, namespaces as subgraphs, notes.
//! `link`, `click`, `style` and the like are read and ignored; so are a member's `$` (static)
//! and `*` (abstract), which Mermaid shows by underlining and italics, and lollipops, which
//! read as circles.

use std::collections::HashMap;

use super::graph::{Dir, Edge, End, Graph, Group, Node, ROOMY_RANK_GAP, Stroke, Table, Tip};
use super::{Error, MAX_EDGES, MAX_GROUPS, MAX_NODES, Outline, clip, label_lines, relation_line};

/// The sections of a class's table.
const ATTRIBUTES: usize = 0;
const METHODS: usize = 1;

/// The most members of a class shown (the source's lines already bound the total).
const MAX_MEMBERS: usize = 200;

struct Parser {
    graph: Graph,
    ids: HashMap<String, usize>,
    /// The namespace being read.
    namespace: Option<usize>,
    /// The class whose `{ … }` is being read.
    body: Option<usize>,
    notes: usize,
    line: usize,
}

fn err<T>(line: usize, m: impl Into<String>) -> Result<T, Error> {
    Err(Error::new(line, m))
}

/// `List~int~` as shown: `List<int>`. Tildes pair up.
fn generics(s: &str) -> String {
    let mut open = true;
    s.chars()
        .map(|c| {
            if c != '~' {
                return c;
            }
            open = !open;
            if open { '>' } else { '<' }
        })
        .collect()
}

/// A member as shown: without its `$`/`*` mark, and a method's type after a colon.
fn member_text(raw: &str) -> String {
    let t = raw.trim().trim_end_matches(['$', '*']).trim_end();
    if let Some((call, result)) = t.rsplit_once(')')
        && !result.trim().is_empty()
    {
        let result = result.trim().trim_end_matches(['$', '*']);
        return clip(&generics(&format!("{call}) : {result}")), super::MAX_LABEL_CHARS);
    }
    clip(&generics(t), super::MAX_LABEL_CHARS)
}

/// A class's name: what comes before generics, a label, a style or a body.
fn class_id(s: &str) -> &str {
    let end = s.find(['~', '[', ':', '{', ' ', '\t']).unwrap_or(s.len());
    s.get(..end).unwrap_or(s).trim_matches('`')
}

/// One side of a relation: a class and its multiplicity, in either order (`"1" A`, `A "1"`).
fn side(text: &str) -> (String, Option<String>) {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('"')
        && let Some((quoted, name)) = rest.split_once('"')
    {
        return (name.trim().to_string(), Some(clip(quoted, 40)));
    }
    if let Some(rest) = text.strip_suffix('"')
        && let Some((name, quoted)) = rest.rsplit_once('"')
    {
        return (name.trim().to_string(), Some(clip(quoted, 40)));
    }
    (text.to_string(), None)
}

/// The tip written just before a relation's line, and what remains before it.
fn left_tip(s: &str) -> (Tip, &str) {
    let t = s.trim_end();
    if let Some(r) = t.strip_suffix("<|") {
        return (Tip::Triangle, r);
    }
    if let Some(r) = t.strip_suffix("()") {
        return (Tip::Circle, r);
    }
    if let Some(r) = t.strip_suffix('<') {
        return (Tip::Arrow, r);
    }
    // A letter or a star counts only on its own: `Foo--Bar` has no aggregation.
    for (mark, tip) in [('*', Tip::Diamond), ('o', Tip::HollowDiamond)] {
        if let Some(r) = t.strip_suffix(mark)
            && (r.is_empty() || r.ends_with([' ', '"']))
        {
            return (tip, r);
        }
    }
    (Tip::None, s)
}

/// The tip written just after a relation's line, and what remains after it.
fn right_tip(s: &str) -> (Tip, &str) {
    let t = s.trim_start();
    if let Some(r) = t.strip_prefix("|>") {
        return (Tip::Triangle, r);
    }
    if let Some(r) = t.strip_prefix("()") {
        return (Tip::Circle, r);
    }
    if let Some(r) = t.strip_prefix('>') {
        return (Tip::Arrow, r);
    }
    for (mark, tip) in [('*', Tip::Diamond), ('o', Tip::HollowDiamond)] {
        if let Some(r) = t.strip_prefix(mark)
            && (r.is_empty() || r.starts_with([' ', '"']))
        {
            return (tip, r);
        }
    }
    (Tip::None, s)
}

pub fn parse(lines: &[(usize, String)]) -> Result<Graph, Error> {
    let mut p = Parser {
        graph: Graph::new(ROOMY_RANK_GAP),
        ids: HashMap::new(),
        namespace: None,
        body: None,
        notes: 0,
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
    if let Some(c) = p.body.and_then(|c| p.graph.nodes.get(c)) {
        return err(p.line, format!("the class `{}` has no `}}`", c.id));
    }
    if let Some(g) = p.namespace.and_then(|g| p.graph.groups.get(g)) {
        return err(p.line, format!("the namespace `{}` has no `}}`", g.id));
    }
    Ok(p.graph)
}

impl Parser {
    fn statement(&mut self, st: &str) -> Result<(), Error> {
        if let Some(class) = self.body {
            if st == "}" {
                self.body = None;
                return Ok(());
            }
            return self.member(class, st);
        }
        let first = st.split_whitespace().next().unwrap_or("");
        let rest = st.get(first.len()..).unwrap_or("").trim();
        match first {
            "}" => {
                if self.namespace.take().is_none() {
                    return err(self.line, "`}` without a class or a namespace");
                }
                Ok(())
            }
            "direction" => match Dir::named(rest) {
                Some(dir) => {
                    self.graph.dir = dir;
                    Ok(())
                }
                None => err(self.line, format!("unknown direction `{}` (TB, BT, LR or RL)", clip(rest, 20))),
            },
            "class" => self.class(rest),
            "namespace" => self.namespace(rest),
            "note" => self.note(rest),
            // Interaction and styling: nothing to follow, and the theme colours diagrams.
            "link" | "click" | "callback" | "style" | "cssClass" | "classDef" | "accTitle" | "accTitle:"
            | "accDescr" | "accDescr:" => Ok(()),
            _ if st.starts_with("<<") => self.annotation(st),
            _ => match relation_line(st) {
                // A colon before the line: a member whose text holds `--`.
                Some((k, _)) if !st.get(..k).unwrap_or("").contains(':') => self.relation(st),
                _ => self.member_or_class(st),
            },
        }
    }

    fn namespace(&mut self, rest: &str) -> Result<(), Error> {
        let Some(name) = rest.strip_suffix('{').map(str::trim).filter(|n| !n.is_empty()) else {
            return err(self.line, "a namespace is `namespace Name {`");
        };
        if self.namespace.is_some() {
            return err(self.line, "namespaces don't nest");
        }
        if self.graph.groups.len() >= MAX_GROUPS {
            return err(self.line, format!("more than {MAX_GROUPS} namespaces"));
        }
        let (id, label) = (clip(name, 200), label_lines(name));
        self.namespace = Some(self.graph.groups.len());
        self.graph.groups.push(Group { id, label, parent: None });
        Ok(())
    }

    /// A class by its name, made the first time it is named.
    fn class_named(&mut self, name: &str) -> Result<usize, Error> {
        if name.is_empty() {
            return err(self.line, "a class needs a name");
        }
        let id = clip(class_id(name), 200);
        if let Some(n) = self.ids.get(&id) {
            return Ok(*n);
        }
        if self.graph.nodes.len() >= MAX_NODES {
            return err(self.line, format!("more than {MAX_NODES} classes"));
        }
        let label = name.split_once(['[', ':', '{', ' ']).map_or(name, |n| n.0);
        let label = vec![clip(&generics(label.trim_matches('`')), super::MAX_LABEL_CHARS)];
        let n = self.graph.nodes.len();
        self.ids.insert(id.clone(), n);
        self.graph.nodes.push(Node::new(id, label, Outline::Rect { round: 0.0 }, self.namespace));
        Ok(n)
    }

    /// `A`, `A~T~`, `A["Label"]`, `A:::style`, each maybe with ` {`.
    fn class(&mut self, rest: &str) -> Result<(), Error> {
        let (head, body) = match rest.split_once('{') {
            Some((head, tail)) => (head.trim(), Some(tail.trim())),
            None => (rest, None),
        };
        let n = self.class_named(head)?;
        if let Some(label) = head.split_once('[').and_then(|(_, r)| r.rsplit_once(']')).map(|l| l.0)
            && let Some(node) = self.graph.nodes.get_mut(n)
        {
            node.label = label_lines(label);
        }
        match body {
            None => Ok(()),
            // `class A { +x }` on one line.
            Some(tail) if tail.ends_with('}') => {
                let inner = tail.trim_end_matches('}').trim();
                if inner.is_empty() { Ok(()) } else { self.member(n, inner) }
            }
            Some("") => {
                self.body = Some(n);
                Ok(())
            }
            Some(tail) => {
                self.body = Some(n);
                self.member(n, tail)
            }
        }
    }

    /// `<<interface>> A`.
    fn annotation(&mut self, st: &str) -> Result<(), Error> {
        let Some((inner, name)) = st.strip_prefix("<<").and_then(|r| r.split_once(">>")) else {
            return err(self.line, "an annotation is `<<name>> Class`");
        };
        let n = self.class_named(name.trim())?;
        self.annotate(n, inner);
        Ok(())
    }

    fn annotate(&mut self, n: usize, text: &str) {
        if let Some(node) = self.graph.nodes.get_mut(n) {
            node.label.insert(0, format!("«{}»", clip(text.trim(), 60)));
        }
    }

    /// A line of a class's body.
    fn member(&mut self, class: usize, text: &str) -> Result<(), Error> {
        if let Some(inner) = text.strip_prefix("<<").and_then(|r| r.strip_suffix(">>")) {
            self.annotate(class, inner);
            return Ok(());
        }
        let Some(node) = self.graph.nodes.get_mut(class) else { return Ok(()) };
        let table = node.table.get_or_insert_with(|| Table { sections: vec![Vec::new(), Vec::new()] });
        let section = if text.contains('(') { METHODS } else { ATTRIBUTES };
        if let Some(rows) = table.sections.get_mut(section)
            && rows.len() < MAX_MEMBERS
        {
            rows.push(vec![member_text(text)]);
        }
        Ok(())
    }

    /// `A : +member`, or a class alone.
    fn member_or_class(&mut self, st: &str) -> Result<(), Error> {
        match st.split_once(':') {
            Some((name, member)) if !st.contains(":::") => {
                let n = self.class_named(name.trim())?;
                if member.trim().is_empty() { Ok(()) } else { self.member(n, member) }
            }
            _ => self.class_named(st).map(|_| ()),
        }
    }

    fn add_edge(&mut self, edge: Edge) -> Result<(), Error> {
        if self.graph.edges.len() >= MAX_EDGES {
            return err(self.line, format!("more than {MAX_EDGES} relations"));
        }
        self.graph.edges.push(edge);
        Ok(())
    }

    /// `A "1" *-- "many" B : label`.
    fn relation(&mut self, st: &str) -> Result<(), Error> {
        let Some((k, dotted)) = relation_line(st) else { return Ok(()) };
        let (before, after) = (st.get(..k).unwrap_or(""), st.get(k.saturating_add(2)..).unwrap_or(""));
        let (start, before) = left_tip(before);
        let (end, after) = right_tip(after);
        let (after, label) = after.split_once(':').unwrap_or((after, ""));
        let ((a, start_label), (b, end_label)) = (side(before), side(after));
        if a.is_empty() || b.is_empty() {
            return err(self.line, "a relation is `A <|-- B`");
        }
        let (from, to) = (self.class_named(&a)?, self.class_named(&b)?);
        let label = if label.trim().is_empty() { Vec::new() } else { label_lines(&generics(label)) };
        let stroke = if dotted { Stroke::Dotted } else { Stroke::Solid };
        self.add_edge(Edge {
            label,
            stroke,
            start,
            end,
            start_label,
            end_label,
            ..Edge::between(End::Node(from), End::Node(to))
        })
    }

    /// `"text"`, `for A "text"`.
    fn note(&mut self, rest: &str) -> Result<(), Error> {
        let (class, text) = match rest.strip_prefix("for ") {
            Some(r) => match r.split_once('"') {
                Some((name, text)) => (Some(name.trim()), text.trim_end_matches('"')),
                None => return err(self.line, "a note is `note for Class \"text\"`"),
            },
            None => (None, rest),
        };
        if self.graph.nodes.len() >= MAX_NODES {
            return err(self.line, format!("more than {MAX_NODES} classes"));
        }
        let class = class.map(|c| self.class_named(c)).transpose()?;
        let n = self.graph.nodes.len();
        self.notes = self.notes.saturating_add(1);
        let id = format!("note {}", self.notes);
        self.graph.nodes.push(Node::note(id, label_lines(text), self.namespace));
        match class {
            Some(c) => self.add_edge(Edge { stroke: Stroke::Dotted, ..Edge::between(End::Node(c), End::Node(n)) }),
            None => Ok(()),
        }
    }
}
