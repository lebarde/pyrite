//! What an expression is worth for a row: a note, one of its tasks, or what a query made of them. A
//! field that isn't there is `null`, never an error: a vault's notes don't all say the same things.
//!
//! The work is counted ([`MAX_STEPS`]): a query that would never end ends with a message
//! (`a_query_that_does_too_much_stops`).

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

use pyrite_extend::{Item, Note, Sight, inline_tags};
use pyrite_model::PropValue;
use pyrite_value::{Duration, MS_DAY, MS_HOUR, MS_MINUTE, MS_SECOND, Value, add_duration, civil, list, natural, text};

use super::functions;
use super::parse::{Expr, Op};
use crate::shared::{day, day_of, duration_words, field_value, iso_week, monday, month_length};

/// Most values computed for a query: some seconds of work.
const MAX_STEPS: u64 = 20_000_000;
/// How deep functions call one another.
const MAX_CALLS: u32 = 200;
/// How deep tasks are nested, as values.
const MAX_CHILDREN: usize = 32;
/// The longest text a computation makes, in bytes.
pub const MAX_TEXT: usize = 1024 * 1024;
/// The note a row's value stands for, in the object that says what was added to it.
const PAGE: &str = "\u{0}page";

/// A row of a query.
#[derive(Clone, Debug, Default)]
pub struct Row {
    /// The note it is, or is from.
    pub page: Option<Arc<Note>>,
    /// The task it is, among the note's items.
    pub item: Option<usize>,
    /// What the query added: a group's `key` and `rows`, what a FLATTEN names, a function's
    /// arguments.
    pub extra: Vec<(Arc<str>, Value)>,
}

impl Row {
    /// A note.
    pub fn page(note: &Arc<Note>) -> Row {
        Row { page: Some(Arc::clone(note)), ..Row::default() }
    }

    /// Its task, when it is one.
    pub fn task(&self) -> Option<&Item> {
        self.page.as_ref()?.read.items.get(self.item?)
    }

    /// The row as a value, in a group's `rows`.
    pub fn value(&self, world: &World<'_>) -> Value {
        let Some(page) = &self.page else {
            return Value::Object(Arc::new(self.extra.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()));
        };
        let mut fields = match self.item {
            Some(i) => world.item(page, i, 0),
            None if self.extra.is_empty() => return Value::File(Arc::clone(&page.path)),
            None => vec![(PAGE.to_string(), Value::File(Arc::clone(&page.path)))],
        };
        fields.extend(self.extra.iter().map(|(k, v)| (k.to_string(), v.clone())));
        Value::Object(Arc::new(fields))
    }
}

/// What every row's expressions share.
pub struct World<'a> {
    /// The vault, the settings, the hour.
    pub sight: &'a Sight,
    /// The note the query is in.
    pub this: Option<Arc<Note>>,
    steps: Cell<u64>,
    calls: Cell<u32>,
    patterns: RefCell<HashMap<String, regex::Regex>>,
}

type Out = Result<Value, String>;

/// A field's name as it can be written in a query: small letters, dashes for spaces, no
/// punctuation.
pub fn canonical(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.trim().chars() {
        match c {
            c if c.is_whitespace() => out.push('-'),
            c if c.is_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii() => out.extend(c.to_lowercase()),
            _ => {}
        }
    }
    out
}

/// Whether a field called `written` is what a query calls `asked` (`wanted`: its canonical form).
fn is_named(written: &str, asked: &str, wanted: &str) -> bool {
    written == asked || (written.len() >= wanted.len() && canonical(written) == wanted)
}

/// Values given one after the other: none, one, or a list of them.
fn gathered(mut found: Vec<Value>) -> Value {
    if found.len() > 1 {
        return list(
            found.into_iter().flat_map(|v| if let Value::List(l) = v { l.to_vec() } else { vec![v] }).collect(),
        );
    }
    found.pop().unwrap_or(Value::Null)
}

/// A property as a value.
pub fn property(v: &PropValue) -> Value {
    match v {
        PropValue::Text(t) => field_value_of_property(t),
        PropValue::List(items) => list(items.iter().map(|t| field_value_of_property(t)).collect()),
        PropValue::Other { raw } => match pyrite_formats::yaml::parse(raw) {
            Ok(y) => y.as_map().first().map_or(Value::Null, |(_, v)| yaml(v, 0)),
            Err(_) => text(raw.as_str()),
        },
    }
}

/// A property's text: a comma doesn't make a list of it, YAML has its own.
fn field_value_of_property(t: &str) -> Value {
    if t.contains(',') && !t.starts_with("[[") && crate::shared::duration(t).is_none() {
        return text(t);
    }
    field_value(t)
}

fn yaml(y: &pyrite_formats::yaml::Yaml, depth: usize) -> Value {
    use pyrite_formats::yaml::Yaml;
    if depth > MAX_CHILDREN {
        return Value::Null;
    }
    match y {
        Yaml::Null => Value::Null,
        Yaml::Bool(b) => Value::Bool(*b),
        Yaml::Number(n) => Value::Number(*n),
        Yaml::Str(s) => field_value_of_property(s),
        Yaml::List(l) => list(l.iter().map(|v| yaml(v, depth + 1)).collect()),
        Yaml::Map(m) => Value::Object(Arc::new(m.iter().map(|(k, v)| (k.clone(), yaml(v, depth + 1))).collect())),
    }
}

/// The dates a task writes with an emoji, by the field each is.
const SHORTHANDS: &[(&str, &str)] = &[
    ("🗓️", "due"),
    ("🗓", "due"),
    ("📅", "due"),
    ("📆", "due"),
    ("✅", "completion"),
    ("➕", "created"),
    ("🛫", "start"),
    ("⏳", "scheduled"),
];

/// A task's dates written with an emoji.
fn shorthand(item: &Item, field: &str) -> Option<Value> {
    SHORTHANDS.iter().filter(|(_, f)| *f == field).find_map(|(emoji, _)| {
        let (_, after) = item.text.split_once(emoji)?;
        crate::shared::date(after.trim_start_matches(['\u{fe0f}', ' ']).get(..10)?)
    })
}

/// The tags of a note, each with those it is inside: `#a/b` is `#a` and `#a/b`.
fn tag_levels(tags: &[String]) -> Vec<Value> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        for (i, _) in tag.match_indices('/').chain(std::iter::once((tag.len(), ""))) {
            let level = format!("#{}", tag.get(..i).unwrap_or(tag));
            if !out.contains(&level) {
                out.push(level);
            }
        }
    }
    out.into_iter().map(text).collect()
}

/// A link to a note.
pub fn link_to(path: &str) -> Value {
    Value::Link { target: path.strip_suffix(".md").unwrap_or(path).into(), display: None }
}

/// A date written in a file's name: `2026-12-24`, or `20261224`.
fn day_in_name(name: &str) -> Option<Value> {
    let starts = name.char_indices().filter(|(i, c)| {
        c.is_ascii_digit() && !name.get(..*i).is_some_and(|b| b.ends_with(|p: char| p.is_ascii_digit()))
    });
    starts
        .filter_map(|(i, _)| {
            let rest = name.get(i..)?;
            let dashed = rest.get(..10).and_then(crate::shared::date);
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            dashed.or_else(|| {
                let t = rest.get(..8).filter(|_| digits == 8)?;
                crate::shared::date(&format!("{}-{}-{}", t.get(..4)?, t.get(4..6)?, t.get(6..8)?))
            })
        })
        .next()
}

/// The fields every note's `file` has.
const FILE_FIELDS: &[&str] = &[
    "path",
    "folder",
    "name",
    "link",
    "outlinks",
    "inlinks",
    "etags",
    "tags",
    "aliases",
    "lists",
    "tasks",
    "ctime",
    "cday",
    "mtime",
    "mday",
    "size",
    "ext",
    "starred",
    "day",
    "frontmatter",
];

impl<'a> World<'a> {
    /// The world of a query asked in the note `sight` is for.
    pub fn new(sight: &'a Sight) -> World<'a> {
        let this = sight.note.as_deref().and_then(|p| sight.vault.note(p)).map(Arc::clone);
        World { sight, this, steps: Cell::new(0), calls: Cell::new(0), patterns: RefCell::default() }
    }

    /// Count `n` values more.
    pub fn work(&self, n: usize) -> Result<(), String> {
        let done = self.steps.get().saturating_add(n as u64);
        self.steps.set(done);
        if done > MAX_STEPS { Err("the query does too much: narrow it with FROM or LIMIT".into()) } else { Ok(()) }
    }

    /// The pattern `p`, made once.
    pub fn pattern(&self, p: &str) -> Result<regex::Regex, String> {
        if let Some(re) = self.patterns.borrow().get(p) {
            return Ok(re.clone());
        }
        let re =
            regex::RegexBuilder::new(p).size_limit(1 << 20).build().map_err(|_| format!("`{p}` isn't a pattern"))?;
        let mut kept = self.patterns.borrow_mut();
        if kept.len() < 1000 {
            kept.insert(p.to_string(), re.clone());
        }
        Ok(re)
    }

    fn note(&self, path: &str) -> Option<&Arc<Note>> {
        self.sight.vault.note(path)
    }

    /// The note a link leads to.
    pub fn linked(&self, target: &str) -> Option<&Arc<Note>> {
        let from = self.this.as_ref().map_or("", |n| &n.path);
        self.sight.vault.resolve(target, from)
    }

    /// A field of a note.
    fn page_field(&self, note: &Arc<Note>, name: &str) -> Value {
        if name == "file" {
            let field = |f: &&str| (f.to_string(), self.file_field(note, f));
            return Value::Object(Arc::new(FILE_FIELDS.iter().map(field).collect()));
        }
        let wanted = canonical(name);
        let own = note.properties.iter().filter(|(k, _)| is_named(k, name, &wanted)).map(|(_, v)| property(v));
        let inline = note.read.fields.iter().filter(|(k, _)| is_named(k, name, &wanted)).map(|(_, v)| field_value(v));
        let mut found: Vec<Value> = own.chain(inline).collect();
        if name == "tags" && found.is_empty() {
            found = vec![list(tag_levels(&note.tags))];
        }
        gathered(found)
    }

    /// A field of a note's `file`.
    fn file_field(&self, note: &Arc<Note>, name: &str) -> Value {
        let at = |ms: Option<i64>, time: bool| match ms {
            Some(ms) => Value::Date { ms: if time { ms } else { day_of(ms) }, time },
            None => Value::Null,
        };
        let items = |tasks: bool| {
            let wanted = note.read.items.iter().enumerate().filter(|(_, i)| !tasks || i.status.is_some());
            list(wanted.map(|(i, _)| Value::Object(Arc::new(self.item(note, i, 0)))).collect())
        };
        let hashed = |tags: &[String]| list(tags.iter().map(|t| text(format!("#{t}"))).collect());
        match name {
            "name" => text(note.name()),
            "folder" => text(note.folder()),
            "path" => text(Arc::clone(&note.path)),
            "ext" => text("md"),
            "link" => link_to(&note.path),
            "size" => Value::Number(note.size as f64),
            "ctime" => at(note.created, true),
            "cday" => at(note.created, false),
            "mtime" => at(note.modified, true),
            "mday" => at(note.modified, false),
            "tags" => list(tag_levels(&note.tags)),
            "etags" => hashed(&note.tags),
            "inlinks" => list(self.sight.vault.linking_to(&note.path).iter().map(|p| link_to(p)).collect()),
            "outlinks" => {
                let link = |l: &pyrite_extend::Link| Value::Link {
                    target: l.target.as_str().into(),
                    display: l.display.as_deref().map(Arc::from),
                };
                list(note.links.iter().map(link).collect())
            }
            "aliases" => {
                let own = note.properties.get("aliases").or_else(|| note.properties.get("alias"));
                list(own.map(property).map_or(Vec::new(), |v| v.items()))
            }
            "tasks" => items(true),
            "lists" => items(false),
            "frontmatter" => {
                let fields = note.properties.iter().map(|(k, v)| (k.clone(), property(v)));
                Value::Object(Arc::new(fields.collect()))
            }
            "day" => day_in_name(note.name()).unwrap_or_else(|| match self.page_field(note, "date") {
                Value::Date { ms, .. } => Value::Date { ms: day_of(ms), time: false },
                _ => Value::Null,
            }),
            "starred" => Value::Bool(false),
            _ => Value::Null,
        }
    }

    /// A field of a note's item `i`.
    fn item_field(&self, note: &Arc<Note>, i: usize, item: &Item, name: &str, depth: usize) -> Option<Value> {
        let ticked = |i: &Item| matches!(i.status, Some('x' | 'X'));
        let own = item.fields.iter().filter(|(k, _)| is_named(k, name, &canonical(name)));
        let own: Vec<Value> = own.map(|(_, v)| field_value(v)).collect();
        if !own.is_empty() {
            return Some(gathered(own));
        }
        if let Some(date) = shorthand(item, name) {
            return Some(date);
        }
        Some(match name {
            "status" => item.status.map_or(Value::Null, |c| text(c.to_string())),
            "checked" => Value::Bool(item.status.is_some_and(|c| c != ' ')),
            "completed" => Value::Bool(ticked(item)),
            "fullyCompleted" => {
                Value::Bool(ticked(item) && descendants(note, i).all(|c| c.status.is_none() || ticked(c)))
            }
            "text" | "visual" => text(item.text.as_str()),
            "line" => Value::Number(item.line as f64),
            "lineCount" => Value::Number(item.lines as f64),
            "path" => text(Arc::clone(&note.path)),
            "section" | "link" => {
                let path = note.path.strip_suffix(".md").unwrap_or(&note.path);
                let part = match (&item.block_id, &item.heading) {
                    (Some(id), _) if name == "link" => format!("{path}#^{id}"),
                    (_, Some(h)) => format!("{path}#{h}"),
                    _ => path.to_string(),
                };
                Value::Link { target: part.into(), display: None }
            }
            "tags" => list(inline_tags(&item.text).into_iter().map(text).collect()),
            "outlinks" => {
                let links = pyrite_formats::wikilink_spans(&item.text);
                list(
                    links
                        .into_iter()
                        .map(|(_, l)| Value::Link { target: l.target.into(), display: l.alias.map(Arc::from) })
                        .collect(),
                )
            }
            "children" if depth >= MAX_CHILDREN => list(Vec::new()),
            "children" => {
                let object = |c: usize| Value::Object(Arc::new(self.item(note, c, depth + 1)));
                list(children(note, i).map(object).collect())
            }
            "task" => Value::Bool(item.status.is_some()),
            "annotated" => Value::Bool(!item.fields.is_empty()),
            "parent" => {
                item.parent.and_then(|p| note.read.items.get(p)).map_or(Value::Null, |p| Value::Number(p.line as f64))
            }
            "blockId" => item.block_id.as_deref().map_or(Value::Null, text),
            _ => return None,
        })
    }

    /// A note's item `i` as an object: its own fields, and the note its other fields are found in.
    fn item(&self, note: &Arc<Note>, i: usize, depth: usize) -> Vec<(String, Value)> {
        const OWN: &[&str] = &[
            "status",
            "checked",
            "completed",
            "fullyCompleted",
            "text",
            "visual",
            "line",
            "lineCount",
            "path",
            "section",
            "tags",
            "outlinks",
            "link",
            "children",
            "task",
            "annotated",
            "parent",
            "blockId",
        ];
        let Some(item) = note.read.items.get(i) else { return Vec::new() };
        let mut out: Vec<(String, Value)> = item.fields.iter().map(|(k, v)| (k.clone(), field_value(v))).collect();
        for (_, field) in SHORTHANDS {
            if let Some(date) = shorthand(item, field)
                && !out.iter().any(|(k, _)| k == field)
            {
                out.push((field.to_string(), date));
            }
        }
        out.extend(OWN.iter().filter_map(|f| Some((f.to_string(), self.item_field(note, i, item, f, depth)?))));
        out.push((PAGE.to_string(), Value::File(Arc::clone(&note.path))));
        out
    }

    /// What `name` is for a row.
    fn name(&self, row: &Row, name: &str) -> Value {
        if let Some((_, v)) = row.extra.iter().rev().find(|(k, _)| **k == *name) {
            return v.clone();
        }
        match name {
            "this" => return self.this.as_ref().map_or(Value::Null, |n| Value::File(Arc::clone(&n.path))),
            "row" => return row.value(self),
            _ => {}
        }
        if let (Some(page), Some(i), Some(item)) = (&row.page, row.item, row.task())
            && let Some(v) = self.item_field(page, i, item, name, 0)
        {
            return v;
        }
        if let Some(page) = &row.page {
            return self.page_field(page, name);
        }
        let wanted = canonical(name);
        row.extra.iter().find(|(k, _)| canonical(k) == wanted).map_or(Value::Null, |(_, v)| v.clone())
    }

    /// `value[key]`.
    pub fn index(&self, value: &Value, key: &Value) -> Out {
        self.work(1)?;
        Ok(match (value, key) {
            (Value::List(l), Value::Number(n)) => {
                // Out of the list, nothing; a place that isn't whole is none.
                let at = (*n >= 0.0 && n.fract() == 0.0).then_some(*n as usize);
                at.and_then(|i| l.get(i)).cloned().unwrap_or(Value::Null)
            }
            (Value::List(l), k) => {
                // A field of each: a list in it is spread.
                let mut out = Vec::with_capacity(l.len());
                for v in l.iter() {
                    match self.index(v, k)? {
                        Value::List(inner) => out.extend(inner.iter().cloned()),
                        v => out.push(v),
                    }
                }
                list(out)
            }
            (v, Value::Str(name)) => self.field(v, name),
            (Value::Str(s), Value::Number(n)) => {
                s.chars().nth(n.max(0.0) as usize).map_or(Value::Null, |c| text(c.to_string()))
            }
            _ => Value::Null,
        })
    }

    /// A field of a value.
    fn field(&self, value: &Value, name: &str) -> Value {
        match value {
            Value::File(path) => self.note(path).map_or(Value::Null, |n| self.page_field(n, name)),
            Value::Link { target, .. } => self.linked(target).map_or(Value::Null, |n| self.page_field(n, name)),
            Value::Object(o) => {
                let wanted = canonical(name);
                let own =
                    o.iter().rev().find(|(k, _)| k == name).or_else(|| o.iter().find(|(k, _)| canonical(k) == wanted));
                match own {
                    Some((_, v)) => v.clone(),
                    None => o.iter().find(|(k, _)| k == PAGE).map_or(Value::Null, |(_, p)| self.field(p, name)),
                }
            }
            Value::Date { ms, .. } => date_part(*ms, name),
            Value::Duration(d) => duration_part(*d, name),
            _ => Value::Null,
        }
    }

    /// What `e` is worth for `row`.
    pub fn eval(&self, e: &Expr, row: &Row) -> Out {
        self.work(1)?;
        Ok(match e {
            Expr::Lit(Value::Link { target, display }) if target.is_empty() => match &self.this {
                // `[[]]`: the note the query is in.
                Some(n) => Value::Link { target: Arc::clone(&n.path), display: display.clone() },
                None => Value::Null,
            },
            Expr::Lit(v) => v.clone(),
            Expr::Name(n) => self.name(row, n),
            Expr::Moment(m) => self.moment(m),
            Expr::Index(of, key) => {
                // `file.name`: the one field, not the whole of `file`.
                if let (Expr::Name(f), Expr::Lit(Value::Str(k)), Some(page)) = (&**of, &**key, &row.page)
                    && f == "file"
                    && !row.extra.iter().any(|(k, _)| **k == **f)
                {
                    return Ok(self.file_field(page, k));
                }
                if let (Expr::Index(this, file), Expr::Lit(Value::Str(k)), Some(note)) = (&**of, &**key, &self.this)
                    && matches!((&**this, &**file), (Expr::Name(t), Expr::Lit(Value::Str(f))) if t == "this" && &**f == "file")
                {
                    return Ok(self.file_field(note, k));
                }
                let (of, key) = (self.eval(of, row)?, self.eval(key, row)?);
                self.index(&of, &key)?
            }
            Expr::List(items) => list(items.iter().map(|i| self.eval(i, row)).collect::<Result<_, _>>()?),
            Expr::Object(fields) => {
                let field = |(k, v): &(String, Expr)| Ok::<_, String>((k.clone(), self.eval(v, row)?));
                Value::Object(Arc::new(fields.iter().map(field).collect::<Result<_, _>>()?))
            }
            Expr::Not(e) => Value::Bool(!truthy(&self.eval(e, row)?)),
            Expr::Minus(e) => match self.eval(e, row)? {
                Value::Number(n) => Value::Number(-n),
                Value::Duration(d) => Value::Duration(d.negated()),
                Value::Null => Value::Null,
                v => return Err(format!("a {} has no opposite", v.type_name())),
            },
            // The second isn't looked at when the first decides.
            Expr::Binary(Op::And, a, b) => Value::Bool(truthy(&self.eval(a, row)?) && truthy(&self.eval(b, row)?)),
            Expr::Binary(Op::Or, a, b) => Value::Bool(truthy(&self.eval(a, row)?) || truthy(&self.eval(b, row)?)),
            Expr::Binary(op, a, b) => self.binary(*op, self.eval(a, row)?, self.eval(b, row)?)?,
            Expr::Call(name, args) => functions::call(self, name, args, row)?,
            Expr::Lambda(..) => return Err("a function `(x) => …` is given to another one, such as filter".into()),
        })
    }

    /// Call `(x) => …` with `args`.
    pub fn apply(&self, f: &Expr, args: &[Value], row: &Row) -> Out {
        let Expr::Lambda(names, body) = f else { return Err("a function `(x) => …` was expected".into()) };
        if self.calls.get() >= MAX_CALLS {
            return Err("functions nested too deep".into());
        }
        self.calls.set(self.calls.get() + 1);
        let mut inner = row.clone();
        inner.extra.extend(names.iter().zip(args).map(|(n, v)| (Arc::from(n.as_str()), v.clone())));
        let out = self.eval(body, &inner);
        self.calls.set(self.calls.get().saturating_sub(1));
        out
    }

    fn moment(&self, name: &str) -> Value {
        let (now, today) = (self.sight.now, self.sight.today());
        let d = civil(today);
        let end = |ms: i64| Value::Date { ms: ms.saturating_add(MS_DAY - 1), time: true };
        let at = |ms: i64| Value::Date { ms, time: false };
        match name {
            "now" => Value::Date { ms: now, time: true },
            "tomorrow" => at(today.saturating_add(MS_DAY)),
            "yesterday" => at(today.saturating_sub(MS_DAY)),
            "sow" | "start-of-week" => at(monday(today)),
            "eow" | "end-of-week" => end(monday(today).saturating_add(6 * MS_DAY)),
            "som" => at(day(d.year, d.month, 1)),
            "eom" => end(day(d.year, d.month, month_length(d.year, d.month))),
            "soy" => at(day(d.year, 1, 1)),
            "eoy" => end(day(d.year, 12, 31)),
            _ => at(today),
        }
    }

    /// `a op b`.
    pub fn binary(&self, op: Op, a: Value, b: Value) -> Out {
        use Value::{Date, List, Null, Number, Str};
        let wrong =
            |a: &Value, b: &Value| Err(format!("a {} and a {} don't go together here", a.type_name(), b.type_name()));
        let order = |wanted: fn(Ordering) -> bool| Ok(Value::Bool(wanted(self.compare(&a, &b))));
        match op {
            Op::Eq => order(Ordering::is_eq),
            Op::Ne => order(Ordering::is_ne),
            Op::Lt => order(Ordering::is_lt),
            Op::Le => order(Ordering::is_le),
            Op::Gt => order(Ordering::is_gt),
            Op::Ge => order(Ordering::is_ge),
            Op::Add => Ok(match (&a, &b) {
                (Number(x), Number(y)) => Number(x + y),
                (Str(_), _) | (_, Str(_)) => {
                    let joined = self.show(&a) + &self.show(&b);
                    self.work(joined.len() / 64)?;
                    if joined.len() > MAX_TEXT {
                        return Err("a text too long".into());
                    }
                    text(joined)
                }
                (Null, _) | (_, Null) => Null,
                (Date { ms, time }, Value::Duration(d)) | (Value::Duration(d), Date { ms, time }) => {
                    moved(*ms, *time, *d)
                }
                (Value::Duration(x), Value::Duration(y)) => Value::Duration(x.plus(*y)),
                (List(x), List(y)) => {
                    self.work(x.len() + y.len())?;
                    list(x.iter().chain(y.iter()).cloned().collect())
                }
                _ => return wrong(&a, &b),
            }),
            Op::Sub => Ok(match (&a, &b) {
                (Number(x), Number(y)) => Number(x - y),
                (Null, _) | (_, Null) => Null,
                (Date { ms: x, .. }, Date { ms: y, .. }) => {
                    Value::Duration(Duration { months: 0, ms: x.saturating_sub(*y) })
                }
                (Date { ms, time }, Value::Duration(d)) => moved(*ms, *time, d.negated()),
                (Value::Duration(x), Value::Duration(y)) => Value::Duration(x.plus(y.negated())),
                _ => return wrong(&a, &b),
            }),
            Op::Mul => Ok(match (&a, &b) {
                (Number(x), Number(y)) => Number(x * y),
                (Null, _) | (_, Null) => Null,
                (Value::Duration(d), Number(n)) | (Number(n), Value::Duration(d)) => Value::Duration(d.scale(*n)),
                (Str(s), Number(n)) | (Number(n), Str(s)) => {
                    let times = n.clamp(0.0, 10_000.0) as usize;
                    self.work(times)?;
                    if s.len().saturating_mul(times) > MAX_TEXT {
                        return Err("a text too long".into());
                    }
                    text(s.repeat(times))
                }
                _ => return wrong(&a, &b),
            }),
            Op::Div | Op::Mod => Ok(match (&a, &b) {
                (Number(x), Number(y)) if op == Op::Mod => Number(x % y),
                (Number(x), Number(y)) => Number(x / y),
                (Null, _) | (_, Null) => Null,
                (Value::Duration(d), Number(n)) if *n != 0.0 && op == Op::Div => Value::Duration(d.scale(1.0 / n)),
                _ => return wrong(&a, &b),
            }),
            Op::And | Op::Or => Ok(Value::Bool(false)),
        }
    }

    /// The order of two values: nothing first, then by their kinds, then by what they say. Two links
    /// to the same note are equal, however each is written.
    pub fn compare(&self, a: &Value, b: &Value) -> Ordering {
        match (a, b) {
            (Value::Null, Value::Null) => Ordering::Equal,
            (Value::Null, _) => Ordering::Less,
            (_, Value::Null) => Ordering::Greater,
            (Value::Number(x), Value::Number(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
            (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
            (Value::Str(x), Value::Str(y)) => {
                if x == y {
                    Ordering::Equal
                } else {
                    natural(x, y)
                }
            }
            (Value::Date { ms: x, .. }, Value::Date { ms: y, .. }) => x.cmp(y),
            (Value::Duration(x), Value::Duration(y)) => x.approx_ms().cmp(&y.approx_ms()),
            (Value::List(x), Value::List(y)) => {
                let each = x.iter().zip(y.iter()).map(|(i, j)| self.compare(i, j)).find(|o| o.is_ne());
                each.unwrap_or_else(|| x.len().cmp(&y.len()))
            }
            (Value::Link { .. } | Value::File(_), Value::Link { .. } | Value::File(_)) => {
                let (x, y) = (self.place(a), self.place(b));
                if x == y { Ordering::Equal } else { natural(&x, &y) }
            }
            (Value::Object(x), Value::Object(y)) => {
                let each = x.iter().zip(y.iter()).map(|(i, j)| i.0.cmp(&j.0).then_with(|| self.compare(&i.1, &j.1)));
                each.into_iter().find(|o| o.is_ne()).unwrap_or_else(|| x.len().cmp(&y.len()))
            }
            _ => a.type_name().cmp(b.type_name()),
        }
    }

    /// Where a link leads: its note's path and what follows `#`, else what it says.
    fn place(&self, v: &Value) -> String {
        match v {
            Value::File(p) => p.to_string(),
            Value::Link { target, .. } => {
                let (note, part) = target.split_once('#').map_or((&**target, ""), |(n, p)| (n, p));
                match self.linked(note) {
                    Some(n) if part.is_empty() => n.path.to_string(),
                    Some(n) => format!("{}#{part}", n.path),
                    None => target.to_string(),
                }
            }
            _ => String::new(),
        }
    }

    /// A value in Markdown, as a row shows it.
    pub fn show(&self, v: &Value) -> String {
        match v {
            Value::Null => "-".into(),
            Value::Date { ms, time } => {
                let format = if *time { self.sight.text("timeFormat") } else { self.sight.text("dateFormat") };
                let format = if format.is_empty() { "YYYY-MM-DD" } else { format };
                pyrite_value::date::format(format, &civil(*ms))
            }
            Value::Duration(d) => duration_words(*d),
            Value::Link { target, display } => {
                let shown = display.as_deref().map_or_else(|| pyrite_value::link_name(target), str::to_string);
                format!("[[{target}|{shown}]]")
            }
            Value::File(path) => self.show(&link_to(path)),
            Value::List(l) => l.iter().map(|v| self.show(v)).collect::<Vec<_>>().join(", "),
            Value::Object(o) => {
                let fields = o.iter().filter(|(k, _)| k != PAGE).map(|(k, v)| format!("{k}: {}", self.show(v)));
                format!("{{ {} }}", fields.collect::<Vec<_>>().join(", "))
            }
            v => v.display(),
        }
    }
}

/// Whether a condition holds on a value.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Duration(d) => d.months != 0 || d.ms != 0,
        v => v.truthy(),
    }
}

/// A date moved; a day moved by hours is a moment.
fn moved(ms: i64, time: bool, d: Duration) -> Value {
    let ms = add_duration(ms, d);
    Value::Date { ms, time: time || ms.rem_euclid(MS_DAY) != 0 }
}

fn date_part(ms: i64, name: &str) -> Value {
    let d = civil(ms);
    let n = |n: i64| Value::Number(n as f64);
    match name {
        "year" => n(d.year),
        "month" => n(d.month.into()),
        "day" => n(d.day.into()),
        "hour" => n(d.hour.into()),
        "minute" => n(d.minute.into()),
        "second" => n(d.second.into()),
        "millisecond" => n(ms.rem_euclid(MS_SECOND)),
        "weekyear" | "week" => n(iso_week(ms).1),
        // Monday is 1, Sunday 7.
        "weekday" => n((i64::from(d.weekday) + 6) % 7 + 1),
        _ => Value::Null,
    }
}

fn duration_part(d: Duration, name: &str) -> Value {
    let whole = |unit: i64| Value::Number((d.ms / unit) as f64);
    match name {
        "years" | "year" => Value::Number((d.months / 12) as f64),
        "months" | "month" => Value::Number(d.months as f64),
        "weeks" | "week" => whole(7 * MS_DAY),
        "days" | "day" => whole(MS_DAY),
        "hours" | "hour" => whole(MS_HOUR),
        "minutes" | "minute" => whole(MS_MINUTE),
        "seconds" | "second" => whole(MS_SECOND),
        _ => Value::Null,
    }
}

/// The items nested in item `i`, whatever the depth: they follow it.
pub fn descendants(note: &Note, i: usize) -> impl Iterator<Item = &Item> {
    note.read.items.iter().skip(i + 1).take_while(move |c| c.parent.is_some_and(|p| p >= i))
}

/// The places of the items nested right in item `i`.
pub fn children(note: &Note, i: usize) -> impl Iterator<Item = usize> {
    descendants(note, i).enumerate().filter(move |(_, c)| c.parent == Some(i)).map(move |(k, _)| i + 1 + k)
}
