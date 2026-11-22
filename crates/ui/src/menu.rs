//! Context menus: every row shows its command's icon beside its label (`menu > item`, styled
//! by the theme: `.title` for the heading row, `.danger` for what deletes, `:disabled` with
//! the reason on hover). Thin: a row is a command id; the caller runs it.

use egui::{Align2, Sense, vec2};
use pyrite_engine::Session;
use pyrite_engine::style::{Node, State};
use pyrite_i18n::tr;

use crate::look::{Look, color, paint_box, tint};

pub const MENU: Node<'static> = Node::new("menu");

/// Gap between the icon and the label, in pixels.
const GAP: f32 = 8.0;
/// The narrowest menu.
const MIN_WIDTH: f32 = 160.0;

/// One row: `icon`, `label`, an optional hint at its right end (a shortcut, `›` for a
/// submenu). Clicks only when `enabled`.
pub fn item(
    ui: &mut egui::Ui,
    look: &mut Look,
    icon: &str,
    label: &str,
    hint: &str,
    classes: &[&str],
    enabled: bool,
) -> egui::Response {
    let base = look.style(&[MENU, Node::with("item", classes)]);
    let font = look.font(&base);
    let (pad, border) = (base.padding, base.border_width);
    let side = (base.font_size * 1.15).max(8.0);
    let text_w = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), font.clone(), color(base.color)).size().x);
    let hint_w = if hint.is_empty() {
        0.0
    } else {
        ui.fonts_mut(|f| f.layout_no_wrap(hint.to_string(), font.clone(), color(base.color)).size().x) + 2.0 * GAP
    };
    let needed = pad.left + border.left + side + GAP + text_w + hint_w + pad.right + border.right;
    let h = (base.font_size * base.line_height).max(side) + pad.top + pad.bottom + border.top + border.bottom;
    // Every row of a menu is as wide as its widest (remembered from the frame before).
    let key = ui.id().with("menu-width");
    let w = ui.ctx().data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0).max(needed).max(MIN_WIDTH);
    ui.ctx().data_mut(|d| d.insert_temp(key, w));
    ui.set_min_width(w);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), sense);
    let state = match (enabled, resp.hovered()) {
        (false, _) => State::DISABLED,
        (true, true) => State::HOVER,
        _ => 0,
    };
    let style = look.style(&[MENU, Node::with("item", classes).state(state)]);
    paint_box(ui.painter(), rect, &style);
    let fg = tint(style.color, &style);
    // The icon at the row's start, the hint at its end: turned in a right-to-left window.
    let rtl = crate::mirror::window();
    let (start, end) = if rtl {
        (
            rect.right() - style.padding.right - style.border_width.right,
            rect.left() + style.padding.left + style.border_width.left,
        )
    } else {
        (
            rect.left() + style.padding.left + style.border_width.left,
            rect.right() - style.padding.right - style.border_width.right,
        )
    };
    let way = if rtl { -1.0 } else { 1.0 };
    let icon_rect =
        egui::Rect::from_center_size(egui::pos2(start + way * side / 2.0, rect.center().y), vec2(side, side));
    crate::icons::paint(icon, ui.painter(), icon_rect, fg);
    let (near, far) =
        if rtl { (Align2::RIGHT_CENTER, Align2::LEFT_CENTER) } else { (Align2::LEFT_CENTER, Align2::RIGHT_CENTER) };
    let label_x = start + way * (side + GAP);
    ui.painter().text(egui::pos2(label_x, rect.center().y), near, label, look.font(&style), fg);
    if !hint.is_empty() {
        let hint = if rtl && hint == "›" { "‹" } else { hint };
        ui.painter().text(egui::pos2(end, rect.center().y), far, hint, font, fg.gamma_multiply(0.7));
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    resp
}

/// The menu's heading: what it acts on (not clickable).
pub fn title(ui: &mut egui::Ui, look: &mut Look, icon: &str, text: &str) {
    item(ui, look, icon, text, "", &["title"], false);
}

/// A command's row: its icon, and `label` (or its own label); greyed out with the reason on
/// hover when the command can't run now. Whether it was clicked (and can run).
/// Whether the window offers `spec`: not a command handing something to the system's programs
/// where there are none (a phone).
pub(crate) fn offered(s: &Session, spec: &pyrite_engine::CommandSpec) -> bool {
    s.system_apps || !matches!(spec.shows, Some(pyrite_engine::shows::Shows::System(_)))
}

pub fn command(ui: &mut egui::Ui, look: &mut Look, s: &Session, id: &str, label: Option<&str>) -> bool {
    command_with(ui, look, s, id, label, &[])
}

/// [`command`] with classes on the row (`danger`).
pub fn command_with(
    ui: &mut egui::Ui,
    look: &mut Look,
    s: &Session,
    id: &str,
    label: Option<&str>,
    classes: &[&str],
) -> bool {
    let Some(spec) = s.registry().get(id) else { return false };
    if !offered(s, spec) {
        return false;
    }
    let why = (spec.enabled)(s);
    // A command's row: its label (or the caller's) in the user's language.
    let key = s.key_shown(spec);
    let keys = if key.is_empty() { String::new() } else { crate::bars::key_label(key) };
    let resp = item(ui, look, spec.icon, tr(label.unwrap_or(spec.label)), &keys, classes, why.is_none());
    let clicked = resp.clicked();
    if let Some(why) = why {
        resp.on_hover_text(tr(why));
    }
    clicked
}

/// A row that opens a submenu on hover (`›`), filled by `content`.
pub fn submenu<R>(
    ui: &mut egui::Ui,
    look: &mut Look,
    icon: &str,
    label: &str,
    content: impl FnOnce(&mut egui::Ui, &mut Look) -> R,
) -> Option<R> {
    let resp = item(ui, look, icon, label, "›", &[], true);
    egui::containers::menu::SubMenu::new().show(ui, &resp, |ui| content(ui, look)).map(|r| r.inner)
}

/// The editor's context menu (a right click in the note), like Obsidian's: links, a table's
/// rows and columns, then the Format, Paragraph and Insert submenus, then the clipboard. The command chosen, with its
/// parameters.
pub fn editor(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<(&'static str, serde_json::Value)> {
    use serde_json::json;
    let mut ask: Option<(&'static str, serde_json::Value)> = None;
    let mut row = |ui: &mut egui::Ui, look: &mut Look, id: &'static str, label: &str, params: serde_json::Value| {
        if command(ui, look, s, id, Some(label)) {
            ask = Some((id, params));
        }
    };
    let selected = !s.tab.sel.is_collapsed();
    if selected {
        row(ui, look, "link.insertWikilink", "Add link", json!({}));
        row(ui, look, "link.insertMarkdownLink", "Add external link", json!({}));
        ui.separator();
    }
    // A right click on a picture put the caret on its line.
    if pyrite_engine::cmd::pictures::caret_has_picture(s) {
        row(ui, look, "embed.copyImage", "Copy picture", json!({}));
        row(ui, look, "embed.lightbox", "View full screen", json!({}));
        ui.separator();
    }
    row(ui, look, "link.copyBlockLink", "Copy link to block", json!({}));
    row(ui, look, "link.copyHeadingLink", "Copy link to heading", json!({}));
    if s.registry().get("link.renameHeading").is_some_and(|c| (c.enabled)(s).is_none()) {
        row(ui, look, "link.renameHeading", "Rename heading…", json!({}));
    }
    ui.separator();
    let mut sub: Option<(&'static str, serde_json::Value)> = None;
    // In a table (a right click there puts the caret in the cell under the pointer): its rows,
    // its columns, as in Obsidian and word processors.
    let in_table = s.registry().get("table.nextCell").is_some_and(|c| (c.enabled)(s).is_none());
    if in_table {
        submenu(ui, look, "table", tr("Row"), |ui, look| {
            for (id, label) in [
                ("table.insertRowAbove", "Insert row above"),
                ("table.insertRowBelow", "Insert row below"),
                ("table.moveRowUp", "Move row up"),
                ("table.moveRowDown", "Move row down"),
            ] {
                if command(ui, look, s, id, Some(label)) {
                    sub = Some((id, json!({})));
                }
            }
            ui.separator();
            if command_with(ui, look, s, "table.deleteRow", Some("Delete row"), &["danger"]) {
                sub = Some(("table.deleteRow", json!({})));
            }
        });
        submenu(ui, look, "table", tr("Column"), |ui, look| {
            for (id, label) in [
                ("table.insertColumnLeft", "Insert column left"),
                ("table.insertColumnRight", "Insert column right"),
                ("table.moveColumnLeft", "Move column left"),
                ("table.moveColumnRight", "Move column right"),
            ] {
                if command(ui, look, s, id, Some(label)) {
                    sub = Some((id, json!({})));
                }
            }
            ui.separator();
            for (align, label) in [("left", "Align left"), ("center", "Align center"), ("right", "Align right")] {
                if command(ui, look, s, "table.alignColumn", Some(label)) {
                    sub = Some(("table.alignColumn", json!({"align": align})));
                }
            }
            ui.separator();
            if command_with(ui, look, s, "table.deleteColumn", Some("Delete column"), &["danger"]) {
                sub = Some(("table.deleteColumn", json!({})));
            }
        });
        if command_with(ui, look, s, "table.delete", Some("Delete table"), &["danger"]) {
            sub = Some(("table.delete", json!({})));
        }
        ui.separator();
    }
    submenu(ui, look, "type", tr("Format"), |ui, look| {
        for (id, label) in [
            ("format.bold", "Bold"),
            ("format.italic", "Italic"),
            ("format.strikethrough", "Strikethrough"),
            ("format.highlight", "Highlight"),
            ("format.code", "Code"),
        ] {
            if command(ui, look, s, id, Some(label)) {
                sub = Some((id, json!({})));
            }
        }
    });
    submenu(ui, look, "heading", tr("Paragraph"), |ui, look| {
        for (id, label) in [
            ("format.bulletList", "Bullet list"),
            ("format.numberedList", "Numbered list"),
            ("format.taskList", "Task list"),
        ] {
            if command(ui, look, s, id, Some(label)) {
                sub = Some((id, json!({})));
            }
        }
        ui.separator();
        for level in 1..=6u8 {
            if command(
                ui,
                look,
                s,
                "format.heading",
                Some(&pyrite_i18n::fill(tr("Heading {level}"), &[("level", &level)])),
            ) {
                sub = Some(("format.heading", json!({"level": level})));
            }
        }
        if command(ui, look, s, "format.heading", Some("Body")) {
            sub = Some(("format.heading", json!({"level": 0})));
        }
        ui.separator();
        if command(ui, look, s, "format.blockquote", Some("Quote")) {
            sub = Some(("format.blockquote", json!({})));
        }
    });
    submenu(ui, look, "new", tr("Insert"), |ui, look| {
        for (id, label) in [
            ("link.insertWikilink", "Internal link"),
            ("link.insertEmbed", "Embed"),
            ("format.codeBlock", "Code block"),
        ] {
            if command(ui, look, s, id, Some(label)) {
                sub = Some((id, json!({})));
            }
        }
        if command(ui, look, s, "table.insert", Some("Table…")) {
            sub = Some(("table.insert", json!({})));
        }
        submenu(ui, look, "diagram", tr("Diagram"), |ui, look| {
            for (label, kind) in crate::bars::DIAGRAMS {
                if command(ui, look, s, "diagram.insert", Some(label)) {
                    sub = Some(("diagram.insert", json!({"kind": kind})));
                }
            }
        });
        if command(ui, look, s, "tools.insertTemplate", Some("Template…")) {
            sub = Some(("tools.insertTemplate", json!({})));
        }
    });
    ui.separator();
    let mut row = |ui: &mut egui::Ui, look: &mut Look, id: &'static str, label: &str| {
        if command(ui, look, s, id, Some(label)) {
            ask = Some((id, json!({})));
        }
    };
    if selected {
        row(ui, look, "edit.cut", "Cut");
        row(ui, look, "edit.copy", "Copy");
    }
    // Paste is always offered: it reads the system clipboard, which the session can't see.
    let paste = item(ui, look, "paste", tr("Paste"), &crate::bars::key_label("Mod+V"), &[], true).clicked();
    row(ui, look, "select.all", "Select all");
    let ask = sub.or(ask).or(paste.then(|| ("edit.paste", json!({}))));
    if ask.is_some() {
        ui.close();
    }
    ask
}

/// What a note's menu asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteAsk {
    OpenInNewTab,
    Rename,
    /// Choose a folder, then `vault.moveFile`.
    Move,
    /// Confirm, then `file.delete`.
    Delete,
    /// One of the copy-path commands, on this note.
    Copy(&'static str),
    /// Its snapshots (`recovery.list`).
    History,
    /// Bookmark it, or remove its bookmark (`bookmark.toggleFile`).
    Bookmark,
    /// In a new pane at the right (`file.openToRight`).
    OpenToRight,
    /// With the system's program for its type (`file.openInDefaultApp`).
    DefaultApp,
    /// Its folder in the system's file manager (`file.showInSystemExplorer`).
    SystemExplorer,
}

/// A note's context menu (the file explorer, the graph view): its name on top, then open,
/// rename, move, copy its path, and Delete last, in the danger colour.
pub fn note(ui: &mut egui::Ui, look: &mut Look, s: &Session, title_text: &str) -> Option<NoteAsk> {
    let mut ask = None;
    title(ui, look, "file-text", title_text);
    ui.separator();
    if item(ui, look, "tab-plus", tr("Open in new tab"), "", &[], true).clicked() {
        ask = Some(NoteAsk::OpenInNewTab);
    }
    if command(ui, look, s, "file.openToRight", Some("Open to the right")) {
        ask = Some(NoteAsk::OpenToRight);
    }
    if command(ui, look, s, "file.openInDefaultApp", Some("Open in default app")) {
        ask = Some(NoteAsk::DefaultApp);
    }
    if command(ui, look, s, "file.showInSystemExplorer", Some("Show in system explorer")) {
        ask = Some(NoteAsk::SystemExplorer);
    }
    ui.separator();
    if command(ui, look, s, "file.rename", Some("Rename…")) {
        ask = Some(NoteAsk::Rename);
    }
    if command(ui, look, s, "vault.moveFile", Some("Move file to…")) {
        ask = Some(NoteAsk::Move);
    }
    let copy = submenu(ui, look, "copy", tr("Copy path"), |ui, look| {
        let mut asked = None;
        for (id, label) in [
            ("file.copyUrl", "As Pyrite URL"),
            ("file.copyPath", "From vault folder"),
            ("file.copySystemPath", "From system root"),
        ] {
            if command(ui, look, s, id, Some(label)) {
                asked = Some(NoteAsk::Copy(id));
            }
        }
        asked
    });
    if let Some(Some(a)) = copy {
        ask = Some(a);
    }
    if command(ui, look, s, "bookmark.toggleFile", Some("Bookmark")) {
        ask = Some(NoteAsk::Bookmark);
    }
    if command(ui, look, s, "recovery.list", Some("Open local history")) {
        ask = Some(NoteAsk::History);
    }
    ui.separator();
    if command_with(ui, look, s, "file.delete", Some("Delete file"), &["danger"]) {
        ask = Some(NoteAsk::Delete);
    }
    if ask.is_some() {
        ui.close();
    }
    ask
}
