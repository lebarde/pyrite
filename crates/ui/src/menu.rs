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
use serde_json::json;

use crate::look::{Look, color, paint_box, tint};
use crate::sheet;

/// A menu's node in the style tree.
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
    let mut h = (base.font_size * base.line_height).max(side) + pad.top + pad.bottom + border.top + border.bottom;
    // A sheet's row is a finger's size, as Android's (48 dp).
    if sheets(ui.ctx()) {
        h = h.max(sheet::ROW);
    }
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
    let (start, end) = crate::mirror::ends(rect, &style);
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
/// where there are none (a phone), nor to a share sheet where there is none (a computer), nor a
/// terminal where the system lets no app start programs (iOS).
pub(crate) fn offered(s: &Session, spec: &pyrite_engine::CommandSpec) -> bool {
    use pyrite_engine::shows::Shows;
    match spec.shows {
        Some(Shows::System(_)) => s.system_apps,
        Some(Shows::Share) => s.share_sheet,
        Some(Shows::Picks(_, pyrite_engine::shows::List::TextApps)) => !s.text_apps.is_empty(),
        Some(Shows::Keyboard) => s.soft_keyboard,
        Some(Shows::KeyboardChooser) => s.keyboard_chooser,
        Some(Shows::Terminal) => s.terminal,
        _ => true,
    }
}

/// A row that runs the command `id`, named `label` or as the command is. Whether it was chosen.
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
    // A command's row: its label (or the caller's) in the user's language.
    command_shown(ui, look, s, id, tr(label.unwrap_or(spec.label)), classes)
}

/// [`command_with`], its label `shown` already in the user's language (a heading's level
/// filled in).
pub fn command_shown(ui: &mut egui::Ui, look: &mut Look, s: &Session, id: &str, shown: &str, classes: &[&str]) -> bool {
    let Some(spec) = s.registry().get(id) else { return false };
    if !offered(s, spec) {
        return false;
    }
    let why = s.why_off(spec);
    let key = s.key_shown(spec);
    let keys = if key.is_empty() { String::new() } else { crate::bars::key_label(key) };
    let resp = item(ui, look, spec.icon, shown, &keys, classes, why.is_none());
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

/// Where a sheet of a submenu stands, and how wide it is: at the foot of the window, across it.
fn sheet_place(ctx: &egui::Context) -> (egui::Pos2, f32) {
    let screen = ctx.content_rect();
    (egui::pos2(screen.center().x, screen.bottom()), screen.width())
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
                sheet::rows(ui, ctx.content_rect().height() * sheet::MAX_HEIGHT, |ui| content(ui, look))
            })
        });
    let r = shown.inner.inner;
    // A command chosen in the submenu closes the whole sheet.
    if shown.response.should_close() {
        close_sheet(ctx);
    }
    Some(r)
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
    // Under a submenu, the sheet itself shows nothing: its rows are laid out hidden, to keep
    // the room the submenu's sheet is drawn over.
    let inner = was_open && !Sheet::get(&ctx).path.is_empty();
    let shown = sheet::show(popup, inner, |ui| {
        let mut sheet = if was_open { Sheet::get(&ctx) } else { Sheet::default() };
        sheet.shown = Some((id, pass));
        sheet.depth = 0;
        sheet.keep = false;
        sheet.put(&ctx);
        content(ui)
    })?;
    // A tap chooses (or misses): the sheet goes, unless it opened or left a submenu.
    if was_open && ctx.input(|i| i.pointer.any_click()) && !Sheet::get(&ctx).keep {
        egui::Popup::close_id(&ctx, id);
    }
    Some(shown)
}

/// The rows of the modules' commands in a context menu, about `what` (a file's path, a tag), after a
/// line of their own; what the one chosen asks.
pub(crate) fn extensions(
    ui: &mut egui::Ui,
    look: &mut Look,
    s: &Session,
    menu: pyrite_engine::extend::Menu,
    what: &str,
) -> Option<crate::shell::Ask> {
    let ids = pyrite_engine::cmd::plugins::in_menu(s, menu);
    if ids.is_empty() {
        return None;
    }
    ui.separator();
    let chosen = ids.into_iter().filter(|id| command(ui, look, s, id, None)).last()?;
    let action = pyrite_engine::extend::Action::new(chosen, json!({menu.param(): what}));
    Some(crate::shell::Ask::Widget(crate::widgets::Act::Run(action), false))
}

/// A command a menu chose, with its parameters.
type Chosen = Option<(&'static str, serde_json::Value)>;

/// A note's menu on a phone (the ⋮ of the title bar), as Obsidian's sheet: its commands in cards,
/// as the computer's tab and note menus name them: the tab's close; the backlinks and the views;
/// the note's own commands. The command chosen, with its parameters.
pub fn note_more(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Chosen {
    let groups: [&[&'static str]; 3] = [
        &["workspace.closeTab"],
        &["workspace.showBacklinks", "workspace.togglePreviewMode", "workspace.toggleSourceMode"],
        &[
            "workspace.togglePin",
            "file.rename",
            "vault.moveFile",
            "bookmark.toggleFile",
            "file.merge",
            "workspace.showProperties",
            "file.exportPdf",
        ],
    ];
    let mut chosen: Chosen = None;
    for (g, group) in groups.iter().enumerate() {
        if g > 0 {
            ui.add_space(sheet::INSET);
        }
        sheet::card(ui, |ui| {
            for &id in group.iter() {
                if command(ui, look, s, id, None) {
                    chosen = Some((id, json!({})));
                }
            }
        });
    }
    chosen
}

/// A row per command of `list` (its id and label), none of them with parameters: the one
/// clicked goes to `chosen`.
fn command_rows(ui: &mut egui::Ui, look: &mut Look, s: &Session, list: &[(&'static str, &str)], chosen: &mut Chosen) {
    for &(id, label) in list {
        if command(ui, look, s, id, Some(label)) {
            *chosen = Some((id, serde_json::json!({})));
        }
    }
}

/// A command that destroys (red), alone on its row.
fn danger(ui: &mut egui::Ui, look: &mut Look, s: &Session, id: &'static str, label: &str, chosen: &mut Chosen) {
    if command_with(ui, look, s, id, Some(label), &["danger"]) {
        *chosen = Some((id, serde_json::json!({})));
    }
}

/// The editor's context menu (a right click in the note), like Obsidian's: links, a table's
/// rows and columns, then the Format, Paragraph and Insert submenus, then the clipboard. The
/// command chosen, with its parameters.
pub fn editor(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<(&'static str, serde_json::Value)> {
    use serde_json::json;
    let mut ask: Chosen = None;
    // A word of a link selected (a long touch on it): the link's rows come first instead.
    let on_link = pyrite_engine::cmd::links::link_here(s, s.tab.sel.focus).is_some();
    let selected = !s.tab.sel.is_collapsed() && !on_link;
    if selected {
        command_rows(
            ui,
            look,
            s,
            &[("link.insertWikilink", "Add link"), ("link.insertMarkdownLink", "Add external link")],
            &mut ask,
        );
        ui.separator();
    }
    // A right click on a picture put the caret on its line.
    if pyrite_engine::cmd::pictures::caret_has_picture(s) {
        command_rows(
            ui,
            look,
            s,
            &[("embed.copyImage", "Copy picture"), ("embed.lightbox", "View full screen")],
            &mut ask,
        );
        ui.separator();
    }
    command_rows(
        ui,
        look,
        s,
        &[("link.copyBlockLink", "Copy link to block"), ("link.copyHeadingLink", "Copy link to heading")],
        &mut ask,
    );
    if s.registry().get("link.renameHeading").is_some_and(|c| (c.enabled)(s).is_none()) {
        command_rows(ui, look, s, &[("link.renameHeading", "Rename heading…")], &mut ask);
    }
    ui.separator();
    let mut sub: Chosen = None;
    // In a table (a right click there puts the caret in the cell under the pointer): its rows,
    // its columns, as in Obsidian and word processors.
    if s.registry().get("table.nextCell").is_some_and(|c| (c.enabled)(s).is_none()) {
        table_menus(ui, look, s, &mut sub);
        ui.separator();
    }
    submenu(ui, look, "type", tr("Format"), |ui, look| {
        let format = [
            ("format.bold", "Bold"),
            ("format.italic", "Italic"),
            ("format.strikethrough", "Strikethrough"),
            ("format.highlight", "Highlight"),
            ("format.code", "Code"),
        ];
        command_rows(ui, look, s, &format, &mut sub);
    });
    submenu(ui, look, "heading", tr("Paragraph"), |ui, look| paragraph_menu(ui, look, s, &mut sub));
    submenu(ui, look, "new", tr("Insert"), |ui, look| insert_menu(ui, look, s, &mut sub));
    ui.separator();
    if selected {
        command_rows(ui, look, s, &[("edit.cut", "Cut"), ("edit.copy", "Copy")], &mut ask);
    }
    // Paste is always offered: it reads the system clipboard, which the session can't see.
    let paste = item(ui, look, "paste", tr("Paste"), &crate::bars::key_label("Mod+V"), &[], true).clicked();
    command_rows(ui, look, s, &[("select.all", "Select all")], &mut ask);
    let ask = sub.or(ask).or(paste.then(|| ("edit.paste", json!({}))));
    if ask.is_some() {
        ui.close();
    }
    ask
}

/// A table's Row and Column submenus, then Delete table.
fn table_menus(ui: &mut egui::Ui, look: &mut Look, s: &Session, sub: &mut Chosen) {
    submenu(ui, look, "table", tr("Row"), |ui, look| {
        let row = [
            ("table.insertRowAbove", "Insert row above"),
            ("table.insertRowBelow", "Insert row below"),
            ("table.moveRowUp", "Move row up"),
            ("table.moveRowDown", "Move row down"),
        ];
        command_rows(ui, look, s, &row, sub);
        ui.separator();
        danger(ui, look, s, "table.deleteRow", "Delete row", sub);
    });
    submenu(ui, look, "table", tr("Column"), |ui, look| {
        let column = [
            ("table.insertColumnLeft", "Insert column left"),
            ("table.insertColumnRight", "Insert column right"),
            ("table.moveColumnLeft", "Move column left"),
            ("table.moveColumnRight", "Move column right"),
        ];
        command_rows(ui, look, s, &column, sub);
        ui.separator();
        for (align, label) in [("left", "Align left"), ("center", "Align center"), ("right", "Align right")] {
            if command(ui, look, s, "table.alignColumn", Some(label)) {
                *sub = Some(("table.alignColumn", serde_json::json!({"align": align})));
            }
        }
        ui.separator();
        danger(ui, look, s, "table.deleteColumn", "Delete column", sub);
    });
    danger(ui, look, s, "table.delete", "Delete table", sub);
}

/// The lists, the headings (and Body), the quote.
fn paragraph_menu(ui: &mut egui::Ui, look: &mut Look, s: &Session, sub: &mut Chosen) {
    use serde_json::json;
    let lists = [
        ("format.bulletList", "Bullet list"),
        ("format.numberedList", "Numbered list"),
        ("format.taskList", "Task list"),
    ];
    command_rows(ui, look, s, &lists, sub);
    ui.separator();
    for level in 1..=6u8 {
        let label = pyrite_i18n::fill(tr("Heading {level}"), &[("level", &level)]);
        if command_shown(ui, look, s, "format.heading", &label, &[]) {
            *sub = Some(("format.heading", json!({"level": level})));
        }
    }
    if command(ui, look, s, "format.heading", Some("Body")) {
        *sub = Some(("format.heading", json!({"level": 0})));
    }
    ui.separator();
    command_rows(ui, look, s, &[("format.blockquote", "Quote")], sub);
}

/// Links, embeds, code, a table, a diagram (its kinds in a submenu), a template.
fn insert_menu(ui: &mut egui::Ui, look: &mut Look, s: &Session, sub: &mut Chosen) {
    let insert = [
        ("link.insertWikilink", "Internal link"),
        ("link.insertEmbed", "Embed"),
        ("format.codeBlock", "Code block"),
        ("table.insert", "Table…"),
    ];
    command_rows(ui, look, s, &insert, sub);
    submenu(ui, look, "diagram", tr("Diagram"), |ui, look| {
        for (label, kind) in crate::bars::DIAGRAMS {
            if command(ui, look, s, "diagram.insert", Some(label)) {
                *sub = Some(("diagram.insert", serde_json::json!({"kind": kind})));
            }
        }
    });
    command_rows(ui, look, s, &[("tools.insertTemplate", "Template…")], sub);
}

/// What a note's menu asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteAsk {
    /// Open it in a tab of its own.
    OpenInNewTab,
    /// Ask for its new name.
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
