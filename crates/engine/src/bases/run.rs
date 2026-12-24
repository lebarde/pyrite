//! Running a view of a base on the vault: the files its filters keep (the base's and the
//! view's, both), each property's value for each, sorted, cut to the limit, grouped, with the
//! columns' summaries.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Value as Json, json};

use super::base::{Base, Filter, Prop, View};
use super::eval::{Ctx, Formulas, Locals, summary_median, summary_stddev};
use super::expr::{self, Expr};
use super::files::Files;
use super::value::{Duration, Value, compare, list, natural};

/// The built-in summaries, by the names a base writes.
pub const SUMMARIES: [&str; 14] = [
    "Average",
    "Min",
    "Max",
    "Sum",
    "Range",
    "Median",
    "Stddev",
    "Earliest",
    "Latest",
    "Checked",
    "Unchecked",
    "Empty",
    "Filled",
    "Unique",
];

/// A column of the results.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// As the base writes it (`status`, `file.name`, `formula.ppu`).
    pub key: String,
    /// Its display name, else a name made from its key.
    pub label: String,
    /// What it shows.
    pub prop: Prop,
}

impl Column {
    /// Whether a cell of it can be edited: a note's property, or the file's name.
    pub fn editable(&self) -> bool {
        matches!(&self.prop, Prop::Note(_)) || self.prop == Prop::File("name".into())
    }
}

/// A cell: its value, or why it has none.
pub type Cell = Result<Value, String>;

/// A file the view shows.
#[derive(Clone, Debug)]
pub struct Row {
    /// The file.
    pub path: Arc<str>,
    /// One per column.
    pub cells: Vec<Cell>,
    /// The cards' picture.
    pub image: Option<Value>,
    /// The map's place for it: latitude, longitude.
    pub place: Option<(f64, f64)>,
}

/// The rows under one value of the grouping property.
#[derive(Clone, Debug)]
pub struct Group {
    /// The value; null for the files without one.
    pub key: Value,
    /// Its text (empty for none).
    pub label: String,
    /// Its files.
    pub rows: Vec<Row>,
    /// One per column: the summary's value, if the column has one.
    pub summaries: Vec<Option<Cell>>,
}

impl Group {
    /// A group with no row yet.
    fn empty(key: Value, label: String) -> Group {
        Group { key, label, rows: Vec::new(), summaries: Vec::new() }
    }
}

/// A view's results.
#[derive(Clone, Debug)]
pub struct Results {
    /// Which of the base's views, from 0.
    pub view: usize,
    /// The columns, in order.
    pub columns: Vec<Column>,
    /// One group (with an empty label) when the view isn't grouped.
    pub groups: Vec<Group>,
    /// Whether the view is grouped.
    pub grouped: bool,
    /// Files the filters kept (before the limit).
    pub total: usize,
    /// Over all the rows shown.
    pub summaries: Vec<Option<Cell>>,
    /// What the filters or formulas couldn't read.
    pub errors: Vec<String>,
}

impl Results {
    /// The files shown, group after group.
    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.groups.iter().flat_map(|g| g.rows.iter())
    }

    /// How many files are shown.
    pub fn shown(&self) -> usize {
        self.groups.iter().map(|g| g.rows.len()).sum()
    }
}

/// A filter whose expressions are read.
enum Compiled {
    Expr(Result<Expr, String>),
    And(Vec<Compiled>),
    Or(Vec<Compiled>),
    Not(Vec<Compiled>),
}

fn compile(f: &Filter) -> Compiled {
    match f {
        Filter::Expr(e) => Compiled::Expr(expr::parse(e).map_err(|m| format!("{e}: {m}"))),
        Filter::And(l) => Compiled::And(l.iter().map(compile).collect()),
        Filter::Or(l) => Compiled::Or(l.iter().map(compile).collect()),
        Filter::Not(l) => Compiled::Not(l.iter().map(compile).collect()),
    }
}

fn holds(f: &Compiled, ctx: &Ctx, errors: &mut Vec<String>) -> bool {
    match f {
        Compiled::Expr(Ok(e)) => match ctx.eval(e) {
            Ok(v) => v.truthy(),
            Err(m) => {
                note(errors, m);
                false
            }
        },
        Compiled::Expr(Err(m)) => {
            note(errors, m.clone());
            false
        }
        Compiled::And(l) => l.iter().all(|f| holds(f, ctx, errors)),
        Compiled::Or(l) => l.iter().any(|f| holds(f, ctx, errors)),
        Compiled::Not(l) => !l.iter().any(|f| holds(f, ctx, errors)),
    }
}

/// Keep an error once (the first few).
fn note(errors: &mut Vec<String>, m: String) {
    if errors.len() < 20 && !errors.contains(&m) {
        errors.push(m);
    }
}

/// The base's formulas, read.
pub fn formulas(base: &Base) -> Formulas {
    base.formulas.iter().map(|(k, f)| (k.clone(), expr::parse(f))).collect()
}

/// The columns of a view.
pub fn columns(base: &Base, view: &View) -> Vec<Column> {
    let keys: Vec<String> = if view.order.is_empty() { vec!["file.name".into()] } else { view.order.clone() };
    keys.into_iter()
        .map(|key| {
            let prop = Prop::of(&key);
            let label = base.display_name(&key).map_or_else(|| prop.default_label(), str::to_string);
            Column { key, label, prop }
        })
        .collect()
}

/// A row kept, with what it is ordered and gathered by.
struct Kept {
    row: Row,
    sort: Vec<Value>,
    group: Value,
}

/// Run view `view` of `base` (the default when out of range) on `files`. `this`: the file it is
/// shown for; `search`: only the rows with a cell holding this text (case aside).
pub fn run(base: &Base, view: usize, files: &Files, this: Option<Arc<str>>, now: i64, search: &str) -> Results {
    let view = if view < base.views.len() { view } else { 0 };
    let fallback = View::new(super::base::Layout::Table, "Table");
    let v = base.views.get(view).unwrap_or(&fallback);
    let formulas = formulas(base);
    let mut errors = Vec::new();
    // (In the base's order: the map's own changes from one run to the next.)
    for (k, _) in &base.formulas {
        if let Some(Err(m)) = formulas.get(k) {
            note(&mut errors, format!("formula `{k}`: {m}"));
        }
    }
    let columns = columns(base, v);
    let mut kept = kept(base, v, &columns, files, &formulas, this.as_ref(), now, search, &mut errors);
    kept.sort_by(|a, b| by_sorts(v, a, b));
    let total = kept.len();
    if let Some(limit) = v.limit {
        kept.truncate(limit);
    }
    let grouped = v.group_by.is_some();
    let mut groups = if grouped {
        grouped_by(v, kept)
    } else {
        vec![Group { rows: kept.into_iter().map(|k| k.row).collect(), ..Group::empty(Value::Null, String::new()) }]
    };
    let summarize = |rows: &[&Row]| -> Vec<Option<Cell>> {
        columns
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let name = v.summary(&c.key)?;
                let values: Vec<Value> = rows.iter().filter_map(|r| r.cells.get(i)?.as_ref().ok().cloned()).collect();
                Some(summary(base, name, values, files, &formulas, this.clone(), now))
            })
            .collect()
    };
    for g in &mut groups {
        let rows: Vec<&Row> = g.rows.iter().collect();
        g.summaries = summarize(&rows);
    }
    let all: Vec<&Row> = groups.iter().flat_map(|g| g.rows.iter()).collect();
    let summaries = summarize(&all);
    Results { view, columns, groups, grouped, total, summaries, errors }
}

/// The files the view's filters and the search keep, in the vault's order, with their cells.
fn kept(
    base: &Base,
    v: &View,
    columns: &[Column],
    files: &Files,
    formulas: &Formulas,
    this: Option<&Arc<str>>,
    now: i64,
    search: &str,
    errors: &mut Vec<String>,
) -> Vec<Kept> {
    let expr = |property: &str| Prop::of(property).expr();
    let filters: Vec<Compiled> = base.filters.iter().chain(v.filters.iter()).map(compile).collect();
    let cells: Vec<Expr> = columns.iter().map(|c| c.prop.expr()).collect();
    let sorts: Vec<Expr> = v.sort.iter().map(|s| expr(&s.property)).collect();
    let group = v.group_by.as_ref().map(|g| expr(&g.property));
    let image = v.image.as_deref().map(expr);
    // A map without its property set looks for `coordinates`.
    let default = (v.layout() == super::base::Layout::Map).then_some("coordinates");
    let place = v.coordinates.as_deref().or(default).map(expr);
    let needle = search.trim().to_lowercase();
    let holds_it = |text: &str| text.to_lowercase().contains(&needle);
    // The whole view's work and the values it keeps are bounded, not only each cell's: a
    // formula making a long list on each of thousands of rows took minutes and gigabytes.
    let view_steps = std::cell::Cell::new(0u64);
    let mut values_kept = 0usize;
    let mut kept = Vec::new();
    for file in &files.rows {
        let ctx = Ctx::new(files, formulas, Some(Arc::clone(&file.path)), this.cloned(), now).in_view(&view_steps);
        if !filters.iter().all(|f| holds(f, &ctx, errors)) {
            continue;
        }
        let cells: Vec<Cell> = cells.iter().map(|e| keep(ctx.eval(e), &mut values_kept)).collect();
        let found = needle.is_empty()
            || holds_it(&file.name)
            || cells.iter().any(|c| c.as_ref().is_ok_and(|v| holds_it(&v.display())));
        if !found {
            continue;
        }
        let value = |e: &Expr| ctx.eval(e).unwrap_or(Value::Null);
        let sort = sorts.iter().map(value).collect();
        let group = group.as_ref().map_or(Value::Null, value);
        let image = image.as_ref().map(value);
        let place = place.as_ref().and_then(|e| ctx.eval(e).ok()?.place());
        kept.push(Kept { row: Row { path: Arc::clone(&file.path), cells, image, place }, sort, group });
    }
    kept
}

/// Two rows by each of the view's sorts in turn; ties keep the vault's order.
fn by_sorts(v: &View, a: &Kept, b: &Kept) -> std::cmp::Ordering {
    let sides = a.sort.iter().zip(&b.sort).zip(&v.sort);
    sides.map(|((x, y), sort)| directed(x, y, sort.desc)).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal)
}

/// Two values in order, or the other way (`desc`). Empty values stay last, whichever the
/// direction.
fn directed(x: &Value, y: &Value, desc: bool) -> std::cmp::Ordering {
    match (x.is_empty(), y.is_empty()) {
        (false, false) if desc => compare(y, x),
        _ => compare(x, y),
    }
}

/// The rows gathered by the value of the view's group, the groups in its order: their value's,
/// then the names it lists (a name without rows has its empty group).
fn grouped_by(v: &View, kept: Vec<Kept>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for k in kept {
        let label = k.group.display();
        let i = *index.entry(label.clone()).or_insert_with(|| {
            groups.push(Group::empty(k.group, label));
            groups.len() - 1
        });
        if let Some(g) = groups.get_mut(i) {
            g.rows.push(k.row);
        }
    }
    let desc = v.group_by.as_ref().is_some_and(|g| g.desc);
    groups.sort_by(|a, b| directed(&a.key, &b.key, desc));
    let Some(order) = &v.group_order else { return groups };
    order
        .iter()
        .map(|name| match groups.iter().position(|g| g.label == *name) {
            Some(i) => groups.remove(i),
            None => Group::empty(super::value::text(name.as_str()), name.clone()),
        })
        .collect()
}

/// A summary of a column's values: a built-in one, or the base's formula over `values`.
pub fn summary(
    base: &Base,
    name: &str,
    values: Vec<Value>,
    files: &Files,
    formulas: &Formulas,
    this: Option<Arc<str>>,
    now: i64,
) -> Cell {
    let filled: Vec<&Value> = values.iter().filter(|v| !v.is_empty()).collect();
    let nums = || filled.iter().filter_map(|v| v.as_number()).collect::<Vec<f64>>();
    let dates = || {
        filled
            .iter()
            .filter_map(|v| match v {
                Value::Date { ms, .. } => Some(*ms),
                _ => None,
            })
            .collect::<Vec<i64>>()
    };
    let num = |n: Option<f64>| n.map_or(Value::Null, Value::Number);
    let date = |ms: Option<i64>| ms.map_or(Value::Null, |ms| Value::Date { ms, time: true });
    let builtin = SUMMARIES.iter().find(|s| s.eq_ignore_ascii_case(name));
    Ok(match builtin.copied() {
        Some("Average") => {
            let n = nums();
            num((!n.is_empty()).then(|| n.iter().sum::<f64>() / n.len() as f64))
        }
        Some("Min") => num(nums().into_iter().reduce(f64::min)),
        Some("Max") => num(nums().into_iter().reduce(f64::max)),
        Some("Sum") => Value::Number(nums().iter().sum()),
        Some("Median") => num(summary_median(nums())),
        Some("Stddev") => num(summary_stddev(&nums())),
        Some("Earliest") => date(dates().into_iter().min()),
        Some("Latest") => date(dates().into_iter().max()),
        Some("Range") => {
            let d = dates();
            if !d.is_empty() && d.len() == filled.len() {
                match (d.iter().min(), d.iter().max()) {
                    (Some(a), Some(b)) => Value::Duration(Duration { months: 0, ms: b - a }),
                    _ => Value::Null,
                }
            } else {
                let n = nums();
                match (n.iter().copied().reduce(f64::min), n.iter().copied().reduce(f64::max)) {
                    (Some(a), Some(b)) => Value::Number(b - a),
                    _ => Value::Null,
                }
            }
        }
        Some("Checked") => Value::Number(values.iter().filter(|v| matches!(v, Value::Bool(true))).count() as f64),
        Some("Unchecked") => Value::Number(values.iter().filter(|v| !matches!(v, Value::Bool(true))).count() as f64),
        Some("Empty") => Value::Number((values.len() - filled.len()) as f64),
        Some("Filled") => Value::Number(filled.len() as f64),
        Some("Unique") => {
            let mut seen: Vec<String> = filled.iter().map(|v| v.display()).collect();
            seen.sort();
            seen.dedup();
            Value::Number(seen.len() as f64)
        }
        _ => {
            let Some(src) = base.summaries.iter().find(|(k, _)| k == name).map(|(_, f)| f) else {
                return Err(format!("there is no summary `{name}`"));
            };
            let e = expr::parse(src)?;
            let ctx = Ctx::new(files, formulas, None, this, now);
            return ctx.eval_with(&e, &Locals::default().with("values", list(values)));
        }
    })
}

/// The most values a view's cells keep, lists' items counted.
pub const MAX_VIEW_VALUES: usize = 1_000_000;

/// A cell's value, kept if the view's cells hold fewer than [`MAX_VIEW_VALUES`] with it.
fn keep(cell: Cell, kept: &mut usize) -> Cell {
    let v = cell?;
    *kept = kept.saturating_add(v.size());
    if *kept > MAX_VIEW_VALUES {
        return Err(format!("the view holds more than {MAX_VIEW_VALUES} values"));
    }
    Ok(v)
}

/// The results as JSON, for agents: each row's values by column key.
pub fn to_json(base: &Base, r: &Results) -> Json {
    let cell = |c: &Cell| match c {
        Ok(v) => v.to_json(),
        Err(e) => json!({"error": e}),
    };
    let summaries = |s: &[Option<Cell>]| -> Json {
        let m: serde_json::Map<String, Json> =
            r.columns.iter().zip(s).filter_map(|(c, v)| Some((c.key.clone(), cell(v.as_ref()?)))).collect();
        Json::Object(m)
    };
    let rows = |g: &super::run::Group| -> Vec<Json> {
        g.rows
            .iter()
            .map(|row| {
                let values: serde_json::Map<String, Json> =
                    r.columns.iter().zip(&row.cells).map(|(c, v)| (c.key.clone(), cell(v))).collect();
                let mut r = json!({"path": row.path.as_ref(), "values": values});
                if let (Some((lat, lng)), Some(o)) = (row.place, r.as_object_mut()) {
                    o.insert("coordinates".into(), json!([lat, lng]));
                }
                r
            })
            .collect()
    };
    let view = base.views.get(r.view);
    let mut out = json!({
        "view": view.map(|v| v.name.as_str()),
        "layout": view.map(|v| v.layout().name()),
        "views": base.views.iter().map(|v| json!({"name": v.name, "layout": v.kind})).collect::<Vec<_>>(),
        "columns": r.columns.iter().map(|c| json!({"key": c.key, "label": c.label})).collect::<Vec<_>>(),
        "total": r.total,
        "shown": r.shown(),
        "summaries": summaries(&r.summaries),
        "errors": r.errors,
    });
    if let Some(o) = out.as_object_mut() {
        if r.grouped {
            let groups: Vec<Json> = r
                .groups
                .iter()
                .map(|g| json!({"group": g.label, "rows": rows(g), "summaries": summaries(&g.summaries)}))
                .collect();
            o.insert("groups".into(), Json::Array(groups));
        } else {
            o.insert("rows".into(), Json::Array(r.groups.iter().flat_map(rows).collect()));
        }
    }
    out
}

/// A cell as text, for a CSV or a table: its value shown, or nothing.
fn cell_text(c: &Cell) -> String {
    c.as_ref().map(Value::display).unwrap_or_default()
}

/// The results as CSV (RFC 4180): the columns' names, then a line a row.
pub fn to_csv(r: &Results) -> String {
    let field = |t: &str| {
        if t.contains([',', '"', '\n', '\r']) { format!("\"{}\"", t.replace('"', "\"\"")) } else { t.to_string() }
    };
    let mut out = r.columns.iter().map(|c| field(&c.label)).collect::<Vec<_>>().join(",");
    out.push_str("\r\n");
    for row in r.rows() {
        out.push_str(&row.cells.iter().map(|c| field(&cell_text(c))).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    out
}

/// The results as a Markdown table.
pub fn to_markdown(r: &Results) -> String {
    let field = |t: &str| t.replace('|', "\\|").replace(['\n', '\r'], " ");
    let mut out = format!("| {} |\n", r.columns.iter().map(|c| field(&c.label)).collect::<Vec<_>>().join(" | "));
    out.push_str(&format!("|{}\n", " --- |".repeat(r.columns.len())));
    for row in r.rows() {
        out.push_str(&format!(
            "| {} |\n",
            row.cells.iter().map(|c| field(&cell_text(c))).collect::<Vec<_>>().join(" | ")
        ));
    }
    out
}

/// Group labels in a person's order (for a board's columns from `groupOrder`).
pub fn sort_labels(labels: &mut [String]) {
    labels.sort_by(|a, b| natural(a, b));
}

#[cfg(test)]
mod tests {
    use super::super::files::FileRow;
    use super::*;
    use pyrite_model::PropValue;

    /// The errors of a base's formulas come in the base's order, each time: in a map's, they
    /// changed places from one display to the next.
    #[test]
    fn a_bases_errors_keep_their_order() {
        let broken: String = (0..12).map(|i| format!("  f{i}: 1 +\n")).collect();
        let base = Base::parse(&format!("formulas:\n{broken}views:\n  - type: table\n    name: All\n")).unwrap();
        let errors = run(&base, 0, &files(), None, 0, "").errors;
        let named: Vec<&str> = errors.iter().map(|e| e.split('`').nth(1).unwrap()).collect();
        assert_eq!(named, (0..12).map(|i| format!("f{i}")).collect::<Vec<_>>());
    }

    fn files() -> Files {
        let mut rows = Vec::new();
        for (i, (name, status, price, done)) in [
            ("A", "todo", "3", "false"),
            ("B", "done", "10", "true"),
            ("C", "todo", "7", "true"),
            ("D", "", "1", "false"),
        ]
        .iter()
        .enumerate()
        {
            let mut r = FileRow::new(&format!("Projects/{name}.md"));
            if !status.is_empty() {
                r.props.insert("status".into(), PropValue::Text((*status).into()));
            }
            r.props.insert("price".into(), PropValue::Text((*price).into()));
            r.props.insert("done".into(), PropValue::Text((*done).into()));
            r.props.insert("due".into(), PropValue::Text(format!("2025-01-0{}", i + 1)));
            r.tags = vec!["project".into()];
            rows.push(r);
        }
        rows.push(FileRow::new("Other/Z.md"));
        rows.push(FileRow::new("Projects/pic.png"));
        Files::new(rows, Default::default())
    }

    fn base(views: &str) -> Base {
        Base::parse(&format!("filters:\n  and:\n    - file.hasTag(\"project\")\nformulas:\n  double: price * 2\nsummaries:\n  span: values.max() - values.min()\nviews:\n{views}")).unwrap()
    }

    fn names(r: &Results) -> Vec<String> {
        r.rows().map(|row| super::super::value::file_basename(&row.path).to_string()).collect()
    }

    #[test]
    fn filters_sort_limit_and_columns() {
        let b = base(
            "  - type: table\n    name: T\n    order: [file.name, status, formula.double]\n    sort:\n      - property: price\n        direction: DESC\n    filters:\n      not:\n        - status == \"done\"\n",
        );
        let r = run(&b, 0, &files(), None, 0, "");
        assert_eq!(names(&r), ["C", "A", "D"]);
        assert_eq!(r.columns.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["file name", "status", "double"]);
        assert_eq!(r.rows().next().unwrap().cells[2].as_ref().unwrap().display(), "14");
        assert!(r.columns[1].editable() && !r.columns[2].editable() && r.columns[0].editable());
        let mut limited = b.clone();
        limited.views[0].limit = Some(2);
        let r = run(&limited, 0, &files(), None, 0, "");
        assert_eq!((names(&r), r.total), (vec!["C".to_string(), "A".to_string()], 3));
        let r = run(&b, 0, &files(), None, 0, "TOD");
        assert_eq!(names(&r), ["C", "A"]);
        assert!(r.errors.is_empty());
        let csv = to_csv(&r);
        assert!(csv.starts_with("file name,status,double\r\nC.md,todo,14\r\n"), "{csv}");
        assert!(to_markdown(&r).contains("| C.md | todo | 14 |"));
    }

    /// A formula making a long list, on many rows: the view stops at its budgets (steps and
    /// values kept) and says so in the cells past them, rather than taking minutes and
    /// gigabytes (a hostile base found in review: 21 GB for 2000 notes).
    #[test]
    fn a_costly_formula_is_bounded_over_the_whole_view() {
        let items: Vec<String> = (0..50).map(|i| i.to_string()).collect();
        let row = |i: usize| {
            let mut r = FileRow::new(&format!("N{i}.md"));
            r.props.insert("l".into(), PropValue::List(items.clone()));
            r
        };
        let rows = (0..100).map(row).collect();
        let files = Files::new(rows, Default::default());
        let b = Base::parse(
            "formulas:\n  big: \"l.map(l.map(l.map(value)))\"\nviews:\n  - type: table\n    name: T\n    order: [formula.big]\n",
        )
        .unwrap();
        let r = run(&b, 0, &files, None, 0, "");
        let cells: Vec<&Cell> = r.rows().map(|row| &row.cells[0]).collect();
        assert_eq!(cells.len(), 100);
        let first = cells[0].as_ref().map(Value::size);
        assert!(first.is_ok_and(|n| n > 100_000), "{:?}", first.map_err(|e| e.clone()));
        let kept: usize = cells.iter().filter_map(|c| c.as_ref().ok()).map(Value::size).sum();
        assert!(kept <= MAX_VIEW_VALUES, "{kept}");
        assert!(cells.last().unwrap().as_ref().is_err_and(|e| e.contains("the view")));
    }

    #[test]
    fn groups_and_summaries() {
        let b = base(
            "  - type: kanban\n    name: Board\n    groupBy:\n      property: status\n      direction: ASC\n    order: [file.name, price, done, due]\n    summaries:\n      price: Sum\n      done: Checked\n      due: Range\n",
        );
        let r = run(&b, 0, &files(), None, 0, "");
        assert!(r.grouped);
        assert_eq!(r.groups.iter().map(|g| g.label.as_str()).collect::<Vec<_>>(), ["done", "todo", ""]);
        assert_eq!(r.groups[1].rows.len(), 2);
        let s = |cells: &[Option<Cell>], i: usize| cells[i].as_ref().unwrap().as_ref().unwrap().display();
        assert_eq!(s(&r.summaries, 1), "21");
        assert_eq!(s(&r.summaries, 2), "2");
        assert_eq!(s(&r.summaries, 3), "3 days");
        assert_eq!(s(&r.groups[1].summaries, 1), "10");
        let mut ordered = b.clone();
        ordered.views[0].group_order = Some(vec!["todo".into(), "waiting".into()]);
        let r = run(&ordered, 0, &files(), None, 0, "");
        assert_eq!(
            r.groups.iter().map(|g| (g.label.as_str(), g.rows.len())).collect::<Vec<_>>(),
            [("todo", 2), ("waiting", 0)]
        );
        let mut custom = b.clone();
        custom.views[0].summaries = vec![("price".into(), "span".into())];
        assert_eq!(s(&run(&custom, 0, &files(), None, 0, "").summaries, 1), "9");
        custom.views[0].summaries = vec![("price".into(), "nothing".into())];
        assert!(run(&custom, 0, &files(), None, 0, "").summaries[1].as_ref().unwrap().is_err());
        let json = to_json(&b, &r);
        assert_eq!(json["groups"][0]["rows"][0]["values"]["price"], 3.0);
    }

    #[test]
    fn broken_filters_and_formulas_are_reported() {
        let b = Base::parse(
            "filters: 'status ==== 1'\nformulas:\n  bad: '1 +'\nviews:\n  - type: table\n    order: [formula.bad]",
        )
        .unwrap();
        let r = run(&b, 0, &files(), None, 0, "");
        assert_eq!(r.shown(), 0);
        assert!(r.errors.len() >= 2, "{:?}", r.errors);
        let b = Base::parse("views:\n  - type: table\n    order: [formula.bad]\nformulas:\n  bad: '1 +'").unwrap();
        let r = run(&b, 0, &files(), None, 0, "");
        assert_eq!(r.shown(), 6);
        assert!(r.rows().next().unwrap().cells[0].is_err());
    }
}
