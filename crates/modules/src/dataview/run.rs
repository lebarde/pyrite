//! A query run: its rows found, then each step applied to them in the order written, as the
//! documentation says (a LIMIT before a SORT limits what is sorted).

use std::collections::HashSet;
use std::sync::Arc;

use pyrite_extend::Note;
use pyrite_value::{Value, list};

use super::eval::{Row, World, truthy};
use super::parse::{Named, Query, Show, Source, Step};

/// What a query found.
pub struct Found {
    /// Its rows.
    pub rows: Vec<Row>,
    /// They are groups: what they are grouped by.
    pub grouped: Option<String>,
}

/// The notes of a source.
fn notes(w: &World<'_>, source: &Source) -> Result<Vec<Arc<Note>>, String> {
    let vault = &w.sight.vault;
    let named = |target: &str| match (target.trim_start_matches('#').is_empty(), &w.this) {
        (true, this) => this.clone(),
        (false, _) => w.linked(target).map(Arc::clone),
    };
    // The notes named once, then asked of each.
    let tests = Test::of(w, source, &named)?;
    w.work(vault.notes().len())?;
    Ok(vault.notes().iter().filter(|n| tests.holds(n)).map(Arc::clone).collect())
}

/// A source made ready to be asked of each note.
enum Test {
    All,
    Tag(String),
    /// A folder's notes, else the note at a path.
    Under(String),
    Among(HashSet<Arc<str>>),
    Not(Box<Test>),
    And(Box<Test>, Box<Test>),
    Or(Box<Test>, Box<Test>),
}

impl Test {
    fn of(w: &World<'_>, source: &Source, named: &impl Fn(&str) -> Option<Arc<Note>>) -> Result<Test, String> {
        let vault = &w.sight.vault;
        let both = |a: &Source, b: &Source| {
            Ok::<_, String>((Box::new(Test::of(w, a, named)?), Box::new(Test::of(w, b, named)?)))
        };
        Ok(match source {
            Source::All => Test::All,
            Source::Tag(t) => Test::Tag(t.to_lowercase()),
            Source::Path(p) => {
                let p = p.trim_matches('/');
                let folder = format!("{p}/");
                if p.is_empty() {
                    Test::All
                } else if vault.notes().iter().any(|n| n.path.starts_with(&folder)) {
                    Test::Under(folder)
                } else {
                    let file = if p.ends_with(".md") { p.to_string() } else { format!("{p}.md") };
                    Test::Among(vault.note(&file).map(|n| Arc::clone(&n.path)).into_iter().collect())
                }
            }
            Source::LinksTo(t) => {
                let note = named(t);
                Test::Among(note.map_or(HashSet::new(), |n| vault.linking_to(&n.path).iter().map(Arc::clone).collect()))
            }
            Source::LinkedFrom(t) => {
                let note = named(t);
                let linked = note.iter().flat_map(|n| {
                    n.links.iter().filter_map(|l| vault.resolve(&l.target, &n.path)).map(|l| Arc::clone(&l.path))
                });
                Test::Among(linked.collect())
            }
            Source::Not(s) => Test::Not(Box::new(Test::of(w, s, named)?)),
            Source::And(a, b) => {
                let (a, b) = both(a, b)?;
                Test::And(a, b)
            }
            Source::Or(a, b) => {
                let (a, b) = both(a, b)?;
                Test::Or(a, b)
            }
        })
    }

    fn holds(&self, n: &Note) -> bool {
        match self {
            Test::All => true,
            Test::Tag(t) => n.tags.iter().any(|x| {
                let x = x.to_lowercase();
                x == *t || x.strip_prefix(t.as_str()).is_some_and(|r| r.starts_with('/'))
            }),
            Test::Under(folder) => n.path.starts_with(folder.as_str()),
            Test::Among(paths) => paths.contains(&n.path),
            Test::Not(t) => !t.holds(n),
            Test::And(a, b) => a.holds(n) && b.holds(n),
            Test::Or(a, b) => a.holds(n) || b.holds(n),
        }
    }
}

/// Run `q`.
pub fn run(w: &World<'_>, q: &Query) -> Result<Found, String> {
    let notes = notes(w, &q.source)?;
    let mut rows: Vec<Row> = if matches!(q.show, Show::Task) {
        let tasks = |n: &Arc<Note>| {
            let n = Arc::clone(n);
            let of = |i: usize| Row { page: Some(Arc::clone(&n)), item: Some(i), extra: Vec::new() };
            let tasks = n.read.items.iter().enumerate().filter(|(_, t)| t.status.is_some());
            tasks.map(|(i, _)| of(i)).collect::<Vec<_>>()
        };
        notes.iter().flat_map(tasks).collect()
    } else {
        notes.iter().map(Row::page).collect()
    };
    let mut grouped = None;
    for step in &q.steps {
        w.work(rows.len())?;
        rows = match step {
            Step::Where(e) => {
                let mut kept = Vec::new();
                for row in rows {
                    if truthy(&w.eval(e, &row)?) {
                        kept.push(row);
                    }
                }
                kept
            }
            Step::Sort(keys) => sorted(w, rows, keys)?,
            Step::Group(by) => {
                grouped = Some(by.name.clone());
                group(w, rows, by)?
            }
            Step::Flatten(what) => flatten(w, rows, what)?,
            Step::Limit(e) => {
                let Value::Number(n) = w.eval(e, &Row::default())? else {
                    return Err("LIMIT is followed by a number".into());
                };
                rows.truncate(n.max(0.0) as usize);
                rows
            }
        };
    }
    Ok(Found { rows, grouped })
}

fn sorted(w: &World<'_>, rows: Vec<Row>, keys: &[(super::parse::Expr, bool)]) -> Result<Vec<Row>, String> {
    let mut keyed = Vec::with_capacity(rows.len());
    for row in rows {
        let values = keys.iter().map(|(e, _)| w.eval(e, &row)).collect::<Result<Vec<_>, _>>()?;
        keyed.push((values, row));
    }
    keyed.sort_by(|(a, _), (b, _)| {
        let each = a.iter().zip(b).zip(keys).map(|((x, y), (_, last_first))| {
            let o = w.compare(x, y);
            if *last_first { o.reverse() } else { o }
        });
        each.into_iter().find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(keyed.into_iter().map(|(_, row)| row).collect())
}

fn group(w: &World<'_>, rows: Vec<Row>, by: &Named) -> Result<Vec<Row>, String> {
    let mut keyed = Vec::with_capacity(rows.len());
    for row in rows {
        keyed.push((w.eval(&by.expr, &row)?, row));
    }
    keyed.sort_by(|(a, _), (b, _)| w.compare(a, b));
    let mut out: Vec<(Value, Vec<Value>)> = Vec::new();
    for (key, row) in keyed {
        match out.last_mut() {
            Some((k, rows)) if w.compare(k, &key).is_eq() => rows.push(row.value(w)),
            _ => out.push((key, vec![row.value(w)])),
        }
    }
    let row = |(key, rows): (Value, Vec<Value>)| {
        let mut extra: Vec<(Arc<str>, Value)> = vec![("rows".into(), list(rows)), ("key".into(), key.clone())];
        if by.name != "key" {
            extra.push((by.name.as_str().into(), key));
        }
        Row { page: None, item: None, extra }
    };
    Ok(out.into_iter().map(row).collect())
}

fn flatten(w: &World<'_>, rows: Vec<Row>, what: &Named) -> Result<Vec<Row>, String> {
    let mut out = Vec::new();
    for row in rows {
        let values = match w.eval(&what.expr, &row)? {
            Value::List(l) => l.to_vec(),
            v => vec![v],
        };
        w.work(values.len())?;
        for v in values {
            let mut one = row.clone();
            one.extra.push((what.name.as_str().into(), v));
            out.push(one);
        }
    }
    Ok(out)
}
