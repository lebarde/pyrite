//! Canvas commands: make a board, open it in a tab, add text cards, notes, links and groups,
//! move, resize, edit and remove them, join them with arrows, undo. Each change is saved to the
//! `.canvas` file at once (`crate::canvas`). The window draws the board and runs these.

use crate::shows::{List, Shows};
use std::path::Path;

use serde_json::json;

use crate::canvas::{CanvasView, Card, Edge, FAR, SIDES};
use crate::params::{FilePath, NoParams};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, io, params};

params! {
    pub struct NewCanvas {
        /// Default "Untitled", in the interface's language.
        name: Option<String>,
        /// Default: the location for new notes.
        folder: Option<String>,
        new_tab: Option<bool>,
    }
}

params! {
    pub struct OpenCanvas {
        /// A .canvas file. Without it: the vault's canvases, to choose.
        path: Option<FilePath>,
        new_tab: Option<bool>,
    }
}

params! {
    pub struct AddCard {
        /// Markdown.
        text: Option<String>,
        /// Default: right of the last card.
        x: Option<f64>,
        /// Default: right of the last card.
        y: Option<f64>,
        width: Option<f64>,
        height: Option<f64>,
        /// "1"…"6" or "#rrggbb".
        color: Option<String>,
    }
}

params! {
    pub struct AddNote {
        /// A file of the vault. Without it: the vault's notes, to choose.
        file: Option<String>,
        /// "#Heading".
        subpath: Option<String>,
        /// Default: right of the last card.
        x: Option<f64>,
        /// Default: right of the last card.
        y: Option<f64>,
        width: Option<f64>,
        height: Option<f64>,
        /// "1"…"6" or "#rrggbb".
        color: Option<String>,
    }
}

params! {
    pub struct AddMedia {
        /// A picture, PDF, sound or video of the vault; without it: the list of the vault's media.
        file: Option<String>,
        /// Default: right of the last card.
        x: Option<f64>,
        /// Default: right of the last card.
        y: Option<f64>,
        width: Option<f64>,
        height: Option<f64>,
        /// "1"…"6" or "#rrggbb".
        color: Option<String>,
    }
}

/// The most media `canvas.addMedia` lists.
const MAX_MEDIA: usize = 10_000;

params! {
    pub struct AddLink {
        /// A web address.
        url: String,
        /// Default: right of the last card.
        x: Option<f64>,
        /// Default: right of the last card.
        y: Option<f64>,
        width: Option<f64>,
        height: Option<f64>,
        /// "1"…"6" or "#rrggbb".
        color: Option<String>,
    }
}

params! {
    pub struct AddGroup {
        label: Option<String>,
        /// Card ids: the group goes around them (instead of a position and size).
        around: Option<Vec<String>>,
        /// Default: right of the last card.
        x: Option<f64>,
        /// Default: right of the last card.
        y: Option<f64>,
        width: Option<f64>,
        height: Option<f64>,
        /// "1"…"6" or "#rrggbb".
        color: Option<String>,
    }
}

params! {
    pub struct EditCard {
        /// The card.
        id: String,
        text: Option<String>,
        label: Option<String>,
        url: Option<String>,
        /// "1"…"6" or "#rrggbb"; "" removes it.
        color: Option<String>,
    }
}

params! {
    pub struct MoveCard {
        /// The card.
        id: String,
        x: f64,
        y: f64,
    }
}

params! {
    pub struct ResizeCard {
        /// The card.
        id: String,
        width: f64,
        height: f64,
    }
}

params! {
    pub struct Id {
        /// A card or an arrow.
        id: String,
    }
}

crate::choice! {
    pub enum Side {
        Top = "top",
        Right = "right",
        Bottom = "bottom",
        Left = "left",
    }
}

params! {
    pub struct Connect {
        /// A card id.
        from: String,
        /// A card id.
        to: String,
        from_side: Option<Side>,
        to_side: Option<Side>,
        label: Option<String>,
    }
}

/// Where a new card goes and its colour.
struct Place {
    x: Option<f64>,
    y: Option<f64>,
    width: Option<f64>,
    height: Option<f64>,
    color: Option<String>,
}

macro_rules! place_of {
    ($v:expr) => {
        Place { x: $v.x, y: $v.y, width: $v.width, height: $v.height, color: $v.color.clone() }
    };
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("canvas.new", "New Canvas", "Canvas", new_canvas)
            .note("an empty .canvas file, opened")
            .when(vault)
            .keeps_document(),
        CommandSpec::new("canvas.open", "Open Canvas", "Canvas", open_canvas)
            .shows(Shows::Picks("path", List::Files))
            .example(r##"{"path": "board.canvas"}"##)
            .when(vault)
            .keeps_document(),
        CommandSpec::new("canvas.addCard", "Add Card to Canvas", "Canvas", add_card)
            .example(r##"{"text": "An idea"}"##)
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.addNote", "Add Note to Canvas", "Canvas", add_note)
            .shows(Shows::Picks("file", List::Files))
            .example(r##"{"file": "Notes/A.md"}"##)
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.addMedia", "Add Media from Vault to Canvas", "Canvas", add_media)
            .shows(Shows::Picks("file", List::Media))
            .example(r##"{"file": "pictures/photo.png"}"##)
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.addLink", "Add Web Page to Canvas", "Canvas", add_link)
            .example(r##"{"url": "https://example.org"}"##)
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.addGroup", "Add Group to Canvas", "Canvas", add_group)
            .example(r##"{"label": "Ideas"}"##)
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.editCard", "Edit Card", "Canvas", edit_card)
            .not_in_palette()
            .example(r#"{"id": "card1", "text": "Changed"}"#)
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.moveCard", "Move Card", "Canvas", move_card)
            .not_in_palette()
            .example(r#"{"id": "card1", "x": 0, "y": 0}"#)
            .note("a group takes the cards inside it along")
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.resizeCard", "Resize Card", "Canvas", resize_card)
            .not_in_palette()
            .example(r#"{"id": "card1", "width": 300, "height": 200}"#)
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.removeCard", "Remove Card", "Canvas", remove_card)
            .not_in_palette()
            .example(r#"{"id": "card1"}"#)
            .note("its arrows go too")
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.connect", "Connect Cards", "Canvas", connect)
            .not_in_palette()
            .example(r#"{"from": "card1", "to": "card2"}"#)
            .note("an arrow")
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.disconnect", "Remove Arrow", "Canvas", disconnect)
            .not_in_palette()
            .example(r#"{"id": "arrow1"}"#)
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.undo", "Undo Canvas Change", "Canvas", undo)
            .when(|s| match &s.tab.canvas {
                Some(c) if c.read_only => Some(crate::canvas::READ_ONLY),
                Some(c) if !c.undo.is_empty() => None,
                Some(_) => Some("nothing to undo on this canvas"),
                None => Some("no canvas is open"),
            })
            .keeps_document(),
        CommandSpec::new("canvas.redo", "Redo Canvas Change", "Canvas", redo)
            .when(|s| match &s.tab.canvas {
                Some(c) if c.read_only => Some(crate::canvas::READ_ONLY),
                Some(c) if !c.redo.is_empty() => None,
                Some(_) => Some("nothing to redo on this canvas"),
                None => Some("no canvas is open"),
            })
            .keeps_document(),
        CommandSpec::new("canvas.data", "Canvas Data", "Canvas", data).when(open).keeps_document(),
    ]
}

fn vault(s: &Session) -> Option<&'static str> {
    if s.vault_root.is_some() { None } else { Some("open a vault first") }
}

fn open(s: &Session) -> Option<&'static str> {
    if s.tab.canvas.is_some() { None } else { Some("no canvas is open in this tab") }
}

/// Whether a path is a canvas file.
pub fn is_canvas(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("canvas"))
}

/// Open a `.canvas` file in the active tab (or a new one): what `file.open` does for one.
pub fn open_path(s: &mut Session, path: &Path, new_tab: bool) -> CmdResult {
    let view = CanvasView::open(&s.access, path)?;
    if let Some(i) = s.tab_with(&view.path) {
        crate::cmd::workspace::leave(s)?;
        s.switch_tab(i);
        return Ok(json!({"path": view.path, "tab": i}));
    }
    if new_tab || s.opens_beside() || (s.tab.dirty && s.tab.path.is_none()) {
        if s.tab_count() >= crate::tabs::MAX_TABS {
            return Err(CmdError::Failed(format!("at most {} tabs are open at once", crate::tabs::MAX_TABS)));
        }
        crate::cmd::workspace::leave(s)?;
        s.push_tab();
    } else {
        crate::cmd::workspace::leave(s)?;
        s.tab.doc = pyrite_model::Document::new();
        s.tab.sel = Selection::default();
        s.tab.path = None;
        s.tab.dirty = false;
        s.tab.history.clear();
        s.tab.redo.clear();
        // A new view in this tab, not an edit of its note.
        s.loaded = true;
    }
    s.tab.graph_view = None;
    s.tab.base = None;
    s.tab.media = None;
    let cards = view.canvas.nodes.len();
    let path = view.path.clone();
    s.tab.canvas = Some(view);
    Ok(json!({"path": path, "cards": cards, "tab": s.active_tab()}))
}

fn new_canvas(s: &mut Session, v: NewCanvas) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let default = crate::cmd::canvas_arrange::new_canvas_folder(s);
    let folder = v.folder.as_deref().unwrap_or(&default).trim_matches('/');
    let dir = if folder.is_empty() { root } else { root.join(pyrite_model::VaultPath::new(folder)?.as_str()) };
    let untitled = pyrite_i18n::tr(crate::options::DEFAULT_NOTE_NAME);
    let name = crate::appearance::file_name(v.name.as_deref().unwrap_or(untitled));
    let name = name.strip_suffix(".canvas").unwrap_or(&name).to_string();
    io::ensure_folder(&s.access, &dir)?;
    let path = io::free_name(&dir, &name, "canvas");
    io::write_text(&s.access, &path, &crate::canvas::Canvas::default().to_text())?;
    s.files_version = s.files_version.wrapping_add(1);
    let mut r = open_path(s, &path, v.new_tab == Some(true))?;
    if let (Some(o), Some(root)) = (r.as_object_mut(), &s.vault_root) {
        o.insert("created".into(), json!(io::vault_relative(root, &path)));
    }
    Ok(r)
}

fn open_canvas(s: &mut Session, v: OpenCanvas) -> CmdResult {
    let Some(raw) = v.path.as_deref() else {
        return super::file::files_to_choose(s, |p| p.to_ascii_lowercase().ends_with(".canvas"));
    };
    let path = match &s.vault_root {
        Some(root) if !Path::new(raw).is_absolute() => root.join(raw),
        _ => raw.into(),
    };
    if !is_canvas(&path) {
        return Err(CmdError::Params("`path` is a .canvas file".into()));
    }
    open_path(s, &path, v.new_tab == Some(true))
}

/// A number parameter as a coordinate or size.
fn coord(x: Option<f64>) -> Option<i64> {
    x.filter(|x| x.is_finite()).map(|x| x.round().clamp(-(FAR as f64), FAR as f64) as i64)
}

fn color(c: Option<&str>) -> Result<Option<String>, CmdError> {
    match c {
        None => Ok(None),
        Some(c) if matches!(c, "1" | "2" | "3" | "4" | "5" | "6") => Ok(Some(c.to_string())),
        Some(c) if c.len() == 7 && c.starts_with('#') && c.chars().skip(1).all(|h| h.is_ascii_hexdigit()) => {
            Ok(Some(c.to_lowercase()))
        }
        Some("") => Ok(None),
        Some(_) => Err(CmdError::Params("`color` is \"1\"…\"6\" or #rrggbb".into())),
    }
}

/// Add a card made by `make` (given its id and place); answer its id.
fn add(s: &mut Session, v: Place, kind: &str, size: (i64, i64), make: impl FnOnce(&mut Card)) -> CmdResult {
    let access = s.access.clone();
    let color = color(v.color.as_deref())?;
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    let seed = view.version.wrapping_add(view.canvas.nodes.len() as u64).wrapping_mul(31).wrapping_add(now_seed());
    let id = view.change(&access, |c| {
        let (fx, fy) = c.free_spot();
        let mut card = Card {
            id: c.new_id(seed),
            kind: kind.to_string(),
            x: coord(v.x).unwrap_or(fx),
            y: coord(v.y).unwrap_or(fy),
            width: coord(v.width).unwrap_or(size.0).clamp(20, FAR),
            height: coord(v.height).unwrap_or(size.1).clamp(20, FAR),
            color,
            ..Card::default()
        };
        make(&mut card);
        let id = card.id.clone();
        if kind == "group" {
            // Groups are drawn first: under the cards.
            c.nodes.insert(0, card);
        } else {
            c.nodes.push(card);
        }
        Ok(id)
    })?;
    Ok(json!({"id": id, "cards": s.tab.canvas.as_ref().map_or(0, |c| c.canvas.nodes.len())}))
}

pub(crate) fn now_seed() -> u64 {
    crate::clock::system_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)
}

fn add_card(s: &mut Session, v: AddCard) -> CmdResult {
    let text = v.text.as_deref().unwrap_or("").chars().take(100_000).collect::<String>();
    add(s, place_of!(v), "text", (250, 60), |c| c.text = Some(text))
}

fn add_note(s: &mut Session, v: AddNote) -> CmdResult {
    let Some(file) = v.file.as_deref() else {
        return super::file::files_to_choose(s, |p| p.to_ascii_lowercase().ends_with(".md"));
    };
    let file = file.trim().trim_start_matches('/').to_string();
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let vp = pyrite_model::VaultPath::new(&file)?;
    if !io::exists(&s.access, &root.join(vp.as_str())) {
        return Err(CmdError::Params(format!("no file `{file}` in the vault")));
    }
    let subpath = v.subpath.as_deref().map(|h| if h.starts_with('#') { h.to_string() } else { format!("#{h}") });
    add(s, place_of!(v), "file", (400, 400), |c| {
        c.file = Some(vp.as_str().to_string());
        c.subpath = subpath;
    })
}

/// A medium of the vault on the board (a file card, which shows a picture); without `file`, the
/// vault's media to choose from.
fn add_media(s: &mut Session, v: AddMedia) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let Some(file) = v.file.as_deref() else {
        let tree = io::scan_vault(&s.access, &root)?;
        return Ok(json!({"media": crate::attachments::media(&tree, MAX_MEDIA)}));
    };
    let file = file.trim().trim_start_matches('/').to_string();
    if !crate::attachments::is_media(&file) {
        return Err(CmdError::Params(format!(
            "`{file}` is not a picture, PDF, sound or video ({})",
            crate::attachments::MEDIA.join(", ")
        )));
    }
    let vp = pyrite_model::VaultPath::new(&file)?;
    if !io::exists(&s.access, &root.join(vp.as_str())) {
        return Err(CmdError::Params(format!("no file `{file}` in the vault")));
    }
    add(s, place_of!(v), "file", (400, 300), |c| c.file = Some(vp.as_str().to_string()))
}

fn add_link(s: &mut Session, v: AddLink) -> CmdResult {
    let url = v.url.as_str().trim().to_string();
    if url.is_empty() || url.len() > 4096 {
        return Err(CmdError::Params("`url` is a web address".into()));
    }
    add(s, place_of!(v), "link", (400, 300), |c| c.url = Some(url))
}

fn add_group(s: &mut Session, v: AddGroup) -> CmdResult {
    let label = v.label.as_deref().map(|l| l.chars().take(500).collect::<String>());
    // Around cards: their bounds and a margin.
    let around: Vec<String> = v.around.clone().unwrap_or_default();
    let mut place = place_of!(v);
    if !around.is_empty()
        && let Some(view) = &s.tab.canvas
    {
        let cards: Vec<&Card> = view.canvas.nodes.iter().filter(|n| around.contains(&n.id)).collect();
        if let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
            cards.iter().map(|n| n.x).min(),
            cards.iter().map(|n| n.y).min(),
            cards.iter().map(|n| n.x.saturating_add(n.width)).max(),
            cards.iter().map(|n| n.y.saturating_add(n.height)).max(),
        ) {
            place.x = Some(x0.saturating_sub(40) as f64);
            place.y = Some(y0.saturating_sub(60) as f64);
            place.width = Some(x1.saturating_sub(x0).saturating_add(80) as f64);
            place.height = Some(y1.saturating_sub(y0).saturating_add(100) as f64);
        }
    }
    add(s, place, "group", (500, 400), |c| c.label = label)
}

/// Change the card `id` with `f`.
fn change_card(s: &mut Session, id: &str, f: impl FnOnce(&mut Card) -> Result<(), CmdError>) -> CmdResult {
    let id = id.to_string();
    let access = s.access.clone();
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    view.change(&access, |c| {
        let card = c.card_mut(&id).ok_or_else(|| CmdError::Params(format!("no card `{id}` on this canvas")))?;
        f(card)
    })?;
    Ok(json!({"id": id}))
}

fn edit_card(s: &mut Session, v: EditCard) -> CmdResult {
    let color = match v.color.as_deref() {
        Some("") => Some(None),
        Some(c) => Some(color(Some(c))?),
        None => None,
    };
    change_card(s, &v.id, |c| {
        if let Some(t) = v.text.as_deref() {
            c.text = Some(t.chars().take(100_000).collect());
        }
        if let Some(l) = v.label.as_deref() {
            c.label = Some(l.chars().take(500).collect());
        }
        if let Some(u) = v.url.as_deref() {
            c.url = Some(u.chars().take(4096).collect());
        }
        if let Some(col) = color {
            c.color = col;
        }
        Ok(())
    })
}

fn move_card(s: &mut Session, v: MoveCard) -> CmdResult {
    let (x, y) = coord(Some(v.x))
        .zip(coord(Some(v.y)))
        .ok_or_else(|| CmdError::Params("`x` and `y` are finite numbers".into()))?;
    let id = v.id.as_str().to_string();
    let access = s.access.clone();
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    view.change(&access, |c| {
        let card = c.card(&id).ok_or_else(|| CmdError::Params(format!("no card `{id}` on this canvas")))?.clone();
        let (dx, dy) = (x - card.x, y - card.y);
        // A group takes the cards inside it along.
        let moving = crate::canvas::inside(c, std::slice::from_ref(&card.id));
        for n in &mut c.nodes {
            if moving.contains(&n.id) {
                n.x = n.x.saturating_add(dx).clamp(-FAR, FAR);
                n.y = n.y.saturating_add(dy).clamp(-FAR, FAR);
            }
        }
        Ok(())
    })?;
    Ok(json!({"id": id, "x": x, "y": y}))
}

fn resize_card(s: &mut Session, v: ResizeCard) -> CmdResult {
    let (w, h) = coord(Some(v.width))
        .zip(coord(Some(v.height)))
        .ok_or_else(|| CmdError::Params("`width` and `height` are finite numbers".into()))?;
    change_card(s, &v.id, |c| {
        c.width = w.clamp(20, FAR);
        c.height = h.clamp(20, FAR);
        Ok(())
    })
}

fn remove_card(s: &mut Session, v: Id) -> CmdResult {
    let id = v.id.as_str().to_string();
    let access = s.access.clone();
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    let edges = view.change(&access, |c| {
        let before = c.nodes.len();
        c.nodes.retain(|n| n.id != id);
        if c.nodes.len() == before {
            return Err(CmdError::Params(format!("no card `{id}` on this canvas")));
        }
        let e = c.edges.len();
        c.edges.retain(|e| e.from_node != id && e.to_node != id);
        Ok(e - c.edges.len())
    })?;
    Ok(json!({"removed": id, "arrows": edges}))
}

fn side(x: Option<Side>) -> Option<String> {
    x.map(|x| x.as_str().to_string()).filter(|x| SIDES.contains(&x.as_str()))
}

fn connect(s: &mut Session, v: Connect) -> CmdResult {
    let from = v.from.as_str().to_string();
    let to = v.to.as_str().to_string();
    if from == to {
        return Err(CmdError::Params("an arrow joins two cards".into()));
    }
    let (fs, ts) = (side(v.from_side), side(v.to_side));
    let label = v.label.as_deref().map(|l| l.chars().take(500).collect::<String>());
    let access = s.access.clone();
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    let seed = now_seed().wrapping_add(view.version);
    let id = view.change(&access, |c| {
        for id in [&from, &to] {
            if c.card(id).is_none() {
                return Err(CmdError::Params(format!("no card `{id}` on this canvas")));
            }
        }
        let id = c.new_id(seed);
        c.edges.push(Edge {
            id: id.clone(),
            from_node: from.clone(),
            from_side: fs,
            to_node: to.clone(),
            to_side: ts,
            label,
            ..Edge::default()
        });
        Ok(id)
    })?;
    Ok(json!({"id": id}))
}

fn disconnect(s: &mut Session, v: Id) -> CmdResult {
    let id = v.id.as_str().to_string();
    let access = s.access.clone();
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    view.change(&access, |c| {
        let before = c.edges.len();
        c.edges.retain(|e| e.id != id);
        if c.edges.len() == before { Err(CmdError::Params(format!("no arrow `{id}` on this canvas"))) } else { Ok(()) }
    })?;
    Ok(json!({"removed": id}))
}

fn undo(s: &mut Session, _: NoParams) -> CmdResult {
    let access = s.access.clone();
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    Ok(json!({"undone": view.step(&access, true)?}))
}

fn redo(s: &mut Session, _: NoParams) -> CmdResult {
    let access = s.access.clone();
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    Ok(json!({"redone": view.step(&access, false)?}))
}

fn data(s: &mut Session, _: NoParams) -> CmdResult {
    let view = s.tab.canvas.as_ref().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    let rel = s.vault_root.as_ref().and_then(|r| io::vault_relative(r, &view.path));
    Ok(json!({"path": rel, "canvas": view.canvas}))
}
