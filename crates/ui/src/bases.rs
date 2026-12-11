//! A base in its tab (`bases.*`): a toolbar (the views, the count and its limit, sort, filter,
//! properties, group, search, a new item), then the view shown as a table, cards, a list or a
//! board of columns. In the table a click selects a cell (Shift+click: a range), the arrows
//! move (the keys are `bases.select`'s), a double click or Enter edits it, a checkbox toggles
//! at once; a column's heading opens its menu (sort, group, summary, rename, hide, move), its
//! right edge resizes it. On the board a card dragged to another column takes that column's
//! value. Thin: the engine runs the view and every change is a command; this keeps the rows
//! laid out until the base, the vault or the search change. Themed by `base` (`bar`, `th`,
//! `td` with `.is-selected`, `tr:hover`, `group`, `summary`, `card`, `column`).

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::{Align2, Color32, Rect, Sense, Stroke, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::bases::run::{Cell, Column, Results};
use pyrite_engine::bases::value::{Value as BValue, file_basename};
use pyrite_engine::bases::{BaseView, Filter, Layout, Prop};
use pyrite_engine::style::{ComputedStyle, Node, State};
use pyrite_i18n::{fill, tr, trn};
use serde_json::{Value, json};

use crate::look::{Look, color, paint_box, tint};

pub const BASE: Node<'static> = Node::new("base");

/// A column's width when the base sets none.
const DEFAULT_WIDTH: f32 = 180.0;
/// The name column's.
const NAME_WIDTH: f32 = 240.0;
/// The narrowest a column is dragged to.
const MIN_WIDTH: f32 = 40.0;
/// Pixels either side of a heading's edge that catch the pointer to resize.
const EDGE: f32 = 4.0;
/// A card's width when the base sets none.
const CARD_WIDTH: f32 = 220.0;
/// A board's column's width.
const COLUMN_WIDTH: f32 = 260.0;
/// Room between cards.
const GAP: f32 = 12.0;
/// Most property lines on a card.
const CARD_LINES: usize = 6;
/// Largest side of a card's decoded picture.
const PICTURE_SIDE: u32 = 640;

/// What the base view asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum BaseAsk {
    Run(&'static str, Value),
    /// Open a file of the vault (`true`: in a new tab).
    Open(String, bool),
}

/// A cell being edited.
#[derive(Clone, Debug)]
struct Edit {
    row: usize,
    col: usize,
    path: String,
    key: String,
    text: String,
    focused: bool,
}

/// A dialog the view shows over itself.
#[derive(Clone, Debug)]
enum Dialog {
    /// The filters: the base's (`global`) or the view's; all or any of the conditions.
    Filter { global: bool, any: bool, items: Vec<String>, nested: bool },
    /// A formula: its name (and the one it had), its expression, the engine's check.
    Formula { old: Option<String>, name: String, text: String, check: Option<Value> },
    /// A name or a number typed in: what it is for, and the text.
    Prompt { what: Prompt, text: String, focused: bool },
}

#[derive(Clone, Debug, PartialEq)]
enum Prompt {
    RenameView,
    AddView(Layout),
    DisplayName(String),
    Limit,
}

/// The rows laid out: what the table shows, a line each.
#[derive(Clone, Debug)]
enum Line {
    /// A group's heading (its index).
    Group(usize),
    /// A row: its group, its place in the group, its place among all the rows shown.
    Row(usize, usize, usize),
    /// A group's summaries (`None`: all the rows').
    Summary(Option<usize>),
}

struct Shown {
    results: Results,
    lines: Vec<Line>,
}

/// The base view's state in the window.
#[derive(Default)]
pub struct BasePane {
    cached: Option<(u64, Arc<Shown>)>,
    editing: Option<Edit>,
    /// The search field's text, for a tab.
    search: Option<(u64, String)>,
    dialog: Option<Dialog>,
    /// A column whose edge is dragged: its index, its width when the drag began.
    resizing: Option<(usize, f32)>,
    /// A card dragged on the board: its file.
    dragged: Option<String>,
    pictures: HashMap<String, Option<egui::TextureHandle>>,
    pictures_version: Option<(u64, u64)>,
    /// A map view: where it looks.
    pub(crate) map: crate::map::MapView,
    /// A narrow window's (a phone's): the bar as Obsidian's on a phone, one row (the view ▾,
    /// ⚙ for the rest, 🔍, +).
    pub compact: bool,
    /// On a phone, the search field shows (🔍 touched).
    search_open: bool,
}

fn label_of(c: &Column) -> String {
    match &c.prop {
        Prop::File(f) if c.label == format!("file {f}") => match f.as_str() {
            "name" => tr("File name").to_string(),
            "basename" => tr("File base name").to_string(),
            "path" => tr("File path").to_string(),
            "folder" => tr("Folder").to_string(),
            "ext" => tr("Extension").to_string(),
            "size" => tr("Size").to_string(),
            "ctime" => tr("Created").to_string(),
            "mtime" => tr("Modified").to_string(),
            "tags" => tr("Tags").to_string(),
            "links" => tr("Links").to_string(),
            "embeds" => tr("Embeds").to_string(),
            "backlinks" => tr("Backlinks").to_string(),
            _ => c.label.clone(),
        },
        _ => c.label.clone(),
    }
}

/// A cell's text: a note's name without `.md` in the name column.
fn cell_text(c: &Column, path: &str, cell: &Cell) -> String {
    match cell {
        Ok(v) if c.key == "file.name" && path.ends_with(".md") => {
            let _ = v;
            file_basename(path).to_string()
        }
        Ok(v) => v.display(),
        Err(e) => format!("! {e}"),
    }
}

/// How tall the table's rows are, in lines of text.
fn row_lines(h: Option<&str>) -> f32 {
    match h {
        Some("medium") => 1.6,
        Some("tall") => 2.4,
        Some("extra-tall") => 3.4,
        _ => 1.0,
    }
}

impl BasePane {
    /// Draw the base of the active tab; what it asks for.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Vec<BaseAsk> {
        let mut asks = Vec::new();
        let Some(b) = s.tab.base.as_ref() else { return asks };
        let root = look.style(&[BASE]);
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, color(root.background));
        let shown = self.shown(s, b);
        self.toolbar(ui, look, s, b, &shown.results, &mut asks);
        if let Some(e) = &b.error {
            let st = look.style(&[BASE, Node::with("group", &["error"])]);
            ui.colored_label(tint(st.color, &st), fill(tr("This base can't be read: {error}"), &[("error", e)]));
        }
        for e in shown.results.errors.iter().take(3) {
            let st = look.style(&[BASE, Node::with("group", &["error"])]);
            ui.colored_label(tint(st.color, &st), format!("! {e}"));
        }
        let layout = b.current().map_or(Layout::Table, |v| v.layout());
        match layout {
            Layout::Table => self.table(ui, look, s, b, &shown, &mut asks),
            Layout::Cards => self.cards(ui, look, s, b, &shown.results, &mut asks),
            Layout::List => self.list(ui, look, &shown.results, &mut asks),
            Layout::Kanban => self.board(ui, look, s, b, &shown.results, &mut asks),
            Layout::Map => {
                let pins = crate::map::pins(&shown.results);
                let start = b.current().map_or((None, None), |v| (v.center, v.default_zoom));
                let key = (b.path.display().to_string(), b.view);
                self.map.show(ui, look, key, &pins, start, &mut asks);
            }
        }
        self.dialogs(ui, look, s, b, &mut asks);
        asks
    }

    /// The view run, kept until something it depends on changes.
    fn shown(&mut self, s: &Session, b: &BaseView) -> Arc<Shown> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (s.tab.id, b.version, s.graph.version(), s.files_version, &b.path).hash(&mut h);
        let key = h.finish();
        if let Some((k, shown)) = &self.cached
            && *k == key
        {
            return Arc::clone(shown);
        }
        let results = pyrite_engine::cmd::bases::shown(s).map(|(r, _)| r).unwrap_or_else(|| Results {
            view: 0,
            columns: Vec::new(),
            groups: Vec::new(),
            grouped: false,
            total: 0,
            summaries: Vec::new(),
            errors: Vec::new(),
        });
        let mut lines = Vec::new();
        let mut flat = 0usize;
        let summed = results.summaries.iter().any(Option::is_some);
        for (gi, g) in results.groups.iter().enumerate() {
            if results.grouped {
                lines.push(Line::Group(gi));
            }
            for ri in 0..g.rows.len() {
                lines.push(Line::Row(gi, ri, flat));
                flat += 1;
            }
            if results.grouped && summed && !g.rows.is_empty() {
                lines.push(Line::Summary(Some(gi)));
            }
        }
        if summed {
            lines.push(Line::Summary(None));
        }
        let shown = Arc::new(Shown { results, lines });
        self.cached = Some((key, Arc::clone(&shown)));
        shown
    }

    /// Start editing the selected cell (Enter).
    pub fn edit_selected(&mut self, s: &Session) {
        let Some(b) = s.tab.base.as_ref() else { return };
        let Some(c) = b.cursor else { return };
        let Some((_, shown)) = &self.cached else { return };
        let shown = Arc::clone(shown);
        let Some(row) = shown.results.rows().nth(c.row) else { return };
        let Some(col) = shown.results.columns.get(c.col) else { return };
        if col.editable() {
            let text = match row.cells.get(c.col) {
                Some(Ok(v)) if col.key == "file.name" => file_basename(&v.display()).to_string(),
                Some(Ok(v)) => v.display(),
                _ => String::new(),
            };
            self.editing = Some(Edit {
                row: c.row,
                col: c.col,
                path: row.path.to_string(),
                key: col.key.clone(),
                text,
                focused: false,
            });
        }
    }

    /// Whether a cell, a field or a dialog has the keyboard (the table's keys wait).
    pub fn is_typing(&self) -> bool {
        self.editing.is_some() || self.dialog.is_some()
    }

    fn toolbar(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        b: &BaseView,
        r: &Results,
        asks: &mut Vec<BaseAsk>,
    ) {
        if self.compact {
            self.phone_toolbar(ui, look, s, b, r, asks);
            return;
        }
        let bar = look.style(&[BASE, Node::new("bar")]);
        let frame = crate::look::frame(&bar);
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let name = b.current().map(|v| v.name.clone()).unwrap_or_default();
                let views = ui.button(name).on_hover_text(tr("Views"));
                crate::menu::show(egui::Popup::menu(&views), |ui| self.views_menu(ui, look, s, b, asks));
                let count = fill(trn("{n} result", "{n} results", r.total as u64), &[("n", &r.total)]);
                let limited = b
                    .current()
                    .and_then(|v| v.limit)
                    .map(|l| fill(tr(" (limit {n})"), &[("n", &l)]))
                    .unwrap_or_default();
                if ui.button(format!("{count}{limited}")).on_hover_text(tr("Limit Results")).clicked() {
                    let text = b.current().and_then(|v| v.limit).map(|l| l.to_string()).unwrap_or_default();
                    self.dialog = Some(Dialog::Prompt { what: Prompt::Limit, text, focused: false });
                }
                let sorted = b.current().is_some_and(|v| !v.sort.is_empty());
                let so = crate::button::IconButton::new(BASE, "sort", tr("Sort"), 26.0).on(Some(sorted)).show(ui, look);
                crate::menu::show(egui::Popup::menu(&so), |ui| self.sort_menu(ui, look, s, b, asks));
                let filtered = b.base.filters.is_some() || b.current().and_then(|v| v.filters.as_ref()).is_some();
                if crate::button::IconButton::new(BASE, "filter", tr("Filter"), 26.0)
                    .on(Some(filtered))
                    .show(ui, look)
                    .clicked()
                {
                    self.open_filter(b, false);
                }
                let p = crate::button::IconButton::new(BASE, "table", tr("Properties"), 26.0).show(ui, look);
                crate::menu::show(egui::Popup::menu(&p), |ui| self.properties_menu(ui, look, s, b, asks));
                let grouped = b.current().and_then(|v| v.group_by.as_ref()).is_some();
                let g = crate::button::IconButton::new(BASE, "stack", tr("Group By"), 26.0)
                    .on(Some(grouped))
                    .show(ui, look);
                crate::menu::show(egui::Popup::menu(&g), |ui| self.group_menu(ui, look, s, b, asks));
                self.search_field(ui, s, b, asks);
                if crate::button::IconButton::new(BASE, "plus", tr("New Item"), 26.0).show(ui, look).clicked() {
                    asks.push(BaseAsk::Run("bases.addItem", json!({})));
                }
            });
        });
    }

    /// The bar on a phone (#35, M20), as Obsidian's: the view's name ▾ (its views), then ⚙ the
    /// display's settings (sort, filter, group, properties, results), 🔍 the search field under
    /// the bar, + a new item.
    fn phone_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        b: &BaseView,
        r: &Results,
        asks: &mut Vec<BaseAsk>,
    ) {
        let bar = look.style(&[BASE, Node::new("bar")]);
        let side = look.target(crate::bars::BUTTON);
        let searching = !b.search.is_empty();
        crate::look::frame(&bar).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let row = vec2(ui.available_width(), side);
            ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let name = b.current().map(|v| v.name.clone()).unwrap_or_default();
                // The name, then a chevron drawn (the bundled fonts have no ▾), one button.
                let label = ui.add(egui::Button::new(name).frame(false).min_size(vec2(0.0, side)));
                let (at, chevron) = ui.allocate_exact_size(vec2(16.0, side), Sense::click());
                let ink = ui.visuals().text_color();
                crate::icons::paint(
                    "chevron-down",
                    ui.painter(),
                    Rect::from_center_size(at.center(), vec2(14.0, 14.0)),
                    ink,
                );
                let views = (label | chevron).on_hover_text(tr("Views"));
                crate::menu::show(egui::Popup::menu(&views), |ui| self.views_menu(ui, look, s, b, asks));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::button::IconButton::new(BASE, "plus", tr("New Item"), side).show(ui, look).clicked() {
                        asks.push(BaseAsk::Run("bases.addItem", json!({})));
                    }
                    let open = self.search_open || searching;
                    if crate::button::IconButton::new(BASE, "search", tr("Search"), side)
                        .on(Some(open))
                        .show(ui, look)
                        .clicked()
                    {
                        self.search_open = !open;
                        if searching {
                            asks.push(BaseAsk::Run("bases.search", json!({"text": ""})));
                            self.search = Some((s.tab.id, String::new()));
                        }
                    }
                    let shaped = !b.current().is_none_or(|v| v.sort.is_empty())
                        || b.base.filters.is_some()
                        || b.current().is_some_and(|v| v.filters.is_some() || v.group_by.is_some());
                    let gear = crate::button::IconButton::new(BASE, "settings", tr("Display"), side)
                        .on(Some(shaped))
                        .show(ui, look);
                    crate::menu::show(egui::Popup::menu(&gear), |ui| self.display_menu(ui, look, s, b, r, asks));
                });
            });
        });
        if self.search_open || searching {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                self.search_field(ui, s, b, asks);
            });
        }
    }

    /// ⚙ on a phone: what shapes the view, each opening its own menu.
    fn display_menu(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        b: &BaseView,
        r: &Results,
        asks: &mut Vec<BaseAsk>,
    ) {
        crate::menu::submenu(ui, look, "sort", tr("Sort"), |ui, look| self.sort_menu(ui, look, s, b, asks));
        if crate::menu::item(ui, look, "filter", tr("Filter"), "›", &[], true).clicked() {
            self.open_filter(b, false);
            ui.close();
        }
        crate::menu::submenu(ui, look, "stack", tr("Group By"), |ui, look| self.group_menu(ui, look, s, b, asks));
        let shown = b.current().map_or(0, |v| v.order.len());
        let properties = format!("{} ({shown})", tr("Properties"));
        crate::menu::submenu(ui, look, "table", &properties, |ui, look| self.properties_menu(ui, look, s, b, asks));
        let count = fill(trn("{n} result", "{n} results", r.total as u64), &[("n", &r.total)]);
        if crate::menu::item(ui, look, "hash", &count, "›", &[], true).on_hover_text(tr("Limit Results")).clicked() {
            let text = b.current().and_then(|v| v.limit).map(|l| l.to_string()).unwrap_or_default();
            self.dialog = Some(Dialog::Prompt { what: Prompt::Limit, text, focused: false });
            ui.close();
        }
    }

    fn search_field(&mut self, ui: &mut egui::Ui, s: &Session, b: &BaseView, asks: &mut Vec<BaseAsk>) {
        let tab = s.tab.id;
        if self.search.as_ref().is_none_or(|(t, _)| *t != tab) {
            self.search = Some((tab, b.search.clone()));
        }
        let Some((_, text)) = self.search.as_mut() else { return };
        let field = crate::mirror::field(egui::TextEdit::singleline(text)).hint_text(tr("Search")).desired_width(160.0);
        if ui.add(field).changed() {
            asks.push(BaseAsk::Run("bases.search", json!({"text": text.clone()})));
        }
    }

    fn views_menu(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, b: &BaseView, asks: &mut Vec<BaseAsk>) {
        for (i, v) in b.base.views.iter().enumerate() {
            let icon = match v.layout() {
                Layout::Table => "base",
                Layout::Cards => "cards",
                Layout::List => "bullet-list",
                Layout::Kanban => "kanban",
                Layout::Map => "map",
            };
            let classes: &[&str] = if i == b.view { &["is-active"] } else { &[] };
            let icon = if i == b.view { "check" } else { icon };
            if crate::menu::item(ui, look, icon, &v.name, "", classes, true).clicked() {
                asks.push(BaseAsk::Run("bases.selectView", json!({"view": v.name})));
                ui.close();
            }
        }
        ui.separator();
        crate::menu::submenu(ui, look, "plus", tr("Add View"), |ui, look| {
            for l in Layout::ALL {
                if crate::menu::item(ui, look, layout_icon(l), tr(l.label()), "", &[], true).clicked() {
                    self.dialog = Some(Dialog::Prompt {
                        what: Prompt::AddView(l),
                        text: tr(l.label()).to_string(),
                        focused: false,
                    });
                    ui.close();
                }
            }
        });
        crate::menu::submenu(ui, look, "eye", tr("Layout"), |ui, look| {
            for (id, l) in [
                ("bases.viewTable", Layout::Table),
                ("bases.viewCards", Layout::Cards),
                ("bases.viewList", Layout::List),
                ("bases.viewKanban", Layout::Kanban),
                ("bases.viewMap", Layout::Map),
            ] {
                let on = b.current().is_some_and(|v| v.layout() == l);
                if crate::menu::item(ui, look, if on { "check" } else { layout_icon(l) }, tr(l.label()), "", &[], true)
                    .clicked()
                {
                    asks.push(BaseAsk::Run(id, json!({})));
                    ui.close();
                }
            }
        });
        match b.current().map(|v| v.layout()) {
            Some(Layout::Table) => {
                crate::menu::submenu(ui, look, "text-size", tr("Row Height"), |ui, look| {
                    for (h, name) in
                        [("short", "Short"), ("medium", "Medium"), ("tall", "Tall"), ("extra-tall", "Extra tall")]
                    {
                        if crate::menu::item(ui, look, "text-size", tr(name), "", &[], true).clicked() {
                            asks.push(BaseAsk::Run("bases.setCardOptions", json!({"rowHeight": h})));
                            ui.close();
                        }
                    }
                });
            }
            Some(Layout::Cards) => self.card_menu(ui, look, s, b, asks),
            _ => {}
        }
        if crate::menu::command(ui, look, s, "bases.renameView", None) {
            let text = b.current().map(|v| v.name.clone()).unwrap_or_default();
            self.dialog = Some(Dialog::Prompt { what: Prompt::RenameView, text, focused: false });
            ui.close();
        }
        if crate::menu::item(ui, look, "copy", tr("Duplicate View"), "", &[], true).clicked() {
            let name = b.current().map(|v| v.name.clone()).unwrap_or_default();
            asks.push(BaseAsk::Run("bases.addView", json!({"copy": name, "name": name})));
            ui.close();
        }
        for id in ["bases.setDefaultView", "bases.exportCsv", "bases.copyResults"] {
            if crate::menu::command(ui, look, s, id, None) {
                asks.push(BaseAsk::Run(id, json!({})));
                ui.close();
            }
        }
        if crate::menu::command_with(ui, look, s, "bases.removeView", None, &["danger"]) {
            asks.push(BaseAsk::Run("bases.removeView", json!({})));
            ui.close();
        }
    }

    fn card_menu(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, b: &BaseView, asks: &mut Vec<BaseAsk>) {
        crate::menu::submenu(ui, look, "image", tr("Picture Property"), |ui, look| {
            if crate::menu::item(ui, look, "x", tr("None"), "", &[], true).clicked() {
                asks.push(BaseAsk::Run("bases.setCardOptions", json!({"image": ""})));
                ui.close();
            }
            for key in available(s, b) {
                if crate::menu::item(ui, look, "property", &key, "", &[], true).clicked() {
                    asks.push(BaseAsk::Run("bases.setCardOptions", json!({"image": key})));
                    ui.close();
                }
            }
        });
        crate::menu::submenu(ui, look, "fit", tr("Card Size"), |ui, look| {
            for (n, name) in [(160.0, "Small"), (220.0, "Medium"), (320.0, "Large")] {
                if crate::menu::item(ui, look, "fit", tr(name), "", &[], true).clicked() {
                    asks.push(BaseAsk::Run("bases.setCardOptions", json!({"cardSize": n})));
                    ui.close();
                }
            }
        });
        crate::menu::submenu(ui, look, "image", tr("Picture Fit"), |ui, look| {
            for (f, name) in [("cover", "Cover"), ("contain", "Contain")] {
                if crate::menu::item(ui, look, "image", tr(name), "", &[], true).clicked() {
                    asks.push(BaseAsk::Run("bases.setCardOptions", json!({"imageFit": f})));
                    ui.close();
                }
            }
        });
        crate::menu::submenu(ui, look, "fit", tr("Picture Shape"), |ui, look| {
            for (r, name) in [(0.5, "Wide"), (0.75, "Landscape"), (1.0, "Square"), (1.5, "Portrait")] {
                if crate::menu::item(ui, look, "fit", tr(name), "", &[], true).clicked() {
                    asks.push(BaseAsk::Run("bases.setCardOptions", json!({"imageAspectRatio": r})));
                    ui.close();
                }
            }
        });
    }

    fn sort_menu(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, b: &BaseView, asks: &mut Vec<BaseAsk>) {
        let sorts = b.current().map(|v| v.sort.clone()).unwrap_or_default();
        let as_json = |v: &[pyrite_engine::bases::SortBy]| -> Vec<Value> {
            v.iter()
                .map(|x| json!({"property": x.property, "direction": if x.desc { "DESC" } else { "ASC" }}))
                .collect()
        };
        for (i, sort) in sorts.iter().enumerate() {
            let arrow = if sort.desc { "↓" } else { "↑" };
            if crate::menu::item(ui, look, "sort", &format!("{} {arrow}", sort.property), "", &[], true).clicked() {
                let mut next = sorts.clone();
                if let Some(x) = next.get_mut(i) {
                    x.desc = !x.desc;
                }
                asks.push(BaseAsk::Run("bases.setSort", json!({"sort": as_json(&next)})));
                ui.close();
            }
        }
        crate::menu::submenu(ui, look, "plus", tr("Add Sort"), |ui, look| {
            for key in available(s, b) {
                if crate::menu::item(ui, look, "property", &key, "", &[], true).clicked() {
                    let mut next = sorts.clone();
                    next.retain(|x| x.property != key);
                    next.push(pyrite_engine::bases::SortBy { property: key.clone(), desc: false });
                    asks.push(BaseAsk::Run("bases.setSort", json!({"sort": as_json(&next)})));
                    ui.close();
                }
            }
        });
        if !sorts.is_empty() && crate::menu::item(ui, look, "x", tr("Clear Sort"), "", &[], true).clicked() {
            asks.push(BaseAsk::Run("bases.setSort", json!({"sort": []})));
            ui.close();
        }
    }

    fn group_menu(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, b: &BaseView, asks: &mut Vec<BaseAsk>) {
        let current = b.current().and_then(|v| v.group_by.clone());
        if crate::menu::item(ui, look, if current.is_none() { "check" } else { "x" }, tr("None"), "", &[], true)
            .clicked()
        {
            asks.push(BaseAsk::Run("bases.setGroup", json!({"property": ""})));
            ui.close();
        }
        if let Some(g) = &current {
            let dir = if g.desc { "ASC" } else { "DESC" };
            if crate::menu::item(ui, look, "sort", tr("Reverse Group Order"), "", &[], true).clicked() {
                asks.push(BaseAsk::Run("bases.setGroup", json!({"property": g.property, "direction": dir})));
                ui.close();
            }
        }
        ui.separator();
        for key in available(s, b) {
            let on = current.as_ref().is_some_and(|g| g.property == key);
            if crate::menu::item(ui, look, if on { "check" } else { "property" }, &key, "", &[], true).clicked() {
                asks.push(BaseAsk::Run("bases.setGroup", json!({"property": key})));
                ui.close();
            }
        }
    }

    fn properties_menu(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        b: &BaseView,
        asks: &mut Vec<BaseAsk>,
    ) {
        let order = b.current().map(|v| v.order.clone()).unwrap_or_default();
        for key in available(s, b) {
            let on = order.contains(&key);
            if crate::menu::item(ui, look, if on { "check" } else { "property" }, &key, "", &[], true).clicked() {
                let mut next = order.clone();
                if on {
                    next.retain(|k| *k != key);
                } else {
                    next.push(key.clone());
                }
                asks.push(BaseAsk::Run("bases.setColumns", json!({"columns": next})));
            }
        }
        ui.separator();
        if crate::menu::item(ui, look, "code", tr("Add Formula"), "", &[], true).clicked() {
            self.dialog = Some(Dialog::Formula { old: None, name: String::new(), text: String::new(), check: None });
            ui.close();
        }
        for (name, f) in &b.base.formulas {
            if crate::menu::item(ui, look, "code", &fill(tr("Edit formula {name}"), &[("name", name)]), "", &[], true)
                .clicked()
            {
                self.dialog =
                    Some(Dialog::Formula { old: Some(name.clone()), name: name.clone(), text: f.clone(), check: None });
                ui.close();
            }
        }
    }

    fn open_filter(&mut self, b: &BaseView, global: bool) {
        let f = if global { b.base.filters.clone() } else { b.current().and_then(|v| v.filters.clone()) };
        let (any, items, nested) = match f {
            None => (false, Vec::new(), false),
            Some(Filter::Expr(e)) => (false, vec![e], false),
            Some(Filter::And(l)) => flat(&l).map_or((false, Vec::new(), true), |i| (false, i, false)),
            Some(Filter::Or(l)) => flat(&l).map_or((false, Vec::new(), true), |i| (true, i, false)),
            Some(Filter::Not(_)) => (false, Vec::new(), true),
        };
        self.dialog = Some(Dialog::Filter { global, any, items, nested });
    }

    /// Each column's width, from the view or the default.
    fn widths(b: &BaseView, r: &Results) -> Vec<f32> {
        r.columns
            .iter()
            .map(|c| {
                let set = b.current().and_then(|v| v.width(&c.key)).map(|w| w as f32);
                set.unwrap_or(if c.key == "file.name" { NAME_WIDTH } else { DEFAULT_WIDTH })
            })
            .collect()
    }

    fn table(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        b: &BaseView,
        shown: &Shown,
        asks: &mut Vec<BaseAsk>,
    ) {
        let r = &shown.results;
        let td = look.style(&[BASE, Node::new("td")]);
        let th = look.style(&[BASE, Node::new("th")]);
        let text_h = td.font_size * td.line_height;
        let row_h =
            text_h * row_lines(b.current().and_then(|v| v.row_height.as_deref())) + td.padding.top + td.padding.bottom;
        let mut widths = Self::widths(b, r);
        if let Some((i, start)) = self.resizing
            && let Some(w) = widths.get_mut(i)
        {
            *w = start;
        }
        let total_w: f32 = widths.iter().sum::<f32>().max(ui.available_width());
        egui::ScrollArea::horizontal().id_salt(("base-h", s.tab.id)).show(ui, |ui| {
            ui.set_min_width(total_w);
            ui.spacing_mut().item_spacing.y = 0.0;
            self.header(ui, look, s, b, r, &widths, &th, asks);
            egui::ScrollArea::vertical().id_salt(("base-v", s.tab.id)).auto_shrink([false, false]).show_rows(
                ui,
                row_h,
                shown.lines.len(),
                |ui, range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for line in shown.lines.get(range).unwrap_or_default() {
                        let (rect, resp) = ui.allocate_exact_size(vec2(total_w, row_h), Sense::hover());
                        match line {
                            Line::Group(gi) => self.group_line(ui, look, b, r, *gi, rect, asks),
                            Line::Row(gi, ri, flat) => {
                                self.row_line(ui, look, s, b, r, (*gi, *ri, *flat), &widths, rect, resp.hovered(), asks)
                            }
                            Line::Summary(g) => self.summary_line(ui, look, r, *g, &widths, rect),
                        }
                    }
                },
            );
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn header(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        b: &BaseView,
        r: &Results,
        widths: &[f32],
        th: &ComputedStyle,
        asks: &mut Vec<BaseAsk>,
    ) {
        let h = th.font_size * th.line_height + th.padding.top + th.padding.bottom;
        let total: f32 = widths.iter().sum::<f32>().max(ui.available_width());
        let (rect, _) = ui.allocate_exact_size(vec2(total, h), Sense::hover());
        paint_box(ui.painter(), rect, th);
        let mut x = rect.left();
        for (i, c) in r.columns.iter().enumerate() {
            let w = widths.get(i).copied().unwrap_or(DEFAULT_WIDTH);
            let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(w, h));
            let resp = ui.interact(cell.shrink2(vec2(EDGE, 0.0)), ui.id().with(("th", i)), Sense::click());
            let st = look.style(&[BASE, Node::new("th").state(if resp.hovered() { State::HOVER } else { 0 })]);
            if resp.hovered() {
                ui.painter().rect_filled(cell, 0.0, color(st.background));
            }
            let sorted = b
                .current()
                .and_then(|v| v.sort.iter().find(|x| x.property == c.key))
                .map(|x| if x.desc { " ↓" } else { " ↑" });
            let text = format!("{}{}", label_of(c), sorted.unwrap_or(""));
            ui.painter().with_clip_rect(cell.shrink(2.0)).text(
                pos2(cell.left() + st.padding.left, cell.center().y),
                Align2::LEFT_CENTER,
                text,
                look.font(&st),
                tint(st.color, &st),
            );
            crate::menu::show(egui::Popup::menu(&resp), |ui| self.column_menu(ui, look, s, b, r, i, asks));
            // The right edge resizes.
            let edge = Rect::from_center_size(pos2(cell.right(), cell.center().y), vec2(EDGE * 2.0, h));
            let drag = ui.interact(edge, ui.id().with(("edge", i)), Sense::drag());
            if drag.hovered() || drag.dragged() {
                ui.ctx().set_cursor_icon(crate::look::portable_cursor(egui::CursorIcon::ResizeColumn));
            }
            if drag.drag_started() {
                self.resizing = Some((i, w));
            }
            if drag.dragged()
                && let Some((_, start)) = self.resizing.as_mut()
            {
                *start = (*start + drag.drag_delta().x).max(MIN_WIDTH);
            }
            if drag.drag_stopped()
                && let Some((_, width)) = self.resizing.take()
            {
                asks.push(BaseAsk::Run("bases.resizeColumn", json!({"property": c.key, "width": width})));
            }
            ui.painter().vline(cell.right(), cell.y_range(), Stroke::new(1.0, tint(th.border_color.right, th)));
            x += w;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn column_menu(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        b: &BaseView,
        r: &Results,
        i: usize,
        asks: &mut Vec<BaseAsk>,
    ) {
        let Some(c) = r.columns.get(i) else { return };
        let key = c.key.clone();
        let order: Vec<String> = r.columns.iter().map(|c| c.key.clone()).collect();
        let mut run = |ui: &mut egui::Ui, id: &'static str, p: Value| {
            asks.push(BaseAsk::Run(id, p));
            ui.close();
        };
        if crate::menu::item(ui, look, "sort", tr("Sort Ascending"), "", &[], true).clicked() {
            run(ui, "bases.setSort", json!({"sort": [{"property": key, "direction": "ASC"}]}));
        }
        if crate::menu::item(ui, look, "sort", tr("Sort Descending"), "", &[], true).clicked() {
            run(ui, "bases.setSort", json!({"sort": [{"property": key, "direction": "DESC"}]}));
        }
        if crate::menu::item(ui, look, "stack", tr("Group by This"), "", &[], true).clicked() {
            run(ui, "bases.setGroup", json!({"property": key}));
        }
        crate::menu::submenu(ui, look, "sigma", tr("Summarize"), |ui, look| {
            let current = b.current().and_then(|v| v.summary(&key)).unwrap_or("");
            if crate::menu::item(ui, look, "x", tr("None"), "", &[], true).clicked() {
                asks.push(BaseAsk::Run("bases.setSummary", json!({"property": key, "summary": ""})));
                ui.close();
            }
            let custom: Vec<String> = b.base.summaries.iter().map(|(k, _)| k.clone()).collect();
            for name in pyrite_engine::bases::run::SUMMARIES.iter().map(|x| x.to_string()).chain(custom) {
                let label = tr_summary(&name);
                if crate::menu::item(ui, look, if current == name { "check" } else { "sigma" }, &label, "", &[], true)
                    .clicked()
                {
                    asks.push(BaseAsk::Run("bases.setSummary", json!({"property": key, "summary": name})));
                    ui.close();
                }
            }
        });
        if crate::menu::item(ui, look, "rename", tr("Rename Property"), "", &[], true).clicked() {
            self.dialog =
                Some(Dialog::Prompt { what: Prompt::DisplayName(key.clone()), text: label_of(c), focused: false });
            ui.close();
        }
        if let Prop::Formula(name) = &c.prop
            && crate::menu::item(ui, look, "code", tr("Edit Formula"), "", &[], true).clicked()
        {
            let text = b.base.formula(name).unwrap_or("").to_string();
            self.dialog = Some(Dialog::Formula { old: Some(name.clone()), name: name.clone(), text, check: None });
            ui.close();
        }
        let moved = |from: usize, to: usize| {
            let mut o = order.clone();
            if from < o.len() && to < o.len() {
                o.swap(from, to);
            }
            o
        };
        if i > 0 && crate::menu::item(ui, look, "arrow-left", tr("Move Left"), "", &[], true).clicked() {
            asks.push(BaseAsk::Run("bases.setColumns", json!({"columns": moved(i, i - 1)})));
            ui.close();
        }
        if i + 1 < order.len() && crate::menu::item(ui, look, "arrow-right", tr("Move Right"), "", &[], true).clicked()
        {
            asks.push(BaseAsk::Run("bases.setColumns", json!({"columns": moved(i, i + 1)})));
            ui.close();
        }
        if crate::menu::item(ui, look, "eye", tr("Hide Property"), "", &[], true).clicked() {
            let o: Vec<String> = order.iter().filter(|k| **k != key).cloned().collect();
            asks.push(BaseAsk::Run("bases.setColumns", json!({"columns": o})));
            ui.close();
        }
        let _ = s;
    }

    #[allow(clippy::too_many_arguments)]
    fn group_line(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        b: &BaseView,
        r: &Results,
        gi: usize,
        rect: Rect,
        asks: &mut Vec<BaseAsk>,
    ) {
        let Some(g) = r.groups.get(gi) else { return };
        let st = look.style(&[BASE, Node::new("group")]);
        paint_box(ui.painter(), rect, &st);
        let folded = b.collapsed.contains(&g.label);
        let name = if g.label.is_empty() { tr("No value").to_string() } else { g.label.clone() };
        let count = if folded { String::new() } else { format!("  {}", g.rows.len()) };
        let side = st.font_size;
        let fg = tint(st.color, &st);
        let chevron =
            Rect::from_center_size(pos2(rect.left() + st.padding.left + side / 2.0, rect.center().y), vec2(side, side));
        crate::icons::paint(if folded { "chevron-right" } else { "chevron-down" }, ui.painter(), chevron, fg);
        let text = format!("{name}{count}");
        ui.painter().text(pos2(chevron.right() + 6.0, rect.center().y), Align2::LEFT_CENTER, text, look.font(&st), fg);
        if ui.interact(rect, ui.id().with(("group", gi)), Sense::click()).clicked() {
            asks.push(BaseAsk::Run("bases.toggleGroup", json!({"group": g.label})));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row_line(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        b: &BaseView,
        r: &Results,
        (gi, ri, flat): (usize, usize, usize),
        widths: &[f32],
        rect: Rect,
        hovered: bool,
        asks: &mut Vec<BaseAsk>,
    ) {
        let Some(row) = r.groups.get(gi).and_then(|g| g.rows.get(ri)) else { return };
        let line = Node::new("tr").state(if hovered { State::HOVER } else { 0 });
        let tr_style = look.style_of(ui.id().with(("row", flat)), &[BASE, line]);
        paint_box(ui.painter(), rect, &tr_style);
        let sel = selection(b);
        let mut x = rect.left();
        for (ci, c) in r.columns.iter().enumerate() {
            let w = widths.get(ci).copied().unwrap_or(DEFAULT_WIDTH);
            let cell_rect = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
            x += w;
            let selected = sel.as_ref().is_some_and(|(rows, cols)| rows.contains(&flat) && cols.contains(&ci));
            let classes: &[&str] = if selected { &["is-selected"] } else { &[] };
            let st = look.style(&[BASE, Node::with("td", classes)]);
            paint_box(ui.painter(), cell_rect, &st);
            let cell = row.cells.get(ci);
            // Being edited: a field in the cell.
            if let Some(e) = self.editing.as_mut().filter(|e| e.row == flat && e.col == ci) {
                let field = crate::mirror::field(egui::TextEdit::singleline(&mut e.text))
                    .frame(egui::Frame::NONE)
                    .desired_width(w - 8.0);
                let resp = ui.put(cell_rect.shrink(3.0), field);
                // The key that began the edit (Enter) is still in this frame's input: the
                // field's keys count from the next frame.
                if !e.focused {
                    resp.request_focus();
                    e.focused = true;
                    continue;
                }
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                if escape {
                    self.editing = None;
                } else if enter || resp.lost_focus() {
                    let p = json!({"path": e.path, "property": e.key, "value": e.text});
                    self.editing = None;
                    asks.push(BaseAsk::Run("bases.editCell", p));
                }
                continue;
            }
            let resp = ui.interact(cell_rect, ui.id().with(("td", flat, ci)), Sense::click());
            match cell {
                Some(Ok(BValue::Bool(on))) => {
                    let side = (st.font_size).max(10.0);
                    let boxr = Rect::from_center_size(
                        pos2(cell_rect.left() + st.padding.left + side / 2.0, cell_rect.center().y),
                        vec2(side, side),
                    );
                    let fg = tint(st.color, &st);
                    ui.painter().rect_stroke(boxr, 2.0, Stroke::new(1.2, fg), egui::StrokeKind::Inside);
                    if *on {
                        crate::icons::paint("check", ui.painter(), boxr.shrink(1.0), fg);
                    }
                    if resp.clicked() && c.editable() {
                        asks.push(BaseAsk::Run(
                            "bases.editCell",
                            json!({"path": row.path.as_ref(), "property": c.key, "value": (!on).to_string()}),
                        ));
                    }
                }
                Some(cell) => {
                    let text = cell_text(c, &row.path, cell);
                    let link = c.key == "file.name" || matches!(cell, Ok(BValue::Link { .. } | BValue::File(_)));
                    let link_st = look.style(&[BASE, Node::new("td"), Node::new("a")]);
                    let err_st = look.style(&[BASE, Node::with("group", &["error"])]);
                    let fg = if cell.is_err() {
                        tint(err_st.color, &err_st)
                    } else if link {
                        tint(link_st.color, &link_st)
                    } else {
                        tint(st.color, &st)
                    };
                    let galley = ui.painter().layout_no_wrap(text, look.font(&st), fg);
                    let text_rect = Rect::from_min_size(
                        pos2(cell_rect.left() + st.padding.left, cell_rect.center().y - galley.size().y / 2.0),
                        galley.size(),
                    );
                    ui.painter().with_clip_rect(cell_rect.shrink(1.0)).galley(text_rect.min, galley, fg);
                    let on_text = resp.hover_pos().is_some_and(|p| text_rect.contains(p));
                    if link && on_text {
                        ui.ctx().set_cursor_icon(crate::look::portable_cursor(egui::CursorIcon::PointingHand));
                    }
                    if resp.clicked() && link && on_text {
                        let target = match cell {
                            Ok(v @ BValue::Link { .. }) => link_path(s, v, &row.path),
                            _ => Some(row.path.to_string()),
                        };
                        if let Some(t) = target {
                            let new_tab = ui.input(|i| i.modifiers.command);
                            asks.push(BaseAsk::Open(t, new_tab));
                        }
                        continue;
                    }
                }
                None => {}
            }
            if resp.clicked() {
                let extend = ui.input(|i| i.modifiers.shift);
                asks.push(BaseAsk::Run("bases.select", json!({"row": flat, "col": ci, "extend": extend})));
            }
            if resp.double_clicked() && c.editable() && !matches!(cell, Some(Ok(BValue::Bool(_)))) {
                let text = match cell {
                    Some(Ok(v)) if c.key == "file.name" => file_basename(&v.display()).to_string(),
                    Some(Ok(v)) => v.display(),
                    _ => String::new(),
                };
                self.editing = Some(Edit {
                    row: flat,
                    col: ci,
                    path: row.path.to_string(),
                    key: c.key.clone(),
                    text,
                    focused: false,
                });
            }
            crate::menu::show(egui::Popup::context_menu(&resp), |ui| {
                if crate::menu::item(ui, look, "file-text", tr("Open"), "", &[], true).clicked() {
                    asks.push(BaseAsk::Open(row.path.to_string(), false));
                    ui.close();
                }
                if crate::menu::item(ui, look, "tab-plus", tr("Open in New Tab"), "", &[], true).clicked() {
                    asks.push(BaseAsk::Open(row.path.to_string(), true));
                    ui.close();
                }
                if c.editable() && crate::menu::item(ui, look, "edit", tr("Edit Cell"), "", &[], true).clicked() {
                    let text = cell.and_then(|c| c.as_ref().ok()).map(BValue::display).unwrap_or_default();
                    self.editing = Some(Edit {
                        row: flat,
                        col: ci,
                        path: row.path.to_string(),
                        key: c.key.clone(),
                        text,
                        focused: false,
                    });
                    ui.close();
                }
                for id in ["bases.copyCells", "bases.pasteCells", "bases.undo", "bases.redo"] {
                    if crate::menu::command(ui, look, s, id, None) {
                        asks.push(BaseAsk::Run(id, json!({})));
                        ui.close();
                    }
                }
            });
        }
    }

    fn summary_line(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        r: &Results,
        g: Option<usize>,
        widths: &[f32],
        rect: Rect,
    ) {
        let st = look.style(&[BASE, Node::new("summary")]);
        paint_box(ui.painter(), rect, &st);
        let sums = match g {
            Some(gi) => r.groups.get(gi).map(|x| &x.summaries),
            None => Some(&r.summaries),
        };
        let Some(sums) = sums else { return };
        let mut x = rect.left();
        for (ci, w) in widths.iter().enumerate() {
            let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(*w, rect.height()));
            x += w;
            let Some(Some(v)) = sums.get(ci) else { continue };
            let text = match v {
                Ok(v) => v.display(),
                Err(e) => format!("! {e}"),
            };
            ui.painter().with_clip_rect(cell.shrink(1.0)).text(
                pos2(cell.right() - st.padding.right, cell.center().y),
                Align2::RIGHT_CENTER,
                text,
                look.font(&st),
                tint(st.color, &st),
            );
        }
    }

    /// A card's picture: a texture, or a colour (`#rrggbb`).
    fn picture(
        &mut self,
        ctx: &egui::Context,
        s: &Session,
        v: &BValue,
        from: &str,
    ) -> Option<Result<egui::TextureId, Color32>> {
        let version = (s.files_version, s.graph.version());
        if self.pictures_version != Some(version) {
            self.pictures_version = Some(version);
            self.pictures.clear();
        }
        let raw = match v {
            BValue::Image(p) | BValue::Str(p) | BValue::File(p) => p.to_string(),
            BValue::Link { target, .. } => target.to_string(),
            BValue::List(l) => return l.first().and_then(|x| self.picture(ctx, s, x, from)),
            _ => return None,
        };
        let raw = raw.trim();
        if let Some(hex) = raw.strip_prefix('#')
            && hex.len() == 6
            && let Ok(n) = u32::from_str_radix(hex, 16)
        {
            return Some(Err(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)));
        }
        let target = raw.strip_prefix("[[").and_then(|x| x.strip_suffix("]]")).unwrap_or(raw).to_string();
        if target.is_empty() || target.contains("://") {
            return None;
        }
        if !self.pictures.contains_key(&target) {
            let loaded = match pyrite_engine::attachments::resolve(s, &target) {
                Some(pyrite_engine::attachments::Embedded::Image(p)) => pyrite_engine::attachments::read(s, &p)
                    .ok()
                    .and_then(|bytes| image::load_from_memory(&bytes).ok())
                    .map(|img| {
                        let img = img.thumbnail(PICTURE_SIDE, PICTURE_SIDE).to_rgba8();
                        let size = [img.width() as usize, img.height() as usize];
                        let ci = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                        ctx.load_texture(format!("base-card:{target}"), ci, egui::TextureOptions::LINEAR)
                    }),
                _ => None,
            };
            self.pictures.insert(target.clone(), loaded);
        }
        let _ = from;
        self.pictures.get(&target).and_then(|t| t.as_ref()).map(|t| Ok(t.id()))
    }

    /// One card: its picture, its name, its other values. Where it was drawn.
    #[allow(clippy::too_many_arguments)]
    fn card(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        b: &BaseView,
        r: &Results,
        row: &pyrite_engine::bases::run::Row,
        width: f32,
        picture: bool,
    ) -> egui::Response {
        let st = look.style(&[BASE, Node::new("card")]);
        let inner = width - st.padding.left - st.padding.right;
        let name_st = look.style(&[BASE, Node::new("card"), Node::new("a")]);
        let ratio = b.current().and_then(|v| v.image_aspect_ratio).unwrap_or(1.0).clamp(0.25, 4.0) as f32;
        let pic_h = if picture { width * ratio } else { 0.0 };
        let line_h = st.font_size * st.line_height;
        let values: Vec<String> = r
            .columns
            .iter()
            .zip(&row.cells)
            .filter(|(c, _)| c.key != "file.name")
            .filter_map(|(c, cell)| {
                let t = cell_text(c, &row.path, cell);
                (!t.is_empty()).then(|| format!("{}: {t}", label_of(c)))
            })
            .take(CARD_LINES)
            .collect();
        let h = pic_h + st.padding.top + st.padding.bottom + line_h * (1 + values.len()) as f32;
        let (rect, resp) = ui.allocate_exact_size(vec2(width, h), Sense::click_and_drag());
        let hovered = resp.hovered();
        let st = look.style_of(resp.id, &[BASE, Node::new("card").state(if hovered { State::HOVER } else { 0 })]);
        paint_box(ui.painter(), rect, &st);
        if picture {
            let pr = Rect::from_min_size(rect.min, vec2(width, pic_h)).shrink(1.0);
            match row.image.as_ref().and_then(|v| self.picture(ui.ctx(), s, v, &row.path)) {
                Some(Ok(tex)) => {
                    let size = ui.ctx().tex_manager().read().meta(tex).map(|m| m.size).unwrap_or([1, 1]);
                    let (tw, th) = (size[0].max(1) as f32, size[1].max(1) as f32);
                    let contain = b.current().and_then(|v| v.image_fit.as_deref()) == Some("contain");
                    let (uv, dest) = fit(pr, tw, th, contain);
                    ui.painter().image(tex, dest, uv, Color32::WHITE);
                }
                Some(Err(c)) => {
                    ui.painter().rect_filled(pr, 0.0, c);
                }
                None => {
                    ui.painter().rect_filled(pr, 0.0, color(st.border_color.top).gamma_multiply(0.3));
                }
            }
        }
        let mut y = rect.top() + pic_h + st.padding.top;
        let x = rect.left() + st.padding.left;
        let clip = ui.painter().with_clip_rect(rect.shrink(1.0));
        let name = if row.path.ends_with(".md") {
            file_basename(&row.path).to_string()
        } else {
            row.path.rsplit('/').next().unwrap_or("").to_string()
        };
        clip.text(pos2(x, y), Align2::LEFT_TOP, name, look.font(&name_st), tint(name_st.color, &name_st));
        y += line_h;
        for v in values {
            let g = ui.painter().layout(v, look.font(&st), tint(st.color, &st).gamma_multiply(0.85), inner);
            clip.galley(pos2(x, y), g, Color32::PLACEHOLDER);
            y += line_h;
        }
        resp
    }

    fn cards(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        b: &BaseView,
        r: &Results,
        asks: &mut Vec<BaseAsk>,
    ) {
        let width = b.current().and_then(|v| v.card_size).map_or(CARD_WIDTH, |w| w as f32);
        let picture = b.current().and_then(|v| v.image.as_ref()).is_some();
        crate::kinetic::show(
            ui,
            egui::ScrollArea::vertical().id_salt(("base-cards", s.tab.id)).auto_shrink([false, false]),
            |ui| {
                for g in &r.groups {
                    if r.grouped {
                        let st = look.style(&[BASE, Node::new("group")]);
                        let name = if g.label.is_empty() { tr("No value").to_string() } else { g.label.clone() };
                        ui.label(
                            egui::RichText::new(format!("{name}  {}", g.rows.len()))
                                .font(look.font(&st))
                                .color(tint(st.color, &st)),
                        );
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                        for row in &g.rows {
                            let resp = self.card(ui, look, s, b, r, row, width, picture);
                            if resp.clicked() {
                                asks.push(BaseAsk::Open(row.path.to_string(), ui.input(|i| i.modifiers.command)));
                            }
                        }
                    });
                    ui.add_space(GAP);
                }
            },
        );
    }

    fn list(&mut self, ui: &mut egui::Ui, look: &mut Look, r: &Results, asks: &mut Vec<BaseAsk>) {
        let st = look.style(&[BASE, Node::new("td")]);
        let link = look.style(&[BASE, Node::new("td"), Node::new("a")]);
        crate::kinetic::show(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
            for g in &r.groups {
                if r.grouped {
                    let gs = look.style(&[BASE, Node::new("group")]);
                    let name = if g.label.is_empty() { tr("No value").to_string() } else { g.label.clone() };
                    ui.label(egui::RichText::new(name).font(look.font(&gs)).color(tint(gs.color, &gs)));
                }
                for row in &g.rows {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("•").color(tint(st.color, &st)));
                        let name = file_basename(&row.path).to_string();
                        let resp = ui.add(
                            egui::Label::new(
                                egui::RichText::new(name).font(look.font(&link)).color(tint(link.color, &link)),
                            )
                            .sense(Sense::click()),
                        );
                        if resp.clicked() {
                            asks.push(BaseAsk::Open(row.path.to_string(), ui.input(|i| i.modifiers.command)));
                        }
                        let rest: Vec<String> = r
                            .columns
                            .iter()
                            .zip(&row.cells)
                            .filter(|(c, _)| c.key != "file.name")
                            .map(|(c, cell)| cell_text(c, &row.path, cell))
                            .filter(|t| !t.is_empty())
                            .collect();
                        if !rest.is_empty() {
                            ui.label(
                                egui::RichText::new(rest.join("  ·  "))
                                    .font(look.font(&st))
                                    .color(tint(st.color, &st).gamma_multiply(0.8)),
                            );
                        }
                    });
                }
            }
        });
    }

    /// The board: a column a group, its cards; a card dropped on another column takes its value.
    fn board(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        b: &BaseView,
        r: &Results,
        asks: &mut Vec<BaseAsk>,
    ) {
        let Some(group) = b.current().and_then(|v| v.group_by.clone()) else {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(tr("A board shows a column for each value of a property: choose one to group by."));
                let group = ui.button(tr("Group By"));
                crate::menu::show(egui::Popup::menu(&group), |ui| self.group_menu(ui, look, s, b, asks));
            });
            return;
        };
        let editable = matches!(Prop::of(&group.property), Prop::Note(_));
        let col_st = look.style(&[BASE, Node::new("column")]);
        let mut drop_on: Option<(String, Rect)> = None;
        let pointer = ui.ctx().pointer_interact_pos();
        egui::ScrollArea::horizontal().id_salt(("base-board", s.tab.id)).auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                for g in &r.groups {
                    let frame = crate::look::frame(&col_st);
                    let resp = frame.show(ui, |ui| {
                        ui.with_layout(crate::mirror::column(), |ui| {
                            ui.set_width(COLUMN_WIDTH);
                            ui.set_min_height(ui.available_height().min(2000.0));
                            let name = if g.label.is_empty() { tr("No value").to_string() } else { g.label.clone() };
                            ui.label(
                                egui::RichText::new(format!("{name}  {}", g.rows.len()))
                                    .font(look.font(&col_st))
                                    .color(tint(col_st.color, &col_st)),
                            );
                            crate::kinetic::show(ui, egui::ScrollArea::vertical().id_salt(("col", &g.label)), |ui| {
                                for row in &g.rows {
                                    let resp = self.card(ui, look, s, b, r, row, COLUMN_WIDTH - 4.0, false);
                                    if resp.clicked() {
                                        asks.push(BaseAsk::Open(
                                            row.path.to_string(),
                                            ui.input(|i| i.modifiers.command),
                                        ));
                                    }
                                    if resp.drag_started() && editable {
                                        self.dragged = Some(row.path.to_string());
                                    }
                                    ui.add_space(6.0);
                                }
                            });
                        })
                    });
                    let rect = resp.response.rect;
                    if pointer.is_some_and(|p| rect.contains(p)) {
                        drop_on = Some((g.label.clone(), rect));
                    }
                }
            });
        });
        if let Some(path) = self.dragged.clone() {
            if let Some((_, rect)) = &drop_on {
                ui.painter().rect_stroke(
                    *rect,
                    4.0,
                    Stroke::new(2.0, ui.visuals().selection.stroke.color),
                    egui::StrokeKind::Inside,
                );
            }
            if let Some(p) = pointer {
                ui.painter().text(
                    p + vec2(12.0, 0.0),
                    Align2::LEFT_CENTER,
                    file_basename(&path),
                    look.font(&col_st),
                    tint(col_st.color, &col_st),
                );
            }
            if ui.input(|i| i.pointer.any_released()) {
                self.dragged = None;
                let from = r.groups.iter().find(|g| g.rows.iter().any(|x| *x.path == *path)).map(|g| g.label.clone());
                if let Some((label, _)) = drop_on
                    && from.as_ref() != Some(&label)
                {
                    let p = if label.is_empty() {
                        json!({"path": path, "property": group.property, "remove": true})
                    } else {
                        json!({"path": path, "property": group.property, "value": label})
                    };
                    asks.push(BaseAsk::Run("bases.editCell", p));
                }
            }
        }
    }

    fn dialogs(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, b: &BaseView, asks: &mut Vec<BaseAsk>) {
        let Some(mut dialog) = self.dialog.take() else { return };
        let ctx = ui.ctx().clone();
        let mut keep = true;
        match &mut dialog {
            Dialog::Prompt { what, text, focused } => {
                let title = match what {
                    Prompt::RenameView => tr("Rename View"),
                    Prompt::AddView(_) => tr("Add View"),
                    Prompt::DisplayName(_) => tr("Rename Property"),
                    Prompt::Limit => tr("Limit Results"),
                };
                egui::Window::new(title)
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_TOP, vec2(0.0, 80.0))
                    .show(&ctx, |ui| {
                        crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                            if *what == Prompt::Limit {
                                ui.label(tr("Most rows shown; empty for all."));
                            }
                            let resp = ui.text_edit_singleline(text);
                            if !*focused {
                                resp.request_focus();
                                *focused = true;
                            }
                            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            ui.horizontal(|ui| {
                                if ui.button(tr("OK")).clicked() || enter {
                                    let t = text.trim().to_string();
                                    let ask = match what {
                                        Prompt::RenameView => BaseAsk::Run("bases.renameView", json!({"name": t})),
                                        Prompt::AddView(l) => {
                                            BaseAsk::Run("bases.addView", json!({"layout": l.name(), "name": t}))
                                        }
                                        Prompt::DisplayName(k) => {
                                            BaseAsk::Run("bases.setDisplayName", json!({"property": k, "name": t}))
                                        }
                                        Prompt::Limit => BaseAsk::Run(
                                            "bases.setLimit",
                                            json!({"limit": t.parse::<u64>().unwrap_or(0)}),
                                        ),
                                    };
                                    asks.push(ask);
                                    keep = false;
                                }
                                if ui.button(tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                    keep = false;
                                }
                            });
                        })
                    });
            }
            Dialog::Filter { global, any, items, nested } => {
                egui::Window::new(tr("Filter")).collapsible(false).anchor(Align2::CENTER_TOP, vec2(0.0, 60.0)).show(
                    &ctx,
                    |ui| {
                        crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                            ui.horizontal(|ui| {
                                if ui.selectable_label(!*global, tr("This view")).clicked() && *global {
                                    self.open_filter(b, false);
                                    keep = false;
                                }
                                if ui.selectable_label(*global, tr("All views")).clicked() && !*global {
                                    self.open_filter(b, true);
                                    keep = false;
                                }
                            });
                            if *nested {
                                ui.label(tr(
                                    "This filter nests groups of conditions: it is replaced if you save it here.",
                                ));
                            }
                            ui.horizontal(|ui| {
                                ui.radio_value(any, false, tr("All of these are true"));
                                ui.radio_value(any, true, tr("Any of these is true"));
                            });
                            let mut remove = None;
                            for (i, item) in items.iter_mut().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        crate::mirror::field(egui::TextEdit::singleline(item))
                                            .desired_width(380.0)
                                            .font(egui::TextStyle::Monospace),
                                    );
                                    if let Err(e) = pyrite_engine::bases::expr::parse(item) {
                                        ui.colored_label(ui.visuals().error_fg_color, "!").on_hover_text(e);
                                    }
                                    if ui.small_button("×").on_hover_text(tr("Remove")).clicked() {
                                        remove = Some(i);
                                    }
                                });
                            }
                            if let Some(i) = remove {
                                items.remove(i);
                            }
                            if ui.button(tr("Add Condition")).clicked() {
                                items.push("file.hasTag(\"\")".into());
                            }
                            ui.label(
                                egui::RichText::new(tr(
                                    "Examples: status != 'done' · file.inFolder('Books') · price > 10",
                                ))
                                .small(),
                            );
                            ui.horizontal(|ui| {
                                if ui.button(tr("Save")).clicked() {
                                    let list: Vec<Value> = items
                                        .iter()
                                        .filter(|i| !i.trim().is_empty())
                                        .map(|i| json!(i.trim()))
                                        .collect();
                                    let filter = if list.is_empty() {
                                        Value::Null
                                    } else if *any {
                                        json!({"or": list})
                                    } else {
                                        json!({"and": list})
                                    };
                                    asks.push(BaseAsk::Run(
                                        "bases.setFilter",
                                        json!({"filter": filter, "global": *global}),
                                    ));
                                    keep = false;
                                }
                                if ui.button(tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                    keep = false;
                                }
                            });
                        })
                    },
                );
            }
            Dialog::Formula { old, name, text, check } => {
                egui::Window::new(tr("Formula")).collapsible(false).anchor(Align2::CENTER_TOP, vec2(0.0, 60.0)).show(
                    &ctx,
                    |ui| {
                        crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                            ui.horizontal(|ui| {
                                ui.label(tr("Name"));
                                ui.text_edit_singleline(name);
                            });
                            let resp = ui.add(
                                crate::mirror::field(egui::TextEdit::multiline(text))
                                    .desired_rows(3)
                                    .desired_width(460.0)
                                    .font(egui::TextStyle::Monospace),
                            );
                            if resp.changed() || check.is_none() {
                                *check = pyrite_engine::cmd::bases::formula_check(s, None, text).ok();
                            }
                            if let Some(c) = check.as_ref() {
                                match c.get("error").and_then(Value::as_str) {
                                    Some(e) => {
                                        ui.colored_label(ui.visuals().error_fg_color, e);
                                    }
                                    None => {
                                        for p in c.get("preview").and_then(Value::as_array).into_iter().flatten() {
                                            let path = p.get("path").and_then(Value::as_str).unwrap_or("");
                                            let v = p
                                                .get("value")
                                                .and_then(Value::as_str)
                                                .or_else(|| p.get("error").and_then(Value::as_str))
                                                .unwrap_or("");
                                            ui.label(
                                                egui::RichText::new(format!("{} → {v}", file_basename(path))).small(),
                                            );
                                        }
                                    }
                                }
                                egui::CollapsingHeader::new(tr("Names and functions")).show(ui, |ui| {
                                    let names: Vec<&str> = c
                                        .get("names")
                                        .and_then(Value::as_array)
                                        .into_iter()
                                        .flatten()
                                        .filter_map(Value::as_str)
                                        .collect();
                                    let funcs: Vec<&str> = c
                                        .get("functions")
                                        .and_then(Value::as_array)
                                        .into_iter()
                                        .flatten()
                                        .filter_map(Value::as_str)
                                        .collect();
                                    ui.horizontal_wrapped(|ui| {
                                        for n in names.iter().chain(funcs.iter()) {
                                            if ui.small_button(*n).clicked() {
                                                text.push_str(n);
                                            }
                                        }
                                    });
                                });
                            }
                            ui.horizontal(|ui| {
                                if ui.button(tr("Save")).clicked() {
                                    let key = old.clone().unwrap_or_else(|| name.trim().to_string());
                                    let rename =
                                        old.as_ref().filter(|o| **o != name.trim()).map(|_| name.trim().to_string());
                                    let mut p = json!({"name": key, "formula": text.trim()});
                                    if let (Some(r), Some(o)) = (rename, p.as_object_mut()) {
                                        o.insert("rename".into(), json!(r));
                                    }
                                    asks.push(BaseAsk::Run("bases.setFormula", p));
                                    if old.is_none() {
                                        let mut cols = b.current().map(|v| v.order.clone()).unwrap_or_default();
                                        cols.push(format!("formula.{}", name.trim()));
                                        asks.push(BaseAsk::Run("bases.setColumns", json!({"columns": cols})));
                                    }
                                    keep = false;
                                }
                                if old.is_some() && ui.button(tr("Delete")).clicked() {
                                    asks.push(BaseAsk::Run(
                                        "bases.setFormula",
                                        json!({"name": old.clone().unwrap_or_default(), "formula": ""}),
                                    ));
                                    keep = false;
                                }
                                if ui.button(tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                    keep = false;
                                }
                            });
                        })
                    },
                );
            }
        }
        let _ = look;
        if keep && self.dialog.is_none() {
            self.dialog = Some(dialog);
        }
    }
}

/// A filter's conditions when each is an expression.
fn flat(l: &[Filter]) -> Option<Vec<String>> {
    l.iter().map(|f| if let Filter::Expr(e) = f { Some(e.clone()) } else { None }).collect()
}

fn layout_icon(l: Layout) -> &'static str {
    match l {
        Layout::Table => "base",
        Layout::Cards => "cards",
        Layout::List => "bullet-list",
        Layout::Kanban => "kanban",
        Layout::Map => "map",
    }
}

/// A built-in summary's name in the user's language.
fn tr_summary(name: &str) -> String {
    match name {
        "Average" => tr("Average"),
        "Min" => tr("Min"),
        "Max" => tr("Max"),
        "Sum" => tr("Sum"),
        "Range" => tr("Range"),
        "Median" => tr("Median"),
        "Stddev" => tr("Standard deviation"),
        "Earliest" => tr("Earliest"),
        "Latest" => tr("Latest"),
        "Checked" => tr("Checked"),
        "Unchecked" => tr("Unchecked"),
        "Empty" => tr("Empty"),
        "Filled" => tr("Filled"),
        "Unique" => tr("Unique"),
        other => return other.to_string(),
    }
    .to_string()
}

/// The properties a view can show: the vault's notes', the files', the base's formulas.
fn available(s: &Session, b: &BaseView) -> Vec<String> {
    let mut out: Vec<String> = vec!["file.name".into()];
    out.extend(s.graph.properties.keys().cloned());
    out.extend(
        [
            "file.folder",
            "file.ext",
            "file.size",
            "file.ctime",
            "file.mtime",
            "file.tags",
            "file.links",
            "file.backlinks",
            "file.path",
        ]
        .map(String::from),
    );
    out.extend(b.base.formulas.iter().map(|(k, _)| format!("formula.{k}")));
    out
}

/// The selected range of a base view, inclusive.
fn selection(b: &BaseView) -> Option<(std::ops::RangeInclusive<usize>, std::ops::RangeInclusive<usize>)> {
    let c = b.cursor?;
    let a = b.anchor.unwrap_or(c);
    Some((a.row.min(c.row)..=a.row.max(c.row), a.col.min(c.col)..=a.col.max(c.col)))
}

/// The vault path a link value leads to, seen from `from`.
fn link_path(s: &Session, v: &BValue, from: &str) -> Option<String> {
    let BValue::Link { target, .. } = v else { return None };
    let _ = from;
    let note = s.graph.resolve(target).map(|p| p.as_str().to_string());
    note.or_else(|| Some(target.to_string()))
}

/// A picture in `r`: the part of it shown (uv) and where, covering `r` or within it.
fn fit(r: Rect, tw: f32, th: f32, contain: bool) -> (Rect, Rect) {
    let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let (rw, rh) = (r.width().max(1.0), r.height().max(1.0));
    let (pic, room) = (tw / th, rw / rh);
    if contain {
        let size = if pic > room { vec2(rw, rw / pic) } else { vec2(rh * pic, rh) };
        return (full, Rect::from_center_size(r.center(), size));
    }
    if pic > room {
        let u = room / pic;
        (Rect::from_min_max(pos2((1.0 - u) / 2.0, 0.0), pos2((1.0 + u) / 2.0, 1.0)), r)
    } else {
        let v = pic / room;
        (Rect::from_min_max(pos2(0.0, (1.0 - v) / 2.0), pos2(1.0, (1.0 + v) / 2.0)), r)
    }
}
