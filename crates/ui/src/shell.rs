//! The panels around the editor: the file explorer (left) and the backlinks (right). Thin:
//! they read the session (`vault.tree`, `link.showBacklinks`) and ask for commands
//! (`file.open`); every colour and spacing comes from the theme's `sidebar` nodes.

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
    /// Open a note and select what the search found on this line (the search query's words).
    Find(String, usize),
    /// Put the caret at the start of this line of the open note (the outline).
    Caret(usize),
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
        }
    }
}

/// The file explorer's state: the vault tree (reloaded when files change) and the folders
/// the user collapsed.
#[derive(Default)]
pub struct Explorer {
    tree: Option<VaultItem>,
    /// `Session::files_version` the tree was read at.
    version: Option<u64>,
    collapsed: BTreeSet<String>,
    /// The open note's vault path, for the file it was computed from.
    current: Option<(Option<std::path::PathBuf>, Option<String>)>,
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
            heading(ui, look, EXPLORER, "Files");
            if row(ui, look, EXPLORER, &["action"], 0.0, "Open a vault…", "", None).clicked() {
                ask = Some(Ask::OpenVault);
            }
            return ask;
        };
        let current = self.current().map(str::to_string);
        let name = s
            .vault_root
            .as_ref()
            .and_then(|r| r.file_name())
            .map_or("Vault".into(), |n| n.to_string_lossy().into_owned());
        heading(ui, look, EXPLORER, &name);
        ui.horizontal(|ui| {
            if ui.small_button("New note").on_hover_text("New Note (Mod+N)").clicked() {
                ask = Some(Ask::NewNote(String::new()));
            }
            if ui.small_button("New folder").clicked() {
                ask = Some(Ask::NewFolder(String::new()));
            }
            if ui.small_button("Switch vault").on_hover_text("Open another vault").clicked() {
                ask = Some(Ask::OpenVault);
            }
        });
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if let VaultItem::Folder { children, .. } = &tree {
                for child in children {
                    self.item(ui, look, s, child, 0, current.as_deref(), &mut ask);
                }
            }
        });
        ask
    }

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
            VaultItem::Folder { path, name, children } => {
                let key = path.as_str().to_string();
                let open = !self.collapsed.contains(&key);
                let resp = row(ui, look, EXPLORER, &["folder"], indent, name, "", Some(open));
                resp.context_menu(|ui| {
                    crate::menu::title(ui, look, "folder", name);
                    ui.separator();
                    if crate::menu::command(ui, look, s, "file.new", Some("New note")) {
                        *ask = Some(Ask::NewNote(key.clone()));
                        ui.close();
                    }
                    if crate::menu::command(ui, look, s, "vault.newFolder", Some("New folder")) {
                        *ask = Some(Ask::NewFolder(key.clone()));
                        ui.close();
                    }
                    if crate::menu::command(ui, look, s, "file.rename", Some("Rename…")) {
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
                if open {
                    for c in children {
                        self.item(ui, look, s, c, depth.saturating_add(1), current, ask);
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

/// The open note's backlinks, read again when the note or the vault's files change.
#[derive(Default)]
pub struct Backlinks {
    key: Option<(Option<String>, u64)>,
    list: Vec<String>,
}

impl Backlinks {
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session, current: Option<&str>) -> Option<Ask> {
        heading(ui, look, BACKLINKS, "Backlinks");
        let key = (current.map(str::to_string), s.files_version);
        if self.key.as_ref() != Some(&key) {
            self.list = match current {
                Some(path) => s
                    .run("link.showBacklinks", &json!({"path": path}))
                    .ok()
                    .and_then(|v| v.get("backlinks").and_then(|b| b.as_array()).cloned())
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect(),
                None => Vec::new(),
            };
            self.key = Some(key);
        }
        let faint = look.style(&[BACKLINKS, Node::with("span", &["hint"])]);
        if current.is_none() {
            ui.label(egui::RichText::new("Open a note of a vault").color(color(faint.color)).font(look.font(&faint)));
            return None;
        }
        if self.list.is_empty() {
            ui.label(egui::RichText::new("No backlinks").color(color(faint.color)).font(look.font(&faint)));
        }
        let mut ask = None;
        for path in self.list.clone() {
            let (folder, name) = match path.rsplit_once('/') {
                Some((f, n)) => (f.to_string(), n.to_string()),
                None => (String::new(), path.clone()),
            };
            let resp =
                row(ui, look, BACKLINKS, &["note"], 0.0, name.strip_suffix(".md").unwrap_or(&name), &folder, None);
            if let Some(a) = open_ask(ui, &resp, path) {
                ask = Some(a);
            }
        }
        ask
    }
}
