//! The graph view's settings ([`crate::graph_view::settings`]): forces, display, colour groups.

use serde_json::{Value, json};

use crate::graph_view::settings::{self, ColorGroup, GraphSettings, is_color};
use crate::graph_view::{GraphData, NodeKind};
use crate::params::NoParams;
use crate::query::Query;
use crate::{CmdError, CmdResult, CommandSpec, Session, io, params};

params! {
    pub struct Forces {
        /// The pull toward the centre, 0 to 1.
        center: Option<f64>,
        /// How hard dots push each other away, 0 to 1000.
        repel: Option<f64>,
        /// How hard links pull, 0 to 1.
        link: Option<f64>,
        /// A link's rest length, 10 to 500.
        distance: Option<f64>,
        /// Write it to the vault's settings (false: while a slider moves).
        save: Option<bool> = true,
    }
}

params! {
    pub struct Display {
        /// Dots' size, 0.2 to 5 times the theme's.
        node_size: Option<f64>,
        /// Links' thickness, 0.1 to 5 times the theme's.
        link_width: Option<f64>,
        /// Higher shows labels sooner, -3 to 3.
        text_fade: Option<f64>,
        /// Arrows on links.
        arrows: Option<bool>,
        /// Write it to the vault's settings (false: while a slider moves).
        save: Option<bool> = true,
    }
}

params! {
    pub struct NewGroup {
        /// In the search pane's language.
        query: String,
        /// `#rrggbb` (default: the next of six colours).
        color: Option<String>,
    }
}

params! {
    pub struct SetGroup {
        /// From `options.graph.groups`, in order.
        index: usize,
        query: Option<String>,
        /// `#rrggbb`.
        color: Option<String>,
        /// Write it to the vault's settings (false: while it is typed).
        save: Option<bool> = true,
    }
}

params! {
    pub struct Group {
        /// From `options.graph.groups`, in order.
        index: usize,
    }
}

fn need_vault(s: &Session) -> Option<&'static str> {
    if s.vault_root.is_none() { Some("no vault is open") } else { None }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    let place = "View › Graph";
    vec![
        CommandSpec::new("graph.setForces", "Set Graph Forces", place, set_forces)
            .example(r#"{"repel": 200, "distance": 80}"#)
            .when(need_vault)
            .keeps_document(),
        CommandSpec::new("graph.setDisplay", "Set Graph Display", place, set_display)
            .example(r#"{"nodeSize": 1.5, "arrows": true}"#)
            .when(need_vault)
            .keeps_document(),
        CommandSpec::new("graph.resetSettings", "Reset Graph Settings", place, reset)
            .note("forces and display; the colour groups and the layout stay")
            .when(need_vault)
            .keeps_document(),
        CommandSpec::new("graph.addGroup", "New Colour Group", place, add_group)
            .note("the notes a search finds take this colour; the first group wins")
            .example(r##"{"query": "tag:#project", "color": "#c0623e"}"##)
            .when(need_vault)
            .keeps_document(),
        CommandSpec::new("graph.setGroup", "Change Colour Group", place, set_group)
            .not_in_palette()
            .example(r##"{"index": 0, "color": "#3e7fbf"}"##)
            .when(need_vault)
            .keeps_document(),
        CommandSpec::new("graph.removeGroup", "Remove Colour Group", place, remove_group)
            .not_in_palette()
            .example(r#"{"index": 0}"#)
            .when(need_vault)
            .keeps_document(),
    ]
}

/// Save the vault's options if asked; the answer: the settings now.
pub(crate) fn answer(s: &Session, save: bool) -> CmdResult {
    let report = if save { s.options.save(&s.access, s.settings_dir().as_deref()) } else { Value::Null };
    let graph = serde_json::to_value(&s.options.graph).map_err(|e| CmdError::Failed(e.to_string()))?;
    Ok(json!({"graph": graph, "settings": report}))
}

/// Put `value`, if any, into `field`: within the setting's range by [`GraphSettings::clamped`].
fn set(field: &mut f32, value: Option<f64>) {
    if let Some(v) = value {
        *field = v as f32;
    }
}

fn set_forces(s: &mut Session, v: Forces) -> CmdResult {
    let g = &mut s.options.graph;
    set(&mut g.center, v.center);
    set(&mut g.repel, v.repel);
    set(&mut g.link, v.link);
    set(&mut g.distance, v.distance);
    s.options.graph = std::mem::take(&mut s.options.graph).clamped();
    answer(s, v.save != Some(false))
}

fn set_display(s: &mut Session, v: Display) -> CmdResult {
    let g = &mut s.options.graph;
    set(&mut g.node_size, v.node_size);
    set(&mut g.link_width, v.link_width);
    set(&mut g.text_fade, v.text_fade);
    if let Some(a) = v.arrows {
        g.arrows = a;
    }
    s.options.graph = std::mem::take(&mut s.options.graph).clamped();
    answer(s, v.save != Some(false))
}

fn reset(s: &mut Session, _: NoParams) -> CmdResult {
    let kept = std::mem::take(&mut s.options.graph);
    let GraphSettings { groups, layout, vectors, .. } = kept;
    s.options.graph = GraphSettings { groups, layout, vectors, ..GraphSettings::default() };
    answer(s, true)
}

/// A search as a group keeps it.
fn query_of(text: &str) -> Result<String, CmdError> {
    if text.len() > settings::MAX_QUERY {
        return Err(CmdError::Params(format!("a query takes at most {} bytes", settings::MAX_QUERY)));
    }
    Ok(text.to_string())
}

fn color_of(text: &str) -> Result<String, CmdError> {
    if !is_color(text) {
        return Err(CmdError::Params("a colour is `#rrggbb`".into()));
    }
    Ok(text.to_ascii_lowercase())
}

fn add_group(s: &mut Session, v: NewGroup) -> CmdResult {
    let groups = &mut s.options.graph.groups;
    if groups.len() >= settings::MAX_GROUPS {
        return Err(CmdError::Failed(format!("at most {} colour groups", settings::MAX_GROUPS)));
    }
    let turn = settings::GROUP_COLORS.get(groups.len() % settings::GROUP_COLORS.len()).copied().unwrap_or("#808080");
    let color = color_of(v.color.as_deref().unwrap_or(turn))?;
    groups.push(ColorGroup { query: query_of(&v.query)?, color });
    answer(s, true)
}

fn set_group(s: &mut Session, v: SetGroup) -> CmdResult {
    let count = s.options.graph.groups.len();
    let group = s
        .options
        .graph
        .groups
        .get_mut(v.index)
        .ok_or_else(|| CmdError::Params(format!("no colour group {} (there are {count})", v.index)))?;
    if let Some(q) = &v.query {
        group.query = query_of(q)?;
    }
    if let Some(c) = &v.color {
        group.color = color_of(c)?;
    }
    answer(s, v.save != Some(false))
}

fn remove_group(s: &mut Session, v: Group) -> CmdResult {
    let groups = &mut s.options.graph.groups;
    if v.index >= groups.len() {
        return Err(CmdError::Params(format!("no colour group {} (there are {})", v.index, groups.len())));
    }
    groups.remove(v.index);
    answer(s, true)
}

/// Give the notes of `data` the colour of the first group that finds them. A group looking
/// at notes' text reads them, so a window does this when the groups or the files change, not
/// at each frame.
pub fn colour_nodes(s: &Session, data: &mut GraphData) {
    let wanted = s.options.graph.groups.iter().filter(|g| !g.query.trim().is_empty());
    // (`[property]` looks at the note too, which `has_content_terms` doesn't count.)
    let read = wanted.clone().any(|g| g.query.contains('[') || Query::parse(&g.query, false).has_content_terms());
    let groups: Vec<(Query, [u8; 3])> =
        wanted.filter_map(|g| Some((Query::parse(&g.query, false), GraphSettings::rgb(&g.color)?))).collect();
    if groups.is_empty() {
        return;
    }
    let root = s.vault_root.clone();
    for node in data.nodes.iter_mut().filter(|n| n.kind == NodeKind::Note) {
        let Ok(path) = pyrite_model::VaultPath::new(&node.id) else { continue };
        let full = root.as_ref().map(|r| r.join(path.as_str()));
        let open = full.is_some() && full.as_ref() == s.tab.path.as_ref();
        let doc = match (&full, read && !open) {
            (Some(f), true) => io::open_path(&s.access, f).map(|(d, _)| d).unwrap_or_default(),
            _ if open => s.tab.doc.clone(),
            _ => pyrite_model::Document::default(),
        };
        let found = groups.iter().find(|(q, _)| super::search::note_matches(q, &s.graph, &path, &doc));
        node.color = found.map(|(_, rgb)| *rgb);
    }
}
