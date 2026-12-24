//! Dataview's blocks and fields, read: what a vault that comes from Obsidian holds most of after
//! its notes. A ```` ```dataview ```` block shows what its query finds, `key:: value` shows as a
//! field. Written from the plugin's published reference, never from its code.
//!
//! What isn't done is said in the block itself: `dataviewjs` runs JavaScript with the whole vault
//! in its hands, and stays the code it is.

mod eval;
mod functions;
mod parse;
mod run;

use std::sync::Arc;

use pyrite_extend::{
    About, Action, Changes, Command, Contributes, Fence, Host, Mark, MarkKind, Module, Note, Param, ParamKind, Refused,
    Setting, SettingKind, Sight, Widget, code_spans, command_id, fields_in,
};
use pyrite_i18n::{fill, tr, trn};
use pyrite_value::{Value, civil};
use serde_json::{Value as Json, json};

use crate::shared::{day_of, follow, has_markdown, month_grid, month_head, months_from, number_param, text_param};
use crate::tasks::ticking;
use eval::{Row, World};
use parse::Show;

const ID: &str = "dataview";
/// How a query in a line starts, in code: `` `= this.rating` ``.
const INLINE: &str = "`= ";
/// Most rows of a group listed in a cell.
const MAX_IN_CELL: usize = 500;

/// The module.
pub struct Dataview;

impl Module for Dataview {
    fn about(&self) -> About {
        About {
            id: ID.into(),
            name: "Dataview".into(),
            description: "Queries over the vault, in dataview blocks, and fields written key:: value".into(),
            on: true,
        }
    }

    fn contributes(&self) -> Contributes {
        let text = |name: &str, description: &str| Param {
            name: name.into(),
            description: description.into(),
            required: true,
            ..Param::default()
        };
        Contributes {
            commands: vec![
                Command {
                    name: "query".into(),
                    label: "Query the vault".into(),
                    description:
                        "LIST, TABLE, TASK or CALENDAR, as in a dataview block; answers its columns and its rows".into(),
                    icon: "search".into(),
                    params: vec![text("query", "The query.")],
                    example: json!({"query": "LIST"}),
                    changes: Changes::Nothing,
                    hidden: true,
                    ..Command::default()
                },
                ticking::command(),
                Command {
                    name: "month".into(),
                    label: "Change the calendar's month".into(),
                    icon: "calendar".into(),
                    params: vec![Param { name: "by".into(), kind: ParamKind::Integer, ..Param::default() }],
                    hidden: true,
                    ..Command::default()
                },
            ],
            blocks: vec![ID.into()],
            settings: vec![
                Setting {
                    name: "dateFormat".into(),
                    label: "Date format".into(),
                    description: String::new(),
                    kind: SettingKind::Text,
                    default: json!("YYYY-MM-DD"),
                },
                Setting {
                    name: "timeFormat".into(),
                    label: "Date and time format".into(),
                    description: String::new(),
                    kind: SettingKind::Text,
                    default: json!("YYYY-MM-DD HH:mm"),
                },
                ticking::done_field(),
            ],
            dresses: vec!["::".into(), INLINE.into()],
            asks_in_lines: vec![INLINE.into()],
            ..Contributes::default()
        }
    }

    fn run(&self, name: &str, params: &Json, host: &mut dyn Host) -> Result<Json, Refused> {
        match name {
            "query" => {
                let sight = host.whole_sight();
                answer(text_param(params, "query"), &sight).map_err(Refused)
            }
            ticking::NAME => ticking::run(params, host),
            "month" => {
                let by = number_param(params, "by").unwrap_or(0);
                let shown = host.sight().kept.get("month").and_then(Json::as_i64).unwrap_or(0);
                let month = if by == 0 { 0 } else { shown.saturating_add(by).clamp(-1200, 1200) };
                host.keep("month", json!(month))?;
                Ok(json!({"month": month}))
            }
            _ => Err(Refused::new("no such command")),
        }
    }

    fn block(&self, fence: &Fence<'_>, sight: &Sight) -> Result<Widget, Refused> {
        show(fence.source, sight).map_err(Refused)
    }

    fn marks(&self, line: &str, sight: &Sight) -> Vec<Mark> {
        let mut out = said_in(line, sight);
        for f in fields_in(line) {
            let whole = f.whole.clone();
            match f.open {
                // A field that is its line stays as it is written: only its parts are told apart.
                None => {
                    out.push(Mark::new(f.key, MarkKind::Key));
                    out.push(Mark::new(f.value, MarkKind::Value));
                }
                // `[key:: value]` shows both, `(key:: value)` the value alone.
                Some(open) => {
                    if open == '[' {
                        out.push(Mark::syntax(whole.start..f.key.start, whole.clone()));
                        out.push(Mark::new(f.key.clone(), MarkKind::Key));
                        // One colon and the space stay between them.
                        out.push(Mark::syntax(f.key.end..f.key.end + 1, whole.clone()));
                    } else {
                        out.push(Mark::syntax(whole.start..f.value.start, whole.clone()));
                    }
                    out.push(Mark::new(f.value.clone(), MarkKind::Value));
                    out.push(Mark::syntax(f.value.end..whole.end, whole));
                }
            }
        }
        out
    }
}

/// The queries in a line, each with its answer.
fn said_in(line: &str, sight: &Sight) -> Vec<Mark> {
    // The vault isn't read yet: the code shows until it is.
    if !line.contains(INLINE) || sight.vault.notes().is_empty() {
        return Vec::new();
    }
    let answer = |r: std::ops::Range<usize>| {
        let asked = line.get(r.clone())?.trim_matches('`').strip_prefix("= ")?;
        let w = World::new(sight);
        let row = w.this.as_ref().map(Row::page).unwrap_or_default();
        let said = parse::expression(asked).and_then(|e| w.eval(&e, &row));
        Some(Mark::said(r, said.map_or_else(|e| format!("({e})"), |v| plain_text(&w, &v))))
    };
    code_spans(line).into_iter().filter_map(answer).collect()
}

/// A value in a line of text: a link by its name.
fn plain_text(w: &World<'_>, v: &Value) -> String {
    match v {
        Value::Link { .. } | Value::File(_) => {
            let shown = w.show(v);
            let name = shown.trim_start_matches("[[").trim_end_matches("]]");
            name.split_once('|').map_or(name, |(_, n)| n).to_string()
        }
        Value::List(l) => l.iter().map(|v| plain_text(w, v)).collect::<Vec<_>>().join(", "),
        v => w.show(v),
    }
}

/// What a value is in a cell.
fn cell(w: &World<'_>, v: &Value) -> Widget {
    match v {
        Value::Null => Widget::faint("-"),
        Value::Link { target, display } => {
            let text = display.as_deref().map_or_else(|| pyrite_value::link_name(target), str::to_string);
            Widget::Link { text, action: follow(target) }
        }
        Value::File(path) => cell(w, &eval::link_to(path)),
        Value::List(l) if l.is_empty() => Widget::faint("-"),
        Value::List(l) if l.len() == 1 => l.first().map_or(Widget::faint("-"), |v| cell(w, v)),
        Value::List(l) => {
            let mut lines: Vec<String> =
                l.iter().take(MAX_IN_CELL).map(|v| format!("- {}", one_line(&w.show(v)))).collect();
            if l.len() > MAX_IN_CELL {
                lines.push(format!("- {}", more(l.len() - MAX_IN_CELL)));
            }
            Widget::markdown(lines.join("\n"))
        }
        Value::Str(s) if has_markdown(s) || s.contains('\n') => Widget::markdown(&**s),
        v => Widget::text(w.show(v)),
    }
}

/// A text on one line, for a list's item.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How many more there are than those shown.
fn more(n: usize) -> String {
    fill(trn("and {n} more", "and {n} more", n as u64), &[("n", &n)])
}

/// A query's answer, drawn.
fn show(source: &str, sight: &Sight) -> Result<Widget, String> {
    if source.trim().is_empty() {
        return Err(tr("An empty query: write LIST, TABLE, TASK or CALENDAR").to_string());
    }
    let q = parse::query(source)?;
    let w = World::new(sight);
    let found = run::run(&w, &q)?;
    if found.rows.is_empty() && !matches!(q.show, Show::Calendar(_)) {
        return Ok(Widget::faint(tr("Nothing found")));
    }
    let key = |row: &Row| row.extra.iter().find(|(k, _)| **k == *"key").map_or(Value::Null, |(_, v)| v.clone());
    let id = |row: &Row| match (&row.page, &found.grouped) {
        (Some(p), None) => eval::link_to(&p.path),
        _ => key(row),
    };
    Ok(match &q.show {
        Show::List { id: with_id, more } => {
            let mut items = Vec::with_capacity(found.rows.len());
            for row in &found.rows {
                let value = more.as_ref().map(|e| w.eval(e, row)).transpose()?;
                items.push(list_item(&w, (*with_id || value.is_none()).then(|| id(row)), value));
            }
            Widget::List { items }
        }
        Show::Table { id: with_id, columns } => {
            let count = found.rows.len();
            let first = if found.grouped.is_some() { tr("Group") } else { tr("File") };
            let mut names: Vec<String> = columns.iter().map(|c| c.name.clone()).collect();
            if *with_id {
                names.insert(0, first.to_string());
            }
            if let Some(name) = names.first_mut() {
                *name = format!("{name} ({count})");
            }
            let mut rows = Vec::with_capacity(count);
            for row in &found.rows {
                let mut cells = if *with_id { vec![cell(&w, &id(row))] } else { Vec::new() };
                for c in columns {
                    cells.push(cell(&w, &w.eval(&c.expr, row)?));
                }
                rows.push(cells);
            }
            Widget::Table { columns: names, rows }
        }
        Show::Task => tasks(&w, &found),
        Show::Calendar(date) => calendar(&w, date, &found.rows, sight)?,
    })
}

/// A list's item: a row's link, what is said of it. A list is a list inside.
fn list_item(w: &World<'_>, id: Option<Value>, value: Option<Value>) -> Widget {
    let head = id.map(|v| w.show(&v));
    let text = match (head, value) {
        (Some(head), Some(Value::List(l))) => {
            let inner: Vec<String> = l.iter().map(|v| format!("\n- {}", one_line(&w.show(v)))).collect();
            head + &inner.concat()
        }
        (Some(head), Some(v)) => format!("{head}: {}", one_line(&w.show(&v))),
        (Some(head), None) => head,
        (None, v) => one_line(&w.show(&v.unwrap_or(Value::Null))),
    };
    Widget::markdown(text)
}

/// The tasks found, under their notes, or under their groups.
fn tasks(w: &World<'_>, found: &run::Found) -> Widget {
    let mut parts = Vec::new();
    if found.grouped.is_none() {
        let mut at = 0usize;
        while let Some(page) = found.rows.get(at).and_then(|r| r.page.as_ref()) {
            let of_note = |r: &&Row| r.page.as_ref().is_some_and(|p| p.path == page.path);
            let of: Vec<usize> = found.rows.iter().skip(at).take_while(of_note).filter_map(|r| r.item).collect();
            at += of.len().max(1);
            parts.push(heading(&w.show(&eval::link_to(&page.path)), of.len()));
            parts.push(task_list(page, &of));
        }
        return Widget::column(parts);
    }
    for row in &found.rows {
        let get =
            |name: &str| row.extra.iter().find(|(k, _)| **k == *name).map(|(_, v)| v.clone()).unwrap_or(Value::Null);
        let rows = get("rows").items();
        parts.push(heading(&w.show(&get("key")), rows.len()));
        // Each task again from its object: its note, its line.
        let mut by_note: Vec<(Arc<Note>, Vec<usize>)> = Vec::new();
        for r in &rows {
            let field = |name: &str| w.index(r, &pyrite_value::text(name)).unwrap_or(Value::Null);
            let (path, line) = (field("path"), field("line"));
            let note = path.as_str().and_then(|p| w.sight.vault.note(p));
            let (Some(note), Some(line)) = (note, line.as_number()) else { continue };
            let Some(i) = note.read.items.iter().position(|t| t.line as f64 == line) else { continue };
            match by_note.last_mut() {
                Some((n, of)) if n.path == note.path => of.push(i),
                _ => by_note.push((Arc::clone(note), vec![i])),
            }
        }
        parts.extend(by_note.iter().map(|(note, of)| task_list(note, of)));
    }
    Widget::column(parts)
}

fn heading(text: &str, count: usize) -> Widget {
    Widget::row(vec![Widget::markdown(format!("**{text}**")), Widget::faint(format!("({count})"))])
}

/// The items `of` of a note, each with what is nested in it. One whose parent is shown is shown there.
fn task_list(note: &Arc<Note>, of: &[usize]) -> Widget {
    let shown_above = |i: usize| {
        let mut at = note.read.items.get(i).and_then(|t| t.parent);
        while let Some(p) = at {
            if of.contains(&p) {
                return true;
            }
            at = note.read.items.get(p).and_then(|t| t.parent);
        }
        false
    };
    Widget::column(of.iter().filter(|i| !shown_above(**i)).filter_map(|i| task(note, *i, 0)).collect())
}

fn task(note: &Arc<Note>, i: usize, depth: usize) -> Option<Widget> {
    const DEEPEST: usize = 12;
    let item = note.read.items.get(i)?;
    let children = if depth < DEEPEST {
        eval::children(note, i).filter_map(|c| task(note, c, depth + 1)).collect()
    } else {
        Vec::new()
    };
    let Some(status) = item.status else {
        // A plain item between tasks.
        let mut parts = vec![Widget::List { items: vec![Widget::markdown(item.text.as_str())] }];
        parts.extend(children);
        return Some(Widget::column(parts));
    };
    let first = item.text.lines().next().unwrap_or("");
    let toggle = ticking::action(ID, &note.path, item.line, first);
    Some(Widget::Task { status, text: item.text.clone(), toggle: Some(toggle), from: None, children })
}

/// A month with a dot for each row on its day.
fn calendar(w: &World<'_>, date: &parse::Expr, rows: &[Row], sight: &Sight) -> Result<Widget, String> {
    let mut days: std::collections::HashMap<i64, Vec<&Row>> = std::collections::HashMap::new();
    for row in rows {
        match w.eval(date, row)? {
            Value::Date { ms, .. } => days.entry(day_of(ms)).or_default().push(row),
            Value::Null => {}
            v => return Err(format!("CALENDAR shows dates, and found a {}", v.type_name())),
        }
    }
    let shown = sight.kept.get("month").and_then(Json::as_i64).unwrap_or(0);
    let today = civil(sight.today());
    let (year, month) = months_from(today.year, today.month, shown);
    let go = |by: i64| Action::new(command_id(ID, "month"), json!({"by": by}));
    let grid = month_grid(year, month, sight.today(), true, |at, cell| {
        let Some(rows) = days.get(&at) else { return };
        cell.dots = rows.len();
        let notes: Vec<&Arc<Note>> = rows.iter().filter_map(|r| r.page.as_ref()).collect();
        cell.hint = notes.iter().take(10).map(|n| n.name()).collect::<Vec<_>>().join(", ");
        // One note opens; of several, the first (their names show when the day is hovered).
        cell.action = notes.first().map(|n| Action::open(&n.path, None));
    });
    Ok(Widget::column(vec![month_head(year, month, go), grid]))
}

/// A query's answer for an agent: its columns, its rows as JSON.
fn answer(query: &str, sight: &Sight) -> Result<Json, String> {
    let q = parse::query(query)?;
    let w = World::new(sight);
    let found = run::run(&w, &q)?;
    let id = |row: &Row| match (&row.page, &found.grouped) {
        (Some(p), None) => json!(&*p.path),
        _ => row.extra.iter().find(|(k, _)| **k == *"key").map_or(Json::Null, |(_, v)| v.to_json()),
    };
    let (columns, exprs): (Vec<String>, Vec<&parse::Expr>) = match &q.show {
        Show::Table { columns, .. } => columns.iter().map(|c| (c.name.clone(), &c.expr)).unzip(),
        Show::List { more: Some(e), .. } => (vec!["value".into()], vec![e]),
        Show::Calendar(e) => (vec!["date".into()], vec![e]),
        _ => (Vec::new(), Vec::new()),
    };
    let mut rows = Vec::with_capacity(found.rows.len());
    for row in &found.rows {
        let mut out = json!({"id": id(row)});
        let Some(o) = out.as_object_mut() else { continue };
        if !exprs.is_empty() {
            let values =
                exprs.iter().map(|e| Ok::<_, String>(plain(&w.eval(e, row)?))).collect::<Result<Vec<_>, _>>()?;
            o.insert("values".into(), json!(values));
        }
        if let Some(t) = row.task() {
            o.insert("line".into(), json!(t.line));
            o.insert("status".into(), json!(t.status.map(String::from)));
            o.insert("text".into(), json!(t.text));
        }
        rows.push(out);
    }
    Ok(json!({"columns": columns, "count": rows.len(), "rows": rows}))
}

/// A value as JSON, without what only a query's inside knows.
fn plain(v: &Value) -> Json {
    match v {
        Value::Object(o) => {
            let fields = o.iter().filter(|(k, _)| !k.starts_with('\u{0}'));
            Json::Object(fields.map(|(k, v)| (k.clone(), plain(v))).collect())
        }
        Value::List(l) => Json::Array(l.iter().map(plain).collect()),
        v => v.to_json(),
    }
}

#[cfg(test)]
mod tests;
