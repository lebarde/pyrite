//! Git graphs (`gitGraph`): `commit [id: "x"] [tag: "v1"] [type: REVERSE | HIGHLIGHT]`,
//! `branch name [order: n]`, `checkout name` or `switch name`, `merge name [id…] [tag…]`,
//! `cherry-pick id: "x"`. Time goes left to right, a lane for each branch; `TB` and `BT` are
//! drawn left to right too.

use super::draw::{after, circle, curve, line, rect, series, slice, text, unquote};
use super::{Anchor, Error, Geometry, Item, MAX_EDGES, MAX_GROUPS, Metrics, Role, clip, pt};

/// Between commits and between lanes, in font sizes.
const STEP: f32 = 3.5;
const LANE: f32 = 3.5;
/// Pieces of a line going from one lane to another.
const CURVE_STEPS: usize = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Normal,
    Reverse,
    Highlight,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Commit {
    pub id: Option<String>,
    pub tag: Option<String>,
    pub kind: Kind,
    pub branch: usize,
    /// The commit before it on its branch, or the one it branched from.
    pub parent: Option<usize>,
    /// What a merge or a cherry-pick brings in.
    pub other: Option<usize>,
    pub picked: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub name: String,
    pub order: Option<i64>,
    pub head: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
/// A `gitGraph`.
pub struct GitGraph {
    /// The branches, each on its own line of the picture.
    pub branches: Vec<Branch>,
    /// The commits, in order.
    pub commits: Vec<Commit>,
}

/// The value after `key:` in a statement: a quoted text, or a word.
fn option(st: &str, key: &str) -> Option<String> {
    let at = st.find(&format!("{key}:"))?;
    let rest = st.get(at.saturating_add(key.len()).saturating_add(1)..)?.trim_start();
    let value = match rest.strip_prefix('"') {
        Some(r) => r.split('"').next().unwrap_or(""),
        None => rest.split_whitespace().next().unwrap_or(""),
    };
    Some(clip(value, 80))
}

impl GitGraph {
    fn branch(&self, name: &str) -> Option<usize> {
        self.branches.iter().position(|b| b.name == name)
    }

    /// A new commit on branch `at`, from its head.
    fn commit(&mut self, at: usize, st: &str, other: Option<usize>, picked: bool, line: usize) -> Result<(), Error> {
        if self.commits.len() >= MAX_EDGES {
            return Err(Error::new(line, format!("more than {MAX_EDGES} commits")));
        }
        let kind = match option(st, "type").as_deref() {
            Some("REVERSE") => Kind::Reverse,
            Some("HIGHLIGHT") => Kind::Highlight,
            _ => Kind::Normal,
        };
        let parent = self.branches.get(at).and_then(|b| b.head);
        let id = if picked { None } else { option(st, "id") };
        self.commits.push(Commit { id, tag: option(st, "tag"), kind, branch: at, parent, other, picked });
        let new = self.commits.len().saturating_sub(1);
        if let Some(b) = self.branches.get_mut(at) {
            b.head = Some(new);
        }
        Ok(())
    }

    fn statement(&mut self, st: &str, current: &mut usize, n: usize) -> Result<(), Error> {
        let name_of = |r: &str| clip(unquote(r.split_whitespace().next().unwrap_or("")), 80);
        if st == "commit" || after(st, "commit").is_some() {
            return self.commit(*current, st, None, false, n);
        }
        if let Some(r) = after(st, "branch") {
            let name = name_of(r);
            if self.branch(&name).is_some() || name.is_empty() {
                return Err(Error::new(n, format!("the branch `{name}` already exists")));
            }
            if self.branches.len() >= MAX_GROUPS {
                return Err(Error::new(n, format!("more than {MAX_GROUPS} branches")));
            }
            let head = self.branches.get(*current).and_then(|b| b.head);
            let order = option(r, "order").and_then(|o| o.parse().ok());
            self.branches.push(Branch { name, order, head });
            *current = self.branches.len().saturating_sub(1);
            return Ok(());
        }
        if let Some(r) = after(st, "checkout").or_else(|| after(st, "switch")) {
            let name = name_of(r);
            *current = self.branch(&name).ok_or_else(|| Error::new(n, format!("no branch `{name}`")))?;
            return Ok(());
        }
        if let Some(r) = after(st, "merge") {
            let name = name_of(r);
            let from = self.branch(&name).ok_or_else(|| Error::new(n, format!("no branch `{name}`")))?;
            if from == *current {
                return Err(Error::new(n, "a branch can't merge itself"));
            }
            let head = self.branches.get(from).and_then(|b| b.head);
            return self.commit(*current, r, head, false, n);
        }
        if let Some(r) = after(st, "cherry-pick") {
            let id = option(r, "id").unwrap_or_default();
            let found = self.commits.iter().position(|c| c.id.as_deref() == Some(id.as_str()));
            let picked = found.ok_or_else(|| Error::new(n, format!("no commit `{id}`")))?;
            return self.commit(*current, r, Some(picked), true, n);
        }
        Err(Error::new(n, format!("`{}` isn't a Git graph statement", clip(st, 40))))
    }
}

pub fn parse(lines: &[(usize, String)]) -> Result<GitGraph, Error> {
    let main = Branch { name: "main".into(), order: None, head: None };
    let mut g = GitGraph { branches: vec![main], commits: Vec::new() };
    let mut current = 0;
    let mut last = 1;
    for (n, t) in lines.iter().filter(|(_, t)| !t.is_empty()).skip(1) {
        last = *n;
        if !t.starts_with("accTitle") && !t.starts_with("accDescr") {
            g.statement(t, &mut current, *n)?;
        }
    }
    if g.commits.is_empty() {
        return Err(Error::new(last, "the Git graph has no commits"));
    }
    Ok(g)
}

pub fn layout(g: &GitGraph, m: &Metrics<'_>) -> Geometry {
    let fs = m.fs();
    let (step, lane) = (STEP * fs, LANE * fs);
    // Lanes in `order`, then as the branches came.
    let mut order: Vec<usize> = (0..g.branches.len()).collect();
    order.sort_by_key(|&b| (g.branches.get(b).and_then(|x| x.order).unwrap_or(i64::MAX), b));
    let lane_of = |b: usize| order.iter().position(|o| *o == b).unwrap_or(0);
    let names_w = g.branches.iter().map(|b| (m.measure)(&b.name)).fold(0.0f32, f32::max) + fs;
    let at = |k: usize, b: usize| pt(names_w + fs + k as f32 * step, lane_of(b) as f32 * lane);
    let right = at(g.commits.len(), 0).x;
    let mut items: Vec<Item> = Vec::with_capacity(g.commits.len() * 4);
    for (b, branch) in g.branches.iter().enumerate() {
        let y = lane_of(b) as f32 * lane;
        items.push(line(vec![pt(names_w, y), pt(right, y)], Role::Lifeline, true));
        items.push(text(pt(0.0, y), branch.name.clone(), Role::Title, Anchor::Start, 1.0, true));
    }
    for (k, c) in g.commits.iter().enumerate() {
        let here = at(k, c.branch);
        let from = |p: usize| g.commits.get(p).map(|o| at(p, o.branch));
        if let Some(start) = c.parent.and_then(from) {
            let points = if start.y == here.y { vec![start, here] } else { curve(start, here, CURVE_STEPS) };
            items.push(line(points, series(lane_of(c.branch)), false));
        }
        if let Some(start) = c.other.and_then(from) {
            let source = c.other.and_then(|o| g.commits.get(o)).map_or(c.branch, |o| o.branch);
            items.push(line(curve(start, here, CURVE_STEPS), series(lane_of(source)), c.picked));
        }
    }
    let r = fs * 0.55;
    for (k, c) in g.commits.iter().enumerate() {
        let here = at(k, c.branch);
        let role = slice(lane_of(c.branch));
        match c.kind {
            Kind::Highlight => items.push(rect(here.x - r, here.y - r, 2.0 * r, 2.0 * r, role, 0.0)),
            _ => items.push(circle(here, r, role)),
        }
        if c.kind == Kind::Reverse {
            let (a, b) = (r * 0.6, Role::Thick);
            items.push(line(vec![pt(here.x - a, here.y - a), pt(here.x + a, here.y + a)], b, false));
            items.push(line(vec![pt(here.x - a, here.y + a), pt(here.x + a, here.y - a)], b, false));
        }
        if let Some(id) = &c.id {
            items.push(text(pt(here.x, here.y + fs * 1.3), id.clone(), Role::Title, Anchor::Middle, 0.8, false));
        }
        if let Some(tag) = &c.tag {
            let (w, h) = ((m.measure)(tag) * 0.8 + fs * 0.6, m.line_h());
            let y = here.y - fs * 1.4;
            items.push(rect(here.x - w / 2.0, y - h / 2.0, w, h, Role::Note, 2.0));
            items.push(text(pt(here.x, y), tag.clone(), Role::Note, Anchor::Middle, 0.8, false));
        }
    }
    Geometry { items, ..Geometry::default() }
}
