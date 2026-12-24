//! Tables, edited as tables (owner's request, 2026-11-03: in Live Preview a table is always
//! shown rendered and used like a word processor's): move from cell to cell (Tab, Shift+Tab,
//! Enter), step over the pipes with the arrows, add and remove rows and columns, insert a
//! table. Every command works on the GFM source ([`pyrite_render::table`]): a row is still
//! one block, and a command rewrites only the rows it changes (a column's commands rewrite
//! every row of the table, in the `| a | b |` form).

use crate::shows::{Dialog, Shows};
use std::ops::Range;

use pyrite_model::Pos;
use pyrite_render::table::{self, Role, Table};
use serde_json::json;

use crate::params::NoParams;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// Most rows and columns `table.insert` makes.
const MAX_INSERT: usize = 64;

params! {
    pub struct Delete {
        /// A word at a time (Mod+Backspace, Mod+Delete), still inside the cell.
        word: Option<bool> = false,
    }
}

params! {
    pub struct AtEnd {
        /// Any line of the table (default: the caret's).
        block: Option<usize>,
    }
}

crate::choice! {
    pub enum AlignName {
        /// `:---`
        Left = "left",
        /// `:---:`
        Center = "center",
        /// `---:`
        Right = "right",
        /// `---` (the reader's default)
        None = "none",
    }
}

params! {
    pub struct AlignColumn {
        align: AlignName,
    }
}

params! {
    pub struct Insert {
        /// Body rows (default 2).
        rows: Option<usize> = 2,
        /// Columns (default 2).
        columns: Option<usize> = 2,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    let in_table = |s: &Session| if at(s).is_some() { None } else { Some("the caret is not in a table") };
    vec![
        CommandSpec::new("table.nextCell", "Next Cell", "Editor › Table", next_cell)
            .note("the cell after the caret's, its text selected; at the last one, a new row")
            .when(in_table),
        CommandSpec::new("table.prevCell", "Previous Cell", "Editor › Table", prev_cell).when(in_table),
        CommandSpec::new("table.nextRow", "Next Row", "Editor › Table", next_row)
            .note("the same column one row down; at the last row, a new row")
            .when(in_table),
        CommandSpec::new("table.caretLeft", "Move Left in Table", "Editor › Table", caret_left)
            .note("at a cell's start: the end of the cell before (the pipes are stepped over)")
            .when(in_table)
            .keeps_document(),
        CommandSpec::new("table.caretRight", "Move Right in Table", "Editor › Table", caret_right)
            .note("at a cell's end: the start of the cell after")
            .when(in_table)
            .keeps_document(),
        CommandSpec::new("table.deleteBackward", "Delete Backward in Cell", "Editor › Table", delete_backward)
            .note("Backspace in a table shown as one: at the cell's start it does nothing, so the pipes stay")
            .when(in_table),
        CommandSpec::new("table.deleteForward", "Delete Forward in Cell", "Editor › Table", delete_forward)
            .note("Delete in a table shown as one: at the cell's end it does nothing")
            .when(in_table),
        CommandSpec::new("table.insertRowBelow", "Insert Row Below", "Editor › Table", row_below)
            .key("Alt+Enter")
            .when(in_table),
        CommandSpec::new("table.insertRowAbove", "Insert Row Above", "Editor › Table", row_above).when(in_table),
        CommandSpec::new("table.deleteRow", "Delete Row", "Editor › Table", delete_row).when(in_table),
        CommandSpec::new("table.insertColumnRight", "Insert Column Right", "Editor › Table", column_right)
            .key("Alt+Shift+Enter")
            .when(in_table),
        CommandSpec::new("table.insertColumnLeft", "Insert Column Left", "Editor › Table", column_left).when(in_table),
        CommandSpec::new("table.deleteColumn", "Delete Column", "Editor › Table", delete_column).when(in_table),
        CommandSpec::new("table.duplicateRow", "Duplicate Row", "Editor › Table", duplicate_row)
            .note("a copy under the caret's row, the caret in it; not the header")
            .when(in_table),
        CommandSpec::new("table.duplicateColumn", "Duplicate Column", "Editor › Table", duplicate_column)
            .note("a copy right of the caret's column, its alignment too, the caret in it")
            .when(in_table),
        CommandSpec::new("table.moveRowUp", "Move Row Up", "Editor › Table", row_up).when(|s| body_row(s, true).err()),
        CommandSpec::new("table.moveRowDown", "Move Row Down", "Editor › Table", row_down)
            .when(|s| body_row(s, false).err()),
        CommandSpec::new("table.moveColumnLeft", "Move Column Left", "Editor › Table", column_move_left)
            .when(|s| column_neighbour(s, false).err()),
        CommandSpec::new("table.moveColumnRight", "Move Column Right", "Editor › Table", column_move_right)
            .when(|s| column_neighbour(s, true).err()),
        CommandSpec::new("table.alignColumn", "Align Column", "Editor › Table", align_column)
            .note("the delimiter row's colons")
            .example(r#"{"align": "center"}"#)
            .when(in_table),
        CommandSpec::new("table.addRow", "Add Row at End", "Editor › Table", add_row_at_end)
            .note("the table's `+` under its last row")
            .example(r#"{"block": 4}"#),
        CommandSpec::new("table.addColumn", "Add Column at End", "Editor › Table", add_column_at_end)
            .note("the table's `+` at its right")
            .example(r#"{"block": 4}"#),
        CommandSpec::new("table.delete", "Delete Table", "Editor › Table", delete_table).when(in_table),
        CommandSpec::new("table.insert", "Insert Table", "Editor › Table", insert)
            .shows(Shows::Asks(&["rows", "columns"], Dialog::TableSize))
            .note("after the caret's line, the caret in its first cell; the window asks for the size on a grid")
            .key("Mod+Alt+T")
            .example(r#"{"rows": 2, "columns": 3}"#),
    ]
}

/// Where the caret is in a table: the table, the row's block, the cell's index.
struct At {
    table: Table,
    row: usize,
    cell: usize,
}

/// The cell holding `off` in a row's text: the one whose room ([`table::rooms`]) it is in, up to
/// the pipe after it (a space typed after a cell's text stays in that cell; the pipe before a
/// cell belongs to it).
fn cell_of(text: &str, off: usize) -> Option<usize> {
    let rooms = table::rooms(text);
    let last = rooms.len().checked_sub(1)?;
    Some(rooms.iter().position(|r| off <= r.end).unwrap_or(last))
}

/// The table cell the caret is in (not on a delimiter row).
fn at(s: &Session) -> Option<At> {
    let pos = s.tab.sel.focus;
    let t = table::table_at(&s.tab.doc, pos.block)?;
    if t.role(pos.block) == Some(Role::Delimiter) {
        return None;
    }
    let text = &s.tab.doc.block(pos.block)?.text;
    let cell = cell_of(text, pos.off)?;
    Some(At { table: t, row: pos.block, cell })
}

/// The rows a caret goes through: the header, then the body (the delimiter is skipped).
fn rows(t: &Table) -> Vec<usize> {
    std::iter::once(t.blocks.start).chain(t.blocks.start.saturating_add(2)..t.blocks.end).collect()
}

fn cells_of(s: &Session, row: usize) -> Vec<Range<usize>> {
    s.tab.doc.block(row).map(|b| table::cells(&b.text)).unwrap_or_default()
}

/// Where the caret goes in a cell: its text's end (`end`) or start; in an empty cell, after
/// the pipe's space.
fn cell_pos(s: &Session, row: usize, cell: usize, end: bool) -> Option<Pos> {
    let text = &s.tab.doc.block(row)?.text;
    let r = table::cells(text).get(cell)?.clone();
    if r.is_empty() {
        let pipe = text.get(..r.start)?.rfind('|').map_or(0, |p| p.saturating_add(1));
        let after_space = if text.get(pipe..pipe.saturating_add(1)) == Some(" ") { pipe + 1 } else { pipe };
        return Some(Pos::new(row, after_space.min(r.start)));
    }
    Some(Pos::new(row, if end { r.end } else { r.start }))
}

/// Select a cell's text, the caret at its end (Tab and Shift+Tab, as a word processor's or a
/// spreadsheet's: typing replaces it; owner's request, 2026-12-02); in an empty cell, the caret.
fn select(s: &mut Session, row: usize, cell: usize) -> CmdResult {
    let start = cell_pos(s, row, cell, false).ok_or_else(|| CmdError::Failed("no such cell".into()))?;
    let end = cell_pos(s, row, cell, true).unwrap_or(start);
    s.tab.sel = crate::Selection { anchor: start, focus: end };
    Ok(json!({"row": row, "cell": cell, "caret": end}))
}

fn go(s: &mut Session, row: usize, cell: usize, end: bool) -> CmdResult {
    let p = cell_pos(s, row, cell, end).ok_or_else(|| CmdError::Failed("no such cell".into()))?;
    s.tab.sel = crate::Selection::caret(p);
    Ok(json!({"row": row, "cell": cell, "caret": p}))
}

/// A row of `n` empty cells.
fn empty_row(n: usize) -> String {
    format!("|{}", "  |".repeat(n.max(1)))
}

/// A row rewritten from its cells' texts.
fn row_text(cells: &[String]) -> String {
    format!("| {} |", cells.join(" | "))
}

fn replace_row(s: &mut Session, row: usize, text: String) -> Result<(), CmdError> {
    s.tab.doc.update_blocks(Pos::new(row, 0), Pos::new(row, 0), |b| b.text = text.clone())?;
    Ok(())
}

/// Insert a row of empty cells after block `after`; its block.
fn add_row(s: &mut Session, after: usize, columns: usize) -> Result<usize, CmdError> {
    let len = s.tab.doc.block(after).map_or(0, |b| b.text.len());
    s.tab.doc.insert_text(Pos::new(after, len), &format!("\n{}", empty_row(columns)))?;
    Ok(after.saturating_add(1))
}

/// Give a row that has fewer cells than its table's columns the missing ones, empty, at its end
/// (a row typed by hand, `| 1 |` under three columns).
fn fill_row(s: &mut Session, row: usize, columns: usize) -> Result<(), CmdError> {
    let Some(text) = s.tab.doc.block(row).map(|b| b.text.trim_end().to_string()) else { return Ok(()) };
    let missing = columns.saturating_sub(table::cells(&text).len());
    if missing == 0 {
        return Ok(());
    }
    let close = if text.ends_with('|') { "" } else { " |" };
    replace_row(s, row, format!("{text}{close}{}", "  |".repeat(missing)))
}

fn next_cell(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    let n = a.table.aligns.len();
    if a.cell.saturating_add(1) < n {
        fill_row(s, a.row, n)?;
        return select(s, a.row, a.cell + 1);
    }
    let rows = rows(&a.table);
    let next = rows.iter().position(|r| *r == a.row).and_then(|i| rows.get(i.saturating_add(1)).copied());
    let row = match next {
        Some(r) => r,
        None => add_row(s, a.row, n)?,
    };
    select(s, row, 0)
}

fn prev_cell(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    if a.cell > 0 {
        return select(s, a.row, a.cell - 1);
    }
    let rows = rows(&a.table);
    let prev = rows.iter().position(|r| *r == a.row).and_then(|i| i.checked_sub(1)).and_then(|i| rows.get(i));
    match prev.copied() {
        Some(r) => {
            let last = cells_of(s, r).len().saturating_sub(1);
            select(s, r, last)
        }
        None => select(s, a.row, 0),
    }
}

fn next_row(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    let rows = rows(&a.table);
    let next = rows.iter().position(|r| *r == a.row).and_then(|i| rows.get(i.saturating_add(1)).copied());
    let row = match next {
        Some(r) => r,
        None => add_row(s, a.row, a.table.aligns.len())?,
    };
    // The same column in a row that lacks it: the row gets its missing cells.
    if a.cell < a.table.aligns.len() {
        fill_row(s, row, a.cell.saturating_add(1))?;
    }
    let cell = a.cell.min(cells_of(s, row).len().saturating_sub(1));
    go(s, row, cell, true)
}

/// Left and Right step over the syntax between cells: at a cell's text start, Left goes to
/// the end of the cell before; at its end, Right goes to the start of the cell after (the row
/// after's first cell, at the row's end). Elsewhere they move by a character.
fn caret_left(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    let start = cell_pos(s, a.row, a.cell, false).map_or(0, |p| p.off);
    if s.tab.sel.focus.off > start {
        return s.run("caret.left", &json!({}));
    }
    if a.cell > 0 {
        return go(s, a.row, a.cell - 1, true);
    }
    let rows = rows(&a.table);
    match rows.iter().position(|r| *r == a.row).and_then(|i| i.checked_sub(1)).and_then(|i| rows.get(i)).copied() {
        Some(r) => {
            let last = cells_of(s, r).len().saturating_sub(1);
            go(s, r, last, true)
        }
        // The table's first cell: out of the table, to the line before's end.
        None => leave(s, Pos::new(a.row, 0), "caret.left"),
    }
}

fn caret_right(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    let end = cells_of(s, a.row).get(a.cell).map_or(0, |c| c.end);
    if s.tab.sel.focus.off < end {
        return s.run("caret.right", &json!({}));
    }
    let n = cells_of(s, a.row).len();
    if a.cell.saturating_add(1) < n {
        return go(s, a.row, a.cell + 1, false);
    }
    let rows = rows(&a.table);
    match rows.iter().position(|r| *r == a.row).and_then(|i| rows.get(i.saturating_add(1)).copied()) {
        Some(r) => go(s, r, 0, false),
        // The table's last cell: out of the table, to the line after's start (the caret used to
        // stay there).
        None => {
            let len = s.tab.doc.block(a.row).map_or(0, |b| b.text.len());
            leave(s, Pos::new(a.row, len), "caret.right")
        }
    }
}

/// Out of the table by one step of `caret` from `edge`, the row's start or end; at the note's
/// start or end the caret stays in its cell.
fn leave(s: &mut Session, edge: Pos, caret: &str) -> CmdResult {
    let back = s.tab.sel;
    s.tab.sel = crate::Selection::caret(edge);
    let r = s.run(caret, &json!({}))?;
    if s.tab.sel.focus.block == edge.block {
        s.tab.sel = back;
    }
    Ok(r)
}

fn row_below(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    // Under the header, the new row goes under the delimiter.
    let after = if a.row == a.table.blocks.start { a.row.saturating_add(1) } else { a.row };
    let row = add_row(s, after, a.table.aligns.len())?;
    go(s, row, a.cell, true)
}

fn row_above(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    if a.row == a.table.blocks.start {
        return Err(CmdError::Disabled("the header is the first row".into()));
    }
    let row = add_row(s, a.row.saturating_sub(1), a.table.aligns.len())?;
    go(s, row, a.cell, true)
}

fn delete_row(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    if a.row == a.table.blocks.start {
        return Err(CmdError::Disabled("the header row can't be deleted (delete the table's lines instead)".into()));
    }
    let prev = a.row.saturating_sub(1);
    let prev_len = s.tab.doc.block(prev).map_or(0, |b| b.text.len());
    let len = s.tab.doc.block(a.row).map_or(0, |b| b.text.len());
    s.tab.doc.delete_range(Pos::new(prev, prev_len), Pos::new(a.row, len))?;
    // The caret goes to the row that took its place, else the one above (the header above the
    // delimiter).
    let end = a.table.blocks.end.saturating_sub(1);
    let delimiter = a.table.blocks.start.saturating_add(1);
    let to = if a.row < end {
        a.row
    } else if prev == delimiter {
        a.table.blocks.start
    } else {
        prev
    };
    let cell = a.cell.min(cells_of(s, to).len().saturating_sub(1));
    go(s, to, cell, true)
}

/// Rewrite every row of the table with `f` on its cells' texts (the delimiter's too).
fn edit_columns(s: &mut Session, t: &Table, f: impl Fn(&mut Vec<String>, bool)) -> Result<(), CmdError> {
    for row in t.blocks.clone() {
        let Some(text) = s.tab.doc.block(row).map(|b| b.text.clone()) else { continue };
        let mut cells: Vec<String> =
            table::cells(&text).into_iter().map(|r| text.get(r).unwrap_or("").to_string()).collect();
        f(&mut cells, t.role(row) == Some(Role::Delimiter));
        replace_row(s, row, row_text(&cells))?;
    }
    Ok(())
}

fn add_column(s: &mut Session, right: bool) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    if a.table.aligns.len() >= table::MAX_COLUMNS {
        return Err(CmdError::Failed(format!("a table has at most {} columns", table::MAX_COLUMNS)));
    }
    let k = if right { a.cell.saturating_add(1) } else { a.cell };
    edit_columns(s, &a.table, |cells, delimiter| {
        let at = k.min(cells.len());
        cells.insert(at, if delimiter { "---".into() } else { String::new() });
    })?;
    go(s, a.row, k, true)
}

fn column_right(s: &mut Session, _: NoParams) -> CmdResult {
    add_column(s, true)
}

fn column_left(s: &mut Session, _: NoParams) -> CmdResult {
    add_column(s, false)
}

fn delete_column(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    if a.table.aligns.len() <= 1 {
        return Err(CmdError::Disabled("a table keeps one column at least".into()));
    }
    edit_columns(s, &a.table, |cells, _| {
        if a.cell < cells.len() {
            cells.remove(a.cell);
        }
    })?;
    go(s, a.row, a.cell.min(a.table.aligns.len().saturating_sub(2)), true)
}

/// How far into its cell the caret is, so that it lands as far into the copy.
fn offset_in_cell(s: &Session, a: &At) -> usize {
    let start = cells_of(s, a.row).get(a.cell).map_or(0, |c| c.start);
    s.tab.sel.focus.off.saturating_sub(start)
}

/// The caret `into` bytes into a cell, kept inside its text.
fn go_into(s: &mut Session, row: usize, cell: usize, into: usize) -> CmdResult {
    let r = cells_of(s, row).get(cell).cloned().ok_or_else(|| CmdError::Failed("no such cell".into()))?;
    let text = s.tab.doc.block(row).map(|b| b.text.clone()).unwrap_or_default();
    let mut off = r.start.saturating_add(into).min(r.end);
    while off > r.start && !text.is_char_boundary(off) {
        off = off.saturating_sub(1);
    }
    s.tab.sel = crate::Selection::caret(Pos::new(row, off));
    Ok(json!({"row": row, "cell": cell, "caret": s.tab.sel.focus}))
}

/// Duplicate Row (Obsidian 1.15.1, observed): the caret's row again under it, the caret in the
/// copy at the same place. The header has no copy: a table has one.
fn duplicate_row(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    if a.row == a.table.blocks.start {
        return Err(CmdError::Disabled("the header row has no copy (a table has one header)".into()));
    }
    let text = s.tab.doc.block(a.row).map(|b| b.text.clone()).unwrap_or_default();
    let into = offset_in_cell(s, &a);
    s.tab.doc.insert_text(Pos::new(a.row, text.len()), &format!("\n{text}"))?;
    go_into(s, a.row.saturating_add(1), a.cell, into)
}

/// Duplicate Column: the caret's column again on its right, the delimiter's alignment with it,
/// the caret in the copy at the same place.
fn duplicate_column(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    if a.table.aligns.len() >= table::MAX_COLUMNS {
        return Err(CmdError::Failed(format!("a table has at most {} columns", table::MAX_COLUMNS)));
    }
    let into = offset_in_cell(s, &a);
    edit_columns(s, &a.table, |cells, delimiter| {
        let copy = cells.get(a.cell).cloned().unwrap_or_else(|| if delimiter { "---".into() } else { String::new() });
        cells.insert(a.cell.saturating_add(1).min(cells.len()), copy);
    })?;
    go_into(s, a.row, a.cell.saturating_add(1), into)
}

fn insert(s: &mut Session, v: Insert) -> CmdResult {
    let rows = v.rows.unwrap_or(2).clamp(1, MAX_INSERT);
    let columns = v.columns.unwrap_or(2).clamp(1, MAX_INSERT);
    let line = s.tab.sel.focus.block;
    let len = s.tab.doc.block(line).map_or(0, |b| b.text.len());
    let header: Vec<String> = (1..=columns).map(|i| format!("Column {i}")).collect();
    let mut text = String::new();
    // After the caret's line, a blank line first unless it is empty.
    if len > 0 {
        text.push('\n');
    }
    text.push_str(&row_text(&header));
    text.push('\n');
    text.push_str(&row_text(&vec!["---".to_string(); columns]));
    for _ in 0..rows {
        text.push('\n');
        text.push_str(&empty_row(columns));
    }
    s.tab.doc.insert_text(Pos::new(line, len), &text)?;
    let header_block = if len > 0 { line.saturating_add(1) } else { line };
    // The first header cell selected: typing names the column.
    let first = header.first().map_or(0, String::len);
    s.tab.sel = crate::Selection { anchor: Pos::new(header_block, 2), focus: Pos::new(header_block, 2 + first) };
    Ok(json!({"table": [header_block, header_block + 2 + rows]}))
}

/// The caret's cell's content (trimmed), `None` outside a table.
fn content(s: &Session) -> Option<(At, Range<usize>)> {
    let a = at(s)?;
    let r = cells_of(s, a.row).get(a.cell)?.clone();
    Some((a, r))
}

/// Backspace inside the caret's cell: at its start (or in an empty cell) nothing is deleted,
/// so a cell emptied by Backspace keeps its pipes. A selection is deleted as everywhere.
fn delete_backward(s: &mut Session, v: Delete) -> CmdResult {
    if !s.tab.sel.is_collapsed() {
        return s.run("text.backspace", &json!({}));
    }
    let (a, r) = content(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    let off = s.tab.sel.focus.off;
    if r.is_empty() || off <= r.start {
        return Ok(json!({"changed": false}));
    }
    // A space typed after the text is still the cell's: deleted like its text.
    let room_end = s.tab.doc.block(a.row).and_then(|b| table::rooms(&b.text).get(a.cell).map(|m| m.end));
    let to = Pos::new(a.row, off.min(room_end.unwrap_or(r.end)));
    let from = if v.word.unwrap_or(false) {
        let w = crate::cmd::caret::word_start(&s.tab.doc, to);
        if w.block == a.row { Pos::new(a.row, w.off.max(r.start)) } else { Pos::new(a.row, r.start) }
    } else {
        s.tab.doc.prev(to).filter(|p| p.block == a.row).unwrap_or(Pos::new(a.row, r.start))
    };
    let at = s.tab.doc.delete_range(from, to)?;
    s.tab.sel = crate::Selection::caret(at);
    Ok(json!({"caret": at}))
}

/// Delete inside the caret's cell: at its end (or in an empty cell) nothing is deleted.
fn delete_forward(s: &mut Session, v: Delete) -> CmdResult {
    if !s.tab.sel.is_collapsed() {
        return s.run("text.delete", &json!({}));
    }
    let (a, r) = content(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    let off = s.tab.sel.focus.off;
    if r.is_empty() || off >= r.end {
        return Ok(json!({"changed": false}));
    }
    let from = Pos::new(a.row, off.max(r.start));
    let to = if v.word.unwrap_or(false) {
        let w = crate::cmd::caret::word_end(&s.tab.doc, from);
        if w.block == a.row { Pos::new(a.row, w.off.min(r.end)) } else { Pos::new(a.row, r.end) }
    } else {
        s.tab.doc.next(from).filter(|p| p.block == a.row).unwrap_or(Pos::new(a.row, r.end))
    };
    let at = s.tab.doc.delete_range(from, to)?;
    s.tab.sel = crate::Selection::caret(at);
    Ok(json!({"caret": at}))
}

/// The body row the caret's row swaps with (`up`: the one above); why it can't.
fn body_row(s: &Session, up: bool) -> Result<(At, usize), &'static str> {
    let a = at(s).ok_or("the caret is not in a table")?;
    let first_body = a.table.blocks.start.saturating_add(2);
    if a.row < first_body {
        return Err("the header row stays on top");
    }
    let other = if up { a.row.checked_sub(1).filter(|r| *r >= first_body) } else { Some(a.row.saturating_add(1)) };
    match other.filter(|r| a.table.blocks.contains(r)) {
        Some(o) => Ok((a, o)),
        None if up => Err("the row is the first under the header"),
        None => Err("the row is the last"),
    }
}

fn move_row(s: &mut Session, up: bool) -> CmdResult {
    let (a, other) = body_row(s, up).map_err(|e| CmdError::Disabled(e.into()))?;
    let mine = s.tab.doc.block(a.row).map(|b| b.text.clone()).unwrap_or_default();
    let theirs = s.tab.doc.block(other).map(|b| b.text.clone()).unwrap_or_default();
    replace_row(s, a.row, theirs)?;
    replace_row(s, other, mine)?;
    go(s, other, a.cell, true)
}

fn row_up(s: &mut Session, _: NoParams) -> CmdResult {
    move_row(s, true)
}

fn row_down(s: &mut Session, _: NoParams) -> CmdResult {
    move_row(s, false)
}

/// The column the caret's column swaps with (`right`: the one after); why it can't.
fn column_neighbour(s: &Session, right: bool) -> Result<(At, usize), &'static str> {
    let a = at(s).ok_or("the caret is not in a table")?;
    let n = a.table.aligns.len();
    let other = if right { a.cell.checked_add(1).filter(|c| *c < n) } else { a.cell.checked_sub(1) };
    match other {
        Some(o) => Ok((a, o)),
        None if right => Err("the column is the last"),
        None => Err("the column is the first"),
    }
}

fn move_column(s: &mut Session, right: bool) -> CmdResult {
    let (a, other) = column_neighbour(s, right).map_err(|e| CmdError::Disabled(e.into()))?;
    edit_columns(s, &a.table, |cells, _| {
        if a.cell < cells.len() && other < cells.len() {
            cells.swap(a.cell, other);
        }
    })?;
    go(s, a.row, other, true)
}

fn column_move_left(s: &mut Session, _: NoParams) -> CmdResult {
    move_column(s, false)
}

fn column_move_right(s: &mut Session, _: NoParams) -> CmdResult {
    move_column(s, true)
}

fn align_column(s: &mut Session, v: AlignColumn) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    let mark = match v.align {
        AlignName::Left => ":---",
        AlignName::Center => ":---:",
        AlignName::Right => "---:",
        AlignName::None => "---",
    };
    // Only the delimiter row changes.
    let row = a.table.blocks.start.saturating_add(1);
    let text = s.tab.doc.block(row).map(|b| b.text.clone()).unwrap_or_default();
    let mut cells: Vec<String> =
        table::cells(&text).into_iter().map(|r| text.get(r).unwrap_or("").to_string()).collect();
    if let Some(c) = cells.get_mut(a.cell) {
        *c = mark.to_string();
    }
    replace_row(s, row, row_text(&cells))?;
    Ok(json!({"column": a.cell, "align": mark}))
}

/// The table holding `block` (default: the caret's line).
fn table_of(s: &Session, block: Option<usize>) -> Result<Table, CmdError> {
    let b = block.unwrap_or(s.tab.sel.focus.block);
    table::table_at(&s.tab.doc, b).ok_or_else(|| CmdError::Disabled(format!("line {b} is not in a table")))
}

fn add_row_at_end(s: &mut Session, v: AtEnd) -> CmdResult {
    let t = table_of(s, v.block)?;
    let last = t.blocks.end.saturating_sub(1);
    let row = add_row(s, last, t.aligns.len())?;
    go(s, row, 0, true)
}

fn add_column_at_end(s: &mut Session, v: AtEnd) -> CmdResult {
    let t = table_of(s, v.block)?;
    if t.aligns.len() >= table::MAX_COLUMNS {
        return Err(CmdError::Failed(format!("a table has at most {} columns", table::MAX_COLUMNS)));
    }
    let n = t.aligns.len();
    edit_columns(s, &t, |cells, delimiter| {
        cells.truncate(n);
        cells.push(if delimiter { "---".into() } else { String::new() });
    })?;
    go(s, t.blocks.start, n, true)
}

fn delete_table(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    let (start, end) = (a.table.blocks.start, a.table.blocks.end);
    let last = end.saturating_sub(1);
    let len = |s: &Session, b: usize| s.tab.doc.block(b).map_or(0, |b| b.text.len());
    let (from, to) = if s.tab.doc.block(end).is_some() {
        (Pos::new(start, 0), Pos::new(end, 0))
    } else if let Some(prev) = start.checked_sub(1) {
        (Pos::new(prev, len(s, prev)), Pos::new(last, len(s, last)))
    } else {
        (Pos::new(start, 0), Pos::new(last, len(s, last)))
    };
    let at = s.tab.doc.delete_range(from, to)?;
    s.tab.sel = crate::Selection::caret(at);
    Ok(json!({"caret": at}))
}

/// The cell a position falls in, as `(row block, cell)`, when it is in a table's row: the
/// window snaps a click on the syntax between cells into a cell, at the end of its text when
/// the click is after it.
pub fn snap(s: &Session, p: Pos) -> Option<Pos> {
    let (cell, r, _) = cell_at(s, p)?;
    if p.off >= r.start && p.off <= r.end && !r.is_empty() {
        return Some(p);
    }
    cell_pos(s, p.block, cell, p.off > r.end)
}

/// Where what is typed at `p` goes in a table's row: `p` itself when it is in a cell's text or
/// after it in the cell's room (after a space just typed: owner's bug, 2026-12-02, the next
/// character went to the next column); on the syntax before a cell's text, that text's start.
pub fn snap_typing(s: &Session, p: Pos) -> Option<Pos> {
    let (cell, r, room) = cell_at(s, p)?;
    let from = if r.is_empty() { room.start } else { r.start };
    if p.off >= from && p.off <= room.end {
        return Some(p);
    }
    cell_pos(s, p.block, cell, p.off > r.end)
}

/// Where Home and End go in a table shown as one (Live Preview): the start or the end of the
/// caret's cell's text, as in Obsidian, where each cell is edited on its own; `None` elsewhere
/// (the line's start or end). Spaces typed after the text are kept by End.
pub fn cell_edge(s: &Session, p: Pos, end: bool) -> Option<Pos> {
    if s.appearance.mode != pyrite_render::Mode::LivePreview {
        return None;
    }
    let (cell, r, _) = cell_at(s, p)?;
    if end && p.off > r.end {
        return Some(p);
    }
    cell_pos(s, p.block, cell, end)
}

/// The cell `p` is in (not on a delimiter row): its index, its text's range and its room.
fn cell_at(s: &Session, p: Pos) -> Option<(usize, Range<usize>, Range<usize>)> {
    let t = table::table_at(&s.tab.doc, p.block)?;
    if t.role(p.block) == Some(Role::Delimiter) {
        return None;
    }
    let text = &s.tab.doc.block(p.block)?.text;
    let cell = cell_of(text, p.off)?;
    let r = table::cells(text).get(cell)?.clone();
    let room = table::rooms(text).get(cell)?.clone();
    Some((cell, r, room))
}
