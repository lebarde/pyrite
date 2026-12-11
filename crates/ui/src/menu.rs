//! Context menus: every row shows its command's icon beside its label (`menu > item`, styled
//! by the theme: `.title` for the heading row, `.detail` for a line about it, `.danger` for
//! what deletes, `:disabled` with the reason on hover). Thin: a row is a command id; the caller
//! runs it.
//!
//! On a narrow window (a phone) a menu is a sheet, as Obsidian's (#35, M9): it rises from the
//! foot of the window, as wide as it, over a dimmed window; a submenu takes its place, with ‹
//! and its name on top to come back; a tap on a command, or outside, puts it away.

use egui::{Align2, Id, Sense, vec2};
use pyrite_engine::Session;
use pyrite_engine::style::{Node, State};
use pyrite_i18n::tr;

use crate::look::{Look, color, paint_box, tint};

pub const MENU: Node<'static> = Node::new("menu");

/// The style tree's node of the menus shown: `menu.sheet` on a narrow window.
fn menu_node(ctx: &egui::Context) -> Node<'static> {
    if sheets(ctx) { Node::with("menu", &["sheet"]) } else { MENU }
}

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
    let menu = menu_node(ui.ctx());
    // A touch screen has no keyboard to teach: its rows keep only the submenu's `›`.
    let hint = if look.finger && hint != "›" { "" } else { hint };
    let base = look.style(&[menu, Node::with("item", classes)]);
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
    // A sheet's rows, as wide as it.
    let w = if sheets(ui.ctx()) {
        ui.available_width().max(needed)
    } else {
        let key = ui.id().with("menu-width");
        let w = ui.ctx().data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0).max(needed).max(MIN_WIDTH);
        ui.ctx().data_mut(|d| d.insert_temp(key, w));
        w
    };
    ui.set_min_width(w);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), sense);
    let state = match (enabled, resp.hovered()) {
        (false, _) => State::DISABLED,
        (true, true) => State::HOVER,
        _ => 0,
    };
    let style = look.style_of(resp.id.with(label), &[menu, Node::with("item", classes).state(state)]);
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
    if !icon.is_empty() {
        crate::icons::paint(icon, ui.painter(), icon_rect, fg);
    }
    let (near, far) =
        if rtl { (Align2::RIGHT_CENTER, Align2::LEFT_CENTER) } else { (Align2::LEFT_CENTER, Align2::RIGHT_CENTER) };
    let label_x = start + way * (side + GAP);
    ui.painter().text(egui::pos2(label_x, rect.center().y), near, label, look.font(&style), fg);
    if !hint.is_empty() {
        let hint = if rtl && hint == "›" { "‹" } else { hint };
        ui.painter().text(egui::pos2(end, rect.center().y), far, hint, font, fg.gamma_multiply(0.7));
    }
    // A sheet's rows hidden under a submenu are not read out either.
    if ui.is_visible() {
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    }
    resp
}

/// The menu's heading: what it acts on (not clickable).
pub fn title(ui: &mut egui::Ui, look: &mut Look, icon: &str, text: &str) {
    item(ui, look, icon, text, "", &["title"], false);
}

/// A line about what the menu acts on, under its heading (when a file was changed).
pub fn detail(ui: &mut egui::Ui, look: &mut Look, text: &str) {
    item(ui, look, "", text, "", &["detail"], false);
}

/// A command's row: its icon, and `label` (or its own label); greyed out with the reason on
/// hover when the command can't run now. Whether it was clicked (and can run).
/// Whether the window offers `spec`: not a command handing something to the system's programs
/// where there are none (a phone), nor to a share sheet where there is none (a computer).
pub(crate) fn offered(s: &Session, spec: &pyrite_engine::CommandSpec) -> bool {
    use pyrite_engine::shows::Shows;
    match spec.shows {
        Some(Shows::System(_)) => s.system_apps,
        Some(Shows::Share) => s.share_sheet,
        Some(Shows::Picks(_, pyrite_engine::shows::List::TextApps)) => !s.text_apps.is_empty(),
        Some(Shows::Keyboard) => s.soft_keyboard,
        _ => true,
    }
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
    let why = s.why_off(spec);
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

/// A row that opens a submenu on hover (`›`), filled by `content`. In a sheet, a tap on it
/// shows the submenu in the sheet's place.
pub fn submenu<R>(
    ui: &mut egui::Ui,
    look: &mut Look,
    icon: &str,
    label: &str,
    content: impl FnOnce(&mut egui::Ui, &mut Look) -> R,
) -> Option<R> {
    let resp = item(ui, look, icon, label, "›", &[], true);
    if !sheets(ui.ctx()) {
        return egui::containers::menu::SubMenu::new().show(ui, &resp, |ui| content(ui, look)).map(|r| r.inner);
    }
    let ctx = ui.ctx().clone();
    let mut sheet = Sheet::get(&ctx);
    let depth = sheet.depth;
    if resp.clicked() {
        sheet.path.truncate(depth);
        sheet.path.push(label.to_string());
        sheet.keep = true;
    }
    if sheet.path.get(depth).map(String::as_str) != Some(label) {
        return None;
    }
    let shown = sheet.path.len() == depth + 1;
    sheet.depth += 1;
    sheet.put(&ctx);
    // A deeper submenu shows: this one's rows stay hidden (in the sheet's hidden rows).
    let r = if shown { page(&ctx, look, label, depth, content) } else { Some(content(ui, look)) };
    let mut sheet = Sheet::get(&ctx);
    sheet.depth = depth;
    sheet.put(&ctx);
    r
}

/// Between a sheet and the window's edges, in points.
const SHEET_MARGIN: f32 = 8.0;
/// The most of the window's height a sheet takes.
const SHEET_HEIGHT: f32 = 0.75;

/// A sheet's state, kept between frames: which it is and the pass it last showed at; the
/// submenus open, by name, outermost first; how deep the rows being drawn are; whether this
/// frame's tap stays in the sheet (it opened or left a submenu).
#[derive(Clone, Default)]
struct Sheet {
    shown: Option<(Id, u64)>,
    path: Vec<String>,
    depth: usize,
    keep: bool,
}

impl Sheet {
    fn id() -> Id {
        Id::new("menu-sheet")
    }
    fn get(ctx: &egui::Context) -> Sheet {
        ctx.data(|d| d.get_temp::<Sheet>(Self::id())).unwrap_or_default()
    }
    fn put(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), self));
    }
}

/// Whether this window's menus show as sheets: on a narrow window ([`set_sheets`]).
pub(crate) fn sheets(ctx: &egui::Context) -> bool {
    let id = Id::new("menu-sheets").with(ctx.viewport_id());
    ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false)
}

/// This window's menus show as sheets from now on (`on`: it is narrow), or as menus.
pub(crate) fn set_sheets(ctx: &egui::Context, on: bool) {
    let id = Id::new("menu-sheets").with(ctx.viewport_id());
    ctx.data_mut(|d| d.insert_temp(id, on));
}

/// Where a sheet stands, and how wide it is: at the foot of the window, across it.
fn sheet_place(ctx: &egui::Context) -> (egui::Pos2, f32) {
    let screen = ctx.content_rect();
    (egui::pos2(screen.center().x, screen.bottom() - SHEET_MARGIN), (screen.width() - 2.0 * SHEET_MARGIN).max(0.0))
}

/// A submenu shown in a sheet's place: ‹ and its name on top (a tap comes back), then its
/// rows.
fn page<R>(
    ctx: &egui::Context,
    look: &mut Look,
    label: &str,
    depth: usize,
    content: impl FnOnce(&mut egui::Ui, &mut Look) -> R,
) -> Option<R> {
    let (at, width) = sheet_place(ctx);
    let back = if crate::mirror::window() { "chevron-right" } else { "chevron-left" };
    let shown = egui::Area::new(Sheet::id().with(("page", depth)))
        .order(egui::Order::Foreground)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(at)
        .show(ctx, |ui| {
            let frame = egui::Frame::popup(ui.style());
            let margin = frame.total_margin().sum().x;
            frame.show(ui, |ui| {
                ui.set_width(width - margin);
                if item(ui, look, back, label, "", &["title"], true).clicked() {
                    let mut sheet = Sheet::get(ctx);
                    sheet.path.truncate(depth);
                    sheet.keep = true;
                    sheet.put(ctx);
                }
                ui.separator();
                rows(ui, ctx, |ui| content(ui, look))
            })
        });
    let r = shown.inner.inner;
    // A command chosen in the submenu closes the whole sheet.
    if shown.response.should_close() {
        close_sheet(ctx);
    }
    Some(r)
}

/// A sheet's rows: scrolled when taller than the room. As tall as they are up to that, whatever
/// room the sheet had the frame before (it stands on the window's foot, from its height then).
fn rows<R>(ui: &mut egui::Ui, ctx: &egui::Context, content: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let height = ctx.content_rect().height() * SHEET_HEIGHT;
    let area = egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height);
    crate::kinetic::show(ui, area, |ui| ui.scope_builder(egui::UiBuilder::new().closable(), content).inner).inner
}

/// The click of this frame leaves the menu open (a tick in it), as a sheet too.
pub(crate) fn keep_open(ctx: &egui::Context) {
    let mut sheet = Sheet::get(ctx);
    sheet.keep = true;
    sheet.put(ctx);
}

/// Closes the sheet open, if any.
fn close_sheet(ctx: &egui::Context) {
    if let Some((id, _)) = Sheet::get(ctx).shown {
        egui::Popup::close_id(ctx, id);
    }
}

/// Shows `popup` (a menu under a button: `egui::Popup::menu`, or a context menu:
/// `egui::Popup::context_menu`), filled by `content`; on a narrow window, as a sheet. What
/// `content` answered, when it shows.
pub fn show<R>(popup: egui::Popup<'_>, content: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    let ctx = popup.ctx().clone();
    if !sheets(&ctx) {
        return popup.show(content).map(|r| r.inner);
    }
    let id = popup.get_id();
    let pass = ctx.cumulative_pass_nr();
    // Every menu of the frame passes here, open or not: only an open one touches the state.
    let was_open = Sheet::get(&ctx).shown.is_some_and(|(shown, at)| shown == id && at + 1 >= pass);
    let inner = was_open && !Sheet::get(&ctx).path.is_empty();
    let (at, width) = sheet_place(&ctx);
    // Under a submenu, the sheet itself shows nothing: its rows are drawn hidden, to reach the
    // submenu's (shown over them).
    let frame = if inner { egui::Frame::NONE } else { egui::Frame::popup(&ctx.global_style()) };
    let margin = frame.total_margin().sum().x;
    let popup = popup
        .anchor(egui::PopupAnchor::Position(at))
        .align(egui::RectAlign::TOP)
        .align_alternatives(&[])
        .gap(0.0)
        .width(width)
        .frame(frame)
        .close_behavior(egui::PopupCloseBehavior::IgnoreClicks);
    let shown = popup.show(|ui| {
        let mut sheet = if was_open { Sheet::get(&ctx) } else { Sheet::default() };
        sheet.shown = Some((id, pass));
        sheet.depth = 0;
        sheet.keep = false;
        sheet.put(&ctx);
        // Hidden, its rows keep their room: the sheet stands where it did when they show again.
        if inner {
            ui.set_invisible();
        }
        ui.set_width(width - margin);
        rows(ui, &ctx, content)
    })?;
    if shown.response.should_close() {
        egui::Popup::close_id(&ctx, id);
    }
    // The window behind, dimmed: a tap there puts the sheet away (and does nothing else).
    let screen = ctx.content_rect();
    egui::Area::new(Sheet::id().with("scrim")).order(egui::Order::Middle).fixed_pos(screen.min).show(&ctx, |ui| {
        ui.allocate_rect(screen, Sense::click());
        ui.painter().rect_filled(screen, 0.0, egui::Color32::from_black_alpha(96));
    });
    // A tap chooses (or misses): the sheet goes, unless it opened or left a submenu.
    if was_open && ctx.input(|i| i.pointer.any_click()) && !Sheet::get(&ctx).keep {
        egui::Popup::close_id(&ctx, id);
    }
    Some(shown.inner)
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
    // A word of a link selected (a long touch on it): the link's rows come first instead.
    let on_link = pyrite_engine::cmd::links::link_here(s, s.tab.sel.focus).is_some();
    let selected = !s.tab.sel.is_collapsed() && !on_link;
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
    /// A copy beside it (`file.duplicate`).
    Duplicate,
    /// To another app, through the system's share sheet (`file.share`).
    Share,
}

/// A note's context menu (the file explorer, the graph view), as Obsidian's long press on a
/// file: its name on top, when it was changed and made (`path`, in the vault), then open, copy,
/// move, copy its path, its history, and Rename and Delete last, Delete in the danger colour.
pub fn note(ui: &mut egui::Ui, look: &mut Look, s: &Session, title_text: &str, path: Option<&str>) -> Option<NoteAsk> {
    let mut ask = None;
    title(ui, look, "file-text", title_text);
    if let Some((modified, created)) = path.and_then(|p| pyrite_engine::cmd::file::dates(s, p)) {
        let when = |secs| pyrite_engine::clock::format("YYYY-MM-DD HH:mm", &pyrite_engine::clock::local(secs));
        detail(ui, look, &pyrite_i18n::fill(tr("Last modified at {date}"), &[("date", &when(modified))]));
        detail(ui, look, &pyrite_i18n::fill(tr("Created at {date}"), &[("date", &when(created))]));
    }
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
    if path.is_some_and(|p| p.ends_with(".md")) && command(ui, look, s, "file.share", Some("Share")) {
        ask = Some(NoteAsk::Share);
    }
    ui.separator();
    if command(ui, look, s, "file.duplicate", Some("Make a copy")) {
        ask = Some(NoteAsk::Duplicate);
    }
    if command(ui, look, s, "vault.moveFile", Some("Move file to…")) {
        ask = Some(NoteAsk::Move);
    }
    if command(ui, look, s, "bookmark.toggleFile", Some("Bookmark")) {
        ask = Some(NoteAsk::Bookmark);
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
    if command(ui, look, s, "recovery.list", Some("Open local history")) {
        ask = Some(NoteAsk::History);
    }
    ui.separator();
    if command(ui, look, s, "file.rename", Some("Rename…")) {
        ask = Some(NoteAsk::Rename);
    }
    if command_with(ui, look, s, "file.delete", Some("Delete file"), &["danger"]) {
        ask = Some(NoteAsk::Delete);
    }
    if ask.is_some() {
        ui.close();
    }
    ask
}
