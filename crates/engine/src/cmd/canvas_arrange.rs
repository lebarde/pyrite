//! Canvas commands that place cards and move the view: duplicate, align, spread out and set
//! out ([`crate::canvas::layout`]), snapping, a read-only board, and the places the window
//! shows (the selection, a group, the card an arrow leads to). Each change is one undo step.

use serde_json::json;

use crate::canvas::layout::{self, Align, Arrange, GRID};
use crate::canvas::{Canvas, CanvasView, Card, Edge, FAR, inside};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// Most cards in one call.
const MAX_IDS: usize = 10_000;

crate::choice! {
    /// Where cards line up.
    pub enum AlignTo {
        Left = "left",
        Right = "right",
        Top = "top",
        Bottom = "bottom",
        /// Centres on one vertical line.
        CenterX = "centerX",
        /// Centres on one horizontal line.
        CenterY = "centerY",
    }
}

crate::choice! {
    /// How cards are set out.
    pub enum ArrangeAs {
        /// The same space between each, across.
        SpreadX = "spreadX",
        /// The same space between each, down.
        SpreadY = "spreadY",
        Row = "row",
        Column = "column",
        Grid = "grid",
    }
}

crate::choice! {
    /// Which end of an arrow.
    pub enum Toward {
        /// Where it goes.
        To = "to",
        /// Where it comes from.
        From = "from",
    }
}

params! {
    pub struct Duplicate {
        /// Card ids; a group's cards come along, and the arrows between the cards copied.
        ids: Vec<String>,
        /// Default: right of the cards, past them.
        dx: Option<f64>,
        /// Default: 0.
        dy: Option<f64>,
    }
}

params! {
    pub struct AlignCards {
        /// Card ids (two or more).
        ids: Vec<String>,
        to: AlignTo,
    }
}

params! {
    pub struct ArrangeCards {
        /// Card ids.
        ids: Vec<String>,
        how: ArrangeAs,
        /// Between cards in a row, a column or the grid; default 40.
        gap: Option<f64>,
    }
}

params! {
    pub struct SetSnap {
        /// Snap to the grid while dragging.
        grid: Option<bool>,
        /// Snap to the other cards' edges and centres.
        objects: Option<bool>,
    }
}

params! {
    pub struct CanvasOptions {
        /// Where a new canvas goes: the vault's root, the open file's folder, or `folder`.
        location: Option<crate::options::NewNoteLocation>,
        /// With "folder": a folder of the vault ("" for its root).
        folder: Option<String>,
        /// What the mouse wheel does: "zoom" or "pan".
        wheel: Option<crate::options::CanvasWheel>,
    }
}

params! {
    pub struct SetReadOnly {
        /// Default: the other way.
        on: Option<bool>,
    }
}

params! {
    pub struct ZoomTo {
        /// Card ids; none: the whole board.
        ids: Option<Vec<String>>,
    }
}

params! {
    pub struct JumpToGroup {
        /// A group's id or label; without it, the board's groups.
        group: Option<String>,
    }
}

params! {
    pub struct Follow {
        /// An arrow, or a card (its first arrow out, or in with "from").
        id: String,
        /// Default "to".
        toward: Option<Toward>,
    }
}

fn open(s: &Session) -> Option<&'static str> {
    if s.tab.canvas.is_some() { None } else { Some("no canvas is open") }
}

/// A board that can change: open and not read-only.
pub fn editable(s: &Session) -> Option<&'static str> {
    match &s.tab.canvas {
        Some(c) if c.read_only => Some(crate::canvas::READ_ONLY),
        Some(_) => None,
        None => Some("no canvas is open"),
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("canvas.duplicate", "Duplicate Cards", "Canvas", duplicate)
            .not_in_palette()
            .note("their copies, with the arrows between them, beside them, selected; one undo step")
            .example(r#"{"ids": ["abc"]}"#)
            .when(editable)
            .keeps_document(),
        CommandSpec::new("canvas.align", "Align Cards", "Canvas", align)
            .not_in_palette()
            .example(r#"{"ids": ["abc", "def"], "to": "left"}"#)
            .when(editable)
            .keeps_document(),
        CommandSpec::new("canvas.arrange", "Arrange Cards", "Canvas", arrange)
            .not_in_palette()
            .note("spreadX and spreadY keep the first and last cards where they are")
            .example(r#"{"ids": ["abc", "def"], "how": "row"}"#)
            .when(editable)
            .keeps_document(),
        CommandSpec::new("canvas.setOptions", "Canvas Options", "Settings › Canvas", set_options)
            .note("where a new canvas goes, what the wheel does over one (Ctrl with it does the other)")
            .example(r#"{"location": "folder", "folder": "Boards", "wheel": "pan"}"#)
            .keeps_document(),
        CommandSpec::new("canvas.setSnap", "Snap to Grid and Cards", "Canvas", set_snap)
            .note("while a card is dragged or resized in the window; saved with the vault")
            .example(r#"{"grid": true, "objects": false}"#)
            .keeps_document(),
        CommandSpec::new("canvas.setReadOnly", "Toggle Read-only Canvas", "Canvas", set_read_only)
            .note("the board then pans, zooms and opens its cards, and changes nothing")
            .when(open)
            .keeps_document(),
        CommandSpec::new("canvas.zoomToSelection", "Zoom to Selection", "Canvas", zoom_to)
            .note("without ids: the whole board")
            .example(r#"{"ids": ["abc"]}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("canvas.jumpToGroup", "Jump to Group", "Canvas", jump_to_group)
            .shows(crate::shows::Shows::Picks("group", crate::shows::List::Groups))
            .example(r#"{"group": "Ideas"}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("canvas.followArrow", "Follow Arrow", "Canvas", follow)
            .not_in_palette()
            .note("the card reached is shown and selected")
            .example(r#"{"id": "abc"}"#)
            .when(open)
            .keeps_document(),
    ]
}

fn board(s: &mut Session) -> Result<&mut CanvasView, CmdError> {
    s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open".into()))
}

fn short(id: &str) -> String {
    id.chars().take(40).collect()
}

fn check_ids(c: &Canvas, ids: &[String]) -> Result<(), CmdError> {
    if ids.len() > MAX_IDS {
        return Err(CmdError::Params(format!("at most {MAX_IDS} cards")));
    }
    match ids.iter().find(|id| c.card(id).is_none()) {
        Some(id) => Err(CmdError::Params(format!("no card `{}`", short(id)))),
        None => Ok(()),
    }
}

fn units(v: f64) -> i64 {
    if v.is_finite() { v.round().clamp(-(FAR as f64), FAR as f64) as i64 } else { 0 }
}

fn duplicate(s: &mut Session, v: Duplicate) -> CmdResult {
    let access = s.access.clone();
    let view = board(s)?;
    let seed = super::canvas::now_seed().wrapping_add(view.version);
    let copies = view.change(&access, |c| {
        check_ids(c, &v.ids)?;
        let taken = inside(c, &v.ids);
        let (x0, _, x1, _) = layout::bounds_of(c, &taken).ok_or_else(|| CmdError::Params("no cards to copy".into()))?;
        let dx = v.dx.map_or(x1.saturating_sub(x0).saturating_add(40), units);
        let dy = v.dy.map_or(0, units);
        let mut map: Vec<(String, String)> = Vec::with_capacity(taken.len());
        // Each copy goes on the board at once: the next fresh id is checked against it.
        let mut groups_at = c.nodes.iter().take_while(|n| n.kind == "group").count();
        for (n, id) in taken.iter().enumerate() {
            let Some(card) = c.card(id) else { continue };
            let mut copy = card.clone();
            copy.id = c.new_id(seed.wrapping_add(n as u64));
            copy.x = copy.x.saturating_add(dx).clamp(-FAR, FAR);
            copy.y = copy.y.saturating_add(dy).clamp(-FAR, FAR);
            map.push((id.clone(), copy.id.clone()));
            // Groups are drawn first: under the cards.
            if copy.kind == "group" {
                c.nodes.insert(groups_at.min(c.nodes.len()), copy);
                groups_at += 1;
            } else {
                c.nodes.push(copy);
            }
        }
        let new_of = |old: &str| map.iter().find(|(o, _)| o == old).map(|(_, n)| n.clone());
        let arrows: Vec<Edge> = c
            .edges
            .iter()
            .filter_map(|e| Some(Edge { from_node: new_of(&e.from_node)?, to_node: new_of(&e.to_node)?, ..e.clone() }))
            .collect();
        for (n, mut e) in arrows.into_iter().enumerate() {
            e.id = c.new_id(seed.wrapping_add(taken.len() as u64).wrapping_add(n as u64));
            c.edges.push(e);
        }
        Ok(map)
    })?;
    let ids: Vec<String> = copies.iter().map(|(_, n)| n.clone()).collect();
    // The copies are selected, where they are.
    board(s)?.show(None, ids.clone());
    let pairs: serde_json::Map<String, serde_json::Value> = copies.iter().map(|(o, n)| (o.clone(), json!(n))).collect();
    Ok(json!({"ids": ids, "copies": pairs}))
}

fn align(s: &mut Session, v: AlignCards) -> CmdResult {
    let how = match v.to {
        AlignTo::Left => Align::Left,
        AlignTo::Right => Align::Right,
        AlignTo::Top => Align::Top,
        AlignTo::Bottom => Align::Bottom,
        AlignTo::CenterX => Align::CenterX,
        AlignTo::CenterY => Align::CenterY,
    };
    place(s, &v.ids, |c, ids| layout::align(c, ids, how))
}

fn arrange(s: &mut Session, v: ArrangeCards) -> CmdResult {
    let how = match v.how {
        ArrangeAs::SpreadX => Arrange::SpreadX,
        ArrangeAs::SpreadY => Arrange::SpreadY,
        ArrangeAs::Row => Arrange::Row,
        ArrangeAs::Column => Arrange::Column,
        ArrangeAs::Grid => Arrange::Grid,
    };
    let gap = v.gap.map_or(2 * GRID, units).clamp(0, FAR);
    place(s, &v.ids, |c, ids| layout::arrange(c, ids, how, gap))
}

/// Move the cards `ids` as `moves` says, as one change; what moved.
fn place(
    s: &mut Session,
    ids: &[String],
    moves: impl FnOnce(&Canvas, &[String]) -> Vec<(String, i64, i64)>,
) -> CmdResult {
    let access = s.access.clone();
    let moved = board(s)?.change(&access, |c| {
        check_ids(c, ids)?;
        let m = moves(c, ids);
        layout::apply(c, &m);
        Ok(m.into_iter().map(|(id, ..)| id).collect::<Vec<_>>())
    })?;
    Ok(json!({"moved": moved}))
}

fn set_snap(s: &mut Session, v: SetSnap) -> CmdResult {
    if let Some(g) = v.grid {
        s.options.canvas_snap_grid = g;
    }
    if let Some(o) = v.objects {
        s.options.canvas_snap_objects = o;
    }
    let report =
        (v.grid.is_some() || v.objects.is_some()).then(|| s.options.save(&s.access, s.settings_dir().as_deref()));
    Ok(json!({"grid": s.options.canvas_snap_grid, "objects": s.options.canvas_snap_objects, "settings": report}))
}

fn set_options(s: &mut Session, v: CanvasOptions) -> CmdResult {
    if let Some(folder) = &v.folder {
        let folder = folder.trim().trim_matches('/');
        if !folder.is_empty() {
            pyrite_model::VaultPath::new(folder)?;
        }
        s.options.canvas_folder = folder.to_string();
    }
    if let Some(location) = v.location {
        s.options.canvas_location = location;
    }
    if let Some(wheel) = v.wheel {
        s.options.canvas_wheel = wheel;
    }
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    let o = &s.options;
    Ok(json!({"location": o.canvas_location, "folder": o.canvas_folder, "wheel": o.canvas_wheel, "settings": report}))
}

/// The folder a new canvas goes in, by Settings › Canvas (`""`: the vault's root).
pub fn new_canvas_folder(s: &Session) -> String {
    use crate::options::NewNoteLocation;
    match s.options.canvas_location {
        NewNoteLocation::Root => String::new(),
        NewNoteLocation::Folder => s.options.canvas_folder.clone(),
        NewNoteLocation::Current => s
            .tab
            .path
            .as_deref()
            .and_then(|p| crate::vault::note_path(s, p))
            .and_then(|n| n.parent())
            .map(|f| f.as_str().to_string())
            .unwrap_or_default(),
    }
}

/// Which snapping is on (the window's drags use it).
pub fn snap(s: &Session) -> layout::Snap {
    layout::Snap { grid: s.options.canvas_snap_grid, objects: s.options.canvas_snap_objects }
}

fn set_read_only(s: &mut Session, v: SetReadOnly) -> CmdResult {
    let view = board(s)?;
    view.read_only = v.on.unwrap_or(!view.read_only);
    Ok(json!({"readOnly": view.read_only}))
}

fn zoom_to(s: &mut Session, v: ZoomTo) -> CmdResult {
    let view = board(s)?;
    let bounds = match v.ids.as_deref() {
        Some(ids) if !ids.is_empty() => {
            check_ids(&view.canvas, ids)?;
            layout::bounds_of(&view.canvas, ids)
        }
        _ => view.canvas.bounds(),
    };
    let b = bounds.unwrap_or((0, 0, 0, 0));
    view.show(Some(b), Vec::new());
    Ok(json!({"bounds": [b.0, b.1, b.2, b.3]}))
}

/// A group's name as the board shows it: its label, else its id.
fn group_name(g: &Card) -> String {
    g.label.clone().filter(|l| !l.trim().is_empty()).unwrap_or_else(|| g.id.clone())
}

fn jump_to_group(s: &mut Session, v: JumpToGroup) -> CmdResult {
    let view = board(s)?;
    let groups = view.canvas.nodes.iter().filter(|c| c.kind == "group");
    let Some(name) = v.group.as_deref() else {
        let mut names: Vec<String> = groups.map(group_name).collect();
        names.sort_by_key(|n| n.to_lowercase());
        return Ok(json!({"groups": names}));
    };
    let mut groups = view.canvas.nodes.iter().filter(|c| c.kind == "group");
    let g = groups
        .clone()
        .find(|g| g.id == name)
        .or_else(|| groups.find(|g| group_name(g) == name))
        .ok_or_else(|| CmdError::Params(format!("no group `{}` on this canvas", short(name))))?;
    let (id, b) = (g.id.clone(), layout::rect(g));
    view.show(Some(b), vec![id.clone()]);
    Ok(json!({"id": id}))
}

fn follow(s: &mut Session, v: Follow) -> CmdResult {
    let back = v.toward == Some(Toward::From);
    let view = board(s)?;
    let c = &view.canvas;
    let edge = match c.edges.iter().find(|e| e.id == v.id) {
        Some(e) => e,
        None if c.card(&v.id).is_some() => {
            c.edges.iter().find(|e| if back { e.to_node == v.id } else { e.from_node == v.id }).ok_or_else(|| {
                CmdError::Failed(format!("no arrow {} this card", if back { "reaches" } else { "leaves" }))
            })?
        }
        None => return Err(CmdError::Params(format!("no card or arrow `{}`", short(&v.id)))),
    };
    let to = if back { edge.from_node.clone() } else { edge.to_node.clone() };
    let card = c.card(&to).ok_or_else(|| CmdError::Failed(format!("the arrow leads to no card `{}`", short(&to))))?;
    let b = layout::rect(card);
    view.show(Some(b), vec![to.clone()]);
    Ok(json!({"id": to}))
}
