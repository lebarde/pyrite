//! Graph view commands: open the global or local graph (the window draws it), and the same
//! graph for agents and scripts as laid-out JSON (`graph.data`) or an SVG picture
//! (`graph.exportSvg`).

use std::path::PathBuf;
use std::sync::Arc;

use pyrite_atlas::Atlas;
use pyrite_model::VaultPath;
use serde::Serialize;
use serde_json::{Value, json};

use crate::graph_view::settings::GraphLayout;
use crate::graph_view::{self, GraphData, GraphQuery, Layout, MAX_DEPTH, SETTLE_TICKS};
use crate::params::{FilePath, NoParams};
use crate::{Binding, CmdError, CmdResult, CommandSpec, Session, io, params};

params! {
    pub struct Open {
        /// The whole vault even with a note open.
        global: Option<bool>,
        /// The global graph in a new tab.
        new_tab: Option<bool>,
    }
}

params! {
    pub struct OpenGlobal {
        /// In a new tab.
        new_tab: Option<bool>,
        /// Show tags as dots.
        tags: Option<bool>,
        /// Show links to notes that don't exist.
        unresolved: Option<bool>,
        /// Show notes without links.
        orphans: Option<bool>,
        /// Only the notes whose path or name contains it.
        search: Option<String>,
    }
}

params! {
    pub struct OpenLocal {
        /// 1 to 5 (default: the "local graph depth" setting, 2).
        depth: Option<usize>,
        /// Show tags as dots.
        tags: Option<bool>,
        /// Show links to notes that don't exist.
        unresolved: Option<bool>,
        /// Show notes without links.
        orphans: Option<bool>,
        /// Only the notes whose path or name contains it.
        search: Option<String>,
    }
}

params! {
    pub struct Timelapse {
        /// A local graph around this note.
        note: Option<String>,
        /// How far a local graph reaches, 1 to 5.
        depth: Option<usize>,
        /// Show tags as dots.
        tags: Option<bool>,
        /// Show links to notes that don't exist.
        unresolved: Option<bool>,
        /// Show notes without links.
        orphans: Option<bool>,
        /// Only the notes whose path or name contains it.
        search: Option<String>,
    }
}

params! {
    pub struct Depth {
        /// 1 to 5.
        depth: usize,
    }
}

params! {
    pub struct Data {
        /// A local graph around this note.
        note: Option<String>,
        /// How far a local graph reaches, 1 to 5.
        depth: Option<usize>,
        /// Show tags as dots.
        tags: Option<bool>,
        /// Show links to notes that don't exist.
        unresolved: Option<bool>,
        /// Show notes without links.
        orphans: Option<bool>,
        /// Only the notes whose path or name contains it.
        search: Option<String>,
        /// Positions x, y.
        layout: Option<bool> = true,
        /// Laid out by subject, on the vault's map, with its regions (default: as the graph view is).
        map: Option<bool>,
        /// Layout steps, at most 2000.
        ticks: Option<usize> = 300,
    }
}

params! {
    pub struct ExportSvg {
        /// A file to write, in the vault when relative (default: the SVG is answered).
        path: Option<FilePath>,
        /// Pixels.
        width: Option<f64> = 1200,
        /// A time-lapse: dots and lines fade in as the vault grew them.
        animate: Option<bool>,
        /// The time-lapse's length.
        seconds: Option<f64> = 12,
        /// Laid out by subject, on the vault's map, with its regions (default: as the graph view is).
        map: Option<bool>,
        /// A local graph around this note.
        note: Option<String>,
        /// How far a local graph reaches, 1 to 5.
        depth: Option<usize>,
        /// Show tags as dots.
        tags: Option<bool>,
        /// Show links to notes that don't exist.
        unresolved: Option<bool>,
        /// Show notes without links.
        orphans: Option<bool>,
        /// Only the notes whose path or name contains it.
        search: Option<String>,
    }
}

/// The filters a graph command sets.
struct Filters {
    tags: Option<bool>,
    unresolved: Option<bool>,
    orphans: Option<bool>,
    search: Option<String>,
    depth: Option<usize>,
}

macro_rules! filters_of {
    ($v:expr, $depth:expr) => {
        Filters {
            tags: $v.tags,
            unresolved: $v.unresolved,
            orphans: $v.orphans,
            search: $v.search.clone(),
            depth: $depth,
        }
    };
}

/// The graph a tab shows: global or local (centred on the tab's note), and its filters.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct GraphView {
    /// Around the tab's note only.
    pub local: bool,
    /// The filters (`center` is unused: a local graph follows the active note).
    pub query: GraphQuery,
    /// The last zoom a command asked for (`graph.zoomIn`, `graph.zoomOut`, `graph.zoomToFit`):
    /// a window applies each one once, by its serial number.
    pub zoom: ZoomAsk,
    /// Bumped by `graph.timelapse`: a window plays the time-lapse once per number.
    pub timelapse: u64,
}

/// A zoom asked by a command: `step` is +1 (closer), -1 (farther) or 0 (everything in view).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ZoomAsk {
    /// One more at each ask: the window knows a new one from one already done.
    pub serial: u64,
    /// Which way.
    pub step: i8,
}

/// How much one zoom step scales the picture.
pub const ZOOM_STEP: f32 = 1.4;

/// Most ticks `graph.data` and `graph.exportSvg` run.
const MAX_TICKS: usize = 2000;

/// The graph's keys while it shows (the note's editing keys do nothing there).
const CLOSE_KEYS: &[Binding] = &[Binding::new("Escape", "{}")];
/// `Mod+=`, `Mod+-` and `Mod+0` zoom the window elsewhere (`app.zoomIn`): over the graph, the graph.
const ZOOM_IN_KEYS: &[Binding] = &[Binding::new("+", "{}"), Binding::new("=", "{}"), Binding::new("Mod+=", "{}")];
const ZOOM_OUT_KEYS: &[Binding] = &[Binding::new("-", "{}"), Binding::new("Mod+-", "{}")];
const FIT_KEYS: &[Binding] = &[Binding::new("0", "{}"), Binding::new("Mod+0", "{}")];

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("graph.open", "Open Graph", "View › Graph", open)
            .note("the open note's local graph, else the whole vault's")
            .example(r#"{"global": true}"#)
            .keeps_document(),
        CommandSpec::new("graph.openGlobal", "Open Graph View", "View › Graph", open_global)
            .note("the filters stay until changed")
            .example(r#"{"tags": true}"#)
            .keeps_document(),
        CommandSpec::new("graph.openLocal", "Open Local Graph", "View › Graph", open_local)
            .note("follows the active note")
            .example(r#"{"depth": 2}"#)
            .when(|s| if active_note(s).is_some() { None } else { Some("open a note of the vault first") })
            .keeps_document(),
        CommandSpec::new("graph.toggleScope", "Toggle Vault / This Note", "View › Graph", toggle_scope)
            .note("the graph shown: the whole vault's, or the active note's local graph")
            .when(|s| if s.tab.graph_view.is_some() && active_note(s).is_some() { None } else { Some("open the graph view over a note first") })
            .keeps_document(),
        CommandSpec::new("graph.cycleNext", "Next Graph View", "View › Graph", cycle_next)
            .note("in the tab: the note, then the whole vault's graph, then the note's local graph, then the note; without a note, the view and the whole vault's graph")
            .key("Mod+G")
            .keeps_document(),
        CommandSpec::new("graph.cyclePrevious", "Previous Graph View", "View › Graph", cycle_previous)
            .note("the same cycle the other way")
            .key("Mod+Shift+G")
            .keeps_document(),
        CommandSpec::new("graph.close", "Close Graph View", "View › Graph", close)
            .when(shown)
            .bindings(CLOSE_KEYS)
            .keeps_document(),
        CommandSpec::new("graph.zoomIn", "Zoom In", "View › Graph", zoom_in)
            .bindings(ZOOM_IN_KEYS)
            .when(shown)
            .keeps_document(),
        CommandSpec::new("graph.zoomOut", "Zoom Out", "View › Graph", zoom_out)
            .bindings(ZOOM_OUT_KEYS)
            .when(shown)
            .keeps_document(),
        CommandSpec::new("graph.zoomToFit", "Zoom to Fit", "View › Graph", zoom_fit)
            .bindings(FIT_KEYS)
            .when(shown)
            .keeps_document(),
        CommandSpec::new("graph.timelapse", "Play Time-lapse", "View › Graph", timelapse)
            .note("the vault growing note after note, by each note's `created` or `date` property, else its file's date: the graph view plays it; the answer lists the dots in the order they appear")
            .example(r#"{}"#)
            .keeps_document(),
        CommandSpec::new("graph.setLocalDepth", "Local Graph Depth", "Settings › Graph", set_local_depth)
            .note("how far a local graph reaches when it opens")
            .example(r#"{"depth": 2}"#)
            .keeps_document(),
        CommandSpec::new("graph.data", "Graph Data", "View › Graph", data)
            .note("default: what the graph view shows")
            .example(r#"{"tags": true}"#)
            .keeps_document(),
        CommandSpec::new("graph.exportSvg", "Export Graph as SVG", "View › Graph", export_svg)
            .example(r#"{"width": 800}"#)
            .keeps_document(),
    ]
}

/// The note a command is about: the one `given`, else the active one.
pub(crate) fn active_or(s: &Session, given: Option<&str>) -> Result<VaultPath, CmdError> {
    let path = given.map(str::to_string).or_else(|| active_note(s));
    let path = path.ok_or_else(|| CmdError::Params("`path` is required when no vault note is open".into()))?;
    s.graph.resolve(&path).cloned().ok_or_else(|| CmdError::Params(format!("no note `{path}` in the vault")))
}

/// The active note's vault path, if it is a note of the open vault.
pub fn active_note(s: &Session) -> Option<String> {
    let path = s.tab.path.as_ref()?;
    crate::vault::note_path(s, path).map(|n| n.as_str().to_string())
}

fn shown(s: &Session) -> Option<&'static str> {
    if s.tab.graph_view.is_some() { None } else { Some("the graph view isn't open") }
}

/// `q` with the filters `v` sets.
fn filters(mut q: GraphQuery, v: &Filters) -> Result<GraphQuery, CmdError> {
    if let Some(b) = v.tags {
        q.tags = b;
    }
    if let Some(b) = v.unresolved {
        q.unresolved = b;
    }
    if let Some(b) = v.orphans {
        q.orphans = b;
    }
    if let Some(t) = &v.search {
        q.search = t.chars().take(200).collect();
    }
    if let Some(d) = v.depth {
        q.depth = Some(d)
            .filter(|d| (1..=MAX_DEPTH).contains(d))
            .ok_or_else(|| CmdError::Params(format!("`depth` is 1 to {MAX_DEPTH}")))?;
    }
    Ok(q)
}

impl Session {
    /// What the side panel's local graph shows: the active note, as far as the setting says,
    /// with the graph view's last filters but its search.
    pub fn side_graph_query(&self) -> Option<GraphQuery> {
        let center = Some(active_note(self)?);
        let depth = self.options.local_graph_depth.clamp(1, MAX_DEPTH);
        let excluded = self.options.excluded.clone();
        Some(GraphQuery { center, depth, search: String::new(), excluded, ..self.graph_filters.clone() })
    }

    /// What the graph view shows now: its filters, centred on the active note if local.
    pub fn graph_query(&self) -> Option<GraphQuery> {
        let view = self.tab.graph_view.as_ref()?;
        let mut q = view.query.clone();
        q.center = if view.local { Some(active_note(self).unwrap_or_default()) } else { None };
        q.excluded.clone_from(&self.options.excluded);
        Some(q)
    }
}

fn opened(s: &mut Session, view: GraphView) -> CmdResult {
    s.tab.graph_view = Some(view);
    let q = s.graph_query().unwrap_or_default();
    let d = graph_view::build(&s.graph, &q);
    Ok(json!({"view": s.tab.graph_view, "nodes": d.nodes.len(), "links": d.links.len(), "tab": s.active_tab()}))
}

/// The filters a graph opens with: the active tab's, else the last ones used.
fn base_query(s: &Session) -> GraphQuery {
    s.tab.graph_view.as_ref().map(|g| g.query.clone()).unwrap_or_else(|| s.graph_filters.clone())
}

fn open_global(s: &mut Session, v: OpenGlobal) -> CmdResult {
    let query = filters(base_query(s), &filters_of!(v, None))?;
    if v.new_tab == Some(true) || s.opens_beside() {
        if s.tab_count() >= crate::tabs::MAX_TABS {
            return Err(CmdError::Failed(format!("at most {} tabs are open at once", crate::tabs::MAX_TABS)));
        }
        crate::cmd::workspace::leave(s)?;
        s.push_tab();
    }
    show_vault_graph(s, query)
}

/// The whole vault's graph in the active tab.
fn show_vault_graph(s: &mut Session, query: GraphQuery) -> CmdResult {
    s.graph_filters = query.clone();
    opened(s, GraphView { local: false, query, ..GraphView::default() })
}

/// A step of the graph cycle (`Mod+G`, `Mod+Shift+G`): what a tab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CycleView {
    /// The note.
    Note,
    /// The whole vault's graph.
    VaultGraph,
    /// The graph around the note.
    NoteGraph,
}

/// Where the cycle goes from what the tab shows, forward or back. Three views put each one a
/// single key from the other two. Without a note there is no local graph: the cycle is the view
/// and the vault's graph.
pub fn cycle_target(s: &Session, forward: bool) -> CycleView {
    use CycleView::{Note, NoteGraph, VaultGraph};
    let shown = match &s.tab.graph_view {
        None => Note,
        Some(view) if view.local => NoteGraph,
        Some(_) => VaultGraph,
    };
    if active_note(s).is_none() {
        return if shown == Note { VaultGraph } else { Note };
    }
    match (shown, forward) {
        (Note, true) | (NoteGraph, false) => VaultGraph,
        (VaultGraph, true) | (Note, false) => NoteGraph,
        (NoteGraph, true) | (VaultGraph, false) => Note,
    }
}

/// One step of the cycle, always in the tab: a graph lies over the tab's note, so a new tab (what
/// `graph.openGlobal` opens from a pinned one) would have no note to come back to.
fn cycle(s: &mut Session, forward: bool) -> CmdResult {
    match cycle_target(s, forward) {
        CycleView::Note => s.run("graph.close", &json!({})),
        CycleView::VaultGraph => show_vault_graph(s, base_query(s)),
        CycleView::NoteGraph => s.run("graph.openLocal", &json!({})),
    }
}

fn cycle_next(s: &mut Session, _: NoParams) -> CmdResult {
    cycle(s, true)
}

fn cycle_previous(s: &mut Session, _: NoParams) -> CmdResult {
    cycle(s, false)
}

/// Over the graph view: the whole vault's graph becomes the note's local graph, and back.
fn toggle_scope(s: &mut Session, _: NoParams) -> CmdResult {
    let local = s.tab.graph_view.as_ref().is_some_and(|g| g.local);
    s.run(if local { "graph.openGlobal" } else { "graph.openLocal" }, &json!({}))
}

fn open_local(s: &mut Session, v: OpenLocal) -> CmdResult {
    let was_local = s.tab.graph_view.as_ref().is_some_and(|g| g.local);
    let mut base = base_query(s);
    if !was_local {
        base.depth = s.options.local_graph_depth.clamp(1, MAX_DEPTH);
    }
    let query = filters(base, &filters_of!(v, v.depth))?;
    s.graph_filters = query.clone();
    opened(s, GraphView { local: true, query, ..GraphView::default() })
}

/// The graph button: the open note's local graph, else the whole vault's; `global` and
/// `newTab` (what Mod+click on the button asks) open the whole vault's in a new tab.
fn open(s: &mut Session, v: Open) -> CmdResult {
    // The graph counts the notes of the vault as they are now: notes another program added
    // since the index last caught up come in first.
    let _ = crate::disk::refresh(s);
    let global = v.global == Some(true) || v.new_tab == Some(true);
    if global || active_note(s).is_none() {
        let new_tab = v.new_tab == Some(true);
        let all = OpenGlobal { new_tab: Some(new_tab), tags: None, unresolved: None, orphans: None, search: None };
        return open_global(s, all);
    }
    open_local(s, OpenLocal { depth: None, tags: None, unresolved: None, orphans: None, search: None })
}

fn zoom(s: &mut Session, step: i8) -> CmdResult {
    let view = s.tab.graph_view.as_mut().ok_or_else(|| CmdError::Disabled("the graph view isn't open".into()))?;
    view.zoom = ZoomAsk { serial: view.zoom.serial.wrapping_add(1), step };
    Ok(json!({"zoom": view.zoom}))
}

fn zoom_in(s: &mut Session, _: NoParams) -> CmdResult {
    zoom(s, 1)
}

fn zoom_out(s: &mut Session, _: NoParams) -> CmdResult {
    zoom(s, -1)
}

fn zoom_fit(s: &mut Session, _: NoParams) -> CmdResult {
    zoom(s, 0)
}

fn set_local_depth(s: &mut Session, v: Depth) -> CmdResult {
    let depth = Some(v.depth)
        .filter(|d| (1..=MAX_DEPTH).contains(d))
        .ok_or_else(|| CmdError::Params(format!("`depth` is 1 to {MAX_DEPTH}")))?;
    s.options.local_graph_depth = depth;
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    Ok(json!({"depth": depth, "settings": report}))
}

fn close(s: &mut Session, _: NoParams) -> CmdResult {
    s.tab.graph_view = None;
    Ok(json!({"view": null}))
}

/// A graph a command asks for.
struct Asked {
    query: GraphQuery,
    data: GraphData,
    layout: Option<Layout>,
    /// The map it is laid out on, when it is by subject.
    map: Option<Arc<Atlas>>,
}

/// The graph a `graph.data` or `graph.exportSvg` call asks for, laid out when `layout`; `map`: by subject
/// (`None`: as the vault's setting says, when it can have a map).
fn asked(
    s: &mut Session,
    note: Option<&str>,
    v: &Filters,
    ticks: Option<usize>,
    layout: bool,
    map: Option<bool>,
) -> Result<Asked, CmdError> {
    let mut q = filters(s.graph_query().unwrap_or_default(), v)?;
    q.excluded.clone_from(&s.options.excluded);
    if let Some(note) = note {
        let n = s.graph.resolve(note).ok_or_else(|| CmdError::Params(format!("no note `{note}` in the vault")))?;
        q.center = Some(n.as_str().to_string());
    }
    let mut d = graph_view::build(&s.graph, &q);
    crate::cmd::graph_settings::colour_nodes(s, &mut d);
    if !layout {
        return Ok(Asked { query: q, data: d, layout: None, map: None });
    }
    let by_setting = s.options.graph.layout == GraphLayout::Subjects && crate::vault_map::refused(s).is_none();
    if map.unwrap_or(by_setting) {
        let map = crate::vault_map::current(s)?;
        let l = graph_view::on_map(&d, &map);
        return Ok(Asked { query: q, data: d, layout: Some(l), map: Some(map) });
    }
    let ticks = ticks.unwrap_or(SETTLE_TICKS).min(MAX_TICKS);
    let mut l = Layout::new(d.nodes.len());
    l.forces = s.options.graph.forces();
    l.settle(&d, ticks);
    Ok(Asked { query: q, data: d, layout: Some(l), map: None })
}

fn data(s: &mut Session, v: Data) -> CmdResult {
    let layout = v.layout.unwrap_or(true);
    let asked = asked(s, v.note.as_deref(), &filters_of!(v, v.depth), v.ticks, layout, v.map)?;
    let Asked { query: q, data: d, layout: l, map } = asked;
    let regions = map.as_ref().map(|m| graph_view::regions(&d, m)).unwrap_or_default();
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
                if map.is_some() {
                    o.insert("region".into(), json!(regions.get(i).copied().flatten()));
                }
            }
            o
        })
        .collect();
    let mut out = json!({
        "query": q,
        "nodes": nodes,
        "links": d.links,
        "truncated": d.truncated,
    });
    if let Some((map, o)) = map.zip(out.as_object_mut()) {
        o.insert("regions".into(), super::map::told_regions(&map));
    }
    Ok(out)
}

/// Each dot's date: a note's `created` or `date` property, else its file's (seconds since
/// 1970); `None` for tags and missing notes.
pub fn births(s: &Session, data: &GraphData) -> Vec<Option<i64>> {
    let Some(root) = s.vault_root.as_ref() else { return vec![None; data.nodes.len()] };
    data.nodes
        .iter()
        .map(|n| {
            if n.kind != graph_view::NodeKind::Note {
                return None;
            }
            let path = root.join(&n.id);
            io::read_head(&s.access, &path, FRONTMATTER_HEAD)
                .ok()
                .and_then(|t| graph_view::date_from_frontmatter(&t))
                .or_else(|| io::file_birth(&s.access, &path))
        })
        .collect()
}

/// Bytes read from the start of a note to find its date.
const FRONTMATTER_HEAD: usize = 4096;

/// `YYYY-MM-DD` of a date in seconds since 1970.
fn day(secs: i64) -> String {
    crate::clock::format("YYYY-MM-DD", &crate::clock::DateTime::from_unix(secs))
}

fn timelapse(s: &mut Session, v: Timelapse) -> CmdResult {
    let d = asked(s, v.note.as_deref(), &filters_of!(v, v.depth), None, false, None)?.data;
    let t = graph_view::timeline(&d, &births(s, &d));
    if let Some(view) = s.tab.graph_view.as_mut() {
        view.timelapse = view.timelapse.wrapping_add(1);
    }
    let steps: Vec<Value> = t
        .order
        .iter()
        .filter_map(|&i| {
            let i = i as usize;
            let n = d.nodes.get(i)?;
            let from = t.parent.get(i).copied().flatten().and_then(|p| d.nodes.get(p as usize)).map(|p| p.id.clone());
            Some(json!({
                "id": n.id,
                "kind": n.kind,
                "born": t.born.get(i).copied().flatten().map(day),
                "at": (f64::from(t.appear.get(i).copied().unwrap_or(0.0)) * 1000.0).round() / 1000.0,
                "from": from,
            }))
        })
        .collect();
    let first = t.born.iter().flatten().min().copied().map(day);
    let last = t.born.iter().flatten().max().copied().map(day);
    Ok(json!({"steps": steps, "from": first, "to": last, "playing": s.tab.graph_view.is_some()}))
}

fn export_svg(s: &mut Session, v: ExportSvg) -> CmdResult {
    let width = v.width.filter(|w| w.is_finite()).unwrap_or(1200.0).clamp(64.0, 16_384.0) as f32;
    let asked = asked(s, v.note.as_deref(), &filters_of!(v, v.depth), None, true, v.map)?;
    let Asked { query: q, data: d, layout: l, map } = asked;
    let l = l.unwrap_or_default();
    let mut look = graph_view::graph_look(s.appearance.theme(), map.is_some());
    look.node_size = s.options.graph.node_size;
    look.link_width = s.options.graph.link_width;
    let current = q.center.clone().or_else(|| active_note(s));
    let film = if v.animate == Some(true) {
        let seconds = v.seconds.filter(|x| x.is_finite()).unwrap_or(12.0).clamp(1.0, 600.0) as f32;
        Some((graph_view::timeline(&d, &births(s, &d)), seconds))
    } else {
        None
    };
    let film = film.as_ref().map(|(t, s)| (t, *s));
    let svg = graph_view::svg_animated(&d, &l, &look, current.as_deref(), width, film, map.as_deref());
    let Some(path) = v.path.as_deref() else {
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
