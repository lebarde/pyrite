//! Tables, edited as tables (owner's request, 2026-11-03: in Live Preview a table is always
//! shown rendered and used like a word processor's): move from cell to cell (Tab, Shift+Tab,
//! Enter), step over the pipes with the arrows, add and remove rows and columns, insert a
//! table. Every command works on the GFM source ([`pyrite_render::table`]): a row is still
//! one block, and a command rewrites only the rows it changes (a column's commands rewrite
//! every row of the table, in the `| a | b |` form).

use std::ops::Range;

use pyrite_model::Pos;
use pyrite_render::table::{self, Role, Table};
use serde_json::json;

use crate::params::NoParams;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// Most rows and columns `table.insert` makes.
const MAX_INSERT: usize = 64;

params! {
    pub struct Insert {
        /// Body rows (default 2).
        rows: Option<usize> = 2,
        /// Columns (default 2).
        columns: Option<usize> = 2,
    }
}

pub fn specs() -> Vec<CommandSpec> {
    let in_table = |s: &Session| if at(s).is_some() { None } else { Some("the caret is not in a table") };
    vec![
        CommandSpec::new("table.nextCell", "Next Cell", "Editor › Table", next_cell)
            .note("the cell after the caret's; at the last one, a new row")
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
        CommandSpec::new("table.insertRowBelow", "Insert Row Below", "Editor › Table", row_below).when(in_table),
        CommandSpec::new("table.insertRowAbove", "Insert Row Above", "Editor › Table", row_above).when(in_table),
        CommandSpec::new("table.deleteRow", "Delete Row", "Editor › Table", delete_row).when(in_table),
        CommandSpec::new("table.insertColumnRight", "Insert Column Right", "Editor › Table", column_right)
            .when(in_table),
        CommandSpec::new("table.insertColumnLeft", "Insert Column Left", "Editor › Table", column_left).when(in_table),
        CommandSpec::new("table.deleteColumn", "Delete Column", "Editor › Table", delete_column).when(in_table),
        CommandSpec::new("table.insert", "Insert Table", "Editor › Table", insert)
            .note("after the caret's line, the caret in its first cell")
            .example(r#"{"rows": 2, "columns": 3}"#),
    ]
}

/// Where the caret is in a table: the table, the row's block, the cell's index.
struct At {
    table: Table,
    row: usize,
    cell: usize,
}

/// The cell holding `off` in a row's text (the pipe before a cell belongs to it).
fn cell_of(text: &str, off: usize) -> Option<usize> {
    let cells = table::cells(text);
    let last = cells.len().checked_sub(1)?;
    Some(cells.iter().position(|c| off <= c.end).unwrap_or(last))
}

/// The table cell the caret is in (not on a delimiter row).
fn at(s: &Session) -> Option<At> {
    let pos = s.tab.sel.focus;
    let t = table::tables(&s.tab.doc).into_iter().find(|t| t.blocks.contains(&pos.block))?;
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

fn next_cell(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    let n = a.table.aligns.len();
    if a.cell.saturating_add(1) < cells_of(s, a.row).len().min(n) {
        return go(s, a.row, a.cell + 1, true);
    }
    let rows = rows(&a.table);
    let next = rows.iter().position(|r| *r == a.row).and_then(|i| rows.get(i.saturating_add(1)).copied());
    let row = match next {
        Some(r) => r,
        None => add_row(s, a.row, n)?,
    };
    go(s, row, 0, true)
}

fn prev_cell(s: &mut Session, _: NoParams) -> CmdResult {
    let a = at(s).ok_or_else(|| CmdError::Disabled("the caret is not in a table".into()))?;
    if a.cell > 0 {
        return go(s, a.row, a.cell - 1, true);
    }
    let rows = rows(&a.table);
    let prev = rows.iter().position(|r| *r == a.row).and_then(|i| i.checked_sub(1)).and_then(|i| rows.get(i));
    match prev.copied() {
        Some(r) => {
            let last = cells_of(s, r).len().saturating_sub(1);
            go(s, r, last, true)
        }
        None => go(s, a.row, 0, false),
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
    prev_cell(s, NoParams {})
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
        None => Ok(json!({"caret": s.tab.sel.focus})),
    }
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

/// The cell a position falls in, as `(row block, cell)`, when it is in a table's row: the
/// window snaps a click on the syntax between cells into a cell.
pub fn snap(s: &Session, p: Pos) -> Option<Pos> {
    let t = table::tables(&s.tab.doc).into_iter().find(|t| t.blocks.contains(&p.block))?;
    if t.role(p.block) == Some(Role::Delimiter) {
        return None;
    }
    let text = &s.tab.doc.block(p.block)?.text;
    let cell = cell_of(text, p.off)?;
    let r = table::cells(text).get(cell)?.clone();
    if p.off >= r.start && p.off <= r.end && !r.is_empty() {
        return Some(p);
    }
    cell_pos(s, p.block, cell, p.off > r.end)
}
