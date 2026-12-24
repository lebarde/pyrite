//! Evaluating a base's expressions on one file of the vault (a row), with the functions
//! Obsidian documents for bases. Bounded: an evaluation stops with an error after
//! [`MAX_STEPS`] steps, a list or a text past [`MAX_ITEMS`] or [`MAX_TEXT`], a formula reading
//! itself through others. An error is the cell's, never a panic.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use super::expr::{BinOp, Expr, UnOp};
use super::files::{Files, link_value};
use super::value::{
    self, Duration, MS_DAY, MS_HOUR, MS_MINUTE, MS_SECOND, Value, add_duration, civil, compare, list, text,
};

/// The most steps one evaluation takes.
pub const MAX_STEPS: u64 = 200_000;
/// The longest list an expression makes.
pub const MAX_ITEMS: usize = 100_000;
/// The longest text an expression makes.
pub const MAX_TEXT: usize = 1 << 20;
/// How deep formulas read formulas.
pub const MAX_FORMULA_DEPTH: usize = 32;
/// The most steps a whole view takes, all its rows together: each cell's own bound times
/// thousands of rows would keep the window busy for minutes (a few seconds' work at most).
pub const MAX_VIEW_STEPS: u64 = 20_000_000;

/// A value, or why there is none: a sentence, shown in the cell.
pub type Result<T> = std::result::Result<T, String>;

/// The formulas of a base, read once.
pub type Formulas = HashMap<String, std::result::Result<Expr, String>>;

/// Where an expression is evaluated: the vault, the base's formulas, the row's file, `this`.
pub struct Ctx<'a> {
    /// The vault.
    pub files: &'a Files,
    /// The base's.
    pub formulas: &'a Formulas,
    /// The row's file (none in a summary).
    pub row: Option<Arc<str>>,
    /// The file the base is shown for (`this`).
    pub this: Option<Arc<str>>,
    /// The moment `now()` gives (one for a whole view).
    pub now: i64,
    steps: Cell<u64>,
    /// The steps of the view this row is one of ([`MAX_VIEW_STEPS`]), when it counts them.
    view_steps: Option<&'a Cell<u64>>,
    memo: RefCell<HashMap<String, Value>>,
    reading: RefCell<Vec<String>>,
}

/// Names bound while a list's `filter`, `map` or `reduce` runs, or a summary's `values`.
#[derive(Clone, Default)]
pub struct Locals(Vec<(&'static str, Value)>);

impl Locals {
    /// These, and `name`, which hides another of that name.
    pub fn with(mut self, name: &'static str, v: Value) -> Locals {
        self.0.retain(|(n, _)| *n != name);
        self.0.push((name, v));
        self
    }

    fn get(&self, name: &str) -> Option<&Value> {
        self.0.iter().rev().find(|(n, _)| *n == name).map(|(_, v)| v)
    }
}

impl<'a> Ctx<'a> {
    /// A place to evaluate: the row's file, the file the base is in (`this`), and what time it is. The
    /// time is given, not asked: every row of a view gets the same one.
    pub fn new(
        files: &'a Files,
        formulas: &'a Formulas,
        row: Option<Arc<str>>,
        this: Option<Arc<str>>,
        now: i64,
    ) -> Ctx<'a> {
        Ctx {
            files,
            formulas,
            row,
            this,
            now,
            steps: Cell::new(0),
            view_steps: None,
            memo: RefCell::default(),
            reading: RefCell::default(),
        }
    }

    /// Evaluate `e` (a step count of its own: each cell gets the whole budget).
    pub fn eval(&self, e: &Expr) -> Result<Value> {
        self.steps.set(0);
        self.value(e, &Locals::default())
    }

    /// [`Self::eval`], with names of its own (`value`, `index`, in a list's functions).
    pub fn eval_with(&self, e: &Expr, locals: &Locals) -> Result<Value> {
        self.steps.set(0);
        self.value(e, locals)
    }

    /// Count this evaluation's steps in `view_steps` too, the whole view's.
    pub fn in_view(mut self, view_steps: &'a Cell<u64>) -> Ctx<'a> {
        self.view_steps = Some(view_steps);
        self
    }

    fn step(&self) -> Result<()> {
        if let Some(view) = self.view_steps {
            let n = view.get().saturating_add(1);
            view.set(n);
            if n > MAX_VIEW_STEPS {
                return Err(format!("the view takes more than {MAX_VIEW_STEPS} steps"));
            }
        }
        let n = self.steps.get().saturating_add(1);
        self.steps.set(n);
        if n > MAX_STEPS { Err(format!("the expression takes more than {MAX_STEPS} steps")) } else { Ok(()) }
    }

    /// A formula's value for the row (computed once per row).
    pub fn formula(&self, name: &str) -> Result<Value> {
        if let Some(v) = self.memo.borrow().get(name) {
            return Ok(v.clone());
        }
        let Some(found) = self.formulas.get(name) else {
            return Err(format!("there is no formula `{name}`"));
        };
        let expr = found.as_ref().map_err(|e| format!("formula `{name}`: {e}"))?;
        {
            let reading = self.reading.borrow();
            if reading.iter().any(|n| n == name) {
                return Err(format!("formula `{name}` reads itself"));
            }
            if reading.len() >= MAX_FORMULA_DEPTH {
                return Err("formulas read each other too deeply".into());
            }
        }
        self.reading.borrow_mut().push(name.to_string());
        let out = self.value(expr, &Locals::default());
        self.reading.borrow_mut().pop();
        let v = out?;
        self.memo.borrow_mut().insert(name.to_string(), v.clone());
        Ok(v)
    }

    fn value(&self, e: &Expr, locals: &Locals) -> Result<Value> {
        self.step()?;
        match e {
            Expr::Lit(v) => Ok(v.clone()),
            Expr::Name(n) => self.name(n, locals),
            Expr::List(items) => {
                let mut out = Vec::with_capacity(items.len());
                for i in items {
                    out.push(self.value(i, locals)?);
                }
                Ok(list(out))
            }
            Expr::Object(entries) => {
                let mut out = Vec::with_capacity(entries.len());
                for (k, v) in entries {
                    out.push((k.clone(), self.value(v, locals)?));
                }
                Ok(Value::Object(Arc::new(out)))
            }
            Expr::Unary(UnOp::Not, e) => Ok(Value::Bool(!self.value(e, locals)?.truthy())),
            Expr::Unary(UnOp::Neg, e) => Ok(match self.value(e, locals)? {
                Value::Duration(d) => Value::Duration(d.negated()),
                v => v.as_number().map_or(Value::Null, |n| Value::Number(-n)),
            }),
            Expr::Binary(BinOp::And, a, b) => {
                Ok(Value::Bool(self.value(a, locals)?.truthy() && self.value(b, locals)?.truthy()))
            }
            Expr::Binary(BinOp::Or, a, b) => {
                Ok(Value::Bool(self.value(a, locals)?.truthy() || self.value(b, locals)?.truthy()))
            }
            Expr::Binary(op, a, b) => {
                let (x, y) = (self.value(a, locals)?, self.value(b, locals)?);
                self.binary(*op, &x, &y)
            }
            Expr::Field(target, name) => match target.as_ref() {
                Expr::Name(ns) if ns == "note" && locals.get("note").is_none() => Ok(self.row_prop(name)),
                Expr::Name(ns) if ns == "formula" => self.formula(name),
                _ => {
                    let t = self.value(target, locals)?;
                    Ok(self.field(&t, name))
                }
            },
            Expr::Index(target, index) => {
                let i = self.value(index, locals)?;
                match target.as_ref() {
                    Expr::Name(ns) if ns == "note" => return Ok(self.row_prop(&i.display())),
                    Expr::Name(ns) if ns == "formula" => return self.formula(&i.display()),
                    _ => {}
                }
                let t = self.value(target, locals)?;
                Ok(match (&t, &i) {
                    (Value::List(l), _) => index_of(l.len(), &i).and_then(|k| l.get(k).cloned()).unwrap_or(Value::Null),
                    (Value::Str(s), _) => index_of(s.chars().count(), &i)
                        .and_then(|k| s.chars().nth(k))
                        .map_or(Value::Null, |c| text(c.to_string())),
                    _ => self.field(&t, &i.display()),
                })
            }
            Expr::Call(name, args) => self.call(name, args, locals),
            Expr::Method(target, name, args) => {
                let t = self.value(target, locals)?;
                self.method(&t, name, args, locals)
            }
        }
    }

    fn name(&self, n: &str, locals: &Locals) -> Result<Value> {
        if let Some(v) = locals.get(n) {
            return Ok(v.clone());
        }
        Ok(match n {
            "file" => self.row.as_ref().map_or(Value::Null, |p| Value::File(Arc::clone(p))),
            "this" => self.this.as_ref().map_or(Value::Null, |p| Value::File(Arc::clone(p))),
            "note" => match &self.row {
                Some(p) => Value::Object(Arc::new(self.files.props(p))),
                None => Value::Null,
            },
            "formula" => return Err("`formula` is read with a name: `formula.name`".into()),
            _ => self.row_prop(n),
        })
    }

    fn row_prop(&self, name: &str) -> Value {
        self.row.as_ref().map_or(Value::Null, |p| self.files.prop(p, name))
    }

    /// The file a value names: a file, a link, or a text holding a path or a link.
    pub fn file_of(&self, v: &Value) -> Option<Arc<str>> {
        let from = self.row.as_deref().or(self.this.as_deref()).unwrap_or("");
        match v {
            Value::File(p) => Some(Arc::clone(p)),
            Value::Link { target, .. } => self.files.resolve(target, from),
            Value::Str(s) => self.files.resolve(s, from),
            _ => None,
        }
    }

    /// `v.name`: a file's, a date's, a list's, an object's… Null when it has none.
    pub fn field(&self, v: &Value, name: &str) -> Value {
        match v {
            Value::File(p) => self.file_field(p, name),
            Value::Link { .. } => match self.file_of(v) {
                Some(p) => self.file_field(&p, name),
                None => Value::Null,
            },
            Value::Object(o) => o.iter().find(|(k, _)| k == name).map_or(Value::Null, |(_, v)| v.clone()),
            Value::Date { ms, .. } => {
                let t = civil(*ms);
                let n = |x: u32| Value::Number(f64::from(x));
                match name {
                    "year" => Value::Number(t.year as f64),
                    "month" => n(t.month),
                    "day" => n(t.day),
                    "hour" => n(t.hour),
                    "minute" => n(t.minute),
                    "second" => n(t.second),
                    "millisecond" => Value::Number(ms.rem_euclid(MS_SECOND) as f64),
                    _ => Value::Null,
                }
            }
            Value::Duration(d) => {
                let ms = d.approx_ms() as f64;
                let per = match name {
                    "years" => 365.0 * MS_DAY as f64,
                    "months" => 30.0 * MS_DAY as f64,
                    "weeks" => 7.0 * MS_DAY as f64,
                    "days" => MS_DAY as f64,
                    "hours" => MS_HOUR as f64,
                    "minutes" => MS_MINUTE as f64,
                    "seconds" => MS_SECOND as f64,
                    "milliseconds" => 1.0,
                    _ => return Value::Null,
                };
                Value::Number((ms / per).trunc())
            }
            Value::Str(s) if name == "length" => Value::Number(s.chars().count() as f64),
            Value::List(l) if name == "length" => Value::Number(l.len() as f64),
            _ => Value::Null,
        }
    }

    fn file_field(&self, path: &Arc<str>, name: &str) -> Value {
        let Some(r) = self.files.row(path) else { return Value::Null };
        let date = |t: Option<i64>| t.map_or(Value::Null, |ms| Value::Date { ms, time: true });
        let links =
            |ts: &[String]| list(ts.iter().map(|t| Value::Link { target: t.as_str().into(), display: None }).collect());
        match name {
            "name" => text(r.name.as_str()),
            "basename" => text(r.basename.as_str()),
            "path" => text(r.path.as_ref()),
            "folder" => text(r.folder.as_str()),
            "ext" => text(r.ext.as_str()),
            "size" => Value::Number(r.size as f64),
            "ctime" => date(r.ctime),
            "mtime" => date(r.mtime),
            "tags" => list(r.tags.iter().map(|t| text(format!("#{t}"))).collect()),
            "links" => links(&r.links),
            "embeds" => links(&r.embeds),
            "backlinks" => list(
                self.files
                    .backlinks(path)
                    .iter()
                    .map(|p| Value::Link { target: Arc::clone(p), display: None })
                    .collect(),
            ),
            "properties" => Value::Object(Arc::new(self.files.props(path))),
            "file" => Value::File(Arc::clone(path)),
            other => self.files.prop(path, other),
        }
    }

    /// Whether two values are the same: a link, a file and a path naming the same file are.
    pub fn equals(&self, a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Null, Value::Null) => true,
            (Value::Null, v) | (v, Value::Null) => v.is_empty(),
            (Value::Bool(x), Value::Bool(y)) => x == y,
            (Value::Number(x), Value::Number(y)) => x == y,
            (Value::Number(x), Value::Str(s)) | (Value::Str(s), Value::Number(x)) => s.trim().parse::<f64>() == Ok(*x),
            (Value::Bool(x), Value::Str(s)) | (Value::Str(s), Value::Bool(x)) => s.trim() == x.to_string(),
            (Value::Date { .. }, _) | (_, Value::Date { .. }) => match (a.as_date(), b.as_date()) {
                (Some((x, _)), Some((y, _))) => x == y,
                _ => false,
            },
            (Value::Duration(x), Value::Duration(y)) => x.approx_ms() == y.approx_ms(),
            (Value::List(x), Value::List(y)) => {
                x.len() == y.len() && x.iter().zip(y.iter()).all(|(i, j)| self.equals(i, j))
            }
            (Value::Link { .. } | Value::File(_), _) | (_, Value::Link { .. } | Value::File(_)) => {
                match (self.file_of(a), self.file_of(b)) {
                    (Some(x), Some(y)) => x == y,
                    _ => link_text(a) == link_text(b),
                }
            }
            (Value::Str(x), Value::Str(y)) => x == y,
            _ => a.display() == b.display() && a.type_name() == b.type_name(),
        }
    }

    fn binary(&self, op: BinOp, a: &Value, b: &Value) -> Result<Value> {
        use std::cmp::Ordering::*;
        let order = |want: &[std::cmp::Ordering]| -> Value {
            match ordered(a, b) {
                Some(o) => Value::Bool(want.contains(&o)),
                None => Value::Bool(false),
            }
        };
        Ok(match op {
            BinOp::Eq => Value::Bool(self.equals(a, b)),
            BinOp::Ne => Value::Bool(!self.equals(a, b)),
            BinOp::Lt => order(&[Less]),
            BinOp::Gt => order(&[Greater]),
            BinOp::Le => order(&[Less, Equal]),
            BinOp::Ge => order(&[Greater, Equal]),
            BinOp::Add => add(a, b)?,
            BinOp::Sub => sub(a, b),
            BinOp::Mul => match (a, b) {
                (Value::Duration(d), n) | (n, Value::Duration(d)) => {
                    n.as_number().map_or(Value::Null, |k| Value::Duration(d.scale(k)))
                }
                _ => arith(a, b, |x, y| x * y),
            },
            BinOp::Div => match (a, b) {
                (Value::Duration(x), Value::Duration(y)) if y.approx_ms() != 0 => {
                    Value::Number(x.approx_ms() as f64 / y.approx_ms() as f64)
                }
                (Value::Duration(d), n) => {
                    n.as_number().filter(|k| *k != 0.0).map_or(Value::Null, |k| Value::Duration(d.scale(1.0 / k)))
                }
                _ => arith(a, b, |x, y| x / y),
            },
            BinOp::Rem => arith(a, b, |x, y| x % y),
            BinOp::And | BinOp::Or => Value::Bool(false),
        })
    }

    fn call(&self, name: &str, args: &[Expr], locals: &Locals) -> Result<Value> {
        if name == "if" {
            let cond = self.arg(args, 0, locals)?.truthy();
            return if cond { self.arg(args, 1, locals) } else { self.arg(args, 2, locals) };
        }
        let mut a = Vec::with_capacity(args.len());
        for e in args {
            a.push(self.value(e, locals)?);
        }
        let first = a.first().cloned().unwrap_or(Value::Null);
        let first_text = first.display();
        Ok(match name {
            "now" => Value::Date { ms: self.now, time: true },
            "today" => Value::Date { ms: self.now.div_euclid(MS_DAY) * MS_DAY, time: false },
            "date" => match first {
                Value::Date { .. } => first,
                _ => value::parse_date(&first_text)
                    .map(|(ms, time)| Value::Date { ms, time })
                    .ok_or_else(|| format!("`{first_text}` isn't a date (YYYY-MM-DD HH:mm:ss)"))?,
            },
            "duration" => match first {
                Value::Duration(_) => first,
                _ => Value::Duration(
                    Duration::parse(&first_text).ok_or_else(|| format!("`{first_text}` isn't a duration"))?,
                ),
            },
            "number" => match &first {
                Value::Null => Value::Null,
                v => Value::Number(v.as_number().ok_or_else(|| format!("`{first_text}` isn't a number"))?),
            },
            "list" => match first {
                Value::List(_) => first,
                Value::Null => list(Vec::new()),
                v => list(vec![v]),
            },
            "link" => {
                let display = a.get(1).filter(|v| !matches!(v, Value::Null)).map(|v| Arc::from(v.display()));
                match &first {
                    Value::File(p) => Value::Link { target: Arc::clone(p), display },
                    Value::Link { target, .. } => Value::Link { target: Arc::clone(target), display },
                    _ if is_url(&first_text) => text(first_text),
                    _ => match link_value(&first_text) {
                        Some(Value::Link { target, display: d }) => Value::Link { target, display: display.or(d) },
                        _ => Value::Link { target: first_text.into(), display },
                    },
                }
            }
            "file" => self.file_of(&first).map_or(Value::Null, Value::File),
            "image" => match &first {
                Value::File(p) => Value::Image(Arc::clone(p)),
                Value::Link { target, .. } => Value::Image(self.file_of(&first).unwrap_or_else(|| Arc::clone(target))),
                _ => Value::Image(first_text.into()),
            },
            "icon" => Value::Icon(first_text.into()),
            "html" => Value::Html(first_text.into()),
            "escapeHTML" => text(escape_html(&first_text)),
            "max" | "min" => {
                let nums: Vec<f64> = a.iter().flat_map(Value::items).filter_map(|v| v.as_number()).collect();
                let pick = if name == "max" {
                    nums.iter().copied().reduce(f64::max)
                } else {
                    nums.iter().copied().reduce(f64::min)
                };
                pick.map_or(Value::Null, Value::Number)
            }
            "random" => Value::Number(pseudo_random(self.now, self.row.as_deref())),
            _ => return Err(format!("there is no function `{name}`")),
        })
    }

    fn arg(&self, args: &[Expr], i: usize, locals: &Locals) -> Result<Value> {
        match args.get(i) {
            Some(e) => self.value(e, locals),
            None => Ok(Value::Null),
        }
    }

    fn method(&self, t: &Value, name: &str, args: &[Expr], locals: &Locals) -> Result<Value> {
        // A list's functions that run an expression on each item.
        if let Value::List(items) = t
            && matches!(name, "filter" | "map" | "reduce")
        {
            return self.over_list(items, name, args, locals);
        }
        let mut a = Vec::with_capacity(args.len());
        for e in args {
            a.push(self.value(e, locals)?);
        }
        let arg = |i: usize| a.get(i).cloned().unwrap_or(Value::Null);
        let num_arg = |i: usize| a.get(i).and_then(Value::as_number);
        // Any value's.
        match name {
            "isTruthy" => return Ok(Value::Bool(t.truthy())),
            "isType" => {
                let want = arg(0).display().to_lowercase();
                let got = t.type_name();
                let ok = got == want || (want == "bool" && got == "boolean") || (want == "array" && got == "list");
                return Ok(Value::Bool(ok));
            }
            "toString" => return Ok(text(t.display())),
            "isEmpty" => return Ok(Value::Bool(t.is_empty())),
            _ => {}
        }
        let unknown = || Err(format!("a {} has no function `{name}`", t.type_name()));
        match t {
            Value::Str(s) => self.text_method(s, name, &a).map_or_else(unknown, Ok),
            Value::Number(n) => Ok(match name {
                "abs" => Value::Number(n.abs()),
                "ceil" => Value::Number(n.ceil()),
                "floor" => Value::Number(n.floor()),
                "round" => {
                    let digits = num_arg(0).unwrap_or(0.0).clamp(0.0, 15.0) as i32;
                    let k = 10f64.powi(digits);
                    Value::Number((n * k).round() / k)
                }
                "toFixed" => {
                    let p = num_arg(0).unwrap_or(0.0).clamp(0.0, 20.0) as usize;
                    text(format!("{n:.p$}"))
                }
                _ => return unknown(),
            }),
            Value::Date { ms, time } => Ok(match name {
                "date" => Value::Date { ms: ms.div_euclid(MS_DAY) * MS_DAY, time: false },
                "time" => {
                    let c = civil(*ms);
                    text(format!("{:02}:{:02}:{:02}", c.hour, c.minute, c.second))
                }
                "format" => text(crate::clock::format(&arg(0).display(), &civil(*ms))),
                "relative" => text(value::relative_text(*ms, self.now)),
                _ => {
                    let _ = time;
                    return unknown();
                }
            }),
            Value::List(items) => self.list_method(items, name, &a).map_or_else(unknown, Ok),
            Value::Object(o) => Ok(match name {
                "keys" => list(o.iter().map(|(k, _)| text(k.as_str())).collect()),
                "values" => list(o.iter().map(|(_, v)| v.clone()).collect()),
                _ => return unknown(),
            }),
            Value::Regex(r) => match name {
                "matches" => Ok(Value::Bool(r.re.is_match(&arg(0).display()))),
                _ => unknown(),
            },
            Value::Link { target, .. } => match name {
                "asFile" => Ok(self.file_of(t).map_or(Value::Null, Value::File)),
                "linksTo" => Ok(Value::Bool(self.file_of(t).is_some_and(|p| Some(p) == self.file_of(&arg(0))))),
                _ => {
                    // A link with a URL works as its text.
                    if is_url(target) { self.text_method(target, name, &a).map_or_else(unknown, Ok) } else { unknown() }
                }
            },
            Value::File(p) => self.file_method(p, name, &a).map_or_else(unknown, Ok),
            _ => unknown(),
        }
    }

    fn text_method(&self, s: &str, name: &str, a: &[Value]) -> Option<Value> {
        let arg = |i: usize| a.get(i).map(Value::display).unwrap_or_default();
        let all = || a.iter().flat_map(Value::items).map(|v| v.display()).collect::<Vec<_>>();
        let chars: Vec<char> = s.chars().collect();
        Some(match name {
            "contains" => Value::Bool(s.contains(arg(0).as_str())),
            "containsAll" => Value::Bool(all().iter().all(|x| s.contains(x.as_str()))),
            "containsAny" => Value::Bool(all().iter().any(|x| s.contains(x.as_str()))),
            "startsWith" => Value::Bool(s.starts_with(arg(0).as_str())),
            "endsWith" => Value::Bool(s.ends_with(arg(0).as_str())),
            "lower" => text(s.to_lowercase()),
            "upper" => text(s.to_uppercase()),
            "title" => text(title_case(s)),
            "trim" => text(s.trim()),
            "reverse" => text(chars.iter().rev().collect::<String>()),
            "repeat" => {
                let n = a.first().and_then(Value::as_number).unwrap_or(0.0).max(0.0) as usize;
                if s.len().saturating_mul(n) > MAX_TEXT {
                    return Some(Value::Null);
                }
                text(s.repeat(n))
            }
            "slice" => {
                let (from, to) = slice_bounds(chars.len(), a);
                text(chars.get(from..to).unwrap_or_default().iter().collect::<String>())
            }
            "split" => {
                let limit = a.get(1).and_then(Value::as_number).map(|n| n.max(0.0) as usize).unwrap_or(MAX_ITEMS);
                let parts: Vec<Value> = match a.first() {
                    Some(Value::Regex(r)) => r.re.split(s).take(limit).map(text).collect(),
                    _ => {
                        let sep = arg(0);
                        if sep.is_empty() {
                            chars.iter().take(limit).map(|c| text(c.to_string())).collect()
                        } else {
                            s.split(sep.as_str()).take(limit).map(text).collect()
                        }
                    }
                };
                list(parts)
            }
            "replace" => {
                let with = arg(1);
                let out = match a.first() {
                    Some(Value::Regex(r)) => {
                        let rep = with.replace("$&", "${0}");
                        if r.global() {
                            r.re.replace_all(s, rep.as_str()).into_owned()
                        } else {
                            r.re.replace(s, rep.as_str()).into_owned()
                        }
                    }
                    _ => {
                        let pat = arg(0);
                        if pat.is_empty() { s.to_string() } else { s.replace(pat.as_str(), &with) }
                    }
                };
                if out.len() > MAX_TEXT {
                    return Some(Value::Null);
                }
                text(out)
            }
            _ => return None,
        })
    }

    fn list_method(&self, items: &Arc<Vec<Value>>, name: &str, a: &[Value]) -> Option<Value> {
        let has = |x: &Value| items.iter().any(|i| self.equals(i, x));
        let wanted = || a.iter().flat_map(Value::items).collect::<Vec<_>>();
        let nums =
            || items.iter().filter_map(|v| if v.is_empty() { None } else { v.as_number() }).collect::<Vec<f64>>();
        Some(match name {
            "contains" => Value::Bool(a.first().is_some_and(has)),
            "containsAll" => Value::Bool(wanted().iter().all(has)),
            "containsAny" => Value::Bool(wanted().iter().any(has)),
            "join" => text(
                items
                    .iter()
                    .map(Value::display)
                    .collect::<Vec<_>>()
                    .join(&a.first().map(Value::display).unwrap_or_else(|| ",".into())),
            ),
            "reverse" => list(items.iter().rev().cloned().collect()),
            "sort" => {
                let mut v = items.as_ref().clone();
                v.sort_by(compare);
                list(v)
            }
            "unique" => {
                let mut out: Vec<Value> = Vec::new();
                for i in items.iter() {
                    if !out.iter().any(|o| self.equals(o, i)) {
                        out.push(i.clone());
                    }
                }
                list(out)
            }
            "flat" => {
                let mut out = Vec::new();
                for i in items.iter() {
                    out.extend(i.items());
                    if out.len() > MAX_ITEMS {
                        return Some(Value::Null);
                    }
                }
                list(out)
            }
            "slice" => {
                let (from, to) = slice_bounds(items.len(), a);
                list(items.get(from..to).unwrap_or_default().to_vec())
            }
            "sum" => Value::Number(nums().iter().sum()),
            "mean" | "average" => {
                let n = nums();
                if n.is_empty() { Value::Null } else { Value::Number(n.iter().sum::<f64>() / n.len() as f64) }
            }
            "median" => median(nums()).map_or(Value::Null, Value::Number),
            "stddev" => stddev(&nums()).map_or(Value::Null, Value::Number),
            "min" => nums().into_iter().reduce(f64::min).map_or(Value::Null, Value::Number),
            "max" => nums().into_iter().reduce(f64::max).map_or(Value::Null, Value::Number),
            "first" => items.first().cloned().unwrap_or(Value::Null),
            "last" => items.last().cloned().unwrap_or(Value::Null),
            _ => return None,
        })
    }

    fn over_list(&self, items: &Arc<Vec<Value>>, name: &str, args: &[Expr], locals: &Locals) -> Result<Value> {
        let Some(body) = args.first() else { return Err(format!("`{name}` takes an expression")) };
        match name {
            "filter" | "map" => {
                let mut out = Vec::new();
                for (i, v) in items.iter().enumerate() {
                    let l = locals.clone().with("value", v.clone()).with("index", Value::Number(i as f64));
                    let r = self.value(body, &l)?;
                    if name == "map" {
                        out.push(r);
                    } else if r.truthy() {
                        out.push(v.clone());
                    }
                }
                Ok(list(out))
            }
            _ => {
                let mut acc = self.arg(args, 1, locals)?;
                for (i, v) in items.iter().enumerate() {
                    let l =
                        locals.clone().with("value", v.clone()).with("index", Value::Number(i as f64)).with("acc", acc);
                    acc = self.value(body, &l)?;
                }
                Ok(acc)
            }
        }
    }

    fn file_method(&self, p: &Arc<str>, name: &str, a: &[Value]) -> Option<Value> {
        let row = self.files.row(p);
        Some(match name {
            "asLink" => Value::Link { target: Arc::clone(p), display: a.first().map(|d| Arc::from(d.display())) },
            "hasTag" => {
                let tags = row.map(|r| r.tags.as_slice()).unwrap_or_default();
                let wanted: Vec<String> = a
                    .iter()
                    .flat_map(Value::items)
                    .map(|v| v.display().trim_start_matches('#').to_lowercase())
                    .collect();
                Value::Bool(wanted.iter().any(|w| {
                    tags.iter().any(|t| {
                        let t = t.to_lowercase();
                        t == *w || t.strip_prefix(w.as_str()).is_some_and(|rest| rest.starts_with('/'))
                    })
                }))
            }
            "inFolder" => {
                let folder = row.map(|r| r.folder.as_str()).unwrap_or("");
                let want = a.first().map(Value::display).unwrap_or_default();
                let want = want.trim_matches('/');
                Value::Bool(
                    want.is_empty() || folder == want || folder.strip_prefix(want).is_some_and(|r| r.starts_with('/')),
                )
            }
            "hasProperty" => {
                let want = a.first().map(Value::display).unwrap_or_default();
                let want = want.strip_prefix("note.").unwrap_or(&want);
                Value::Bool(row.is_some_and(|r| r.props.keys().any(|k| k.eq_ignore_ascii_case(want))))
            }
            "hasLink" => {
                let Some(target) = a.first().and_then(|v| self.file_of(v)) else { return Some(Value::Bool(false)) };
                let links = row.map(|r| r.links.as_slice()).unwrap_or_default();
                Value::Bool(links.iter().any(|l| self.files.resolve(l, p).is_some_and(|x| x == target)))
            }
            _ => return None,
        })
    }
}

/// `"1d"` added to a date, a number to a number, texts joined.
fn add(a: &Value, b: &Value) -> Result<Value> {
    Ok(match (a, b) {
        (Value::Date { ms, time }, d) | (d, Value::Date { ms, time }) if d.as_duration().is_some() => {
            let dur = d.as_duration().unwrap_or_default();
            Value::Date { ms: add_duration(*ms, dur), time: *time || dur.ms % MS_DAY != 0 }
        }
        (Value::Duration(x), Value::Duration(y)) => Value::Duration(x.plus(*y)),
        (Value::List(x), Value::List(y)) => {
            if x.len().saturating_add(y.len()) > MAX_ITEMS {
                return Err(format!("a list holds at most {MAX_ITEMS} items"));
            }
            list(x.iter().chain(y.iter()).cloned().collect())
        }
        (Value::Number(_) | Value::Null | Value::Bool(_), Value::Number(_) | Value::Null | Value::Bool(_)) => {
            Value::Number(a.as_number().unwrap_or(0.0) + b.as_number().unwrap_or(0.0))
        }
        _ => {
            let joined = format!("{}{}", a.display(), b.display());
            if joined.len() > MAX_TEXT {
                return Err(format!("a text is at most {MAX_TEXT} bytes"));
            }
            text(joined)
        }
    })
}

fn sub(a: &Value, b: &Value) -> Value {
    match (a, b) {
        (Value::Date { ms: x, .. }, Value::Date { ms: y, .. }) => {
            Value::Duration(Duration { months: 0, ms: x.saturating_sub(*y) })
        }
        (Value::Date { ms, time }, d) if d.as_duration().is_some() => {
            let dur = d.as_duration().unwrap_or_default();
            Value::Date { ms: add_duration(*ms, dur.negated()), time: *time || dur.ms % MS_DAY != 0 }
        }
        (Value::Date { ms: x, .. }, s @ Value::Str(_)) => match s.as_date() {
            Some((y, _)) => Value::Duration(Duration { months: 0, ms: x.saturating_sub(y) }),
            None => Value::Null,
        },
        (Value::Duration(x), Value::Duration(y)) => Value::Duration(x.plus(y.negated())),
        _ => arith(a, b, |x, y| x - y),
    }
}

fn arith(a: &Value, b: &Value, f: impl Fn(f64, f64) -> f64) -> Value {
    let num = |v: &Value| match v {
        Value::Null => Some(0.0),
        v => v.as_number(),
    };
    match (num(a), num(b)) {
        (Some(x), Some(y)) => Value::Number(f(x, y)),
        _ => Value::Null,
    }
}

/// The order of two values for `<` and the like: `None` when they don't compare.
fn ordered(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    if a.is_empty() || b.is_empty() {
        return None;
    }
    match (a, b) {
        (Value::Date { .. }, _) | (_, Value::Date { .. }) => Some(a.as_date()?.0.cmp(&b.as_date()?.0)),
        (Value::Duration(_), _) | (_, Value::Duration(_)) => {
            Some(a.as_duration()?.approx_ms().cmp(&b.as_duration()?.approx_ms()))
        }
        (Value::Str(x), Value::Str(y)) => Some(x.cmp(y)),
        _ => a.as_number()?.partial_cmp(&b.as_number()?),
    }
}

fn link_text(v: &Value) -> String {
    match v {
        Value::Link { target, .. } => target.to_string(),
        Value::File(p) => p.strip_suffix(".md").unwrap_or(p).to_string(),
        v => v.display(),
    }
}

fn index_of(len: usize, i: &Value) -> Option<usize> {
    let n = i.as_number()?;
    if n.fract() != 0.0 {
        return None;
    }
    let k = if n < 0.0 { len as f64 + n } else { n };
    (k >= 0.0 && (k as usize) < len).then_some(k as usize)
}

/// `slice(start, end)`'s bounds in a length (negative counts from the end, as in JavaScript).
fn slice_bounds(len: usize, a: &[Value]) -> (usize, usize) {
    let at = |v: Option<&Value>, default: usize| -> usize {
        match v.and_then(Value::as_number) {
            None => default,
            Some(n) if n < 0.0 => (len as f64 + n).max(0.0) as usize,
            Some(n) => (n as usize).min(len),
        }
    };
    let from = at(a.first(), 0);
    let to = at(a.get(1), len);
    (from.min(to), to)
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = v.len() / 2;
    if v.len().is_multiple_of(2) { Some((v.get(mid - 1)? + v.get(mid)?) / 2.0) } else { v.get(mid).copied() }
}

/// The population's standard deviation.
fn stddev(v: &[f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    Some((v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64).sqrt())
}

pub(crate) fn summary_median(v: Vec<f64>) -> Option<f64> {
    median(v)
}

pub(crate) fn summary_stddev(v: &[f64]) -> Option<f64> {
    stddev(v)
}

fn title_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.chars() {
        if start {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        start = c.is_whitespace() || c == '-';
    }
    out
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// Whether a text is an address to open, by how it starts.
pub fn is_url(s: &str) -> bool {
    s.starts_with("http://") || s.starts_with("https://") || s.starts_with("mailto:")
}

/// A number in [0, 1) that stays the same for a row while the view is shown.
fn pseudo_random(seed: i64, row: Option<&str>) -> f64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (seed, row).hash(&mut h);
    (h.finish() >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::super::expr::parse;
    use super::super::files::{FileRow, Files};
    use super::*;
    use pyrite_model::PropValue;

    fn vault() -> Files {
        let mut a = FileRow::new("Books/Dune.md");
        a.props.insert("price".into(), PropValue::Text("12.5".into()));
        a.props.insert("age".into(), PropValue::Text("5".into()));
        a.props.insert("author".into(), PropValue::Text("[[Frank Herbert]]".into()));
        a.props.insert("due".into(), PropValue::Text("2025-01-31".into()));
        a.props.insert("genres".into(), PropValue::List(vec!["sf".into(), "classic".into()]));
        a.props.insert("status".into(), PropValue::Text("done".into()));
        a.tags = vec!["book/sf".into(), "fav".into()];
        a.links = vec!["Frank Herbert".into(), "Arrakis".into()];
        a.size = 1234;
        let b = FileRow::new("People/Frank Herbert.md");
        let c = FileRow::new("pics/cover.png");
        Files::new(vec![a, b, c], Default::default())
    }

    fn run(files: &Files, formulas: &Formulas, src: &str) -> String {
        let ctx = Ctx::new(files, formulas, Some("Books/Dune.md".into()), Some("People/Frank Herbert.md".into()), 0);
        match ctx.eval(&parse(src).unwrap()) {
            Ok(v) => v.display(),
            Err(e) => format!("error: {e}"),
        }
    }

    #[test]
    fn the_documented_examples_compute() {
        let f = vault();
        let mut formulas: Formulas = HashMap::new();
        formulas.insert("ppu".into(), parse("(price / age).toFixed(2)"));
        formulas.insert("formatted_price".into(), parse("if(price, price.toFixed(2) + \" dollars\")"));
        formulas.insert("loop".into(), parse("formula.loop2 + 1"));
        formulas.insert("loop2".into(), parse("formula.loop * 2"));
        let r = |s: &str| run(&f, &formulas, s);
        assert_eq!(r("formula.ppu"), "2.50");
        assert_eq!(r("formula.formatted_price"), "12.50 dollars");
        assert!(r("formula.loop").contains("reads itself"));
        assert_eq!(r("file.hasTag(\"book\")"), "true");
        assert_eq!(r("file.hasTag(\"bo\")"), "false");
        assert_eq!(r("file.inFolder(\"Books\") && !file.inFolder(\"Book\")"), "true");
        assert_eq!(r("file.hasLink(\"Frank Herbert\")"), "true");
        assert_eq!(r("author == this"), "true");
        assert_eq!(r("[author].contains(this)"), "true");
        assert_eq!(r("status != \"done\""), "false");
        assert_eq!(r("price > 2.1 && age >= 5"), "true");
        assert_eq!(r("file.name + ' ' + file.basename + ' ' + file.ext + ' ' + file.folder"), "Dune.md Dune md Books");
        assert_eq!(r("file.size"), "1234");
        assert_eq!(r("due + \"1M\""), "2025-02-28");
        assert_eq!(r("(date(\"2025-02-10\") - due).days"), "10");
        assert_eq!(r("date(\"2024-12-01\") + \"1M\" + \"4h\" + \"3m\""), "2025-01-01 04:03");
        assert_eq!(r("due.year * 100 + due.month"), "202501");
        assert_eq!(r("due.format(\"dddd D MMMM YYYY\")"), "Friday 31 January 2025");
        assert_eq!(r("genres.length + genres.join(\"|\").length"), "12");
        assert_eq!(r("genres.map(value.upper()).join()"), "SF,CLASSIC");
        assert_eq!(r("[1,2,3].reduce(acc + value, 0)"), "6");
        assert_eq!(r("[3,1,2].filter(value > 1).sort()"), "2, 3");
        assert_eq!(r("[1,[2,3]].flat().unique().reverse()"), "3, 2, 1");
        assert_eq!(r("[2, 4, 9].mean().round(3)"), "5");
        assert_eq!(r("\"a-b-c\".split(\"-\", 2)"), "a, b");
        assert_eq!(r("\"hello world\".title() + \"x\".repeat(3)"), "Hello Worldxxx");
        assert_eq!(r("\"a1b22\".replace(/[0-9]+/g, \"#\")"), "a#b#");
        assert_eq!(r("\"a1b22\".replace(/([a-z])/, \"$1$1\")"), "aa1b22");
        assert_eq!(r("/abc/.matches(\"abcde\")"), "true");
        assert_eq!(r("{\"k\": 1}.keys()"), "k");
        assert_eq!(r("max(1, 5, 3) - min(4, 2)"), "3");
        assert_eq!(r("number(\"3\") + number(true)"), "4");
        assert_eq!(r("list(1).length + list([1,2]).length"), "3");
        assert_eq!(r("author.asFile().path"), "People/Frank Herbert.md");
        assert_eq!(r("link(\"pics/cover.png\").asFile().ext"), "png");
        assert_eq!(r("file.links.length"), "2");
        assert_eq!(r("this.file.backlinks.length"), "1");
        assert_eq!(r("price.isType(\"number\") && genres.isType(\"list\")"), "true");
        assert_eq!(r("missing.isEmpty() && !price.isEmpty()"), "true");
        assert_eq!(r("note[\"price\"] * 2"), "25");
        assert_eq!(r("escapeHTML(\"<b>\")"), "&lt;b&gt;");
        assert_eq!(r("(duration(\"1d\") * 2).hours"), "48");
        assert_eq!(r("if(false, 1)"), "");
        assert!(r("nope(1)").starts_with("error"));
        assert!(r("price.nope()").starts_with("error"));
        assert!(r("date(\"soon\")").starts_with("error"));
    }

    #[test]
    fn evaluation_is_bounded() {
        let f = vault();
        let formulas: Formulas = HashMap::new();
        let r = |s: &str| run(&f, &formulas, s);
        assert!(r("[1,2,3,4,5,6,7,8,9,10].map([1,2,3,4,5,6,7,8,9,10].map([1,2,3,4,5,6,7,8,9,10].map([1,2,3,4,5,6,7,8,9,10].map([1,2,3,4,5,6,7,8,9,10].map(value)))))").starts_with("error"));
        assert_eq!(r("\"x\".repeat(100000000)"), "");
        assert_eq!(r("[1].slice(-5, 99)"), "1");
        assert_eq!(r("\"abc\".slice(2, 1)"), "");
        assert_eq!(r("[1,2][9]"), "");
        assert_eq!(r("1 / 0"), "Infinity");
    }
}
