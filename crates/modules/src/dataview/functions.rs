//! The functions a query calls, as Dataview's reference describes them. Those that take one value
//! take a list of them too, and answer a list ([`each`]).

use std::cmp::Ordering;
use std::sync::Arc;

use pyrite_value::{Duration, MS_DAY, MS_HOUR, MS_MINUTE, MS_SECOND, Value, civil, list, text};

use super::eval::{MAX_TEXT, Row, World, truthy};
use super::parse::{Expr, Op};
use crate::shared::{day_of, iso_week, month_name, weekday_name};

type Out = Result<Value, String>;

/// Call `name`. The functions given another one, `(x) => …`, get their arguments unread.
pub fn call(w: &World<'_>, name: &str, args: &[Expr], row: &Row) -> Out {
    if let Some(out) = with_function(w, name, args, row) {
        return out;
    }
    let args = args.iter().map(|a| w.eval(a, row)).collect::<Result<Vec<_>, _>>()?;
    let a = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
    if let Some(out) = strings(w, name, &args) {
        return out;
    }
    if let Some(out) = lists(w, name, &args) {
        return out;
    }
    if let Some(out) = numbers(w, name, &args) {
        return out;
    }
    if let Some(out) = dates(w, name, &args) {
        return out;
    }
    Ok(match name {
        "object" => {
            let pairs = args.chunks(2).filter_map(|p| Some((p.first()?.as_str()?.to_string(), p.get(1).cloned()?)));
            Value::Object(Arc::new(pairs.collect()))
        }
        "list" | "array" => list(args),
        "typeof" => text(match a(0).type_name() {
            "list" => "array",
            "file" => "link",
            t => t,
        }),
        "string" => text(w.show(&a(0))),
        "display" => text(match a(0) {
            Value::Link { target, display } => {
                display.map_or_else(|| pyrite_value::link_name(&target), |d| d.to_string())
            }
            v => w.show(&v),
        }),
        "link" => match a(0) {
            Value::Str(t) => Value::Link { target: t, display: args.get(1).and_then(Value::as_str).map(Arc::from) },
            Value::Link { target, display } => {
                Value::Link { target, display: args.get(1).and_then(Value::as_str).map(Arc::from).or(display) }
            }
            _ => Value::Null,
        },
        "embed" => a(0),
        "elink" => match (a(0), args.get(1)) {
            (Value::Str(url), Some(d)) => text(format!("[{}]({url})", d.display())),
            (Value::Str(url), None) => text(format!("[{url}]({url})")),
            _ => Value::Null,
        },
        "default" => each_with(w, a(0), &a(1), |v, other| if matches!(v, Value::Null) { other.clone() } else { v })?,
        "ldefault" => {
            if matches!(a(0), Value::Null) {
                a(1)
            } else {
                a(0)
            }
        }
        "choice" => {
            if truthy(&a(0)) {
                a(1)
            } else {
                a(2)
            }
        }
        "hash" => {
            let seed: String = args.iter().map(|v| v.display() + "\u{0}").collect();
            // FNV-1a: the same on every computer, for an order that looks shuffled and stays.
            let h =
                seed.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
            Value::Number((h >> 12) as f64)
        }
        "meta" => match a(0) {
            Value::Link { target, display } => {
                let (path, sub) = target.split_once('#').map_or((&*target, None), |(p, s)| (p, Some(s)));
                let kind = match sub {
                    Some(s) if s.starts_with('^') => "block",
                    Some(_) => "header",
                    None => "file",
                };
                Value::Object(Arc::new(vec![
                    ("display".into(), display.map_or(Value::Null, Value::Str)),
                    ("embed".into(), Value::Bool(false)),
                    ("path".into(), text(path)),
                    ("subpath".into(), sub.map_or(Value::Null, |s| text(s.trim_start_matches('^')))),
                    ("type".into(), text(kind)),
                ]))
            }
            _ => Value::Null,
        },
        _ => return Err(format!("there is no function `{}`", name.chars().take(40).collect::<String>())),
    })
}

/// The functions that take another one.
fn with_function(w: &World<'_>, name: &str, args: &[Expr], row: &Row) -> Option<Out> {
    let f = args.get(1).filter(|f| matches!(f, Expr::Lambda(..)));
    if !matches!(name, "filter" | "map" | "minby" | "maxby") && !(matches!(name, "all" | "any" | "none") && f.is_some())
    {
        return None;
    }
    let run = || -> Out {
        let f = f.ok_or_else(|| format!("{name}() takes a list and a function `(x) => …`"))?;
        let items = w.eval(args.first().ok_or("a list was expected")?, row)?;
        let items = items.items();
        let given = items.iter().map(|v| w.apply(f, std::slice::from_ref(v), row)).collect::<Result<Vec<_>, _>>()?;
        let mut pairs = items.iter().zip(&given);
        Ok(match name {
            "map" => list(given),
            "filter" => list(pairs.filter(|(_, g)| truthy(g)).map(|(v, _)| v.clone()).collect()),
            "all" => Value::Bool(pairs.all(|(_, g)| truthy(g))),
            "any" => Value::Bool(pairs.any(|(_, g)| truthy(g))),
            "none" => Value::Bool(!pairs.any(|(_, g)| truthy(g))),
            "minby" => pairs.min_by(|a, b| w.compare(a.1, b.1)).map_or(Value::Null, |(v, _)| v.clone()),
            _ => pairs.max_by(|a, b| w.compare(a.1, b.1)).map_or(Value::Null, |(v, _)| v.clone()),
        })
    };
    Some(run())
}

/// `f` on a value, or on each of a list's.
fn each(w: &World<'_>, v: Value, f: &impl Fn(Value) -> Out) -> Out {
    match v {
        Value::List(l) => {
            w.work(l.len())?;
            Ok(list(l.iter().map(|v| each(w, v.clone(), f)).collect::<Result<_, _>>()?))
        }
        v => f(v),
    }
}

/// `f` on a value and another, or on each of a list's and the other.
fn each_with(w: &World<'_>, v: Value, other: &Value, f: impl Fn(Value, &Value) -> Value) -> Out {
    each(w, v, &|v| Ok(f(v, other)))
}

/// A text's part from character `start` to `end`.
fn cut(s: &str, start: usize, end: usize) -> String {
    s.chars().skip(start).take(end.saturating_sub(start)).collect()
}

fn strings(w: &World<'_>, name: &str, args: &[Value]) -> Option<Out> {
    let a = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
    let s = |i: usize| args.get(i).and_then(Value::as_str).unwrap_or("").to_string();
    let n = |i: usize| args.get(i).and_then(Value::as_number);
    let on_text = |f: &dyn Fn(&str) -> Value| each(w, a(0), &|v| Ok(v.as_str().map_or(Value::Null, f)));
    // The patterns take their text second, the others first.
    let pattern = |p: &str, whole: bool| w.pattern(&if whole { format!("^(?:{p})$") } else { p.to_string() });
    Some(match name {
        "lower" => on_text(&|t| text(t.to_lowercase())),
        "upper" => on_text(&|t| text(t.to_uppercase())),
        "startswith" => on_text(&|t| Value::Bool(t.starts_with(&s(1)))),
        "endswith" => on_text(&|t| Value::Bool(t.ends_with(&s(1)))),
        "regextest" | "regexmatch" => pattern(&s(0), name == "regexmatch")
            .and_then(|re| each(w, a(1), &|v| Ok(Value::Bool(v.as_str().is_some_and(|t| re.is_match(t)))))),
        "regexreplace" => pattern(&s(1), false).map(|re| match a(0).as_str() {
            Some(t) => text(shortened(re.replace_all(t, s(2).as_str()).into_owned())),
            None => Value::Null,
        }),
        "replace" => {
            let (from, to) = (s(1), s(2));
            on_text(&|t| text(if from.is_empty() { t.to_string() } else { shortened(t.replace(&from, &to)) }))
        }
        "split" => pattern(&s(1), false).map(|re| match a(0).as_str() {
            Some(t) => {
                let most = n(2).map_or(usize::MAX, |n| n.max(0.0) as usize);
                list(re.split(t).take(most.min(100_000)).map(text).collect())
            }
            None => Value::Null,
        }),
        "padleft" | "padright" => {
            let pad = args.get(2).and_then(Value::as_str).and_then(|p| p.chars().next()).unwrap_or(' ');
            let to = n(1).unwrap_or(0.0).clamp(0.0, 10_000.0) as usize;
            on_text(&|t| {
                let more: String = std::iter::repeat_n(pad, to.saturating_sub(t.chars().count())).collect();
                text(if name == "padleft" { more + t } else { t.to_string() + &more })
            })
        }
        "substring" => {
            let start = n(1).unwrap_or(0.0).max(0.0) as usize;
            let end = n(2).map_or(usize::MAX, |n| n.max(0.0) as usize);
            on_text(&|t| text(cut(t, start, end)))
        }
        "truncate" => {
            let most = n(1).unwrap_or(0.0).max(0.0) as usize;
            let suffix = if args.len() > 2 { s(2) } else { "...".into() };
            on_text(&|t| {
                if t.chars().count() <= most {
                    return text(t);
                }
                text(cut(t, 0, most.saturating_sub(suffix.chars().count())) + &suffix)
            })
        }
        _ => return None,
    })
}

/// A text no longer than one may be.
fn shortened(mut t: String) -> String {
    if t.len() > MAX_TEXT {
        let end = (0..=MAX_TEXT).rev().find(|i| t.is_char_boundary(*i)).unwrap_or(0);
        t.truncate(end);
    }
    t
}

/// Whether `v` holds `what`: a key, an element, a part of a text.
fn contains(w: &World<'_>, v: &Value, what: &Value, fold: bool, exact: bool) -> bool {
    let folded = |t: &str| if fold { t.to_lowercase() } else { t.to_string() };
    match v {
        Value::Str(s) => folded(s).contains(&folded(&what.display())),
        Value::Object(o) => o.iter().any(|(k, _)| Some(k.as_str()) == what.as_str()),
        // An element that is a text may hold it, but for an exact look.
        Value::List(l) if exact => l.iter().any(|x| w.compare(x, what).is_eq()),
        Value::List(l) => l.iter().any(|x| match (x, what) {
            (Value::Str(_) | Value::List(_), _) => contains(w, x, what, fold, false),
            _ => w.compare(x, what).is_eq(),
        }),
        v => w.compare(v, what).is_eq(),
    }
}

fn lists(w: &World<'_>, name: &str, args: &[Value]) -> Option<Out> {
    let a = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
    let items = || if args.len() > 1 { args.to_vec() } else { a(0).items() };
    Some(Ok(match name {
        "contains" => Value::Bool(contains(w, &a(0), &a(1), false, false)),
        "icontains" => Value::Bool(contains(w, &a(0), &a(1), true, false)),
        "econtains" => Value::Bool(contains(w, &a(0), &a(1), false, true)),
        "containsword" => {
            let word = a(1).display().to_lowercase();
            let has = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|x| x == word);
            return Some(each(w, a(0), &|v| Ok(Value::Bool(v.as_str().is_some_and(has)))));
        }
        "extract" => {
            let keys = args.iter().skip(1).filter_map(Value::as_str);
            let field = |k: &str| Ok::<_, String>((k.to_string(), w.index(&a(0), &text(k))?));
            return Some(keys.map(field).collect::<Result<Vec<_>, _>>().map(|f| Value::Object(Arc::new(f))));
        }
        "sort" => {
            let mut l = a(0).items();
            l.sort_by(|x, y| w.compare(x, y));
            list(l)
        }
        "reverse" => {
            let mut l = a(0).items();
            l.reverse();
            list(l)
        }
        "length" => Value::Number(match a(0) {
            Value::Null => 0,
            Value::List(l) => l.len(),
            Value::Object(o) => o.len(),
            Value::Str(s) => s.chars().count(),
            _ => 1,
        } as f64),
        "nonnull" => list(a(0).items().into_iter().filter(|v| !matches!(v, Value::Null)).collect()),
        "firstvalue" => a(0).items().into_iter().find(|v| !matches!(v, Value::Null)).unwrap_or(Value::Null),
        "all" => Value::Bool(items().iter().all(truthy)),
        "any" => Value::Bool(items().iter().any(truthy)),
        "none" => Value::Bool(!items().iter().any(truthy)),
        "join" => {
            let between = args.get(1).and_then(Value::as_str).unwrap_or(", ");
            text(shortened(a(0).items().iter().map(|v| w.show(v)).collect::<Vec<_>>().join(between)))
        }
        "unique" => {
            let mut out: Vec<Value> = Vec::new();
            let l = a(0).items();
            for v in l {
                if let Err(e) = w.work(out.len()) {
                    return Some(Err(e));
                }
                if !out.iter().any(|x| w.compare(x, &v).is_eq()) {
                    out.push(v);
                }
            }
            list(out)
        }
        "flat" => {
            let depth = args.get(1).and_then(Value::as_number).unwrap_or(1.0).clamp(0.0, 32.0) as usize;
            let mut l = a(0).items();
            for _ in 0..depth {
                l = l.into_iter().flat_map(|v| if let Value::List(x) = v { x.to_vec() } else { vec![v] }).collect();
            }
            list(l)
        }
        "slice" => {
            let l = a(0).items();
            let place = |v: Option<&Value>, other: usize| match v.and_then(Value::as_number) {
                Some(n) if n < 0.0 => l.len().saturating_sub((-n) as usize),
                Some(n) => (n as usize).min(l.len()),
                None => other,
            };
            let (from, to) = (place(args.get(1), 0), place(args.get(2), l.len()));
            list(l.get(from..to.max(from)).unwrap_or_default().to_vec())
        }
        _ => return None,
    }))
}

fn numbers(w: &World<'_>, name: &str, args: &[Value]) -> Option<Out> {
    let a = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
    let on_number = |f: &dyn Fn(f64) -> f64| {
        each(w, a(0), &|v| Ok(if let Value::Number(n) = v { Value::Number(f(n)) } else { Value::Null }))
    };
    let items = || -> Vec<Value> {
        let l = if args.len() > 1 { args.to_vec() } else { a(0).items() };
        l.into_iter().filter(|v| !matches!(v, Value::Null)).collect()
    };
    let folded = |op: Op| {
        let mut l = items().into_iter();
        let Some(first) = l.next() else { return Ok(Value::Null) };
        l.try_fold(first, |x, y| w.binary(op, x, y))
    };
    let best = |wanted: Ordering| {
        items().into_iter().reduce(|x, y| if w.compare(&y, &x) == wanted { y } else { x }).unwrap_or(Value::Null)
    };
    Some(match name {
        "round" => {
            let digits = args.get(1).and_then(Value::as_number).unwrap_or(0.0).clamp(0.0, 15.0) as i32;
            let by = 10f64.powi(digits);
            on_number(&|n| (n * by).round() / by)
        }
        "trunc" => on_number(&f64::trunc),
        "floor" => on_number(&f64::floor),
        "ceil" => on_number(&f64::ceil),
        "min" => Ok(best(Ordering::Less)),
        "max" => Ok(best(Ordering::Greater)),
        "sum" => folded(Op::Add),
        "product" => folded(Op::Mul),
        "average" => {
            let n = items().len();
            folded(Op::Add)
                .and_then(|sum| if n == 0 { Ok(sum) } else { w.binary(Op::Div, sum, Value::Number(n as f64)) })
        }
        "reduce" => {
            let op = match a(1).as_str() {
                Some("+") => Op::Add,
                Some("-") => Op::Sub,
                Some("*") => Op::Mul,
                Some("/") => Op::Div,
                Some("&") => return Some(Ok(Value::Bool(a(0).items().iter().all(truthy)))),
                Some("|") => return Some(Ok(Value::Bool(a(0).items().iter().any(truthy)))),
                _ => return Some(Err("reduce() takes a list and one of \"+\" \"-\" \"*\" \"/\" \"&\" \"|\"".into())),
            };
            let mut l = a(0).items().into_iter();
            let first = l.next().unwrap_or(Value::Null);
            l.try_fold(first, |x, y| w.binary(op, x, y))
        }
        "number" => each(w, a(0), &|v| {
            Ok(match &v {
                Value::Number(_) => v,
                Value::Str(s) => {
                    let start = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
                    let signed = s.get(..start).is_some_and(|b| b.ends_with('-'));
                    let rest = s.get(start..).unwrap_or("");
                    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
                    let n: Option<f64> = rest.get(..end).and_then(|t| t.trim_end_matches('.').parse().ok());
                    n.map_or(Value::Null, |n| Value::Number(if signed { -n } else { n }))
                }
                _ => Value::Null,
            })
        }),
        "currencyformat" => Ok(match a(0) {
            Value::Number(n) => text(format!("{n:.2} {}", args.get(1).and_then(Value::as_str).unwrap_or("")).trim()),
            _ => Value::Null,
        }),
        _ => return None,
    })
}

fn dates(w: &World<'_>, name: &str, args: &[Value]) -> Option<Out> {
    let a = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
    Some(match name {
        "date" => each(w, a(0), &|v| {
            Ok(match (&v, args.get(1).and_then(Value::as_str)) {
                (Value::Date { .. }, _) => v,
                (Value::Str(s), Some(format)) => {
                    // The format's letters as Moment writes them.
                    let format = format.replace('y', "Y").replace('d', "D");
                    pyrite_value::date::parse_day(&format, s)
                        .map_or(Value::Null, |(y, m, d)| Value::Date { ms: crate::shared::day(y, m, d), time: false })
                }
                (Value::Str(s), None) => crate::shared::date(s.trim()).unwrap_or(Value::Null),
                (Value::Link { target, display }, _) => {
                    let named = display.as_deref().and_then(crate::shared::date);
                    named.or_else(|| crate::shared::date(&pyrite_value::link_name(target))).unwrap_or(Value::Null)
                }
                _ => Value::Null,
            })
        }),
        "dur" => each(w, a(0), &|v| {
            Ok(match &v {
                Value::Duration(_) => v,
                Value::Str(s) => crate::shared::duration(s).map_or(Value::Null, Value::Duration),
                _ => Value::Null,
            })
        }),
        "striptime" => each(w, a(0), &|v| {
            Ok(if let Value::Date { ms, .. } = v { Value::Date { ms: day_of(ms), time: false } } else { v })
        }),
        "localtime" => Ok(a(0)),
        "dateformat" => {
            let format = args.get(1).and_then(Value::as_str).unwrap_or("yyyy-MM-dd").to_string();
            each(w, a(0), &|v| {
                Ok(if let Value::Date { ms, .. } = v { text(date_format(&format, ms)) } else { Value::Null })
            })
        }
        "durationformat" => {
            let format = args.get(1).and_then(Value::as_str).unwrap_or("").to_string();
            each(w, a(0), &|v| {
                Ok(if let Value::Duration(d) = v { text(duration_format(&format, d)) } else { Value::Null })
            })
        }
        _ => return None,
    })
}

/// A format's pieces: a letter repeated, or a text copied as it is (between single quotes, or not
/// a letter).
fn pieces(format: &str) -> Vec<(Option<char>, usize, String)> {
    let mut out: Vec<(Option<char>, usize, String)> = Vec::new();
    let mut quoted = false;
    for c in format.chars().take(1000) {
        if c == '\'' {
            quoted = !quoted;
            continue;
        }
        let letter = (!quoted && c.is_ascii_alphabetic()).then_some(c);
        match out.last_mut() {
            Some((l, n, t)) if *l == letter => {
                *n += 1;
                t.push(c);
            }
            _ => out.push((letter, 1, c.to_string())),
        }
    }
    out
}

/// A date in Luxon's tokens, which the documentation names: `yyyy-MM-dd`, `cccc d MMMM`, `HH:mm`.
pub fn date_format(format: &str, ms: i64) -> String {
    let d = civil(ms);
    let pad = |n: i64, width: usize| format!("{n:0width$}");
    let mut out = String::new();
    for (letter, n, written) in pieces(format) {
        let part = match letter {
            Some('y') if n == 2 => pad(d.year.rem_euclid(100), 2),
            Some('y') => pad(d.year, n.min(4)),
            Some('M' | 'L') if n >= 4 => month_name(d.month).to_string(),
            Some('M' | 'L') if n == 3 => month_name(d.month).chars().take(3).collect(),
            Some('M' | 'L') => pad(d.month.into(), n),
            Some('d') => pad(d.day.into(), n.min(2)),
            Some('c' | 'E') if n >= 4 => weekday_name(d.weekday).to_string(),
            Some('c' | 'E') if n == 3 => weekday_name(d.weekday).chars().take(3).collect(),
            Some('c' | 'E') => pad((i64::from(d.weekday) + 6) % 7 + 1, 1),
            Some('H') => pad(d.hour.into(), n.min(2)),
            Some('h') => pad(if d.hour.is_multiple_of(12) { 12 } else { i64::from(d.hour % 12) }, n.min(2)),
            Some('m') => pad(d.minute.into(), n.min(2)),
            Some('s') => pad(d.second.into(), n.min(2)),
            Some('S') => pad(ms.rem_euclid(MS_SECOND), 3),
            Some('a') => if d.hour < 12 { "AM" } else { "PM" }.to_string(),
            Some('W') => pad(iso_week(ms).1, n.min(2)),
            Some('k') => pad(iso_week(ms).0, 4),
            Some('o') => pad((day_of(ms) - crate::shared::day(d.year, 1, 1)) / MS_DAY + 1, n.min(3)),
            Some('q') => pad(i64::from(d.month + 2) / 3, 1),
            _ => written,
        };
        out.push_str(&part);
    }
    out
}

/// A length of time in its tokens: each letter takes what the larger ones named leave.
fn duration_format(format: &str, d: Duration) -> String {
    let pieces = pieces(format);
    let named = |c: char| pieces.iter().any(|(l, ..)| *l == Some(c));
    let (mut months, mut ms) = (d.months, d.ms);
    let years = if named('y') { months / 12 } else { 0 };
    months -= years * 12;
    if !named('M') {
        ms = ms.saturating_add(months.saturating_mul(30 * MS_DAY));
        months = 0;
    }
    let mut values = vec![('y', years), ('M', months)];
    for (letter, unit) in
        [('w', 7 * MS_DAY), ('d', MS_DAY), ('h', MS_HOUR), ('m', MS_MINUTE), ('s', MS_SECOND), ('S', 1)]
    {
        let n = if named(letter) { ms / unit } else { 0 };
        ms -= n * unit;
        values.push((letter, n));
    }
    let part = |(letter, n, written): &(Option<char>, usize, String)| {
        let value = values.iter().find(|(l, _)| Some(*l) == *letter);
        value.map_or_else(|| written.clone(), |(_, v)| format!("{v:0width$}", width = (*n).min(10)))
    };
    pieces.iter().map(part).collect()
}
