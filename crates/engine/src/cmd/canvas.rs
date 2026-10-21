//! Canvas commands: make a board, open it in a tab, add text cards, notes, links and groups,
//! move, resize, edit and remove them, join them with arrows, undo. Each change is saved to the
//! `.canvas` file at once (`crate::canvas`). The window draws the board and runs these.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use std::path::Path;

use serde_json::{Value, json};

use crate::canvas::{CanvasView, Card, Edge, FAR, SIDES};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, io, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("canvas.new", "New Canvas", "Canvas", new_canvas)
            .params(r##"{"name"?: string (default "Untitled"), "folder"?: string (default: the location for new notes), "newTab"?: bool} (an empty .canvas file, opened)"##)
            .when(vault)
            .pure(),
        CommandSpec::new("canvas.open", "Open Canvas", "Canvas", open_canvas)
            .params(r##"{"path": string (a .canvas file), "newTab"?: bool}"##)
            .example(r##"{"path": "board.canvas"}"##)
            .when(vault)
            .pure(),
        CommandSpec::new("canvas.addCard", "Add Card to Canvas", "Canvas", add_card)
            .params(r##"{"text"?: string (Markdown), "x"?: n, "y"?: n (default: right of the last card), "width"?: n, "height"?: n, "color"?: "1"…"6" or "#rrggbb"}"##)
            .example(r##"{"text": "An idea"}"##)
            .when(open)
            .pure(),
        CommandSpec::new("canvas.addNote", "Add Note to Canvas", "Canvas", add_note)
            .params(r##"{"file": string (a file of the vault), "subpath"?: string ("#Heading"), …position and size}"##)
            .example(r##"{"file": "Notes/A.md"}"##)
            .when(open)
            .pure(),
        CommandSpec::new("canvas.addLink", "Add Web Page to Canvas", "Canvas", add_link)
            .params(r##"{"url": string, …position and size}"##)
            .example(r##"{"url": "https://example.org"}"##)
            .when(open)
            .pure(),
        CommandSpec::new("canvas.addGroup", "Add Group to Canvas", "Canvas", add_group)
            .params(r##"{"label"?: string, …position and size (default: around the cards given in "around")}, "around"?: [id]}"##)
            .example(r##"{"label": "Ideas"}"##)
            .when(open)
            .pure(),
        CommandSpec::new("canvas.editCard", "Edit Card", "Canvas", edit_card)
            .params(r##"{"id": string, "text"?: string, "label"?: string, "url"?: string, "color"?: string ("" removes it)}"##)
            .when(open)
            .pure(),
        CommandSpec::new("canvas.moveCard", "Move Card", "Canvas", move_card)
            .params(r##"{"id": string, "x": n, "y": n} (a group takes the cards inside it along)"##)
            .when(open)
            .pure(),
        CommandSpec::new("canvas.resizeCard", "Resize Card", "Canvas", resize_card)
            .params(r##"{"id": string, "width": n, "height": n}"##)
            .when(open)
            .pure(),
        CommandSpec::new("canvas.removeCard", "Remove Card", "Canvas", remove_card)
            .params(r##"{"id": string} (its arrows go too)"##)
            .when(open)
            .pure(),
        CommandSpec::new("canvas.connect", "Connect Cards", "Canvas", connect)
            .params(r##"{"from": id, "to": id, "fromSide"?: "top" | "right" | "bottom" | "left", "toSide"?: …, "label"?: string} (an arrow)"##)
            .when(open)
            .pure(),
        CommandSpec::new("canvas.disconnect", "Remove Arrow", "Canvas", disconnect)
            .params(r##"{"id": string}"##)
            .when(open)
            .pure(),
        CommandSpec::new("canvas.undo", "Undo Canvas Change", "Canvas", undo)
            .when(|s| match &s.tab.canvas {
                Some(c) if !c.undo.is_empty() => None,
                Some(_) => Some("nothing to undo on this canvas"),
                None => Some("no canvas is open"),
            })
            .pure(),
        CommandSpec::new("canvas.redo", "Redo Canvas Change", "Canvas", redo)
            .when(|s| match &s.tab.canvas {
                Some(c) if !c.redo.is_empty() => None,
                Some(_) => Some("nothing to redo on this canvas"),
                None => Some("no canvas is open"),
            })
            .pure(),
        CommandSpec::new("canvas.data", "Canvas Data", "Canvas", data).when(open).pure(),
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
    if new_tab || (s.tab.dirty && s.tab.path.is_none()) {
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
    }
    s.tab.graph_view = None;
    let cards = view.canvas.nodes.len();
    let path = view.path.clone();
    s.tab.canvas = Some(view);
    Ok(json!({"path": path, "cards": cards, "tab": s.active_tab()}))
}

fn new_canvas(s: &mut Session, v: &Value) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let default = crate::cmd::links::new_note_folder(s);
    let folder = p::str(v, "folder").unwrap_or(&default).trim_matches('/');
    let dir = if folder.is_empty() { root } else { root.join(pyrite_model::VaultPath::new(folder)?.as_str()) };
    let name = crate::appearance::file_name(p::str(v, "name").unwrap_or("Untitled"));
    let name = name.strip_suffix(".canvas").unwrap_or(&name).to_string();
    io::ensure_folder(&s.access, &dir)?;
    let path = io::free_name(&dir, &name, "canvas");
    io::write_text(&s.access, &path, &crate::canvas::Canvas::default().to_text())?;
    s.files_version = s.files_version.wrapping_add(1);
    let mut r = open_path(s, &path, p::bool(v, "newTab") == Some(true))?;
    if let (Some(o), Some(root)) = (r.as_object_mut(), &s.vault_root) {
        o.insert("created".into(), json!(io::vault_relative(root, &path)));
    }
    Ok(r)
}

fn open_canvas(s: &mut Session, v: &Value) -> CmdResult {
    let raw = p::req_str(v, "path")?;
    let path = match &s.vault_root {
        Some(root) if !Path::new(raw).is_absolute() => root.join(raw),
        _ => raw.into(),
    };
    if !is_canvas(&path) {
        return Err(CmdError::Params("`path` is a .canvas file".into()));
    }
    open_path(s, &path, p::bool(v, "newTab") == Some(true))
}

/// A number parameter as a coordinate or size.
fn coord(v: &Value, k: &str) -> Option<i64> {
    p::f64(v, k).map(|x| x.round().clamp(-(FAR as f64), FAR as f64) as i64)
}

fn color(v: &Value) -> Result<Option<String>, CmdError> {
    match p::str(v, "color") {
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
fn add(s: &mut Session, v: &Value, kind: &str, size: (i64, i64), make: impl FnOnce(&mut Card)) -> CmdResult {
    let access = s.access.clone();
    let color = color(v)?;
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    let seed = view.version.wrapping_add(view.canvas.nodes.len() as u64).wrapping_mul(31).wrapping_add(now_seed());
    let id = view.change(&access, |c| {
        let (fx, fy) = c.free_spot();
        let mut card = Card {
            id: c.new_id(seed),
            kind: kind.to_string(),
            x: coord(v, "x").unwrap_or(fx),
            y: coord(v, "y").unwrap_or(fy),
            width: coord(v, "width").unwrap_or(size.0).clamp(20, FAR),
            height: coord(v, "height").unwrap_or(size.1).clamp(20, FAR),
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

fn now_seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)
}

fn add_card(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::str(v, "text").unwrap_or("").chars().take(100_000).collect::<String>();
    add(s, v, "text", (250, 60), |c| c.text = Some(text))
}

fn add_note(s: &mut Session, v: &Value) -> CmdResult {
    let file = p::req_str(v, "file")?.trim().trim_start_matches('/').to_string();
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let vp = pyrite_model::VaultPath::new(&file)?;
    if !io::exists(&s.access, &root.join(vp.as_str())) {
        return Err(CmdError::Params(format!("no file `{file}` in the vault")));
    }
    let subpath = p::str(v, "subpath").map(|h| if h.starts_with('#') { h.to_string() } else { format!("#{h}") });
    add(s, v, "file", (400, 400), |c| {
        c.file = Some(vp.as_str().to_string());
        c.subpath = subpath;
    })
}

fn add_link(s: &mut Session, v: &Value) -> CmdResult {
    let url = p::req_str(v, "url")?.trim().to_string();
    if url.is_empty() || url.len() > 4096 {
        return Err(CmdError::Params("`url` is a web address".into()));
    }
    add(s, v, "link", (400, 300), |c| c.url = Some(url))
}

fn add_group(s: &mut Session, v: &Value) -> CmdResult {
    let label = p::str(v, "label").map(|l| l.chars().take(500).collect::<String>());
    // Around cards: their bounds and a margin.
    let around: Vec<String> = v
        .get("around")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|i| i.as_str().map(String::from))
        .collect();
    let mut v = v.clone();
    if !around.is_empty()
        && let Some(view) = &s.tab.canvas
    {
        let cards: Vec<&Card> = view.canvas.nodes.iter().filter(|n| around.contains(&n.id)).collect();
        if let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
            cards.iter().map(|n| n.x).min(),
            cards.iter().map(|n| n.y).min(),
            cards.iter().map(|n| n.x.saturating_add(n.width)).max(),
            cards.iter().map(|n| n.y.saturating_add(n.height)).max(),
        ) && let Some(o) = v.as_object_mut()
        {
            o.insert("x".into(), json!(x0 - 40));
            o.insert("y".into(), json!(y0 - 60));
            o.insert("width".into(), json!(x1 - x0 + 80));
            o.insert("height".into(), json!(y1 - y0 + 100));
        }
    }
    add(s, &v, "group", (500, 400), |c| c.label = label)
}

/// Change the card `id` with `f`.
fn change_card(s: &mut Session, v: &Value, f: impl FnOnce(&mut Card) -> Result<(), CmdError>) -> CmdResult {
    let id = p::req_str(v, "id")?.to_string();
    let access = s.access.clone();
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    view.change(&access, |c| {
        let card = c.card_mut(&id).ok_or_else(|| CmdError::Params(format!("no card `{id}` on this canvas")))?;
        f(card)
    })?;
    Ok(json!({"id": id}))
}

fn edit_card(s: &mut Session, v: &Value) -> CmdResult {
    let color = match p::str(v, "color") {
        Some("") => Some(None),
        Some(_) => Some(color(v)?),
        None => None,
    };
    change_card(s, v, |c| {
        if let Some(t) = p::str(v, "text") {
            c.text = Some(t.chars().take(100_000).collect());
        }
        if let Some(l) = p::str(v, "label") {
            c.label = Some(l.chars().take(500).collect());
        }
        if let Some(u) = p::str(v, "url") {
            c.url = Some(u.chars().take(4096).collect());
        }
        if let Some(col) = color {
            c.color = col;
        }
        Ok(())
    })
}

fn move_card(s: &mut Session, v: &Value) -> CmdResult {
    let (x, y) = coord(v, "x")
        .zip(coord(v, "y"))
        .ok_or_else(|| CmdError::Params("`x` and `y` (numbers) are required".into()))?;
    let id = p::req_str(v, "id")?.to_string();
    let access = s.access.clone();
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    view.change(&access, |c| {
        let card = c.card(&id).ok_or_else(|| CmdError::Params(format!("no card `{id}` on this canvas")))?.clone();
        let (dx, dy) = (x - card.x, y - card.y);
        // A group takes the cards inside it along.
        let inside: Vec<String> = if card.kind == "group" {
            c.nodes
                .iter()
                .filter(|n| {
                    n.id != card.id
                        && n.x >= card.x
                        && n.y >= card.y
                        && n.x.saturating_add(n.width) <= card.x.saturating_add(card.width)
                        && n.y.saturating_add(n.height) <= card.y.saturating_add(card.height)
                })
                .map(|n| n.id.clone())
                .collect()
        } else {
            Vec::new()
        };
        for n in &mut c.nodes {
            if n.id == card.id || inside.contains(&n.id) {
                n.x = n.x.saturating_add(dx).clamp(-FAR, FAR);
                n.y = n.y.saturating_add(dy).clamp(-FAR, FAR);
            }
        }
        Ok(())
    })?;
    Ok(json!({"id": id, "x": x, "y": y}))
}

fn resize_card(s: &mut Session, v: &Value) -> CmdResult {
    let (w, h) = coord(v, "width")
        .zip(coord(v, "height"))
        .ok_or_else(|| CmdError::Params("`width` and `height` (numbers) are required".into()))?;
    change_card(s, v, |c| {
        c.width = w.clamp(20, FAR);
        c.height = h.clamp(20, FAR);
        Ok(())
    })
}

fn remove_card(s: &mut Session, v: &Value) -> CmdResult {
    let id = p::req_str(v, "id")?.to_string();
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

fn side(v: &Value, k: &str) -> Result<Option<String>, CmdError> {
    match p::str(v, k) {
        None => Ok(None),
        Some(x) if SIDES.contains(&x) => Ok(Some(x.to_string())),
        Some(_) => Err(CmdError::Params(format!("`{k}` is top, right, bottom or left"))),
    }
}

fn connect(s: &mut Session, v: &Value) -> CmdResult {
    let from = p::req_str(v, "from")?.to_string();
    let to = p::req_str(v, "to")?.to_string();
    if from == to {
        return Err(CmdError::Params("an arrow joins two cards".into()));
    }
    let (fs, ts) = (side(v, "fromSide")?, side(v, "toSide")?);
    let label = p::str(v, "label").map(|l| l.chars().take(500).collect::<String>());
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

fn disconnect(s: &mut Session, v: &Value) -> CmdResult {
    let id = p::req_str(v, "id")?.to_string();
    let access = s.access.clone();
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    view.change(&access, |c| {
        let before = c.edges.len();
        c.edges.retain(|e| e.id != id);
        if c.edges.len() == before { Err(CmdError::Params(format!("no arrow `{id}` on this canvas"))) } else { Ok(()) }
    })?;
    Ok(json!({"removed": id}))
}

fn undo(s: &mut Session, _: &Value) -> CmdResult {
    let access = s.access.clone();
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    Ok(json!({"undone": view.step(&access, true)?}))
}

fn redo(s: &mut Session, _: &Value) -> CmdResult {
    let access = s.access.clone();
    let view = s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    Ok(json!({"redone": view.step(&access, false)?}))
}

fn data(s: &mut Session, _: &Value) -> CmdResult {
    let view = s.tab.canvas.as_ref().ok_or_else(|| CmdError::Disabled("no canvas is open in this tab".into()))?;
    let rel = s.vault_root.as_ref().and_then(|r| io::vault_relative(r, &view.path));
    Ok(json!({"path": rel, "canvas": view.canvas}))
}
