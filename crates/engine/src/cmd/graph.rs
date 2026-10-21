//! Graph view commands: open the global or local graph (the window draws it), and the same
//! graph for agents and scripts as laid-out JSON (`graph.data`) or an SVG picture
//! (`graph.exportSvg`).
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use std::path::PathBuf;

use serde::Serialize;
use serde_json::{Value, json};

use crate::graph_view::{self, GraphData, GraphQuery, Layout, MAX_DEPTH, SETTLE_TICKS};
use crate::{CmdError, CmdResult, CommandSpec, Session, io, p};

/// The graph the window shows: global or local (centred on the active note), and its filters.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct GraphView {
    pub local: bool,
    /// The filters (`center` is unused: a local graph follows the active note).
    pub query: GraphQuery,
}

/// Most ticks `graph.data` and `graph.exportSvg` run.
const MAX_TICKS: usize = 2000;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("graph.openGlobal", "Open Graph View", "View › Graph", open_global)
            .key("Mod+G")
            .params(r#"{"tags"?: bool, "unresolved"?: bool, "orphans"?: bool, "search"?: string} (the filters stay until changed)"#)
            .example(r#"{"tags": true}"#)
            .pure(),
        CommandSpec::new("graph.openLocal", "Open Local Graph", "View › Graph", open_local)
            .params(r#"{"depth"?: n (1 to 5, default 1), "tags"?: bool, "unresolved"?: bool, "orphans"?: bool, "search"?: string} (follows the active note)"#)
            .example(r#"{"depth": 2}"#)
            .when(|s| if active_note(s).is_some() { None } else { Some("open a note of the vault first") })
            .pure(),
        CommandSpec::new("graph.close", "Close Graph View", "View › Graph", close)
            .when(|s| if s.graph_view.is_some() { None } else { Some("the graph view isn't open") })
            .pure(),
        CommandSpec::new("graph.data", "Graph Data", "View › Graph", data)
            .params(r#"{"note"?: string (a local graph around this note), "depth"?: n, "tags"?: bool, "unresolved"?: bool, "orphans"?: bool, "search"?: string, "layout"?: bool (default true: positions x, y), "ticks"?: n (default 300)} (default: what the graph view shows)"#)
            .example(r#"{"tags": true}"#)
            .pure(),
        CommandSpec::new("graph.exportSvg", "Export Graph as SVG", "View › Graph", export_svg)
            .params(r#"{"path"?: string (a file to write, in the vault when relative; default: the SVG is answered), "width"?: n (pixels, default 1200), "note"?: string, "depth"?: n, "tags"?: bool, "unresolved"?: bool, "orphans"?: bool, "search"?: string}"#)
            .example(r#"{"width": 800}"#)
            .pure(),
    ]
}

/// The active note's vault path, if it is a note of the open vault.
pub fn active_note(s: &Session) -> Option<String> {
    let path = s.path.as_ref()?;
    crate::vault::note_path(s, path).map(|n| n.as_str().to_string())
}

/// `q` with the filters `v` sets.
fn filters(mut q: GraphQuery, v: &Value) -> Result<GraphQuery, CmdError> {
    if let Some(b) = p::bool(v, "tags") {
        q.tags = b;
    }
    if let Some(b) = p::bool(v, "unresolved") {
        q.unresolved = b;
    }
    if let Some(b) = p::bool(v, "orphans") {
        q.orphans = b;
    }
    if let Some(t) = p::str(v, "search") {
        q.search = t.chars().take(200).collect();
    }
    if v.get("depth").is_some() {
        q.depth = p::usize(v, "depth")
            .filter(|d| (1..=MAX_DEPTH).contains(d))
            .ok_or_else(|| CmdError::Params(format!("`depth` is 1 to {MAX_DEPTH}")))?;
    }
    Ok(q)
}

impl Session {
    /// What the graph view shows now: its filters, centred on the active note if local.
    pub fn graph_query(&self) -> Option<GraphQuery> {
        let view = self.graph_view.as_ref()?;
        let mut q = view.query.clone();
        q.center = if view.local { Some(active_note(self).unwrap_or_default()) } else { None };
        Some(q)
    }
}

fn opened(s: &mut Session, view: GraphView) -> CmdResult {
    s.graph_view = Some(view);
    let q = s.graph_query().unwrap_or_default();
    let d = graph_view::build(&s.graph, &q);
    Ok(json!({"view": s.graph_view, "nodes": d.nodes.len(), "links": d.links.len()}))
}

fn open_global(s: &mut Session, v: &Value) -> CmdResult {
    let base = s.graph_view.as_ref().map(|g| g.query.clone()).unwrap_or_default();
    let query = filters(base, v)?;
    opened(s, GraphView { local: false, query })
}

fn open_local(s: &mut Session, v: &Value) -> CmdResult {
    let base = s.graph_view.as_ref().map(|g| g.query.clone()).unwrap_or_default();
    let query = filters(base, v)?;
    opened(s, GraphView { local: true, query })
}

fn close(s: &mut Session, _: &Value) -> CmdResult {
    s.graph_view = None;
    Ok(json!({"view": null}))
}

/// The graph a `graph.data` or `graph.exportSvg` call asks for, laid out when `layout`.
fn asked(s: &Session, v: &Value, layout: bool) -> Result<(GraphQuery, GraphData, Option<Layout>), CmdError> {
    let mut q = filters(s.graph_query().unwrap_or_default(), v)?;
    if let Some(note) = p::str(v, "note") {
        let n = s.graph.resolve(note).ok_or_else(|| CmdError::Params(format!("no note `{note}` in the vault")))?;
        q.center = Some(n.as_str().to_string());
    }
    let d = graph_view::build(&s.graph, &q);
    if !layout {
        return Ok((q, d, None));
    }
    let ticks = p::usize(v, "ticks").unwrap_or(SETTLE_TICKS).min(MAX_TICKS);
    let mut l = Layout::new(d.nodes.len());
    l.settle(&d, ticks);
    Ok((q, d, Some(l)))
}

fn data(s: &mut Session, v: &Value) -> CmdResult {
    let layout = p::bool(v, "layout").unwrap_or(true);
    let (q, d, l) = asked(s, v, layout)?;
    let nodes: Vec<Value> = d
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let mut o = json!(n);
            if let (Some(l), Some(o)) = (&l, o.as_object_mut()) {
                let round = |x: Option<&f32>| x.map(|x| (f64::from(*x) * 10.0).round() / 10.0);
                o.insert("x".into(), json!(round(l.x.get(i))));
                o.insert("y".into(), json!(round(l.y.get(i))));
            }
            o
        })
        .collect();
    Ok(json!({
        "query": q,
        "nodes": nodes,
        "links": d.links,
        "truncated": d.truncated,
    }))
}

fn export_svg(s: &mut Session, v: &Value) -> CmdResult {
    let width = p::f64(v, "width").unwrap_or(1200.0).clamp(64.0, 16_384.0) as f32;
    let (q, d, l) = asked(s, v, true)?;
    let l = l.unwrap_or_default();
    let look = graph_view::graph_look(s.appearance.theme());
    let current = q.center.clone().or_else(|| active_note(s));
    let svg = graph_view::svg(&d, &l, &look, current.as_deref(), width);
    let Some(path) = p::str(v, "path") else {
        return Ok(json!({"svg": svg, "nodes": d.nodes.len(), "links": d.links.len()}));
    };
    if path.trim().is_empty() {
        return Err(CmdError::Params("`path` is empty".into()));
    }
    let mut dest = PathBuf::from(path);
    if dest.is_relative() {
        let root =
            s.vault_root.clone().ok_or_else(|| CmdError::Params("a relative `path` needs an open vault".into()))?;
        if io::vault_relative(&root, &root.join(&dest)).is_none() {
            return Err(CmdError::Params("`path` must stay inside the vault".into()));
        }
        dest = root.join(dest);
    }
    let written = io::write_text(&s.access, &dest, &svg)?;
    s.files_version = s.files_version.wrapping_add(1);
    Ok(json!({"path": written.display().to_string(), "nodes": d.nodes.len(), "links": d.links.len()}))
}
