//! Canvas: an infinite board of cards (text, notes, links, groups) joined by arrows, saved as
//! `.canvas` files in the open JSON Canvas format (jsoncanvas.org, version 1.0), so boards
//! made elsewhere open here and the other way round. Unknown fields are kept as they were.
//! A canvas lives in a tab like a note ([`CanvasView`], parked with its tab); every change is
//! saved at once (atomically) and can be undone (`canvas.undo`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{CmdError, FileAccess, io};

pub mod layout;
pub mod links;
pub mod png;

/// Largest canvas file read.
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
/// Most cards and arrows on one canvas.
pub const MAX_ITEMS: usize = 20_000;
/// Undo steps kept per canvas.
pub const MAX_UNDO: usize = 200;
/// Coordinates and sizes are kept within this (hostile files can't make infinities).
pub const FAR: i64 = 1_000_000_000;

fn is_none<T>(v: &Option<T>) -> bool {
    v.is_none()
}

/// A coordinate or size: any JSON number (some apps write fractions), rounded and bounded.
fn num<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let v = f64::deserialize(d)?;
    Ok(if v.is_finite() { v.round().clamp(-(FAR as f64), FAR as f64) as i64 } else { 0 })
}

/// A card: `text`, `file` (a note or a file of the vault), `link` (a web page) or `group`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Card {
    /// Its id, which the arrows name.
    pub id: String,
    /// Its kind. A text, not an enum: a kind another app adds is kept and shown as well as can be.
    #[serde(rename = "type")]
    pub kind: String,
    /// Its left side, in board units.
    #[serde(default, deserialize_with = "num")]
    pub x: i64,
    /// Its top.
    #[serde(default, deserialize_with = "num")]
    pub y: i64,
    /// Its width.
    #[serde(default, deserialize_with = "num")]
    pub width: i64,
    /// Its height.
    #[serde(default, deserialize_with = "num")]
    pub height: i64,
    /// A preset `"1"`…`"6"` or `#rrggbb`.
    #[serde(default, skip_serializing_if = "is_none")]
    pub color: Option<String>,
    /// A `text` card's Markdown.
    #[serde(default, skip_serializing_if = "is_none")]
    pub text: Option<String>,
    /// A `file` card's path in the vault.
    #[serde(default, skip_serializing_if = "is_none")]
    pub file: Option<String>,
    /// The part of the file shown: `#Heading` or `#^block`.
    #[serde(default, skip_serializing_if = "is_none")]
    pub subpath: Option<String>,
    /// A `link` card's address.
    #[serde(default, skip_serializing_if = "is_none")]
    pub url: Option<String>,
    /// A `group`'s name.
    #[serde(default, skip_serializing_if = "is_none")]
    pub label: Option<String>,
    /// A group's picture (a file of the vault), under its cards.
    #[serde(default, skip_serializing_if = "is_none")]
    pub background: Option<String>,
    /// How the picture fills the group: `cover` (the default), `ratio`, `repeat`.
    #[serde(default, rename = "backgroundStyle", skip_serializing_if = "is_none")]
    pub background_style: Option<String>,
    /// Fields this version doesn't know, kept as they were.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An arrow from one card to another.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    /// Its id.
    pub id: String,
    /// The card it leaves.
    pub from_node: String,
    /// The side it leaves it by ([`SIDES`]); `None`: the nearest.
    #[serde(default, skip_serializing_if = "is_none")]
    pub from_side: Option<String>,
    /// Its tail: `none` (the default) or `arrow`.
    #[serde(default, skip_serializing_if = "is_none")]
    pub from_end: Option<String>,
    /// The card it reaches.
    pub to_node: String,
    /// The side it reaches it by; `None`: the nearest.
    #[serde(default, skip_serializing_if = "is_none")]
    pub to_side: Option<String>,
    /// Its head: `arrow` (the default) or `none`.
    #[serde(default, skip_serializing_if = "is_none")]
    pub to_end: Option<String>,
    /// Its colour, as a card's.
    #[serde(default, skip_serializing_if = "is_none")]
    pub color: Option<String>,
    /// The text on it.
    #[serde(default, skip_serializing_if = "is_none")]
    pub label: Option<String>,
    /// Keys Pyrite doesn't know, kept.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A board: its cards (drawn in order: groups first is the convention) and arrows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Canvas {
    /// The cards.
    #[serde(default)]
    pub nodes: Vec<Card>,
    /// The arrows.
    #[serde(default)]
    pub edges: Vec<Edge>,
    /// Keys Pyrite doesn't know, kept.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
    /// It held more than [`MAX_ITEMS`] cards or arrows: shown in part, never written back
    /// (the rest would be lost).
    #[serde(skip)]
    pub cut: bool,
}

/// Longest arrow label kept, in characters.
pub const MAX_LABEL: usize = 500;

/// `ids` with what lies inside the groups among them (a group within a group too), each once,
/// in order: what moves when they do. A card is inside when all of it is.
pub fn inside(board: &Canvas, ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(ids.len());
    let mut todo: Vec<String> = ids.iter().rev().cloned().collect();
    while let Some(id) = todo.pop() {
        if out.contains(&id) {
            continue;
        }
        if let Some(g) = board.card(&id).filter(|c| c.kind == "group") {
            let within = |c: &&Card| {
                c.id != g.id
                    && c.x >= g.x
                    && c.y >= g.y
                    && c.x.saturating_add(c.width) <= g.x.saturating_add(g.width)
                    && c.y.saturating_add(c.height) <= g.y.saturating_add(g.height)
            };
            let held: Vec<String> = board.nodes.iter().filter(within).map(|c| c.id.clone()).collect();
            todo.extend(held.into_iter().rev());
        }
        out.push(id);
    }
    out
}

/// The sides an arrow can leave or reach a card by.
pub const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

impl Canvas {
    /// Read a `.canvas`. An empty file is an empty board: other apps make it so.
    pub fn parse(text: &str) -> Result<Canvas, CmdError> {
        if text.trim().is_empty() {
            return Ok(Canvas::default());
        }
        let mut c: Canvas =
            serde_json::from_str(text).map_err(|e| CmdError::Failed(format!("not a JSON Canvas file: {e}")))?;
        c.cut = c.nodes.len() > MAX_ITEMS || c.edges.len() > MAX_ITEMS;
        c.nodes.truncate(MAX_ITEMS);
        c.edges.truncate(MAX_ITEMS);
        for n in &mut c.nodes {
            n.x = n.x.clamp(-FAR, FAR);
            n.y = n.y.clamp(-FAR, FAR);
            n.width = n.width.clamp(1, FAR);
            n.height = n.height.clamp(1, FAR);
        }
        Ok(c)
    }

    /// The board as its file holds it.
    pub fn to_text(&self) -> String {
        // Tabs, like the files other apps write.
        let mut out = Vec::new();
        let fmt = serde_json::ser::PrettyFormatter::with_indent(b"\t");
        let mut ser = serde_json::Serializer::with_formatter(&mut out, fmt);
        if self.serialize(&mut ser).is_err() {
            return "{}".into();
        }
        String::from_utf8(out).unwrap_or_else(|_| "{}".into())
    }

    /// The card `id`.
    pub fn card(&self, id: &str) -> Option<&Card> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// The card `id`, to change it.
    pub fn card_mut(&mut self, id: &str) -> Option<&mut Card> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    /// A fresh id (16 hex digits, like other apps write), not used on this canvas.
    pub fn new_id(&self, seed: u64) -> String {
        let mut x = seed ^ 0x9E37_79B9_7F4A_7C15;
        loop {
            // SplitMix64.
            x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            let id = format!("{z:016x}");
            if self.card(&id).is_none() && !self.edges.iter().any(|e| e.id == id) {
                return id;
            }
        }
    }

    /// Where a new card goes when none is asked: right of the rightmost card.
    pub fn free_spot(&self) -> (i64, i64) {
        match self.nodes.iter().filter(|n| n.kind != "group").max_by_key(|n| n.x.saturating_add(n.width)) {
            Some(n) => (n.x.saturating_add(n.width).saturating_add(60).min(FAR), n.y),
            None => (0, 0),
        }
    }

    /// The bounds of every card: (x0, y0, x1, y1).
    pub fn bounds(&self) -> Option<(i64, i64, i64, i64)> {
        let mut it = self.nodes.iter();
        let first = it.next()?;
        let mut b = (first.x, first.y, first.x.saturating_add(first.width), first.y.saturating_add(first.height));
        for n in it {
            b.0 = b.0.min(n.x);
            b.1 = b.1.min(n.y);
            b.2 = b.2.max(n.x.saturating_add(n.width));
            b.3 = b.3.max(n.y.saturating_add(n.height));
        }
        Some(b)
    }
}

/// What a command asks the window to show and select ([`CanvasView::show`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Focus {
    /// What comes into view, whole (left, top, right, bottom); `None`: the view stays.
    pub bounds: Option<layout::Bounds>,
    /// The cards then selected (a group jumped to, the card an arrow leads to, the copies just
    /// made); none: the selection stays.
    pub select: Vec<String>,
    /// Bumped by each request: the window shows a request once.
    pub serial: u64,
}

/// A canvas open in a tab: its file, its board, and its undo and redo steps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CanvasView {
    /// Its file.
    pub path: PathBuf,
    /// The board as it is now.
    pub canvas: Canvas,
    /// The boards before each change, whole: a board is small, and going back can't go wrong.
    pub undo: Vec<Canvas>,
    /// The boards taken back.
    pub redo: Vec<Canvas>,
    /// Bumped by every change (a window redraws, an id seed).
    pub version: u64,
    /// Nothing on it changes (`canvas.setReadOnly`); it pans, zooms and opens cards still.
    pub read_only: bool,
    /// The place last asked to be shown.
    pub focus: Option<Focus>,
}

/// Why a read-only board refuses a change.
pub const READ_ONLY: &str = "this canvas is read-only (canvas.setReadOnly)";
/// Why a board too big to show whole refuses a change.
pub const CUT: &str =
    "this canvas holds more than 20000 cards or arrows: Pyrite shows the first ones and doesn't change it";

impl CanvasView {
    /// Open the canvas at `path`.
    pub fn open(access: &FileAccess, path: &Path) -> Result<CanvasView, CmdError> {
        let canon = access.check_read(path)?;
        let text = io::read_text(access, &canon, MAX_BYTES)?;
        Ok(CanvasView { path: canon, canvas: Canvas::parse(&text)?, ..CanvasView::default() })
    }

    /// Write it to its file; refused for a board read in part ([`Canvas::cut`]).
    pub fn save(&self, access: &FileAccess) -> Result<(), CmdError> {
        if self.canvas.cut {
            return Err(CmdError::Disabled(CUT.into()));
        }
        io::write_text(access, &self.path, &self.canvas.to_text()).map(|_| ())
    }

    /// Change the board: the old one becomes an undo step, then the file is saved. A failed
    /// change leaves everything as it was.
    pub fn change<T>(
        &mut self,
        access: &FileAccess,
        f: impl FnOnce(&mut Canvas) -> Result<T, CmdError>,
    ) -> Result<T, CmdError> {
        if self.read_only {
            return Err(CmdError::Disabled(READ_ONLY.into()));
        }
        if self.canvas.cut {
            return Err(CmdError::Disabled(CUT.into()));
        }
        let before = self.canvas.clone();
        let out = match f(&mut self.canvas) {
            Ok(v) => v,
            Err(e) => {
                self.canvas = before;
                return Err(e);
            }
        };
        if self.canvas.nodes.len() > MAX_ITEMS || self.canvas.edges.len() > MAX_ITEMS {
            self.canvas = before;
            return Err(CmdError::Failed(format!("a canvas holds at most {MAX_ITEMS} cards and arrows")));
        }
        if let Err(e) = self.save(access) {
            self.canvas = before;
            return Err(e);
        }
        self.undo.push(before);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.version = self.version.wrapping_add(1);
        Ok(out)
    }

    /// Undo (`back`) or redo the last change; whether there was one.
    pub fn step(&mut self, access: &FileAccess, back: bool) -> Result<bool, CmdError> {
        if self.read_only {
            return Err(CmdError::Disabled(READ_ONLY.into()));
        }
        if self.canvas.cut {
            return Err(CmdError::Disabled(CUT.into()));
        }
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some(prev) = from.pop() else { return Ok(false) };
        to.push(std::mem::replace(&mut self.canvas, prev));
        self.version = self.version.wrapping_add(1);
        self.save(access)?;
        Ok(true)
    }

    /// Ask the window to show `bounds` and select `select`.
    pub fn show(&mut self, bounds: Option<layout::Bounds>, select: Vec<String>) {
        let serial = self.focus.as_ref().map_or(1, |f| f.serial.wrapping_add(1));
        self.focus = Some(Focus { bounds, select, serial });
    }
}

#[cfg(test)]
mod tests {
    /// A canvas past MAX_ITEMS shows its first cards and is never written back: saved, it
    /// lost the others (found in review).
    #[test]
    fn a_canvas_too_big_is_shown_in_part_and_left_as_it_is() {
        let dir = std::env::temp_dir().join(format!("pyrite-canvas-cut-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Huge.canvas");
        let nodes: Vec<String> = (0..MAX_ITEMS + 5)
            .map(|i| format!(r#"{{"id":"c{i}","type":"text","text":"x","x":0,"y":0,"width":10,"height":10}}"#))
            .collect();
        let text = format!(r#"{{"nodes":[{}],"edges":[]}}"#, nodes.join(","));
        std::fs::write(&path, &text).unwrap();
        let mut view = CanvasView::open(&FileAccess::Unrestricted, &path).unwrap();
        assert_eq!(view.canvas.nodes.len(), MAX_ITEMS);
        let changed = view.change(&FileAccess::Unrestricted, |c| {
            c.nodes.pop();
            Ok(())
        });
        assert!(changed.is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "the file is untouched");
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::*;

    #[test]
    fn json_canvas_round_trips_with_unknown_fields() {
        let text = r##"{"nodes":[{"id":"a1","type":"text","x":10,"y":-20,"width":250,"height":60,"text":"Hello","color":"2","styleAttributes":{}},{"id":"b2","type":"file","x":300,"y":0,"width":400,"height":400,"file":"Notes/A.md"}],"edges":[{"id":"e","fromNode":"a1","fromSide":"right","toNode":"b2","toSide":"left","toEnd":"arrow"}],"metadata":{"v":1}}"##;
        let c = Canvas::parse(text).unwrap();
        assert_eq!(c.nodes.len(), 2);
        assert_eq!(c.edges[0].from_side.as_deref(), Some("right"));
        let again = Canvas::parse(&c.to_text()).unwrap();
        assert_eq!(again, c);
        assert!(c.to_text().contains("styleAttributes") && c.to_text().contains("metadata"));
        assert_eq!(Canvas::parse("").unwrap(), Canvas::default());
        assert!(Canvas::parse("[1,2]").is_err());
        let huge = Canvas::parse(r#"{"nodes":[{"id":"x","type":"text","x":1e30,"y":0,"width":-5,"height":0}]}"#);
        assert!(huge.is_err() || huge.unwrap().nodes[0].width >= 1);
        let id = c.new_id(7);
        assert_eq!(id.len(), 16);
        assert_ne!(id, c.new_id(8));
    }
}
