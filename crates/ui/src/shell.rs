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
    /// Open this note.
    Open(String),
    /// Open in a new tab (Mod+click, middle click, the context menu).
    OpenInNewTab(String),
    /// Open a vault (the app asks for its folder).
    OpenVault,
    /// A new note in this folder of the vault (`""`: the root).
    NewNote(String),
    /// A new folder inside this one.
    NewFolder(String),
    /// Ask for this file's new name.
    Rename(String),
    /// Choose a folder to move this note into.
    Move(String),
    /// Choose a folder to move these files and folders into.
    MoveMany(Vec<String>),
    /// Delete (after the app asks to confirm, if the setting says so).
    Delete(String),
    /// Delete these files and folders (likewise).
    DeleteMany(Vec<String>),
    /// Run a command (copy a path, change a property, switch a panel's view).
    Run(&'static str, serde_json::Value),
    /// What a module drew was clicked: what that does; `true`: in a new tab.
    Widget(crate::widgets::Act, bool),
    /// Ask for a command's parameters, filled from this JSON, in its form.
    Form(&'static str, String),
    /// Open a note, in a new tab if asked, and select what the search found on this line (the
    /// search query's words).
    Find(String, usize, bool),
    /// Put the caret at the start of this line of the open note (the outline).
    Caret(usize),
    /// Replace what this query finds with this text (after the app shows how much).
    Replace(String, String),
    /// One, then the other.
    Then(Box<Ask>, Box<Ask>),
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
            NoteAsk::OpenToRight => Ask::Run("file.openToRight", json!({"path": path})),
            NoteAsk::DefaultApp => Ask::Run("file.openInDefaultApp", json!({"path": path})),
            NoteAsk::SystemExplorer => Ask::Run("file.showInSystemExplorer", json!({"path": path})),
            NoteAsk::Duplicate => Ask::Run("file.duplicate", json!({"path": path})),
            NoteAsk::Share => Ask::Run("file.share", json!({"path": path})),
        }
    }
}

/// The explorer's sort orders (`files.setSort`).
pub(crate) const SORTS: &[(&str, &str)] = &[
    ("Name (A to Z)", "nameAsc"),
    ("Name (Z to A)", "nameDesc"),
    ("Modified (newest first)", "modifiedNew"),
    ("Modified (oldest first)", "modifiedOld"),
    ("Created (newest first)", "createdNew"),
    ("Created (oldest first)", "createdOld"),
];

/// The search pane's orders (`search.setSort`): by relevance, then the explorer's.
pub(crate) fn search_sorts() -> impl Iterator<Item = (&'static str, &'static str)> {
    std::iter::once(("Relevance", "relevance")).chain(SORTS.iter().copied())
}

/// The file explorer's state: the vault tree (reloaded when files change). The folded folders
/// and the selection are the session's ([`pyrite_engine::cmd::explorer::Explorer`]).
#[derive(Default)]
pub struct Explorer {
    /// Shared, so a frame reads it without copying 20,000 rows.
    tree: Option<std::sync::Arc<VaultItem>>,
    /// `Session::files_version` the tree was read at.
    version: Option<u64>,
    /// The row Shift+click selects from: the last one clicked.
    anchor: Option<String>,
    /// The height a row of each kind ([`row_kind`]) took when last drawn, margins and spacing
    /// included: what a row out of view is skipped by.
    pitch: std::collections::HashMap<&'static str, f32>,
    /// The icons the modules give the files, and what they were asked from.
    icons: ((u64, u64), std::collections::HashMap<String, Option<String>>),
    /// The open note's vault path, for the file it was computed from.
    current: Option<(Option<std::path::PathBuf>, Option<String>)>,
    /// The part of the list last shown: its top in the list, its height.
    seen: Option<(f32, f32)>,
    /// A row whose name is edited in place (a folder just made, as Obsidian's).
    naming: Option<Naming>,
    /// The frame the list was last drawn in: a list not drawn the frame before comes back
    /// (its view chosen again, the sidebar shown again), on the open note.
    drawn: Option<u64>,
}

/// A name edited in its row: the row's vault path, the name typed, whether the field took the
/// keyboard yet.
struct Naming {
    path: String,
    text: String,
    focused: bool,
}

/// Between a row's label and its hint, at least.
const HINT_GAP: f32 = 8.0;

/// A row's height before one of its kind was drawn (corrected at the first one drawn).
const ESTIMATED_PITCH: f32 = 26.0;

/// What a row being dragged carries: the vault paths it moves (the selection, when the row is
/// in it).
#[derive(Clone, Debug)]
struct Dragged(Vec<String>);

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
/// The backlinks' panel.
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
    // What it shows names it from one frame to the next, not its place, which a list scrolled
    // or changed gives to another.
    let id = ui.id().with((label, indent.to_bits()));
    row_sensing(ui, look, id, panel, classes, indent, (None, label), hint, chevron, Sense::click())
}

/// [`row`], known as `id` from one frame to the next, sensing `sense` (the explorer's rows are
/// dragged too).
fn row_sensing(
    ui: &mut egui::Ui,
    look: &mut Look,
    id: egui::Id,
    panel: Node<'static>,
    classes: &[&str],
    indent: f32,
    (icon, label): (Option<&str>, &str),
    hint: &str,
    chevron: Option<bool>,
    sense: Sense,
) -> egui::Response {
    let w = ui.available_width();
    let base = look.style(&[panel, Node::with("item", classes)]);
    if base.hidden {
        return ui.allocate_response(vec2(0.0, 0.0), Sense::hover());
    }
    let (pad, border) = (base.padding, base.border_width);
    let h = look.row_target(base.font_size * base.line_height + pad.top + pad.bottom + border.top + border.bottom);
    ui.add_space(base.margin.top);
    let (full, resp) = ui.allocate_exact_size(vec2(w, h), sense);
    let rect =
        egui::Rect::from_min_max(full.min + vec2(base.margin.left, 0.0), full.max - vec2(base.margin.right, 0.0));
    ui.add_space(base.margin.bottom);
    let state = if resp.hovered() { State::HOVER } else { 0 };
    let style = look.style_of(id, &[panel, Node::with("item", classes).state(state)]);
    paint_box(ui.painter(), rect, &style);
    // From the row's start: its left, its right in a right-to-left window (the indent, a
    // closed folder's chevron pointing the other way).
    let rtl = crate::mirror::window();
    let way = if rtl { -1.0 } else { 1.0 };
    let (start, end) = crate::mirror::ends(rect, &style);
    let mut x = start + way * indent;
    if let Some(open) = chevron {
        let c = egui::pos2(x + way * 4.0, rect.center().y);
        let r = (style.font_size * 0.22).max(2.5);
        let pts = if open {
            vec![c + vec2(-r, -r * 0.5), c + vec2(r, -r * 0.5), c + vec2(0.0, r * 0.7)]
        } else {
            vec![c + vec2(-way * r * 0.5, -r), c + vec2(-way * r * 0.5, r), c + vec2(way * r * 0.7, 0.0)]
        };
        ui.painter().add(egui::Shape::convex_polygon(pts, color(style.color), egui::Stroke::NONE));
        x += way * 14.0;
    }
    // Its icon, one of Pyrite's or a text (an emoji), in the same room.
    if let Some(icon) = icon {
        let side = style.font_size * 1.15;
        let at = egui::Rect::from_center_size(egui::pos2(x + way * side / 2.0, rect.center().y), vec2(side, side));
        if pyrite_engine::icons::path(icon).is_some() {
            crate::icons::paint(icon, ui.painter(), at, color(style.color));
        } else {
            let font = egui::FontId::new(style.font_size, look.font(&style).family);
            ui.painter().text(at.center(), Align2::CENTER_CENTER, icon, font, color(style.color));
        }
        x += way * (side + 5.0);
    }
    let far = if rtl { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
    // The hint at the end; the label up to it, cut with "…" when longer (a long file name in a
    // narrow panel).
    let mut room = (end - x).abs();
    if !hint.is_empty() {
        let faint = look.style(&[panel, Node::with("item", classes), Node::with("span", &["hint"])]);
        let shown =
            ui.painter().text(egui::pos2(end, rect.center().y), far, hint, look.font(&faint), color(faint.color));
        room -= shown.width() + HINT_GAP;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_string(), look.font(&style), color(style.color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
    let galley = ui.painter().layout_job(job);
    let left = if rtl { x - galley.size().x } else { x };
    ui.painter().galley(egui::pos2(left, rect.center().y - galley.size().y / 2.0), galley, color(style.color));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    resp
}

/// Whether `resp`, which stands for a note, was asked to open it, and then whether in a new tab:
/// a click opens it, Mod+click and the middle button in a new tab. The one rule for every view.
pub(crate) fn opens(resp: &egui::Response) -> Option<bool> {
    if resp.middle_clicked() {
        return Some(true);
    }
    resp.clicked().then(|| resp.ctx.input(|i| i.modifiers.command))
}

/// A click on a note opens it, as [`opens`] says. Hovered, its
/// preview shows as Settings › Page preview says for `source`.
pub(crate) fn open_ask(ui: &egui::Ui, resp: &egui::Response, path: String, source: &'static str) -> Option<Ask> {
    if resp.hovered() {
        crate::preview::hovering(ui.ctx(), path.clone(), resp.rect, source);
    }
    opens(resp).map(|new_tab| if new_tab { Ask::OpenInNewTab(path) } else { Ask::Open(path) })
}

pub(crate) fn heading(ui: &mut egui::Ui, look: &mut Look, panel: Node<'static>, text: &str) {
    let style = look.style(&[panel, Node::new("h2")]);
    if style.hidden {
        return;
    }
    ui.add_space(style.margin.top);
    ui.label(egui::RichText::new(text).font(look.font(&style)).color(color(style.color)));
    ui.add_space(style.margin.bottom);
}

impl Explorer {
    /// Edit `path`'s name in its row (a folder just made): selected whole, typing replaces it.
    pub fn name_in_place(&mut self, path: &str) {
        let name = pyrite_engine::model::split_folder(path).1.to_string();
        self.naming = Some(Naming { path: path.to_string(), text: name, focused: false });
    }

    /// The row whose name is edited: the field over it. Enter, or a click elsewhere, renames
    /// it (`file.rename`); Escape, or a name left as it was or empty, keeps its name.
    fn naming_row(&mut self, ui: &mut egui::Ui, look: &mut Look, indent: f32) -> Option<Ask> {
        let id = ui.id().with("naming");
        let resp = row_sensing(
            ui,
            look,
            id,
            EXPLORER,
            &["folder", "is-selected"],
            indent,
            (None, ""),
            "",
            Some(false),
            Sense::hover(),
        );
        let style = look.style(&[EXPLORER, Node::with("item", &["folder", "is-selected"])]);
        let naming = self.naming.as_mut()?;
        // Where the label would be: after the indent and the chevron.
        let start = indent + 14.0 + style.padding.left + style.border_width.left;
        let (left, right) = if crate::mirror::window() {
            (resp.rect.left() + style.padding.left, resp.rect.right() - start)
        } else {
            (resp.rect.left() + start, resp.rect.right() - style.padding.right)
        };
        let field = egui::Rect::from_min_max(
            egui::pos2(left, resp.rect.top()),
            egui::pos2(right.max(left), resp.rect.bottom()),
        );
        let out = ui
            .scope_builder(egui::UiBuilder::new().max_rect(field), |ui| {
                crate::mirror::field(egui::TextEdit::singleline(&mut naming.text))
                    .font(look.font(&style))
                    .desired_width(field.width())
                    .vertical_align(egui::Align::Center)
                    .show(ui)
            })
            .inner;
        // A character a name can't hold never enters the field.
        if out.response.changed() {
            naming.text.retain(|c| !pyrite_engine::model::FORBIDDEN_NAME_CHARS.contains(&c) && !c.is_control());
        }
        if !naming.focused {
            naming.focused = true;
            out.response.request_focus();
            let mut state = out.state;
            let end = egui::text::CCursor::new(naming.text.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
            state.store(ui.ctx(), out.response.id);
            return None;
        }
        if !out.response.lost_focus() {
            return None;
        }
        let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let n = self.naming.take()?;
        let (parent, was) = pyrite_engine::model::split_folder(&n.path);
        let name = n.text.trim();
        if escaped || name.is_empty() || name == was {
            return None;
        }
        let to = if parent.is_empty() { name.to_string() } else { format!("{parent}/{name}") };
        Some(Ask::Run("file.rename", json!({"from": n.path, "to": to})))
    }

    /// Reload the tree when the vault's files changed. `back`: the list wasn't drawn the frame
    /// before, and comes back on the open note.
    fn sync(&mut self, s: &mut Session, back: bool) {
        if back || self.current.as_ref().is_none_or(|(p, _)| *p != s.tab.path) {
            let rel =
                s.tab.path.clone().and_then(|p| pyrite_engine::vault::note_path(s, &p)).map(|p| p.as_str().to_string());
            // Auto-reveal: the explorer follows the note opened, without taking the sidebar, and
            // comes back to it when shown again (owner's request, 2026-12-02).
            if s.options.auto_reveal
                && let Some(rel) = &rel
            {
                let _ = s.run("file.revealInNavigation", &json!({"path": rel, "show": false}));
            }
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
            pyrite_engine::cmd::file::tree(s).ok().flatten().map(std::sync::Arc::new)
        };
    }

    /// The open note's path in the vault (cached).
    pub fn current(&self) -> Option<&str> {
        self.current.as_ref().and_then(|(_, rel)| rel.as_deref())
    }

    /// Show it; what the person asks of the window comes back.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session) -> Option<Ask> {
        let frame = ui.ctx().cumulative_frame_nr();
        let back = self.drawn.is_none_or(|f| f.saturating_add(1) < frame);
        self.drawn = Some(frame);
        self.sync(s, back);
        let mut ask = None;
        let Some(tree) = self.tree.clone() else {
            heading(ui, look, EXPLORER, tr("Files"));
            if row(ui, look, EXPLORER, &["action"], 0.0, tr("Open a vault…"), "", None).clicked() {
                ask = Some(Ask::OpenVault);
            }
            return ask;
        };
        let current = self.current().map(str::to_string);
        if let Some(a) = self.header(ui, look, s, &tree) {
            ask = Some(a);
        }
        if let Some(a) = self.rows(ui, look, s, &tree, current.as_deref()) {
            ask = Some(a);
        }
        ask
    }

    /// The vault's name, and at its right: new note, new folder, the order, fold or unfold
    /// every folder. What a button asks.
    fn header(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session, tree: &VaultItem) -> Option<Ask> {
        let mut ask = None;
        let name = s
            .vault_root
            .as_ref()
            .and_then(|r| r.file_name())
            .map_or(tr("Vault").into(), |n| n.to_string_lossy().into_owned());
        // A temporary vault says so (the vault switcher explains it on hover).
        let name = if s.vault_temporary { fill(tr("{name} (temporary)"), &[("name", &name)]) } else { name };
        let folders = folder_paths(tree);
        let all_folded = !folders.is_empty() && folders.iter().all(|f| s.explorer.collapsed.contains(f));
        // (Its margins above and below; a long name is cut short before the buttons.)
        let h2 = look.style(&[EXPLORER, Node::new("h2")]);
        ui.add_space(h2.margin.top);
        let mut sort = None;
        ui.horizontal(|ui| {
            ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| {
                let (icon, label) =
                    if all_folded { ("unfold-all", tr("Unfold All")) } else { ("fold-all", tr("Fold All")) };
                if !folders.is_empty()
                    && crate::panels::icon_button(ui, look, EXPLORER, icon, label, "", None).clicked()
                {
                    let id = if all_folded { "files.expandAll" } else { "files.collapseAll" };
                    ask = Some(Ask::Run(id, json!({})));
                }
                let button = crate::panels::icon_button(ui, look, EXPLORER, "sort", tr("Sort Files"), "", None);
                let current = s.options.file_sort.as_str();
                crate::menu::show(egui::Popup::menu(&button), |ui| {
                    for (label, order) in SORTS {
                        if ui.selectable_label(*order == current, tr(label)).clicked() {
                            sort = Some(*order);
                        }
                    }
                    ui.separator();
                    if ui.selectable_label(s.options.auto_reveal, tr("Auto-reveal current file")).clicked() {
                        ask = Some(Ask::Run("files.setAutoReveal", json!({"value": !s.options.auto_reveal})));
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
                    ui.with_layout(crate::mirror::row(egui::Align::Center), |ui| {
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
        ask
    }

    /// The rows of the folders open, then room below them that is the vault's root (to drop
    /// rows on, or to clear the selection). What a row asks.
    fn rows(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &mut Session,
        tree: &VaultItem,
        current: Option<&str>,
    ) -> Option<Ask> {
        let mut ask = None;
        // Only the rows in view are drawn: the others are skipped over by their height, known
        // from the rows of their kind drawn before (a vault of 20,000 notes, all folders open,
        // drew every row each frame: 70 ms).
        let mut rows = Vec::new();
        if let VaultItem::Folder { children, .. } = tree {
            visible_rows(&s.explorer.collapsed, children, 0, &mut rows);
        }
        let paths: Vec<&str> = rows.iter().map(|(_, item)| item.path().as_str()).collect();
        // A row revealed (Reveal in Navigation, Auto-reveal) scrolls into view, a third of the
        // way down: its place is the pitches of the rows above it. A row already in view stays
        // where it is (a row clicked doesn't move under the pointer).
        // A row not in the tree yet (a file just made, the tree read again a frame later)
        // waits for it.
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(target) = s.explorer.revealed.as_deref()
            && let Some(i) = rows.iter().position(|(_, item)| item.path().as_str() == target)
        {
            s.explorer.revealed = None;
            let pitch = |item: &VaultItem| self.pitch.get(row_kind(item, current)).copied().unwrap_or(ESTIMATED_PITCH);
            let above: f32 = rows.iter().take(i).map(|(_, item)| pitch(item)).sum();
            let own = rows.get(i).map_or(ESTIMATED_PITCH, |(_, item)| pitch(item));
            let in_view = self.seen.is_some_and(|(top, h)| above >= top && above + own <= top + h);
            if !in_view {
                let height = ui.available_height();
                area = area.vertical_scroll_offset((above - height / 3.0).max(0.0));
            }
        }
        crate::kinetic::show_viewport(ui, area, |ui, view| {
            self.seen = Some((view.min.y, view.height()));
            let mut walk = crate::in_view::InView::new(view);
            for (depth, item) in rows.iter().copied() {
                let kind = row_kind(item, current);
                let pitch = self.pitch.get(kind).copied().unwrap_or(ESTIMATED_PITCH);
                if !walk.shows(ui, Some(pitch), false) {
                    continue;
                }
                let top = ui.cursor().min.y;
                self.item(ui, look, s, item, depth, current, &paths, &mut ask);
                let drawn = walk.drawn(ui, top);
                self.pitch.insert(kind, drawn);
            }
            walk.end(ui);
            // Below the rows: the vault's root, to drop rows on, and to clear the selection.
            let rest = ui.available_height().max(ESTIMATED_PITCH);
            let (_, zone) = ui.allocate_exact_size(vec2(ui.available_width(), rest), Sense::click());
            if let Some(dropped) = zone.dnd_release_payload::<Dragged>() {
                ask = Some(Ask::Run("files.moveDragged", json!({"paths": dropped.0, "folder": ""})));
            } else if zone.dnd_hover_payload::<Dragged>().is_some() {
                ui.painter().rect_filled(zone.rect, 2.0, ui.visuals().selection.bg_fill.gamma_multiply(0.25));
            }
            if zone.clicked() && !s.explorer.selected.is_empty() {
                ask = Some(Ask::Run("files.select", json!({"mode": "clear"})));
            }
        });
        ask
    }

    /// What a click on the row `path` selects (Alt+click: in or out of the selection;
    /// Shift+click: the rows from the last one clicked, added to it), as `files.select`'s parameters; `None`
    /// for a plain click, which opens.
    fn selecting(&mut self, ui: &egui::Ui, path: &str, rows: &[&str]) -> Option<Ask> {
        let m = ui.input(|i| i.modifiers);
        if m.shift {
            let from = self.anchor.as_deref().and_then(|a| rows.iter().position(|r| *r == a));
            let to = rows.iter().position(|r| *r == path)?;
            let (a, b) = from.map_or((to, to), |f| (f.min(to), f.max(to)));
            let range: Vec<&str> = rows.get(a..=b).map(<[&str]>::to_vec).unwrap_or_default();
            return Some(Ask::Run("files.select", json!({"paths": range, "mode": "add"})));
        }
        self.anchor = Some(path.to_string());
        if m.alt {
            return Some(Ask::Run("files.select", json!({"paths": [path], "mode": "toggle"})));
        }
        None
    }

    /// What dragging the row `path` carries: the selection when the row is in it.
    fn dragged(s: &Session, path: &str) -> Dragged {
        if s.explorer.selected.contains(path) {
            Dragged(s.explorer.selected.iter().cloned().collect())
        } else {
            Dragged(vec![path.to_string()])
        }
    }

    /// Several rows selected: the menu acts on them all.
    fn selection_menu(ui: &mut egui::Ui, look: &mut Look, s: &Session, ask: &mut Option<Ask>) {
        let picked: Vec<String> = s.explorer.selected.iter().cloned().collect();
        let n = picked.len().to_string();
        crate::menu::title(ui, look, "file-text", &fill(tr("{n} files"), &[("n", &n)]));
        ui.separator();
        if crate::menu::command(ui, look, s, "files.moveDragged", Some(tr("Move files to…"))) {
            *ask = Some(Ask::MoveMany(picked.clone()));
            ui.close();
        }
        ui.separator();
        if crate::menu::command_with(ui, look, s, "file.delete", Some(tr("Delete files")), &["danger"]) {
            *ask = Some(Ask::DeleteMany(picked));
            ui.close();
        }
    }

    /// A folder's menu: what is made in it or done to it.
    fn folder_menu(ui: &mut egui::Ui, look: &mut Look, s: &Session, name: &str, path: &str, ask: &mut Option<Ask>) {
        crate::menu::title(ui, look, "folder", name);
        ui.separator();
        let path = || path.to_string();
        let mut row = |ui: &mut egui::Ui, command: &str, label: &str, classes: &[&str], to_ask: &dyn Fn() -> Ask| {
            if crate::menu::command_with(ui, look, s, command, Some(label), classes) {
                *ask = Some(to_ask());
                ui.close();
            }
        };
        row(ui, "file.new", tr("New note"), &[], &|| Ask::NewNote(path()));
        row(ui, "vault.newFolder", tr("New folder"), &[], &|| Ask::NewFolder(path()));
        row(ui, "file.rename", tr("Rename…"), &[], &|| Ask::Rename(path()));
        row(ui, "files.moveDragged", tr("Move folder to…"), &[], &|| Ask::MoveMany(vec![path()]));
        let shown = "file.showInSystemExplorer";
        row(ui, shown, tr("Show in system explorer"), &[], &|| Ask::Run(shown, json!({"path": path()})));
        ui.separator();
        row(ui, "file.delete", tr("Delete folder"), &["danger"], &|| Ask::DeleteMany(vec![path()]));
    }

    /// One row: a folder (a click opens or closes it) or a note. Rows are dragged onto a folder
    /// (or a note, for its folder) to move them; Alt+click and Shift+click select.
    fn item(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        item: &VaultItem,
        depth: usize,
        current: Option<&str>,
        rows: &[&str],
        ask: &mut Option<Ask>,
    ) {
        let indent = 14.0 * depth.min(16) as f32;
        let key = item.path().as_str().to_string();
        if self.naming.as_ref().is_some_and(|n| n.path == key) {
            if let Some(renamed) = self.naming_row(ui, look, indent) {
                *ask = Some(renamed);
            }
            return;
        }
        let is_folder = matches!(item, VaultItem::Folder { .. });
        let (VaultItem::Folder { name, .. } | VaultItem::Note { name, .. }) = item;
        let open = is_folder && !s.explorer.collapsed.contains(&key);
        let selected = s.explorer.selected.contains(&key);
        let classes: Vec<&str> = [
            ("folder", is_folder),
            ("note", !is_folder),
            ("is-active", !is_folder && current == Some(key.as_str())),
            ("is-selected", selected),
            ("is-drop-target", is_folder && self.dropping_on(ui, item, current)),
        ]
        .into_iter()
        .filter_map(|(class, on)| on.then_some(class))
        .collect();
        let label = if is_folder { name.as_str() } else { name.strip_suffix(".md").unwrap_or(name) };
        // (A note's name starts where a folder's does, after its chevron.)
        let indent = if is_folder { indent } else { indent + 14.0 };
        // A finger dragged up or down scrolls the list, as on every phone (a row that sensed the
        // drag would take it from the list): a file moves from its menu, Move file to….
        let sense = if look.finger { Sense::click() } else { Sense::click_and_drag() };
        let id = ui.id().with(&key);
        let icon = self.icon_of(s, &key);
        let named = (icon.as_deref(), label);
        let resp = row_sensing(ui, look, id, EXPLORER, &classes, indent, named, "", is_folder.then_some(open), sense);
        if resp.drag_started() {
            resp.dnd_set_drag_payload(Self::dragged(s, &key));
        }
        if let Some(dropped) = resp.dnd_release_payload::<Dragged>() {
            // Into this folder, or this note's.
            let into = if is_folder { key.as_str() } else { pyrite_engine::model::split_folder(&key).0 };
            *ask = Some(Ask::Run("files.moveDragged", json!({"paths": dropped.0, "folder": into})));
            return;
        }
        crate::menu::show(egui::Popup::context_menu(&resp), |ui| {
            // Several rows selected, and this one among them: the menu acts on them all.
            if selected && s.explorer.selected.len() > 1 {
                Self::selection_menu(ui, look, s, ask);
            } else if is_folder {
                Self::folder_menu(ui, look, s, name, &key, ask);
            } else if let Some(a) = crate::menu::note(ui, look, s, label, Some(&key)) {
                *ask = Some(Ask::from_note(a, key.clone()));
            }
            if !(selected && s.explorer.selected.len() > 1) {
                *ask = crate::menu::extensions(ui, look, s, pyrite_engine::extend::Menu::File, &key).or(ask.take());
            }
        });
        if resp.clicked()
            && let Some(a) = self.selecting(ui, &key, rows)
        {
            *ask = Some(a);
        } else if is_folder {
            if resp.clicked() {
                *ask = Some(Ask::Run("files.toggleFolder", json!({"path": key, "open": !open})));
            }
        } else if let Some(a) = open_ask(ui, &resp, key.clone(), "files") {
            // A plain click opens the note and ends a selection.
            *ask = Some(if s.explorer.selected.is_empty() {
                a
            } else {
                Ask::Then(Box::new(Ask::Run("files.select", json!({"mode": "clear"}))), Box::new(a))
            });
            self.anchor = Some(key);
        }
    }

    /// The icon a module gives the file at `path`, asked once until the modules, their settings or
    /// the vault they read change.
    fn icon_of(&mut self, s: &Session, path: &str) -> Option<String> {
        if !s.gives_icons() {
            return None;
        }
        let (vault, modules, _) = s.drawn_from();
        if self.icons.0 != (vault, modules) {
            self.icons = ((vault, modules), Default::default());
        }
        self.icons.1.entry(path.to_string()).or_insert_with(|| s.file_icon(path)).clone()
    }

    /// Whether rows are being dragged over the place of `item`'s row, the next one drawn.
    fn dropping_on(&self, ui: &egui::Ui, item: &VaultItem, current: Option<&str>) -> bool {
        let pitch = self.pitch.get(row_kind(item, current)).copied().unwrap_or(ESTIMATED_PITCH);
        ui.ctx().dragged_id().is_some()
            && egui::DragAndDrop::has_payload_of_type::<Dragged>(ui.ctx())
            && ui.rect_contains_pointer(egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), pitch)))
    }
}

/// The rows the tree shows (inside open folders), with their depth, in order.
fn visible_rows<'t>(
    collapsed: &BTreeSet<String>,
    items: &'t [VaultItem],
    depth: usize,
    out: &mut Vec<(usize, &'t VaultItem)>,
) {
    for item in items {
        out.push((depth, item));
        if let VaultItem::Folder { path, children, .. } = item
            && !collapsed.contains(path.as_str())
        {
            visible_rows(collapsed, children, depth.saturating_add(1), out);
        }
    }
}

/// Every folder of the tree, by path (the vault's root left out).
fn folder_paths(tree: &VaultItem) -> Vec<String> {
    tree.folders().map(|f| f.as_str().to_string()).collect()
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

pub(crate) fn split_name(path: &str) -> (String, String) {
    let (folder, name) = pyrite_engine::model::split_folder(path);
    // A note's name, or a canvas's (among the backlinks).
    let name = name.strip_suffix(".md").or_else(|| name.strip_suffix(".canvas")).unwrap_or(name);
    (folder.to_string(), name.to_string())
}

impl Backlinks {
    /// Show the links to `current`; what the person asks of the window comes back.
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
        crate::kinetic::show(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
            let n = self.linked.len();
            row(ui, look, BACKLINKS, &["section"], 0.0, tr("Linked mentions"), &n.to_string(), None);
            if self.linked.is_empty() {
                ui.label(egui::RichText::new(tr("No backlinks")).color(color(faint.color)).font(look.font(&faint)));
            }
            for note in &self.linked {
                let path = note.get("path").and_then(|p| p.as_str()).unwrap_or("").to_string();
                let (folder, name) = split_name(&path);
                let resp = row(ui, look, BACKLINKS, &["note"], 0.0, &name, &folder, None);
                if let Some(a) = open_ask(ui, &resp, path.clone(), "backlinks") {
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
                    let resp = crate::panels::snippet_row(ui, look, &item, &mark, text, &links);
                    if let Some(new_tab) = opens(&resp) {
                        ask = Some(Ask::Find(path.clone(), block, new_tab));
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
                if let Some(a) = open_ask(ui, &resp, path.clone(), "backlinks") {
                    ask = Some(a);
                }
                for line in note.get("lines").and_then(|l| l.as_array()).into_iter().flatten().take(8) {
                    let num = |k: &str| line.get(k).and_then(serde_json::Value::as_u64).unwrap_or(0) as usize;
                    let (block, off, len) = (num("block"), num("off"), num("len"));
                    let text = line.get("text").and_then(|t| t.as_str()).unwrap_or("");
                    let hit = [(off, off.saturating_add(len))];
                    let resp = crate::panels::snippet_row(ui, look, &item, &mark, text, &hit);
                    if let Some(new_tab) = opens(&resp) {
                        ask = Some(Ask::Find(path.clone(), block, new_tab));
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
    /// Show the links `current` holds; what the person asks of the window comes back.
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
        crate::kinetic::show(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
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
                        if let Some(a) = open_ask(ui, &resp, path.to_string(), "outgoing") {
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
                if let Some(a) = open_ask(ui, &resp, path.clone(), "outgoing") {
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
