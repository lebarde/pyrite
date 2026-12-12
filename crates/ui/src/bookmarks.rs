//! The bookmarks pane (`bookmark.list`): the list in reading order, what a group holds
//! indented under it. A click opens a bookmark (Mod+click: a note in a new tab) or folds a
//! group; dragging one moves it next to another or into a group; the context menu renames,
//! moves up or down, or removes. Thin: everything is a `bookmark.*` command, and what is
//! folded is only how this window shows the list.

use std::collections::BTreeSet;

use egui::{Rect, Sense};
use pyrite_engine::Session;
use pyrite_i18n::tr;
use serde_json::{Value, json};

use crate::look::Look;
use crate::panels::{hint, icon_button};
use crate::shell::{Ask, EXPLORER, row};

/// Pixels a level of groups indents what it holds.
const INDENT: f32 = 14.0;
/// The part of a group's row, at the top and at the bottom, where a drop lands beside it
/// rather than in it.
const GROUP_EDGE: f32 = 0.25;

/// What the pane keeps between frames.
#[derive(Default)]
pub struct BookmarksPane {
    /// The groups folded, by the titles leading to them (see [`Row::key`]).
    folded: BTreeSet<String>,
    /// The bookmark being dragged, by index.
    dragging: Option<usize>,
}

/// One bookmark of the list, as `bookmark.list` gives it.
struct Row<'a> {
    item: &'a Value,
    index: usize,
    depth: usize,
    /// Its title and those of the groups around it: which group it is, as the indexes shift
    /// while the list changes.
    key: String,
}

impl Row<'_> {
    fn field(&self, name: &str) -> &str {
        self.item.get(name).and_then(Value::as_str).unwrap_or("")
    }

    fn is_group(&self) -> bool {
        self.field("type") == "group"
    }

    /// The faint text at the end of its row.
    fn hint(&self) -> &str {
        match self.field("type") {
            "search" => tr("Search"),
            "folder" => tr("Folder"),
            "group" => "",
            _ => pyrite_engine::model::split_folder(self.field("path")).0,
        }
    }
}

/// A list's rows in order, leaving out what folded groups hold.
fn visible<'a>(items: &'a [Value], folded: &BTreeSet<String>) -> Vec<Row<'a>> {
    let mut out = Vec::with_capacity(items.len());
    // The titles of the groups around the current item.
    let mut path: Vec<&str> = Vec::new();
    // The depth under which everything is in a folded group.
    let mut hidden_below: Option<usize> = None;
    for (index, item) in items.iter().enumerate() {
        let depth = item.get("depth").and_then(Value::as_u64).and_then(|d| usize::try_from(d).ok()).unwrap_or(0);
        path.truncate(depth);
        let title = item.get("label").and_then(Value::as_str).unwrap_or("");
        if hidden_below.is_some_and(|d| depth <= d) {
            hidden_below = None;
        }
        let key = path.iter().chain([&title]).copied().collect::<Vec<_>>().join("/");
        if item.get("type").and_then(Value::as_str) == Some("group") {
            path.push(title);
            if hidden_below.is_none() && folded.contains(&key) {
                out.push(Row { item, index, depth, key });
                hidden_below = Some(depth);
                continue;
            }
        }
        if hidden_below.is_none() {
            out.push(Row { item, index, depth, key });
        }
    }
    out
}

/// Where a bookmark let go at height `y` lands, among the rows drawn (index, place, whether
/// it is a group): the row it would go next to or in, `bookmark.move`'s `place`, and what to
/// light up. `from` is the one dragged; it can't land on itself.
fn landing(rows: &[(usize, Rect, bool)], y: f32, from: usize) -> Option<(usize, &'static str, Rect)> {
    let &(to, r, group) = rows.iter().find(|(_, r, _)| y < r.bottom()).or_else(|| rows.last())?;
    if to == from {
        return None;
    }
    let part = ((y - r.top()) / r.height().max(1.0)).clamp(0.0, 1.0);
    let line = |at: f32| Rect::from_min_max(egui::pos2(r.left(), at - 1.0), egui::pos2(r.right(), at + 1.0));
    Some(if group && (GROUP_EDGE..1.0 - GROUP_EDGE).contains(&part) {
        (to, "into", r)
    } else if part < 0.5 {
        (to, "before", line(r.top()))
    } else {
        (to, "after", line(r.bottom()))
    })
}

impl BookmarksPane {
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session) -> Option<Ask> {
        if s.vault_root.is_none() {
            hint(ui, look, EXPLORER, tr("Open a vault"));
            return None;
        }
        let mut ask = new_group_button(ui, look, s);
        let list = s.run("bookmark.list", &json!({})).ok();
        let items = list.as_ref().and_then(|l| l.get("items")).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        if items.is_empty() {
            hint(ui, look, EXPLORER, tr("No bookmarks yet: Bookmark in a note's menu or the palette"));
            return ask;
        }
        let rows = visible(items, &self.folded);
        let mut spots = Vec::with_capacity(rows.len());
        crate::kinetic::show(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
            for r in &rows {
                let (shown, asked) = self.row(ui, look, s, r, items.len());
                spots.push((r.index, shown, r.is_group()));
                ask = asked.or(ask.take());
            }
        });
        self.drop(ui, &spots).or(ask)
    }

    /// One row: where it is drawn, and what it asks for.
    fn row(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        r: &Row<'_>,
        count: usize,
    ) -> (Rect, Option<Ask>) {
        let group = r.is_group();
        let class = if r.field("type") == "file" { "note" } else { "folder" };
        let label = r.field("label");
        let chevron = group.then(|| !self.folded.contains(&r.key));
        let indent = INDENT * r.depth as f32;
        // A finger dragged up or down scrolls the list, as in the file explorer.
        let sense = if look.finger { Sense::click() } else { Sense::click_and_drag() };
        let resp = row(ui, look, EXPLORER, &[class], indent, label, r.hint(), chevron).interact(sense);
        if resp.drag_started() {
            self.dragging = Some(r.index);
        }
        let new_tab = resp.middle_clicked() || resp.clicked() && ui.input(|x| x.modifiers.command);
        let mut ask = None;
        if group && resp.clicked() {
            if !self.folded.remove(&r.key) {
                self.folded.insert(r.key.clone());
            }
        } else if new_tab || resp.clicked() {
            ask = Some(Ask::Run("bookmark.open", json!({"index": r.index, "newTab": new_tab})));
        }
        if r.field("type") == "file" && resp.hovered() {
            let target = format!("{}{}", r.field("path"), r.field("subpath"));
            crate::preview::hovering(ui.ctx(), target, resp.rect, "bookmarks");
        }
        crate::menu::show(egui::Popup::context_menu(&resp), |ui| {
            ask = menu(ui, look, s, r, count).or(ask.take());
            if ask.is_some() {
                ui.close();
            }
        });
        (resp.rect, ask)
    }

    /// Follow a drag: light up where it would land; letting go asks for the move.
    fn drop(&mut self, ui: &egui::Ui, spots: &[(usize, Rect, bool)]) -> Option<Ask> {
        let from = self.dragging?;
        let (down, pointer) = ui.input(|i| (i.pointer.any_down(), i.pointer.latest_pos()));
        let target = pointer.and_then(|p| landing(spots, p.y, from));
        if !down {
            self.dragging = None;
            let (to, place, _) = target?;
            return Some(Ask::Run("bookmark.move", json!({"from": from, "to": to, "place": place})));
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some((_, _, lit)) = target {
            let fill = ui.visuals().selection.bg_fill.gamma_multiply(0.45);
            ui.painter().rect_filled(lit, 2.0, fill);
        }
        None
    }
}

/// The button that starts a group (it asks for its title).
fn new_group_button(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
    let spec = s.registry().get("bookmark.addGroup")?;
    let pressed = icon_button(ui, look, EXPLORER, spec.icon, tr(spec.label), "", None).clicked();
    pressed.then(|| Ask::Form("bookmark.addGroup", json!({"title": ""}).to_string()))
}

/// A bookmark's context menu.
fn menu(ui: &mut egui::Ui, look: &mut Look, s: &Session, r: &Row<'_>, count: usize) -> Option<Ask> {
    let i = r.index;
    let label = r.field("label");
    crate::menu::title(ui, look, "bookmark", label);
    ui.separator();
    let mut ask = None;
    if crate::menu::item(ui, look, "edit", tr("Rename…"), "", &[], true).clicked() {
        ask = Some(Ask::Form("bookmark.rename", json!({"index": i, "title": label}).to_string()));
    }
    if i > 0 && crate::menu::item(ui, look, "undo", tr("Move up"), "", &[], true).clicked() {
        ask = Some(Ask::Run("bookmark.move", json!({"from": i, "to": i - 1})));
    }
    if i + 1 < count && crate::menu::item(ui, look, "redo", tr("Move down"), "", &[], true).clicked() {
        ask = Some(Ask::Run("bookmark.move", json!({"from": i, "to": i + 1})));
    }
    if crate::menu::command_with(ui, look, s, "bookmark.remove", Some(tr("Remove bookmark")), &["danger"]) {
        ask = Some(Ask::Run("bookmark.remove", json!({"index": i})));
    }
    ask
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(depth: u64, kind: &str, label: &str) -> Value {
        json!({"depth": depth, "type": kind, "label": label})
    }

    #[test]
    fn folded_groups_hide_what_they_hold() {
        let items = vec![
            item(0, "group", "A"),
            item(1, "group", "B"),
            item(2, "file", "x"),
            item(1, "file", "y"),
            item(0, "file", "z"),
        ];
        let shown = |folded: &[&str]| -> Vec<usize> {
            let folded = folded.iter().map(|f| f.to_string()).collect();
            visible(&items, &folded).iter().map(|r| r.index).collect()
        };
        assert_eq!(shown(&[]), vec![0, 1, 2, 3, 4]);
        assert_eq!(shown(&["A/B"]), vec![0, 1, 3, 4]);
        assert_eq!(shown(&["A"]), vec![0, 4]);
        assert_eq!(shown(&["A", "A/B"]), vec![0, 4]);
        assert_eq!(visible(&items, &BTreeSet::new()).get(2).map(|r| r.key.as_str()), Some("A/B/x"));
    }

    #[test]
    fn a_drop_lands_by_where_it_is_on_the_row() {
        let rect = |top: f32| Rect::from_min_size(egui::pos2(0.0, top), egui::vec2(100.0, 20.0));
        let rows = [(0, rect(0.0), false), (1, rect(20.0), true), (3, rect(40.0), false)];
        let at = |y: f32| landing(&rows, y, 9).map(|(to, place, _)| (to, place));
        assert_eq!(at(5.0), Some((0, "before")));
        assert_eq!(at(15.0), Some((0, "after")));
        assert_eq!(at(22.0), Some((1, "before")));
        assert_eq!(at(30.0), Some((1, "into")));
        assert_eq!(at(38.0), Some((1, "after")));
        assert_eq!(at(500.0), Some((3, "after")), "under the list");
        assert_eq!(landing(&rows, 45.0, 3), None, "not on itself");
    }
}
