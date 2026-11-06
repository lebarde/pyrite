//! The panels around the editor: the file explorer (left) and the backlinks (right). Thin:
//! they read the session (`vault.tree`, `link.mentions`) and ask for commands
//! (`file.open`); every colour and spacing comes from the theme's `sidebar` nodes.

use pyrite_i18n::{fill, tr};
use std::collections::BTreeSet;

use egui::{Align2, Sense, vec2};
use pyrite_engine::Session;
use pyrite_engine::model::VaultItem;
use pyrite_engine::style::{Node, State};
use serde_json::json;

use crate::look::{Look, color, paint_box};

/// What a panel asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Open(String),
    /// Open in a new tab (Mod+click, middle click, the context menu).
    OpenInNewTab(String),
    /// Open a vault (the app asks for its folder).
    OpenVault,
    /// A new note in this folder of the vault (`""`: the root).
    NewNote(String),
    /// A new folder inside this one.
    NewFolder(String),
    Rename(String),
    /// Choose a folder to move this note into.
    Move(String),
    /// Delete (after the app asks to confirm).
    Delete(String),
    /// Run a command (copy a path, change a property, switch a panel's view).
    Run(&'static str, serde_json::Value),
    /// Ask for a command's parameters, filled from this JSON, in its form.
    Form(&'static str, String),
    /// Open a note and select what the search found on this line (the search query's words).
    Find(String, usize),
    /// Put the caret at the start of this line of the open note (the outline).
    Caret(usize),
    /// Replace what this query finds with this text (after the app shows how much).
    Replace(String, String),
}

impl Ask {
    /// What a note's context menu asked for, on the note at `path`.
    pub fn from_note(ask: crate::menu::NoteAsk, path: String) -> Ask {
        use crate::menu::NoteAsk;
        match ask {
            NoteAsk::OpenInNewTab => Ask::OpenInNewTab(path),
            NoteAsk::Rename => Ask::Rename(path),
            NoteAsk::Move => Ask::Move(path),
            NoteAsk::Delete => Ask::Delete(path),
            NoteAsk::Copy(id) => Ask::Run(id, json!({"path": path})),
            NoteAsk::History => Ask::Run("recovery.list", json!({"path": path})),
            NoteAsk::Bookmark => Ask::Run("bookmark.toggleFile", json!({"path": path})),
        }
    }
}

/// The explorer's sort orders (`files.setSort`).
const SORTS: &[(&str, &str)] = &[
    ("Name (A to Z)", "nameAsc"),
    ("Name (Z to A)", "nameDesc"),
    ("Modified (newest first)", "modifiedNew"),
    ("Modified (oldest first)", "modifiedOld"),
    ("Created (newest first)", "createdNew"),
    ("Created (oldest first)", "createdOld"),
];

/// The file explorer's state: the vault tree (reloaded when files change) and the folders
/// the user collapsed.
#[derive(Default)]
pub struct Explorer {
    /// Shared, so a frame reads it without copying 20,000 rows.
    tree: Option<std::sync::Arc<VaultItem>>,
    /// `Session::files_version` the tree was read at.
    version: Option<u64>,
    collapsed: BTreeSet<String>,
    /// The height a row of each kind ([`row_kind`]) took when last drawn, margins and spacing
    /// included: what a row out of view is skipped by.
    pitch: std::collections::HashMap<&'static str, f32>,
    /// The open note's vault path, for the file it was computed from.
    current: Option<(Option<std::path::PathBuf>, Option<String>)>,
}

/// A row's height before one of its kind was drawn (corrected at the first one drawn).
const ESTIMATED_PITCH: f32 = 26.0;

/// Rows of one kind share a height: they have the same style.
fn row_kind(item: &VaultItem, current: Option<&str>) -> &'static str {
    match item {
        VaultItem::Folder { .. } => "folder",
        VaultItem::Note { path, .. } if current == Some(path.as_str()) => "active note",
        VaultItem::Note { .. } => "note",
    }
}

/// The panels' root nodes: `sidebar.explorer`, `sidebar.backlinks`.
pub const EXPLORER: Node<'static> = Node::with("sidebar", &["explorer"]);
pub const BACKLINKS: Node<'static> = Node::with("sidebar", &["backlinks"]);

/// One row of a panel: background by state, an indent, a label, an optional faint hint, and
/// for a folder a chevron drawn in code (`Some(open)`).
pub fn row(
    ui: &mut egui::Ui,
    look: &mut Look,
    panel: Node<'static>,
    classes: &[&str],
    indent: f32,
    label: &str,
    hint: &str,
    chevron: Option<bool>,
) -> egui::Response {
    let w = ui.available_width();
    let base = look.style(&[panel, Node::with("item", classes)]);
    if base.hidden {
        return ui.allocate_response(vec2(0.0, 0.0), Sense::hover());
    }
    let (pad, border) = (base.padding, base.border_width);
    let h = base.font_size * base.line_height + pad.top + pad.bottom + border.top + border.bottom;
    ui.add_space(base.margin.top);
    let (full, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let rect =
        egui::Rect::from_min_max(full.min + vec2(base.margin.left, 0.0), full.max - vec2(base.margin.right, 0.0));
    ui.add_space(base.margin.bottom);
    let state = if resp.hovered() { State::HOVER } else { 0 };
    let style = look.style(&[panel, Node::with("item", classes).state(state)]);
    paint_box(ui.painter(), rect, &style);
    let mut x = rect.left() + style.padding.left + style.border_width.left + indent;
    if let Some(open) = chevron {
        let c = egui::pos2(x + 4.0, rect.center().y);
        let r = (style.font_size * 0.22).max(2.5);
        let pts = if open {
            vec![c + vec2(-r, -r * 0.5), c + vec2(r, -r * 0.5), c + vec2(0.0, r * 0.7)]
        } else {
            vec![c + vec2(-r * 0.5, -r), c + vec2(-r * 0.5, r), c + vec2(r * 0.7, 0.0)]
        };
        ui.painter().add(egui::Shape::convex_polygon(pts, color(style.color), egui::Stroke::NONE));
        x += 14.0;
    }
    ui.painter().text(
        egui::pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        look.font(&style),
        color(style.color),
    );
    if !hint.is_empty() {
        let faint = look.style(&[panel, Node::with("item", classes), Node::with("span", &["hint"])]);
        ui.painter().text(
            egui::pos2(rect.right() - style.padding.right - style.border_width.right, rect.center().y),
            Align2::RIGHT_CENTER,
            hint,
            look.font(&faint),
            color(faint.color),
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    resp
}

/// A click on a note opens it; Mod+click or a middle click opens it in a new tab.
fn open_ask(ui: &egui::Ui, resp: &egui::Response, path: String) -> Option<Ask> {
    if resp.hovered() {
        crate::preview::hovering(ui.ctx(), path.clone(), resp.rect, true);
    }
    if resp.middle_clicked() || resp.clicked() && ui.input(|i| i.modifiers.command) {
        Some(Ask::OpenInNewTab(path))
    } else if resp.clicked() {
        Some(Ask::Open(path))
    } else {
        None
    }
}

fn heading(ui: &mut egui::Ui, look: &mut Look, panel: Node<'static>, text: &str) {
    let style = look.style(&[panel, Node::new("h2")]);
    if style.hidden {
        return;
    }
    ui.add_space(style.margin.top);
    ui.label(egui::RichText::new(text).font(look.font(&style)).color(color(style.color)));
    ui.add_space(style.margin.bottom);
}

impl Explorer {
    /// Reload the tree when the vault's files changed.
    fn sync(&mut self, s: &mut Session) {
        if self.current.as_ref().is_none_or(|(p, _)| *p != s.tab.path) {
            let rel =
                s.tab.path.clone().and_then(|p| pyrite_engine::vault::note_path(s, &p)).map(|p| p.as_str().to_string());
            self.current = Some((s.tab.path.clone(), rel));
        }
        if self.version == Some(s.files_version) {
            return;
        }
        self.version = Some(s.files_version);
        // Without a vault there is no tree (and no error to report).
        self.tree = if s.vault_root.is_none() {
            None
        } else {
            s.run("vault.tree", &json!({}))
                .ok()
                .and_then(|v| v.get("tree").cloned())
                .and_then(|t| serde_json::from_value(t).ok())
                .map(std::sync::Arc::new)
        };
    }

    /// The open note's path in the vault (cached).
    pub fn current(&self) -> Option<&str> {
        self.current.as_ref().and_then(|(_, rel)| rel.as_deref())
    }

    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session) -> Option<Ask> {
        self.sync(s);
        let mut ask = None;
        let Some(tree) = self.tree.clone() else {
            heading(ui, look, EXPLORER, tr("Files"));
            if row(ui, look, EXPLORER, &["action"], 0.0, tr("Open a vault…"), "", None).clicked() {
                ask = Some(Ask::OpenVault);
            }
            return ask;
        };
        let current = self.current().map(str::to_string);
        let name = s
            .vault_root
            .as_ref()
            .and_then(|r| r.file_name())
            .map_or(tr("Vault").into(), |n| n.to_string_lossy().into_owned());
        // A temporary vault says so (the vault switcher explains it on hover).
        let name = if s.vault_temporary { fill(tr("{name} (temporary)"), &[("name", &name)]) } else { name };
        // The vault's name, and at its right: new note, new folder, fold or unfold every folder.
        let folders = folder_paths(&tree);
        let all_folded = !folders.is_empty() && folders.iter().all(|f| self.collapsed.contains(f));
        // (Its margins above and below; a long name is cut short before the buttons.)
        let h2 = look.style(&[EXPLORER, Node::new("h2")]);
        ui.add_space(h2.margin.top);
        let mut sort = None;
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (icon, label) =
                    if all_folded { ("unfold-all", tr("Unfold All")) } else { ("fold-all", tr("Fold All")) };
                if !folders.is_empty()
                    && crate::panels::icon_button(ui, look, EXPLORER, icon, label, "", None).clicked()
                {
                    if all_folded {
                        self.collapsed.clear();
                    } else {
                        self.collapsed.extend(folders.iter().cloned());
                    }
                }
                let button = crate::panels::icon_button(ui, look, EXPLORER, "sort", tr("Sort Files"), "", None);
                let current = s.options.file_sort.name();
                egui::Popup::menu(&button).show(|ui| {
                    for (label, order) in SORTS {
                        if ui.selectable_label(*order == current, tr(label)).clicked() {
                            sort = Some(*order);
                        }
                    }
                });
                let key = |id: &str| s.registry().get(id).map_or("", |c| s.shortcut(c));
                let folder = crate::panels::icon_button(
                    ui,
                    look,
                    EXPLORER,
                    "folder-plus",
                    tr("New folder"),
                    key("vault.newFolder"),
                    None,
                );
                if folder.clicked() {
                    ask = Some(Ask::NewFolder(String::new()));
                }
                if crate::panels::icon_button(ui, look, EXPLORER, "new", tr("New note"), key("file.new"), None)
                    .clicked()
                {
                    ask = Some(Ask::NewNote(String::new()));
                }
                if !h2.hidden {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let text = egui::RichText::new(&name).font(look.font(&h2)).color(color(h2.color));
                        ui.add(egui::Label::new(text).truncate());
                    });
                }
            });
        });
        ui.add_space(h2.margin.bottom);
        if let Some(order) = sort
            && let Err(e) = s.run("files.setSort", &json!({"order": order}))
        {
            s.status = e.to_string();
        }
        // Only the rows in view are drawn: the others are skipped over by their height, known
        // from the rows of their kind drawn before (a vault of 20,000 notes, all folders open,
        // drew every row each frame: 70 ms).
        let mut rows = Vec::new();
        if let VaultItem::Folder { children, .. } = &*tree {
            self.visible_rows(children, 0, &mut rows);
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_viewport(ui, |ui, view| {
            let mut y = 0.0f32;
            let mut skipped = 0.0f32;
            for (depth, item) in rows {
                let kind = row_kind(item, current.as_deref());
                let pitch = self.pitch.get(kind).copied().unwrap_or(ESTIMATED_PITCH);
                if y + pitch < view.min.y || y > view.max.y {
                    y += pitch;
                    skipped += pitch;
                    continue;
                }
                if skipped > 0.0 {
                    ui.add_space(skipped);
                    skipped = 0.0;
                }
                let top = ui.cursor().min.y;
                self.item(ui, look, s, item, depth, current.as_deref(), &mut ask);
                let drawn = ui.cursor().min.y - top;
                self.pitch.insert(kind, drawn);
                y += drawn;
            }
            if skipped > 0.0 {
                ui.add_space(skipped);
            }
        });
        ask
    }

    /// The rows the tree shows (inside open folders), with their depth, in order.
    fn visible_rows<'t>(&self, items: &'t [VaultItem], depth: usize, out: &mut Vec<(usize, &'t VaultItem)>) {
        for item in items {
            out.push((depth, item));
            if let VaultItem::Folder { path, children, .. } = item
                && !self.collapsed.contains(path.as_str())
            {
                self.visible_rows(children, depth.saturating_add(1), out);
            }
        }
    }

    /// One row: a folder (a click opens or closes it) or a note.
    #[allow(clippy::too_many_arguments)]
    fn item(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        item: &VaultItem,
        depth: usize,
        current: Option<&str>,
        ask: &mut Option<Ask>,
    ) {
        let indent = 14.0 * depth.min(16) as f32;
        match item {
            VaultItem::Folder { path, name, .. } => {
                let key = path.as_str().to_string();
                let open = !self.collapsed.contains(&key);
                let resp = row(ui, look, EXPLORER, &["folder"], indent, name, "", Some(open));
                resp.context_menu(|ui| {
                    crate::menu::title(ui, look, "folder", name);
                    ui.separator();
                    if crate::menu::command(ui, look, s, "file.new", Some(tr("New note"))) {
                        *ask = Some(Ask::NewNote(key.clone()));
                        ui.close();
                    }
                    if crate::menu::command(ui, look, s, "vault.newFolder", Some(tr("New folder"))) {
                        *ask = Some(Ask::NewFolder(key.clone()));
                        ui.close();
                    }
                    if crate::menu::command(ui, look, s, "file.rename", Some(tr("Rename…"))) {
                        *ask = Some(Ask::Rename(key.clone()));
                        ui.close();
                    }
                });
                if resp.clicked() {
                    if open {
                        self.collapsed.insert(key);
                    } else {
                        self.collapsed.remove(&key);
                    }
                }
            }
            VaultItem::Note { path, name, .. } => {
                let active = current == Some(path.as_str());
                let classes: &[&str] = if active { &["note", "is-active"] } else { &["note"] };
                let label = name.strip_suffix(".md").unwrap_or(name);
                let resp = row(ui, look, EXPLORER, classes, indent + 14.0, label, "", None);
                let p = path.as_str().to_string();
                resp.context_menu(|ui| {
                    if let Some(a) = crate::menu::note(ui, look, s, label) {
                        *ask = Some(Ask::from_note(a, p.clone()));
                    }
                });
                if let Some(a) = open_ask(ui, &resp, p) {
                    *ask = Some(a);
                }
            }
        }
    }
}

/// Every folder of the tree, by path.
fn folder_paths(tree: &VaultItem) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![tree];
    while let Some(item) = stack.pop() {
        if let VaultItem::Folder { path, children, .. } = item {
            if !path.as_str().is_empty() {
                out.push(path.as_str().to_string());
            }
            stack.extend(children.iter());
        }
    }
    out
}

/// The open note's backlinks with their lines (`link.mentions`), read again when the note or
/// the vault's files change; below, the unlinked mentions, looked for only while that section
/// is open (it reads the whole vault), each with a Link action (`link.linkMention`).
#[derive(Default)]
pub struct Backlinks {
    key: Option<(Option<String>, u64)>,
    linked: Vec<serde_json::Value>,
    unlinked: Option<Vec<serde_json::Value>>,
    show_unlinked: bool,
}

fn mention_list(s: &mut Session, path: &str, unlinked: bool, key: &str) -> Vec<serde_json::Value> {
    s.run("link.mentions", &json!({"path": path, "unlinked": unlinked}))
        .ok()
        .and_then(|v| v.get(key).and_then(|b| b.as_array()).cloned())
        .unwrap_or_default()
}

fn split_name(path: &str) -> (String, String) {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    (folder.to_string(), name.strip_suffix(".md").unwrap_or(name).to_string())
}

impl Backlinks {
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session, current: Option<&str>) -> Option<Ask> {
        heading(ui, look, BACKLINKS, tr("Backlinks"));
        let key = (current.map(str::to_string), s.files_version);
        if self.key.as_ref() != Some(&key) {
            self.linked = current.map(|p| mention_list(s, p, false, "linked")).unwrap_or_default();
            self.unlinked = None;
            self.key = Some(key);
        }
        let faint = look.style(&[BACKLINKS, Node::with("span", &["hint"])]);
        let Some(current) = current else {
            ui.label(
                egui::RichText::new(tr("Open a note of a vault")).color(color(faint.color)).font(look.font(&faint)),
            );
            return None;
        };
        if self.show_unlinked && self.unlinked.is_none() {
            self.unlinked = Some(mention_list(s, current, true, "unlinked"));
        }
        let item = look.style(&[BACKLINKS, Node::new("item")]);
        let mark = look.style(&[crate::editor::EDITOR, Node::new("p"), Node::new("mark")]);
        let mut ask = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let n = self.linked.len();
            row(ui, look, BACKLINKS, &["section"], 0.0, tr("Linked mentions"), &n.to_string(), None);
            if self.linked.is_empty() {
                ui.label(egui::RichText::new(tr("No backlinks")).color(color(faint.color)).font(look.font(&faint)));
            }
            for note in &self.linked {
                let path = note.get("path").and_then(|p| p.as_str()).unwrap_or("").to_string();
                let (folder, name) = split_name(&path);
                let resp = row(ui, look, BACKLINKS, &["note"], 0.0, &name, &folder, None);
                if let Some(a) = open_ask(ui, &resp, path.clone()) {
                    ask = Some(a);
                }
                for line in note.get("lines").and_then(|l| l.as_array()).into_iter().flatten().take(8) {
                    let text = line.get("text").and_then(|t| t.as_str()).unwrap_or("");
                    let block = line.get("block").and_then(serde_json::Value::as_u64).unwrap_or(0) as usize;
                    // The links to the open note stand out.
                    let links: Vec<(usize, usize)> = line
                        .get("links")
                        .and_then(|l| l.as_array())
                        .into_iter()
                        .flatten()
                        .filter_map(|r| Some((r.get(0)?.as_u64()? as usize, r.get(1)?.as_u64()? as usize)))
                        .collect();
                    if crate::panels::snippet_row(ui, look, &item, &mark, text, &links).clicked() {
                        ask = Some(Ask::Find(path.clone(), block));
                    }
                }
            }
            let count = self.unlinked.as_ref().map_or(String::new(), |u| u.len().to_string());
            let toggle =
                row(ui, look, BACKLINKS, &["section"], 0.0, tr("Unlinked mentions"), &count, Some(self.show_unlinked));
            if toggle.clicked() {
                self.show_unlinked = !self.show_unlinked;
            }
            if !self.show_unlinked {
                return;
            }
            let list = self.unlinked.clone().unwrap_or_default();
            if list.is_empty() {
                ui.label(
                    egui::RichText::new(tr("No unlinked mentions")).color(color(faint.color)).font(look.font(&faint)),
                );
            }
            for note in &list {
                let path = note.get("path").and_then(|p| p.as_str()).unwrap_or("").to_string();
                let (folder, name) = split_name(&path);
                let resp = row(ui, look, BACKLINKS, &["note"], 0.0, &name, &folder, None);
                if let Some(a) = open_ask(ui, &resp, path.clone()) {
                    ask = Some(a);
                }
                for line in note.get("lines").and_then(|l| l.as_array()).into_iter().flatten().take(8) {
                    let num = |k: &str| line.get(k).and_then(serde_json::Value::as_u64).unwrap_or(0) as usize;
                    let (block, off, len) = (num("block"), num("off"), num("len"));
                    let text = line.get("text").and_then(|t| t.as_str()).unwrap_or("");
                    let hit = [(off, off.saturating_add(len))];
                    if crate::panels::snippet_row(ui, look, &item, &mark, text, &hit).clicked() {
                        ask = Some(Ask::Find(path.clone(), block));
                    }
                    if row(ui, look, BACKLINKS, &["action"], 12.0, tr("Link"), "", None).clicked() {
                        let params = json!({"path": path, "block": block, "off": off, "len": len, "target": current});
                        ask = Some(Ask::Run("link.linkMention", params));
                    }
                }
            }
        });
        if matches!(ask, Some(Ask::Run(..))) {
            // The mention becomes a link: read the lists again next frame.
            self.key = None;
        }
        ask
    }
}

/// The open note's outgoing links (`link.outgoing`): a click opens the note, or creates it for
/// a link to nothing yet; below, the notes it names without a link, each with a Link action.
/// Read again when the vault index changes.
#[derive(Default)]
pub struct Outgoing {
    key: Option<(Option<String>, u64)>,
    data: serde_json::Value,
}

impl Outgoing {
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session, current: Option<&str>) -> Option<Ask> {
        heading(ui, look, BACKLINKS, tr("Outgoing links"));
        let faint = look.style(&[BACKLINKS, Node::with("span", &["hint"])]);
        let Some(current) = current else {
            ui.label(
                egui::RichText::new(tr("Open a note of a vault")).color(color(faint.color)).font(look.font(&faint)),
            );
            return None;
        };
        let key = (Some(current.to_string()), s.graph.version());
        if self.key.as_ref() != Some(&key) {
            self.data = s.run("link.outgoing", &json!({"path": current})).unwrap_or_default();
            self.key = Some(key);
        }
        let list = |k: &str| self.data.get(k).and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let (links, mentions) = (list("links"), list("mentions"));
        let mut ask = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            row(ui, look, BACKLINKS, &["section"], 0.0, tr("Links"), &links.len().to_string(), None);
            if links.is_empty() {
                ui.label(egui::RichText::new(tr("No links")).color(color(faint.color)).font(look.font(&faint)));
            }
            for l in &links {
                let target = l.get("target").and_then(|t| t.as_str()).unwrap_or("");
                match l.get("resolved").and_then(|r| r.as_str()) {
                    Some(path) => {
                        let (folder, name) = split_name(path);
                        let resp = row(ui, look, BACKLINKS, &["note"], 0.0, &name, &folder, None);
                        if let Some(a) = open_ask(ui, &resp, path.to_string()) {
                            ask = Some(a);
                        }
                    }
                    None => {
                        let resp = row(ui, look, BACKLINKS, &["note"], 0.0, target, "not created yet", None);
                        if resp.clicked() {
                            ask = Some(Ask::Run("link.followLink", json!({"target": target})));
                        }
                    }
                }
            }
            row(ui, look, BACKLINKS, &["section"], 0.0, tr("Unlinked mentions"), &mentions.len().to_string(), None);
            for m in &mentions {
                let path = m.get("path").and_then(|p| p.as_str()).unwrap_or("").to_string();
                let num = |k: &str| m.get(k).and_then(serde_json::Value::as_u64).unwrap_or(0) as usize;
                let (folder, name) = split_name(&path);
                let resp = row(ui, look, BACKLINKS, &["note"], 0.0, &name, &folder, None);
                if let Some(a) = open_ask(ui, &resp, path.clone()) {
                    ask = Some(a);
                }
                if row(ui, look, BACKLINKS, &["action"], 12.0, tr("Link"), "", None).clicked() {
                    let params = json!({"path": current, "block": num("block"), "off": num("off"), "len": num("len"), "target": path});
                    ask = Some(Ask::Run("link.linkMention", params));
                }
            }
        });
        if matches!(ask, Some(Ask::Run(..))) {
            self.key = None;
        }
        ask
    }
}
