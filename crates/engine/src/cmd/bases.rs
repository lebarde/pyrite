//! Bases' commands ([`crate::bases`]): a `.base` file created, opened, embedded; its views
//! (table, cards, list, board) added, chosen, renamed, removed; its filters, formulas,
//! columns, sort, groups, summaries and limit; its cells edited, selected, copied and pasted,
//! with undo; its results searched, exported as CSV, copied, and answered as JSON to agents.
//! A command acts on the base of the active tab, on its view shown unless `view` names one.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pyrite_model::PropValue;
use serde_json::{Value, json};

use crate::bases::{self, Base, BaseView, CellPos, Filter, Layout, Prop, SortBy, Step, View};
use crate::params::NoParams;
use crate::shows::Shows;
use crate::{Binding, CmdError, CmdResult, CommandSpec, Selection, Session, io, params};

/// Most cells copied or pasted at once.
const MAX_CELLS: usize = 10_000;
/// Rows a formula's preview evaluates.
const PREVIEW_ROWS: usize = 5;
/// A view's name, at most.
const MAX_NAME: usize = 200;

crate::choice! {
    /// A direction.
    pub enum Direction {
        /// Smallest first.
        Asc = "ASC",
        /// Largest first.
        Desc = "DESC",
    }
}

crate::choice! {
    /// A view's layout.
    pub enum LayoutName {
        /// Rows and columns.
        Table = "table",
        /// A grid of cards.
        Cards = "cards",
        /// A list.
        List = "list",
        /// Columns of cards, one per group.
        Kanban = "kanban",
        /// The notes with coordinates, on a map of the world.
        Map = "map",
    }
}

crate::choice! {
    /// Where the selection moves.
    pub enum Move {
        /// A row up.
        Up = "up",
        /// A row down.
        Down = "down",
        /// A column left.
        Left = "left",
        /// A column right.
        Right = "right",
        /// The row's first cell.
        Home = "home",
        /// The row's last cell.
        End = "end",
        /// The first row.
        Top = "top",
        /// The last row.
        Bottom = "bottom",
    }
}

fn layout_of(l: LayoutName) -> Layout {
    match l {
        LayoutName::Table => Layout::Table,
        LayoutName::Cards => Layout::Cards,
        LayoutName::List => Layout::List,
        LayoutName::Kanban => Layout::Kanban,
        LayoutName::Map => Layout::Map,
    }
}

params! {
    pub struct NewBase {
        /// Default "Untitled", in the interface's language.
        name: Option<String>,
        /// Default: the location for new notes.
        folder: Option<String>,
        new_tab: Option<bool>,
    }
}

params! {
    pub struct OpenBase {
        /// A .base file (in the vault when relative). Without it: the vault's bases, to choose.
        path: Option<String>,
        /// The view to show; default: the first.
        view: Option<String>,
        new_tab: Option<bool>,
    }
}

params! {
    pub struct Embed {
        /// A .base file of the vault. Without it: the vault's bases, to choose.
        path: Option<String>,
        /// The view it shows; default: the first.
        view: Option<String>,
    }
}

params! {
    pub struct AddBase {
        /// A .base file of the vault; without it, the vault's bases to choose from.
        path: Option<String>,
        /// Default: right of the last card.
        x: Option<f64>,
        y: Option<f64>,
    }
}

params! {
    pub struct ViewOnly {
        /// A view's name; default: the one shown.
        view: Option<String>,
    }
}

params! {
    pub struct AddView {
        /// Default "table".
        layout: Option<LayoutName>,
        /// Default: the layout's name, numbered if taken.
        name: Option<String>,
        /// Copy this view's settings (a view's name).
        copy: Option<String>,
    }
}

params! {
    pub struct SelectView {
        /// A view's name, or its place from 1.
        view: String,
    }
}

params! {
    pub struct RenameView {
        /// Its new name.
        name: String,
        /// Default: the one shown.
        view: Option<String>,
    }
}

params! {
    pub struct SetFilter {
        /// An expression, or `{"and" | "or" | "not": [...]}`; null removes it.
        filter: Value,
        /// The whole base's filter instead of the view's.
        global: Option<bool>,
        view: Option<String>,
    }
}

params! {
    pub struct SetFormula {
        /// The formula's name (its column is `formula.name`).
        name: String,
        /// Its expression; "" removes it.
        formula: String,
        /// Its new name.
        rename: Option<String>,
    }
}

params! {
    pub struct EditFormula {
        /// An expression to check.
        formula: String,
        view: Option<String>,
    }
}

params! {
    pub struct DisplayName {
        /// A property (`status`, `file.name`, `formula.ppu`).
        property: String,
        /// "" for its own name.
        name: String,
    }
}

params! {
    pub struct SetColumns {
        /// The properties shown, in order.
        columns: Vec<String>,
        view: Option<String>,
    }
}

params! {
    pub struct ResizeColumn {
        property: String,
        /// Pixels, 40 to 2000; 0 for the default width.
        width: f64,
        view: Option<String>,
    }
}

params! {
    pub struct SetSort {
        /// [{"property": "file.mtime", "direction": "DESC"}, …]; [] for none.
        sort: Vec<Value>,
        view: Option<String>,
    }
}

params! {
    pub struct SetGroup {
        /// The property to group by; "" for none.
        property: String,
        direction: Option<Direction>,
        view: Option<String>,
    }
}

params! {
    pub struct SetGroupOrder {
        /// The groups shown, in this order ("" for the files without a value); [] for all, by value.
        order: Vec<String>,
        view: Option<String>,
    }
}

params! {
    pub struct ToggleGroup {
        /// A group's label ("" for the files without a value).
        group: String,
    }
}

params! {
    pub struct SetSummary {
        property: String,
        /// Average, Min, Max, Sum, Range, Median, Stddev, Earliest, Latest, Checked, Unchecked, Empty, Filled, Unique, or a custom summary's name; "" for none.
        summary: String,
        /// For a custom summary: its formula over `values`.
        formula: Option<String>,
        view: Option<String>,
    }
}

params! {
    pub struct SetLimit {
        /// 0 for no limit.
        limit: u64,
        view: Option<String>,
    }
}

params! {
    pub struct CardOptions {
        /// The picture property ("" for none).
        image: Option<String>,
        /// A card's width, 100 to 800.
        card_size: Option<f64>,
        /// "cover" or "contain".
        image_fit: Option<String>,
        /// Height over width, 0.25 to 4.
        image_aspect_ratio: Option<f64>,
        /// A table's rows: "short", "medium", "tall", "extra-tall".
        row_height: Option<String>,
        /// A map's property holding each note's place ("" for `coordinates`).
        coordinates: Option<String>,
        /// Where a map opens: `[latitude, longitude]` (`[]`: around its notes).
        center: Option<Vec<f64>>,
        /// How near a map opens, 0 (the whole world) to 18.
        default_zoom: Option<f64>,
        view: Option<String>,
    }
}

params! {
    pub struct Search {
        /// "" shows every row.
        text: String,
    }
}

params! {
    pub struct EditCell {
        /// The row's file (a vault path).
        path: String,
        /// The column (`status`, `note.status`, `file.name`).
        property: String,
        /// Its new value; a list's items separated by commas.
        value: Option<String>,
        /// A list's items.
        items: Option<Vec<String>>,
        /// Remove the property from the note.
        remove: Option<bool>,
    }
}

params! {
    pub struct AddItem {
        /// Default "Untitled", in the interface's language.
        name: Option<String>,
        /// Default: a folder the filters ask for, else the location for new notes.
        folder: Option<String>,
        view: Option<String>,
    }
}

params! {
    pub struct Select {
        row: Option<u64>,
        col: Option<u64>,
        /// Move from the cell selected.
        r#move: Option<Move>,
        /// Grow the selection from where it started.
        extend: Option<bool>,
        /// Select nothing.
        clear: Option<bool>,
    }
}

params! {
    pub struct Paste {
        /// Cells: tabs between them, a line a row; default: the clipboard.
        text: Option<String>,
    }
}

params! {
    pub struct ExportCsv {
        /// Where to write it; default: beside the base, under its and the view's names.
        path: Option<String>,
        view: Option<String>,
    }
}

params! {
    pub struct Query {
        /// A .base file; default: the active tab's base.
        path: Option<String>,
        /// A base's YAML (a ```base block's text) instead of a file.
        source: Option<String>,
        view: Option<String>,
        /// Only the rows holding this text.
        search: Option<String>,
        /// The file `this` is (a vault path); default: the base's file.
        this: Option<String>,
    }
}

/// The table's keys: arrows move from cell to cell, with Shift the selection grows.
const SELECT_KEYS: &[Binding] = &[
    Binding::new("Up", r#"{"move": "up"}"#),
    Binding::new("Down", r#"{"move": "down"}"#),
    Binding::new("Left", r#"{"move": "left"}"#),
    Binding::new("Right", r#"{"move": "right"}"#),
    Binding::new("Home", r#"{"move": "home"}"#),
    Binding::new("End", r#"{"move": "end"}"#),
    Binding::new("Mod+Home", r#"{"move": "top"}"#),
    Binding::new("Mod+End", r#"{"move": "bottom"}"#),
    Binding::new("Shift+Up", r#"{"move": "up", "extend": true}"#),
    Binding::new("Shift+Down", r#"{"move": "down", "extend": true}"#),
    Binding::new("Shift+Left", r#"{"move": "left", "extend": true}"#),
    Binding::new("Shift+Right", r#"{"move": "right", "extend": true}"#),
    Binding::new("Escape", r#"{"clear": true}"#),
];
const COPY_KEYS: &[Binding] = &[Binding::new("Mod+C", "{}")];
const UNDO_KEYS: &[Binding] = &[Binding::new("Mod+Z", "{}")];
const REDO_KEYS: &[Binding] = &[Binding::new("Mod+Y", "{}"), Binding::new("Mod+Shift+Z", "{}")];

fn open(s: &Session) -> Option<&'static str> {
    if s.tab.base.is_some() { None } else { Some("no base is open") }
}

fn vault(s: &Session) -> Option<&'static str> {
    if s.vault_root.is_some() { None } else { Some("open a vault first") }
}

fn note(s: &Session) -> Option<&'static str> {
    if s.tab.base.is_none() && s.tab.canvas.is_none() && s.tab.graph_view.is_none() && s.vault_root.is_some() {
        None
    } else {
        Some("open a note first")
    }
}

#[allow(clippy::too_many_lines, reason = "a list: one entry per command")]
pub fn specs() -> Vec<CommandSpec> {
    let loc = "Bases";
    let mut v = vec![
        CommandSpec::new("bases.new", "New Base", loc, new_base)
            .example(r#"{"name": "Books"}"#)
            .when(vault)
            .keeps_document(),
        CommandSpec::new("bases.open", "Open Base", loc, open_base)
            .shows(Shows::Picks("path", crate::shows::List::Files))
            .example(r#"{"path": "Books.base"}"#)
            .keeps_document(),
        CommandSpec::new("bases.embed", "Embed Base", loc, embed)
            .shows(Shows::Picks("path", crate::shows::List::Files))
            .example(r#"{"path": "Books.base", "view": "Table"}"#)
            .when(note),
        CommandSpec::new("bases.renderBlock", "Insert Base Block", loc, render_block).when(note),
        CommandSpec::new("canvas.addBase", "Add Base to Canvas", "Canvas", add_to_canvas)
            .shows(Shows::Picks("path", crate::shows::List::Files))
            .example(r#"{"path": "Books.base"}"#)
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("bases.addView", "Add View", loc, add_view)
            .example(r#"{"layout": "cards", "name": "Covers"}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.selectView", "Show View", loc, select_view)
            .not_in_palette()
            .example(r#"{"view": "Covers"}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.renameView", "Rename View", loc, rename_view)
            .not_in_palette()
            .example(r#"{"name": "All books"}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.removeView", "Delete View", loc, remove_view).when(open).keeps_document(),
        CommandSpec::new("bases.setDefaultView", "Make Default View", loc, set_default_view)
            .note("the first view, the one an embed shows")
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.setFilter", "Set Filter", loc, set_filter)
            .not_in_palette()
            .example(r#"{"filter": {"and": ["file.hasTag(\"book\")", "status != \"done\""]}}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.setFormula", "Set Formula", loc, set_formula)
            .not_in_palette()
            .example(r#"{"name": "ppu", "formula": "(price / age).toFixed(2)"}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.editFormula", "Check Formula", loc, edit_formula)
            .not_in_palette()
            .note("its errors, its value on the first rows, the names it can use")
            .example(r#"{"formula": "price * 2"}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.setDisplayName", "Rename Property", loc, set_display_name)
            .not_in_palette()
            .example(r#"{"property": "file.ext", "name": "Extension"}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.setColumns", "Choose Properties", loc, set_columns)
            .not_in_palette()
            .example(r#"{"columns": ["file.name", "status", "formula.ppu"]}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.resizeColumn", "Resize Column", loc, resize_column)
            .not_in_palette()
            .example(r#"{"property": "file.name", "width": 240}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.setSort", "Sort", loc, set_sort)
            .not_in_palette()
            .example(r#"{"sort": [{"property": "file.mtime", "direction": "DESC"}]}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.setGroup", "Group By", loc, set_group)
            .not_in_palette()
            .example(r#"{"property": "status"}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.setGroupOrder", "Order Groups", loc, set_group_order)
            .not_in_palette()
            .example(r#"{"order": ["Planned", "In progress", "Done"]}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.toggleGroup", "Fold Group", loc, toggle_group)
            .not_in_palette()
            .example(r#"{"group": "Done"}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.setSummary", "Summarize", loc, set_summary)
            .not_in_palette()
            .example(r#"{"property": "price", "summary": "Average"}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.setLimit", "Limit Results", loc, set_limit)
            .not_in_palette()
            .example(r#"{"limit": 50}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.setCardOptions", "View Options", loc, card_options)
            .example(r#"{"image": "note.cover", "cardSize": 220}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.search", "Search Results", loc, search)
            .not_in_palette()
            .example(r#"{"text": "dune"}"#)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.editCell", "Edit Cell", loc, edit_cell)
            .not_in_palette()
            .note("writes the note's property, the rest of the file as it was; `file.name` renames the file")
            .example(r#"{"path": "Books/Dune.md", "property": "status", "value": "done"}"#)
            .when(vault)
            .keeps_document(),
        CommandSpec::new("bases.addItem", "New Item", loc, add_item)
            .note("a new note, with the properties and the folder the filters ask for")
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.select", "Select Cells", loc, select)
            .example(r#"{"move": "down", "extend": true}"#)
            .bindings(SELECT_KEYS)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.copyCells", "Copy Cells", loc, copy_cells)
            .shows(Shows::Clipboard)
            .bindings(COPY_KEYS)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.pasteCells", "Paste Cells", loc, paste_cells).when(open).keeps_document(),
        CommandSpec::new("bases.undo", "Undo", loc, undo).bindings(UNDO_KEYS).when(open).keeps_document(),
        CommandSpec::new("bases.redo", "Redo", loc, redo).bindings(REDO_KEYS).when(open).keeps_document(),
        CommandSpec::new("bases.exportCsv", "Export as CSV", loc, export_csv).when(open).keeps_document(),
        CommandSpec::new("bases.copyResults", "Copy Results", loc, copy_results)
            .note("a Markdown table")
            .shows(Shows::Clipboard)
            .when(open)
            .keeps_document(),
        CommandSpec::new("bases.query", "Query Base", loc, query)
            .note("the rows as JSON, for agents")
            .example(r#"{"path": "Books.base", "view": "Table"}"#)
            .keeps_document(),
    ];
    for (id, label, layout) in [
        ("bases.viewTable", "Show as Table", LayoutName::Table),
        ("bases.viewCards", "Show as Cards", LayoutName::Cards),
        ("bases.viewList", "Show as List", LayoutName::List),
        ("bases.viewKanban", "Show as Board", LayoutName::Kanban),
        ("bases.viewMap", "Show as Map", LayoutName::Map),
    ] {
        let spec = match layout {
            LayoutName::Table => CommandSpec::new(id, label, loc, |s, v: ViewOnly| set_layout(s, v, Layout::Table)),
            LayoutName::Cards => CommandSpec::new(id, label, loc, |s, v: ViewOnly| set_layout(s, v, Layout::Cards)),
            LayoutName::List => CommandSpec::new(id, label, loc, |s, v: ViewOnly| set_layout(s, v, Layout::List)),
            LayoutName::Kanban => CommandSpec::new(id, label, loc, |s, v: ViewOnly| set_layout(s, v, Layout::Kanban)),
            LayoutName::Map => CommandSpec::new(id, label, loc, |s, v: ViewOnly| set_layout(s, v, Layout::Map))
                .note("the notes whose `coordinates` property (or the one the view names: `bases.setCardOptions`) holds a place, on a map of the world drawn from the map bundled with Pyrite: nothing is fetched"),
        };
        v.push(spec.when(open).keeps_document());
    }
    v
}

fn board(s: &mut Session) -> Result<&mut BaseView, CmdError> {
    s.tab.base.as_mut().ok_or_else(|| CmdError::Disabled("no base is open".into()))
}

/// The index of the view a command names (default: the one shown).
fn view_index(b: &BaseView, name: Option<&str>) -> Result<usize, CmdError> {
    match name {
        None => Ok(b.view),
        Some(n) => b
            .base
            .views
            .iter()
            .position(|v| v.name == n)
            .ok_or_else(|| CmdError::Params(format!("the base has no view `{n}`"))),
    }
}

/// Change a view of the active base (written at once, one undo step).
fn change_view(s: &mut Session, name: Option<&str>, f: impl FnOnce(&mut View) -> Result<(), CmdError>) -> CmdResult {
    let access = s.access.clone();
    let b = board(s)?;
    let i = view_index(b, name)?;
    b.change(&access, |base| match base.views.get_mut(i) {
        Some(v) => f(v),
        None => Err(CmdError::Failed("the view is gone".into())),
    })?;
    b.bump();
    let view = b.base.views.get(i).map(|v| v.name.clone());
    Ok(json!({"view": view}))
}

fn change_base(s: &mut Session, f: impl FnOnce(&mut Base) -> Result<(), CmdError>) -> Result<(), CmdError> {
    let access = s.access.clone();
    let b = board(s)?;
    b.change(&access, f)?;
    b.bump();
    Ok(())
}

pub fn open_path(s: &mut Session, path: &Path, new_tab: bool, view: Option<&str>) -> CmdResult {
    let mut opened = BaseView::open(&s.access, path)?;
    opened.view = opened.base.view_index(view);
    if let Some(i) = s.tab_with(&opened.path) {
        crate::cmd::workspace::leave(s)?;
        s.switch_tab(i);
        if let (Some(b), Some(_)) = (s.tab.base.as_mut(), view) {
            b.view = opened.view;
            b.bump();
        }
        return Ok(json!({"path": opened.path, "tab": i}));
    }
    if new_tab || s.opens_beside() || (s.tab.dirty && s.tab.path.is_none()) {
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
        // A new view in this tab, not an edit of its note.
        s.loaded = true;
    }
    s.tab.graph_view = None;
    s.tab.canvas = None;
    s.tab.media = None;
    let path = opened.path.clone();
    let error = opened.error.clone();
    let views: Vec<String> = opened.base.views.iter().map(|v| v.name.clone()).collect();
    s.tab.base = Some(opened);
    Ok(json!({"path": path, "views": views, "error": error, "tab": s.active_tab()}))
}

fn new_base(s: &mut Session, v: NewBase) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let default = crate::cmd::links::new_note_folder(s);
    let folder = v.folder.as_deref().unwrap_or(&default).trim_matches('/');
    let dir = if folder.is_empty() { root } else { root.join(pyrite_model::VaultPath::new(folder)?.as_str()) };
    let name =
        crate::appearance::file_name(v.name.as_deref().unwrap_or(pyrite_i18n::tr(crate::options::DEFAULT_NOTE_NAME)));
    let name = name.strip_suffix(".base").unwrap_or(&name).to_string();
    io::ensure_folder(&s.access, &dir)?;
    let path = io::free_name(&dir, &name, "base");
    io::write_text(&s.access, &path, &Base::default().to_text())?;
    s.files_version = s.files_version.wrapping_add(1);
    let mut r = open_path(s, &path, v.new_tab == Some(true), None)?;
    if let (Some(o), Some(root)) = (r.as_object_mut(), &s.vault_root) {
        o.insert("created".into(), json!(io::vault_relative(root, &path)));
    }
    Ok(r)
}

fn base_file(s: &Session, raw: &str) -> Result<PathBuf, CmdError> {
    let path = crate::cmd::file::resolve_path(s, raw);
    if bases::is_base(&path) { Ok(path) } else { Err(CmdError::Params("`path` is a .base file".into())) }
}

/// A `.base` file, by its path.
fn is_base(p: &str) -> bool {
    p.to_ascii_lowercase().ends_with(".base")
}

fn open_base(s: &mut Session, v: OpenBase) -> CmdResult {
    let Some(raw) = v.path.as_deref() else { return super::file::files_to_choose(s, is_base) };
    let path = base_file(s, raw)?;
    open_path(s, &path, v.new_tab == Some(true), v.view.as_deref())
}

/// Text inserted at the caret, as typing it.
fn insert(s: &mut Session, text: &str) -> CmdResult {
    crate::cmd::text::delete_selection(s)?;
    let end = s.tab.doc.insert_text(s.tab.sel.focus, text)?;
    s.tab.sel = Selection::caret(end);
    Ok(json!({"inserted": text}))
}

fn embed(s: &mut Session, v: Embed) -> CmdResult {
    let Some(raw) = v.path.as_deref() else { return super::file::files_to_choose(s, is_base) };
    let path = base_file(s, raw)?;
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let rel =
        io::vault_relative(&root, &path).ok_or_else(|| CmdError::Params("the base is outside the vault".into()))?;
    let view = v.view.map(|n| format!("#{n}")).unwrap_or_default();
    insert(s, &format!("![[{rel}{view}]]"))
}

/// A ```base block's starting text: a table of the notes in the note's folder.
const BLOCK: &str = "```base\nfilters:\n  and:\n    - file.inFolder(this.file.folder)\nviews:\n  - type: table\n    name: Table\n    order:\n      - file.name\n```\n";

fn render_block(s: &mut Session, _: NoParams) -> CmdResult {
    let at_line_start = s.tab.sel.focus.off == 0;
    let text = if at_line_start { BLOCK.to_string() } else { format!("\n{BLOCK}") };
    insert(s, &text)
}

fn add_to_canvas(s: &mut Session, v: AddBase) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let Some(raw) = v.path.as_deref() else {
        let tree = io::scan_vault(&s.access, &root)?;
        let files: Vec<&str> = tree
            .notes()
            .map(|p| p.as_str())
            .filter(|p| p.to_ascii_lowercase().ends_with(".base"))
            .take(10_000)
            .collect();
        return Ok(json!({"files": files}));
    };
    let path = base_file(s, raw)?;
    let rel =
        io::vault_relative(&root, &path).ok_or_else(|| CmdError::Params("the base is outside the vault".into()))?;
    let mut p = json!({"file": rel, "width": 600, "height": 400});
    if let (Some(o), Some(x), Some(y)) = (p.as_object_mut(), v.x, v.y) {
        o.insert("x".into(), json!(x));
        o.insert("y".into(), json!(y));
    }
    s.run("canvas.addNote", &p)
}

fn add_view(s: &mut Session, v: AddView) -> CmdResult {
    let b = board(s)?;
    let layout = v.layout.map_or(Layout::Table, layout_of);
    let copy = match v.copy.as_deref() {
        Some(n) => Some(b.base.views.get(view_index(b, Some(n))?).cloned().unwrap_or_else(|| View::new(layout, ""))),
        None => None,
    };
    if b.base.views.len() >= bases::base::MAX_VIEWS {
        return Err(CmdError::Failed(format!("a base holds at most {} views", bases::base::MAX_VIEWS)));
    }
    let wanted = v.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    let name = b.base.free_view_name(&wanted.unwrap_or_else(|| layout.label().to_string()));
    let name: String = name.chars().take(MAX_NAME).collect();
    let mut view = copy.unwrap_or_else(|| View::new(layout, &name));
    view.name = name.clone();
    if v.layout.is_some() {
        view.kind = layout.name().into();
    }
    change_base(s, |base| {
        base.views.push(view);
        Ok(())
    })?;
    let b = board(s)?;
    b.view = b.base.views.len().saturating_sub(1);
    Ok(json!({"view": name, "views": b.base.views.len()}))
}

fn select_view(s: &mut Session, v: SelectView) -> CmdResult {
    let b = board(s)?;
    let i = match b.base.views.iter().position(|x| x.name == v.view) {
        Some(i) => i,
        None => v
            .view
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|n| *n >= 1 && *n <= b.base.views.len())
            .map(|n| n - 1)
            .ok_or_else(|| CmdError::Params(format!("the base has no view `{}`", v.view)))?,
    };
    b.view = i;
    b.cursor = None;
    b.anchor = None;
    b.bump();
    Ok(
        json!({"view": b.base.views.get(i).map(|x| x.name.clone()), "layout": b.base.views.get(i).map(|x| x.kind.clone())}),
    )
}

fn rename_view(s: &mut Session, v: RenameView) -> CmdResult {
    let name: String = v.name.trim().chars().take(MAX_NAME).collect();
    if name.is_empty() {
        return Err(CmdError::Params("a view's name can't be empty".into()));
    }
    let b = board(s)?;
    let i = view_index(b, v.view.as_deref())?;
    if b.base.views.iter().enumerate().any(|(j, x)| j != i && x.name == name) {
        return Err(CmdError::Failed(format!("a view is already named `{name}`")));
    }
    change_view(s, v.view.as_deref(), |view| {
        view.name = name;
        Ok(())
    })
}

fn remove_view(s: &mut Session, v: ViewOnly) -> CmdResult {
    let b = board(s)?;
    let i = view_index(b, v.view.as_deref())?;
    if b.base.views.len() <= 1 {
        return Err(CmdError::Failed("a base keeps one view at least".into()));
    }
    let name = b.base.views.get(i).map(|x| x.name.clone());
    change_base(s, |base| {
        base.views.remove(i);
        Ok(())
    })?;
    let b = board(s)?;
    if b.view >= i && b.view > 0 {
        b.view -= 1;
    }
    Ok(json!({"removed": name}))
}

fn set_default_view(s: &mut Session, v: ViewOnly) -> CmdResult {
    let b = board(s)?;
    let i = view_index(b, v.view.as_deref())?;
    change_base(s, |base| {
        if i < base.views.len() {
            let view = base.views.remove(i);
            base.views.insert(0, view);
        }
        Ok(())
    })?;
    let b = board(s)?;
    b.view = 0;
    Ok(json!({"default": b.base.views.first().map(|x| x.name.clone())}))
}

fn set_layout(s: &mut Session, v: ViewOnly, layout: Layout) -> CmdResult {
    change_view(s, v.view.as_deref(), |view| {
        view.kind = layout.name().into();
        Ok(())
    })
}

/// Read every expression of a filter (to refuse a filter that can't run).
fn check_filter(f: &Filter) -> Result<(), CmdError> {
    for e in f.exprs() {
        bases::expr::parse(e).map_err(|m| CmdError::Params(format!("{e}: {m}")))?;
    }
    Ok(())
}

fn set_filter(s: &mut Session, v: SetFilter) -> CmdResult {
    let filter = match &v.filter {
        Value::Null => None,
        Value::Object(m) if m.is_empty() => None,
        other => {
            let f = Filter::from_json(other, 0).map_err(CmdError::Params)?;
            check_filter(&f)?;
            Some(f)
        }
    };
    let shown = filter.as_ref().map(Filter::to_json);
    if v.global == Some(true) {
        change_base(s, |base| {
            base.filters = filter;
            Ok(())
        })?;
        return Ok(json!({"filter": shown, "global": true}));
    }
    change_view(s, v.view.as_deref(), |view| {
        view.filters = filter;
        Ok(())
    })?;
    Ok(json!({"filter": shown, "global": false}))
}

/// A formula's or a summary's name: letters, digits, `_`, `-` and spaces.
fn check_name(name: &str) -> Result<(), CmdError> {
    if name.is_empty() || name.len() > MAX_NAME || name.contains(['.', ':', '\n', '"', '\'']) {
        return Err(CmdError::Params(format!("`{name}` can't be a formula's name")));
    }
    Ok(())
}

fn set_formula(s: &mut Session, v: SetFormula) -> CmdResult {
    let name = v.name.trim().to_string();
    check_name(&name)?;
    let formula = v.formula.trim().to_string();
    if !formula.is_empty() {
        let e = bases::expr::parse(&formula).map_err(|m| CmdError::Params(format!("{formula}: {m}")))?;
        // A formula reading itself, through others or not, is refused.
        let b = board(s)?;
        let mut graph: Vec<(String, Vec<String>)> = b
            .base
            .formulas
            .iter()
            .filter(|(k, _)| *k != name)
            .map(|(k, f)| {
                let mut reads = Vec::new();
                if let Ok(e) = bases::expr::parse(f) {
                    e.formulas(&mut reads);
                }
                (k.clone(), reads)
            })
            .collect();
        let mut reads = Vec::new();
        e.formulas(&mut reads);
        let new_name = v.rename.as_deref().map(str::trim).unwrap_or(&name).to_string();
        graph.push((new_name.clone(), reads));
        if cycles(&graph, &new_name) {
            return Err(CmdError::Params(format!("formula `{new_name}` would read itself")));
        }
    }
    let rename = v.rename.as_deref().map(str::trim).filter(|r| !r.is_empty() && *r != name).map(str::to_string);
    if let Some(r) = &rename {
        check_name(r)?;
    }
    let (n, f, r) = (name.clone(), formula.clone(), rename.clone());
    change_base(s, move |base| {
        let at = base.formulas.iter().position(|(k, _)| *k == n);
        match (at, f.is_empty()) {
            (Some(i), true) => {
                base.formulas.remove(i);
                let key = format!("formula.{n}");
                for view in &mut base.views {
                    view.order.retain(|o| *o != key);
                }
            }
            (Some(i), false) => {
                if let Some(slot) = base.formulas.get_mut(i) {
                    slot.1 = f;
                }
            }
            (None, false) => base.formulas.push((n.clone(), f)),
            (None, true) => return Err(CmdError::Failed(format!("there is no formula `{n}`"))),
        }
        if let Some(r) = r {
            if base.formulas.iter().any(|(k, _)| *k == r) {
                return Err(CmdError::Failed(format!("a formula is already named `{r}`")));
            }
            if let Some(slot) = base.formulas.iter_mut().find(|(k, _)| *k == n) {
                slot.0 = r.clone();
            }
            let (old, new) = (format!("formula.{n}"), format!("formula.{r}"));
            for view in &mut base.views {
                for o in &mut view.order {
                    if *o == old {
                        o.clone_from(&new);
                    }
                }
            }
        }
        Ok(())
    })?;
    Ok(json!({"name": rename.unwrap_or(name), "formula": formula}))
}

/// Whether `start` reaches itself through `graph`'s edges.
fn cycles(graph: &[(String, Vec<String>)], start: &str) -> bool {
    let mut stack: Vec<&str> =
        graph.iter().filter(|(k, _)| k == start).flat_map(|(_, r)| r.iter().map(String::as_str)).collect();
    let mut seen: Vec<&str> = Vec::new();
    while let Some(n) = stack.pop() {
        if n == start {
            return true;
        }
        if seen.contains(&n) {
            continue;
        }
        seen.push(n);
        stack.extend(graph.iter().filter(|(k, _)| k == n).flat_map(|(_, r)| r.iter().map(String::as_str)));
    }
    false
}

/// The names a formula can use: the vault's properties, the file's, the base's formulas.
fn names(s: &Session, base: &Base) -> Vec<String> {
    let mut out: Vec<String> = s.graph.properties.keys().map(|k| format!("note.{k}")).collect();
    out.extend(FILE_FIELDS.iter().map(|f| format!("file.{f}")));
    out.extend(base.formulas.iter().map(|(k, _)| format!("formula.{k}")));
    out
}

/// The facts of a file a base can show.
pub const FILE_FIELDS: [&str; 14] = [
    "name",
    "basename",
    "path",
    "folder",
    "ext",
    "size",
    "ctime",
    "mtime",
    "tags",
    "links",
    "embeds",
    "backlinks",
    "properties",
    "file",
];

/// The functions a formula can call, for the editor's suggestions.
pub const FUNCTIONS: [&str; 16] = [
    "if",
    "now",
    "today",
    "date",
    "duration",
    "number",
    "list",
    "link",
    "file",
    "image",
    "icon",
    "html",
    "escapeHTML",
    "max",
    "min",
    "random",
];

/// The vault's files, the base's `this` and the moment of the view.
fn context(s: &Session, base_path: Option<&Path>) -> (bases::files::Files, Option<Arc<str>>, i64) {
    let files = bases::files::gather(s);
    let this = base_path.and_then(|p| bases::vault_path(s, p));
    (files, this, bases::value::now_ms())
}

fn edit_formula(s: &mut Session, v: EditFormula) -> CmdResult {
    formula_check(s, v.view.as_deref(), &v.formula)
}

/// A formula's check for the active base's view (`view`: its name, default the one shown):
/// whether it reads, its value on the first rows, the names and functions it can use. Reads
/// the session only: the window's formula editor calls it as it is typed.
pub fn formula_check(s: &Session, view: Option<&str>, formula: &str) -> CmdResult {
    let b = s.tab.base.as_ref().ok_or_else(|| CmdError::Disabled("no base is open".into()))?;
    let i = view_index(b, view)?;
    let names = names(s, &b.base);
    let parsed = bases::expr::parse(formula);
    let Ok(e) = parsed else {
        return Ok(json!({"ok": false, "error": parsed.err(), "preview": [], "names": names, "functions": FUNCTIONS}));
    };
    let (files, this, now) = context(s, Some(&b.path));
    let results = bases::run(&b.base, i, &files, this.clone(), now, "");
    let formulas = bases::run::formulas(&b.base);
    let preview: Vec<Value> = results
        .rows()
        .take(PREVIEW_ROWS)
        .map(|row| {
            let ctx = bases::eval::Ctx::new(&files, &formulas, Some(Arc::clone(&row.path)), this.clone(), now);
            match ctx.eval(&e) {
                Ok(val) => json!({"path": row.path.as_ref(), "value": val.display()}),
                Err(m) => json!({"path": row.path.as_ref(), "error": m}),
            }
        })
        .collect();
    Ok(json!({"ok": true, "error": null, "preview": preview, "names": names, "functions": FUNCTIONS}))
}

fn set_display_name(s: &mut Session, v: DisplayName) -> CmdResult {
    let key = v.property.trim().to_string();
    if key.is_empty() {
        return Err(CmdError::Params("`property` can't be empty".into()));
    }
    let name: String = v.name.trim().chars().take(MAX_NAME).collect();
    let (k, n) = (key.clone(), name.clone());
    change_base(s, move |base| {
        base.display_names.retain(|(p, _)| *p != k);
        if !n.is_empty() {
            base.display_names.push((k, n));
        }
        Ok(())
    })?;
    Ok(json!({"property": key, "name": name}))
}

fn clean_key(k: &str) -> Result<String, CmdError> {
    let k = k.trim();
    if k.is_empty() || k.len() > MAX_NAME || k.contains('\n') {
        return Err(CmdError::Params(format!("`{k}` isn't a property")));
    }
    Ok(k.to_string())
}

fn set_columns(s: &mut Session, v: SetColumns) -> CmdResult {
    let mut cols: Vec<String> = Vec::new();
    for c in &v.columns {
        let c = clean_key(c)?;
        if !cols.contains(&c) {
            cols.push(c);
        }
    }
    let shown = cols.clone();
    change_view(s, v.view.as_deref(), move |view| {
        view.order = cols;
        Ok(())
    })?;
    Ok(json!({"columns": shown}))
}

fn resize_column(s: &mut Session, v: ResizeColumn) -> CmdResult {
    let key = clean_key(&v.property)?;
    let width = if v.width.is_finite() && v.width > 0.0 { Some(v.width.clamp(40.0, 2000.0).round()) } else { None };
    let k = key.clone();
    change_view(s, v.view.as_deref(), move |view| {
        view.column_size.retain(|(c, _)| *c != k);
        if let Some(w) = width {
            view.column_size.push((k, w));
        }
        Ok(())
    })?;
    Ok(json!({"property": key, "width": width}))
}

fn set_sort(s: &mut Session, v: SetSort) -> CmdResult {
    let mut sort = Vec::new();
    for item in &v.sort {
        let property = item
            .get("property")
            .and_then(Value::as_str)
            .ok_or_else(|| CmdError::Params("a sort has a `property`".into()))?;
        let desc = match item.get("direction").and_then(Value::as_str) {
            None => false,
            Some(d) if d.eq_ignore_ascii_case("asc") => false,
            Some(d) if d.eq_ignore_ascii_case("desc") => true,
            Some(d) => return Err(CmdError::Params(format!("`{d}` isn't a direction (ASC, DESC)"))),
        };
        sort.push(SortBy { property: clean_key(property)?, desc });
    }
    let shown: Vec<Value> = sort
        .iter()
        .map(|s| json!({"property": s.property, "direction": if s.desc { "DESC" } else { "ASC" }}))
        .collect();
    change_view(s, v.view.as_deref(), move |view| {
        view.sort = sort;
        Ok(())
    })?;
    Ok(json!({"sort": shown}))
}

fn set_group(s: &mut Session, v: SetGroup) -> CmdResult {
    let property = v.property.trim().to_string();
    let group = if property.is_empty() {
        None
    } else {
        Some(SortBy { property: clean_key(&property)?, desc: v.direction == Some(Direction::Desc) })
    };
    let changed = group.as_ref().map(|g| g.property.clone());
    change_view(s, v.view.as_deref(), move |view| {
        if view.group_by.as_ref().map(|g| &g.property) != changed.as_ref() {
            view.group_order = None;
        }
        view.group_by = group;
        Ok(())
    })?;
    board(s)?.collapsed.clear();
    Ok(json!({"property": property}))
}

fn set_group_order(s: &mut Session, v: SetGroupOrder) -> CmdResult {
    let order: Vec<String> = v.order.iter().map(|g| g.trim().chars().take(MAX_NAME).collect()).collect();
    let shown = order.clone();
    change_view(s, v.view.as_deref(), move |view| {
        view.group_order = if order.is_empty() { None } else { Some(order) };
        Ok(())
    })?;
    Ok(json!({"order": shown}))
}

fn toggle_group(s: &mut Session, v: ToggleGroup) -> CmdResult {
    let b = board(s)?;
    let folded = if b.collapsed.remove(&v.group) {
        false
    } else {
        b.collapsed.insert(v.group.clone());
        true
    };
    b.bump();
    Ok(json!({"group": v.group, "folded": folded}))
}

fn set_summary(s: &mut Session, v: SetSummary) -> CmdResult {
    let key = clean_key(&v.property)?;
    let summary = v.summary.trim().to_string();
    let builtin = bases::run::SUMMARIES.iter().find(|x| x.eq_ignore_ascii_case(&summary)).map(|x| x.to_string());
    let custom = match (&builtin, &v.formula) {
        (None, Some(f)) if !summary.is_empty() => {
            check_name(&summary)?;
            bases::expr::parse(f).map_err(|m| CmdError::Params(format!("{f}: {m}")))?;
            Some(f.trim().to_string())
        }
        _ => None,
    };
    if builtin.is_none() && custom.is_none() && !summary.is_empty() {
        let known = s.tab.base.as_ref().is_some_and(|b| b.base.summaries.iter().any(|(k, _)| *k == summary));
        if !known {
            return Err(CmdError::Params(format!("`{summary}` isn't a summary (give its `formula` to make one)")));
        }
    }
    let name = builtin.unwrap_or_else(|| summary.clone());
    if let Some(f) = custom {
        let n = name.clone();
        change_base(s, move |base| {
            base.summaries.retain(|(k, _)| *k != n);
            base.summaries.push((n, f));
            Ok(())
        })?;
    }
    let (k, n) = (key.clone(), name.clone());
    change_view(s, v.view.as_deref(), move |view| {
        view.summaries.retain(|(p, _)| *p != k);
        if !n.is_empty() {
            view.summaries.push((k, n));
        }
        Ok(())
    })?;
    Ok(json!({"property": key, "summary": name}))
}

fn set_limit(s: &mut Session, v: SetLimit) -> CmdResult {
    let limit = (v.limit > 0).then(|| usize::try_from(v.limit.min(1_000_000_000)).unwrap_or(usize::MAX));
    change_view(s, v.view.as_deref(), move |view| {
        view.limit = limit;
        Ok(())
    })?;
    Ok(json!({"limit": limit}))
}

/// The nearest a map's zoom goes.
pub const MAX_MAP_ZOOM: f64 = 18.0;

fn card_options(s: &mut Session, v: CardOptions) -> CmdResult {
    if let Some(f) = v.image_fit.as_deref()
        && f != "cover"
        && f != "contain"
    {
        return Err(CmdError::Params("`imageFit` is \"cover\" or \"contain\"".into()));
    }
    if let Some(h) = v.row_height.as_deref()
        && !["short", "medium", "tall", "extra-tall"].contains(&h)
    {
        return Err(CmdError::Params("`rowHeight` is short, medium, tall or extra-tall".into()));
    }
    let image = match v.image.as_deref().map(str::trim) {
        Some("") => Some(None),
        Some(k) => Some(Some(clean_key(k)?)),
        None => None,
    };
    let coordinates = match v.coordinates.as_deref().map(str::trim) {
        Some("") => Some(None),
        Some(k) => Some(Some(clean_key(k)?)),
        None => None,
    };
    let center = match v.center.as_deref() {
        None => None,
        Some([]) => Some(None),
        Some([lat, lng]) => Some(Some(crate::bases::value::checked_place(*lat, *lng).ok_or_else(|| {
            CmdError::Params("`center` is a latitude (-90 to 90) and a longitude (-180 to 180)".into())
        })?)),
        Some(_) => return Err(CmdError::Params("`center` is [latitude, longitude]".into())),
    };
    let v2 = v.clone();
    change_view(s, v.view.as_deref(), move |view| {
        if let Some(i) = image {
            view.image = i;
        }
        if let Some(c) = v2.card_size.filter(|c| c.is_finite()) {
            view.card_size = Some(c.clamp(100.0, 800.0));
        }
        if let Some(f) = v2.image_fit {
            view.image_fit = Some(f);
        }
        if let Some(r) = v2.image_aspect_ratio.filter(|r| r.is_finite()) {
            view.image_aspect_ratio = Some((r.clamp(0.25, 4.0) * 100.0).round() / 100.0);
        }
        if let Some(h) = v2.row_height {
            view.row_height = Some(h);
        }
        if let Some(c) = coordinates {
            view.coordinates = c;
        }
        if let Some(c) = center {
            view.center = c;
        }
        if let Some(z) = v2.default_zoom.filter(|z| z.is_finite()) {
            view.default_zoom = Some(z.clamp(0.0, MAX_MAP_ZOOM).round());
        }
        Ok(())
    })
}

fn search(s: &mut Session, v: Search) -> CmdResult {
    let b = board(s)?;
    b.search = v.text.chars().take(MAX_NAME).collect();
    b.cursor = None;
    b.anchor = None;
    b.bump();
    Ok(json!({"search": b.search}))
}

/// Edit one cell; the note's text before and after for the undo step (`None`: a file renamed,
/// which the base's undo doesn't take back).
fn write_cell(
    s: &mut Session,
    path: &str,
    property: &str,
    value: Option<PropValue>,
) -> Result<Option<(PathBuf, String, String)>, CmdError> {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let vp = pyrite_model::VaultPath::new(path)?;
    let file = root.join(vp.as_str());
    match Prop::of(property) {
        Prop::Note(key) => {
            if !vp.is_markdown() {
                return Err(CmdError::Failed(format!("{path} isn't a note: it has no properties")));
            }
            if key.is_empty() || key.contains([':', '\n']) {
                return Err(CmdError::Params(format!("`{key}` can't be a property's name")));
            }
            let (before, after) = bases::write_property(s, &file, &key, value)?;
            Ok((before != after).then_some((file, before, after)))
        }
        Prop::File(f) if f == "name" || f == "basename" => {
            let wanted = value.map(|v| v.text()).unwrap_or_default();
            let wanted = wanted.trim();
            if wanted.is_empty() {
                return Err(CmdError::Params("a file's name can't be empty".into()));
            }
            let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("");
            let name =
                if f == "basename" || !wanted.contains('.') { format!("{wanted}.{ext}") } else { wanted.to_string() };
            let to = file.with_file_name(name.trim_end_matches('.'));
            s.run("file.rename", &json!({"from": file.display().to_string(), "to": to.display().to_string()}))?;
            Ok(None)
        }
        Prop::File(f) => Err(CmdError::Failed(format!("file.{f} can't be edited"))),
        Prop::Formula(f) => Err(CmdError::Failed(format!("formula.{f} is computed: it can't be edited"))),
    }
}

fn edit_cell(s: &mut Session, v: EditCell) -> CmdResult {
    let key = Prop::of(&v.property);
    let value = if v.remove == Some(true) {
        None
    } else if let Some(items) = &v.items {
        Some(PropValue::List(items.iter().map(|i| i.trim().to_string()).filter(|i| !i.is_empty()).collect()))
    } else {
        let text = v.value.clone().unwrap_or_default();
        if text.len() > 8192 {
            return Err(CmdError::Params("a value is at most 8192 bytes".into()));
        }
        let old = match &key {
            Prop::Note(k) => s.vault_root.clone().and_then(|r| {
                let vp = pyrite_model::VaultPath::new(&v.path).ok()?;
                let file = r.join(vp.as_str());
                let note = crate::vault::note_path(s, &file)?;
                s.graph.values_of(&note)?.get(k).cloned()
            }),
            _ => None,
        };
        let name = match &key {
            Prop::Note(k) => k.clone(),
            _ => String::new(),
        };
        Some(bases::prop_value(s, &name, &text, old.as_ref()))
    };
    let shown = value.as_ref().map(PropValue::text);
    let changed = write_cell(s, &v.path, &v.property, value)?;
    if let (Some(change), Some(b)) = (changed, s.tab.base.as_mut()) {
        b.record(Step { base: None, files: vec![change] });
    } else if let Some(b) = s.tab.base.as_mut() {
        b.bump();
    }
    Ok(json!({"path": v.path, "property": v.property, "value": shown}))
}

/// The properties a new item takes from simple filters (`status == "todo"`, `file.hasTag("x")`),
/// and the folder one asks for (`file.inFolder("Books")`).
fn implied(filters: &[&Filter]) -> (Vec<(String, PropValue)>, Vec<String>, Option<String>) {
    let mut props = Vec::new();
    let mut tags = Vec::new();
    let mut folder = None;
    let mut stack: Vec<&Filter> = filters.to_vec();
    while let Some(f) = stack.pop() {
        match f {
            Filter::And(l) => stack.extend(l.iter()),
            Filter::Expr(e) => {
                let Ok(parsed) = bases::expr::parse(e) else { continue };
                implied_expr(&parsed, &mut props, &mut tags, &mut folder);
            }
            Filter::Or(_) | Filter::Not(_) => {}
        }
    }
    (props, tags, folder)
}

/// [`implied`] for one expression: `a && b` gives both.
fn implied_expr(
    e: &bases::expr::Expr,
    props: &mut Vec<(String, PropValue)>,
    tags: &mut Vec<String>,
    folder: &mut Option<String>,
) {
    use bases::expr::{BinOp, Expr};
    match e {
        Expr::Binary(BinOp::And, a, b) => {
            implied_expr(a, props, tags, folder);
            implied_expr(b, props, tags, folder);
        }
        Expr::Binary(BinOp::Eq, a, b) => {
            let key = match a.as_ref() {
                Expr::Name(n) if !["file", "this", "formula", "note"].contains(&n.as_str()) => Some(n.clone()),
                Expr::Field(t, n) if matches!(t.as_ref(), Expr::Name(x) if x == "note") => Some(n.clone()),
                _ => None,
            };
            if let (Some(k), Expr::Lit(v)) = (key, b.as_ref())
                && !matches!(v, bases::value::Value::Null)
            {
                props.push((k, PropValue::Text(v.display())));
            }
        }
        Expr::Method(t, m, args) if matches!(t.as_ref(), Expr::Name(x) if x == "file") => {
            let lits = || args.iter().filter_map(|a| if let Expr::Lit(v) = a { Some(v.display()) } else { None });
            match m.as_str() {
                "hasTag" => tags.extend(lits().map(|t| t.trim_start_matches('#').to_string())),
                "inFolder" => *folder = folder.take().or_else(|| lits().next()),
                _ => {}
            }
        }
        _ => {}
    }
}

fn add_item(s: &mut Session, v: AddItem) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let b = s.tab.base.as_ref().ok_or_else(|| CmdError::Disabled("no base is open".into()))?;
    let i = view_index(b, v.view.as_deref())?;
    let filters: Vec<&Filter> =
        b.base.filters.iter().chain(b.base.views.get(i).and_then(|x| x.filters.as_ref())).collect();
    let (props, tags, wanted_folder) = implied(&filters);
    let default = crate::cmd::links::new_note_folder(s);
    let folder = v.folder.clone().or(wanted_folder).unwrap_or(default);
    let folder = folder.trim_matches('/');
    let dir = if folder.is_empty() { root.clone() } else { root.join(pyrite_model::VaultPath::new(folder)?.as_str()) };
    let name =
        crate::appearance::file_name(v.name.as_deref().unwrap_or(pyrite_i18n::tr(crate::options::DEFAULT_NOTE_NAME)));
    let name = name.strip_suffix(".md").unwrap_or(&name).to_string();
    io::ensure_folder(&s.access, &dir)?;
    let path = io::free_name(&dir, &name, "md");
    let mut doc = pyrite_model::Document::new();
    for (k, val) in props {
        doc.frontmatter.insert(k, val);
    }
    if !tags.is_empty() {
        doc.frontmatter.insert("tags".into(), PropValue::List(tags));
    }
    io::save_path(&s.access, &path, &doc)?;
    let text = io::read_text(&s.access, &path, pyrite_model::MAX_DOC_BYTES)?;
    bases::reindexed(s, &path, &text);
    s.files_version = s.files_version.wrapping_add(1);
    if let Some(b) = s.tab.base.as_mut() {
        b.bump();
    }
    let rel = io::vault_relative(&root, &path);
    Ok(json!({"created": rel, "properties": doc.frontmatter}))
}

/// The active base's view shown, run.
fn results(s: &Session) -> Result<(bases::Results, bases::files::Files), CmdError> {
    let b = s.tab.base.as_ref().ok_or_else(|| CmdError::Disabled("no base is open".into()))?;
    let (files, this, now) = context(s, Some(&b.path));
    let mut r = bases::run(&b.base, b.view, &files, this, now, &b.search);
    for g in &mut r.groups {
        if b.collapsed.contains(&g.label) {
            g.rows.clear();
        }
    }
    Ok((r, files))
}

fn select(s: &mut Session, v: Select) -> CmdResult {
    let (r, _) = results(s)?;
    let (rows, cols) = (r.shown(), r.columns.len());
    let b = board(s)?;
    if v.clear == Some(true) || rows == 0 || cols == 0 {
        b.cursor = None;
        b.anchor = None;
        b.bump();
        return Ok(json!({"cursor": null}));
    }
    let last = CellPos { row: rows - 1, col: cols - 1 };
    let from = b.cursor.unwrap_or_default();
    let clamp = |p: CellPos| CellPos { row: p.row.min(last.row), col: p.col.min(last.col) };
    let mut to = from;
    if let Some(row) = v.row {
        to.row = usize::try_from(row).unwrap_or(usize::MAX);
    }
    if let Some(col) = v.col {
        to.col = usize::try_from(col).unwrap_or(usize::MAX);
    }
    if b.cursor.is_some() || v.r#move.is_none() {
        to = match v.r#move {
            Some(Move::Up) => CellPos { row: to.row.saturating_sub(1), ..to },
            Some(Move::Down) => CellPos { row: to.row.saturating_add(1), ..to },
            Some(Move::Left) => CellPos { col: to.col.saturating_sub(1), ..to },
            Some(Move::Right) => CellPos { col: to.col.saturating_add(1), ..to },
            Some(Move::Home) => CellPos { col: 0, ..to },
            Some(Move::End) => CellPos { col: last.col, ..to },
            Some(Move::Top) => CellPos { row: 0, ..to },
            Some(Move::Bottom) => CellPos { row: last.row, ..to },
            None => to,
        };
    }
    let to = clamp(to);
    if v.extend == Some(true) {
        b.anchor = Some(b.anchor.or(b.cursor).unwrap_or(to));
    } else {
        b.anchor = Some(to);
    }
    b.cursor = Some(to);
    b.bump();
    let path = r.rows().nth(to.row).map(|row| row.path.to_string());
    let column = r.columns.get(to.col).map(|c| c.key.clone());
    Ok(
        json!({"cursor": {"row": to.row, "col": to.col}, "anchor": b.anchor.map(|a| json!({"row": a.row, "col": a.col})), "path": path, "property": column}),
    )
}

/// The selected range: rows and columns, inclusive.
fn range(b: &BaseView) -> Option<(std::ops::RangeInclusive<usize>, std::ops::RangeInclusive<usize>)> {
    let c = b.cursor?;
    let a = b.anchor.unwrap_or(c);
    Some((a.row.min(c.row)..=a.row.max(c.row), a.col.min(c.col)..=a.col.max(c.col)))
}

fn copy_cells(s: &mut Session, _: NoParams) -> CmdResult {
    let (r, _) = results(s)?;
    let b = s.tab.base.as_ref().ok_or_else(|| CmdError::Disabled("no base is open".into()))?;
    let (rows, cols) = range(b).ok_or_else(|| CmdError::Disabled("no cell is selected".into()))?;
    let mut lines = Vec::new();
    let mut count = 0usize;
    for row in r.rows().skip(*rows.start()).take(rows.end() - rows.start() + 1) {
        let cells: Vec<String> = cols
            .clone()
            .map(|c| {
                row.cells
                    .get(c)
                    .and_then(|x| x.as_ref().ok())
                    .map(|v| v.display().replace(['\t', '\n'], " "))
                    .unwrap_or_default()
            })
            .collect();
        count += cells.len();
        if count > MAX_CELLS {
            return Err(CmdError::Failed(format!("at most {MAX_CELLS} cells are copied at once")));
        }
        lines.push(cells.join("\t"));
    }
    let text = lines.join("\n");
    s.clipboard.clone_from(&text);
    Ok(json!({"text": text, "cells": count}))
}

fn paste_cells(s: &mut Session, v: Paste) -> CmdResult {
    let text = v.text.unwrap_or_else(|| s.clipboard.clone());
    let grid: Vec<Vec<String>> = text.lines().map(|l| l.split('\t').map(str::to_string).collect()).collect();
    if grid.iter().map(Vec::len).sum::<usize>() > MAX_CELLS {
        return Err(CmdError::Failed(format!("at most {MAX_CELLS} cells are pasted at once")));
    }
    let (r, _) = results(s)?;
    let b = s.tab.base.as_ref().ok_or_else(|| CmdError::Disabled("no base is open".into()))?;
    let (rows, cols) = range(b).ok_or_else(|| CmdError::Disabled("no cell is selected".into()))?;
    let (row0, col0) = (*rows.start(), *cols.start());
    // One value pasted over a range fills it.
    let fill = grid.len() == 1 && grid.first().is_some_and(|g| g.len() == 1);
    let mut targets: Vec<(String, String, String)> = Vec::new();
    let all: Vec<&bases::run::Row> = r.rows().collect();
    let (h, w) = if fill {
        (rows.end() - row0 + 1, cols.end() - col0 + 1)
    } else {
        (grid.len(), grid.iter().map(Vec::len).max().unwrap_or(0))
    };
    for i in 0..h {
        for j in 0..w {
            let value = if fill { grid.first().and_then(|g| g.first()) } else { grid.get(i).and_then(|g| g.get(j)) };
            let (Some(value), Some(row), Some(col)) = (value, all.get(row0 + i), r.columns.get(col0 + j)) else {
                continue;
            };
            if matches!(col.prop, Prop::Note(_)) {
                targets.push((row.path.to_string(), col.key.clone(), value.clone()));
            }
        }
    }
    let mut files = Vec::new();
    let mut written = 0usize;
    for (path, key, value) in targets {
        let name = match Prop::of(&key) {
            Prop::Note(k) => k,
            _ => continue,
        };
        let v = bases::prop_value(s, &name, &value, None);
        if let Some(change) = write_cell(s, &path, &key, Some(v))? {
            // A note written twice keeps its first text before and its last after.
            match files.iter_mut().find(|(f, _, _): &&mut (PathBuf, String, String)| *f == change.0) {
                Some(slot) => slot.2 = change.2,
                None => files.push(change),
            }
        }
        written += 1;
    }
    if let Some(b) = s.tab.base.as_mut() {
        if files.is_empty() { b.bump() } else { b.record(Step { base: None, files }) }
    }
    Ok(json!({"cells": written}))
}

fn undo(s: &mut Session, _: NoParams) -> CmdResult {
    Ok(json!({"undone": bases::step(s, true)?}))
}

fn redo(s: &mut Session, _: NoParams) -> CmdResult {
    Ok(json!({"redone": bases::step(s, false)?}))
}

fn export_csv(s: &mut Session, v: ExportCsv) -> CmdResult {
    let b = s.tab.base.as_ref().ok_or_else(|| CmdError::Disabled("no base is open".into()))?;
    let i = view_index(b, v.view.as_deref())?;
    let (base, base_path, search) = (b.base.clone(), b.path.clone(), b.search.clone());
    let (files, this, now) = context(s, Some(&base_path));
    let r = bases::run(&base, i, &files, this, now, &search);
    let path = match v.path.as_deref() {
        Some(p) => crate::cmd::file::resolve_path(s, p),
        None => {
            let stem = base_path.file_stem().and_then(|x| x.to_str()).unwrap_or("Base");
            let view = base.views.get(i).map(|x| crate::appearance::file_name(&x.name)).unwrap_or_default();
            let dir = base_path.parent().map(Path::to_path_buf).unwrap_or_default();
            io::free_name(&dir, &format!("{stem} - {view}"), "csv")
        }
    };
    let written = io::write_text(&s.access, &path, &bases::run::to_csv(&r))?;
    s.files_version = s.files_version.wrapping_add(1);
    let rel = s.vault_root.as_ref().and_then(|root| io::vault_relative(root, &written));
    Ok(json!({"path": rel.unwrap_or_else(|| written.display().to_string()), "rows": r.shown()}))
}

fn copy_results(s: &mut Session, _: NoParams) -> CmdResult {
    let (r, _) = results(s)?;
    let text = bases::run::to_markdown(&r);
    s.clipboard.clone_from(&text);
    Ok(json!({"text": text, "rows": r.shown()}))
}

fn query(s: &mut Session, v: Query) -> CmdResult {
    let (base, path) = match (&v.source, &v.path) {
        (Some(src), _) => (Base::parse(src).map_err(CmdError::Params)?, None),
        (None, Some(p)) => {
            let file = base_file(s, p)?;
            let opened = BaseView::open(&s.access, &file)?;
            if let Some(e) = opened.error {
                return Err(CmdError::Failed(e));
            }
            (opened.base, Some(opened.path))
        }
        (None, None) => {
            let b = s
                .tab
                .base
                .as_ref()
                .ok_or_else(|| CmdError::Params("give `path` or `source`, or open a base".into()))?;
            (b.base.clone(), Some(b.path.clone()))
        }
    };
    let view = match v.view.as_deref() {
        Some(n) => base
            .views
            .iter()
            .position(|x| x.name == n)
            .ok_or_else(|| CmdError::Params(format!("the base has no view `{n}`")))?,
        None if v.path.is_none() && v.source.is_none() => s.tab.base.as_ref().map_or(0, |b| b.view),
        None => 0,
    };
    let (files, this, now) = context(s, path.as_deref());
    let this = match v.this.as_deref() {
        Some(t) => files.resolve(t, "").or(Some(Arc::from(t))),
        None => this,
    };
    // The active tab's base is queried with its search, unless another is given.
    let tab_search =
        if v.path.is_none() && v.source.is_none() { s.tab.base.as_ref().map(|b| b.search.clone()) } else { None };
    let search = v.search.or(tab_search).unwrap_or_default();
    let r = bases::run(&base, view, &files, this, now, &search);
    Ok(bases::run::to_json(&base, &r))
}

/// What a base embedded in a note (`![[x.base#View]]`, a ```base block) or shown on a canvas
/// card shows: its view run, `this` being the note. The window lays it out.
pub fn embedded(s: &Session, base: &Base, view: Option<&str>, this: Option<&Path>) -> bases::Results {
    let (files, this, now) = context(s, this);
    bases::run(base, base.view_index(view), &files, this, now, "")
}

/// The active tab's base, run for the window (its folded groups emptied), with the vault's
/// files it read.
pub fn shown(s: &Session) -> Option<(bases::Results, bases::files::Files)> {
    results(s).ok()
}
