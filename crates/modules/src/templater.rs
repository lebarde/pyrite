//! Templates with `<% tp.… %>` in them, as the Templater plugin writes them, without its JavaScript:
//! dates, the note's own name, questions, where the caret lands. A template can only say things; it
//! can do nothing, so one found on the web is as safe as a text. What asks for JavaScript (`<%* … %>`,
//! a function of the user's, the web) stays as it is written, and is said.
//!
//! The language is what the plugin's reference gives of `tp.date`, `tp.file`, `tp.frontmatter`,
//! `tp.system.prompt` and `suggester`, with literal values as arguments, and `+` between texts.

use std::collections::BTreeMap;
use std::sync::Arc;

use pyrite_extend::{
    About, Changes, Command, Contributes, Host, Module, Note, Param, ParamKind, Refused, Sight, asking,
};
use pyrite_i18n::{fill, tr};
use pyrite_value::date::{format as date_format, parse_day};
use pyrite_value::{Duration, MS_DAY, add_duration, civil};
use serde_json::{Map, Value as Json, json};

use crate::shared::{day, monday, text_param};

/// Most templates put one in the other.
const MAX_INCLUDED: usize = 10;
/// Where the caret lands, until the text is written: a character no note holds.
const CURSOR: char = '\u{e000}';

/// The module.
pub struct Templater;

/// A value of the language.
#[derive(Clone, Debug, PartialEq)]
enum Val {
    Text(String),
    Number(f64),
    Bool(bool),
    List(Vec<Val>),
    Null,
}

impl Val {
    fn text(&self) -> String {
        match self {
            Val::Text(t) => t.clone(),
            Val::Number(n) => pyrite_value::number_text(*n),
            Val::Bool(b) => b.to_string(),
            Val::List(l) => l.iter().map(Val::text).collect::<Vec<_>>().join(", "),
            Val::Null => String::new(),
        }
    }
}

/// An expression.
#[derive(Clone, Debug, PartialEq)]
enum Expr {
    Lit(Val),
    List(Vec<Expr>),
    /// `tp.file.title`, with the arguments of a call.
    Path(Vec<String>, Option<Vec<Expr>>),
    Add(Box<Expr>, Box<Expr>),
}

/// Reads an expression, a character at a time.
struct Reader<'a> {
    rest: &'a str,
    depth: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn take(&mut self, mark: &str) -> bool {
        self.space();
        match self.rest.strip_prefix(mark) {
            Some(r) => {
                self.rest = r;
                true
            }
            None => false,
        }
    }

    fn word(&mut self) -> Option<String> {
        self.space();
        let end = self.rest.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).unwrap_or(self.rest.len());
        let (w, r) = self.rest.split_at(end);
        self.rest = r;
        (!w.is_empty()).then(|| w.to_string())
    }

    fn expr(&mut self) -> Option<Expr> {
        self.depth += 1;
        if self.depth > 30 {
            return None;
        }
        let mut left = self.one()?;
        while self.take("+") {
            left = Expr::Add(Box::new(left), Box::new(self.one()?));
            self.depth += 1;
            if self.depth > 200 {
                return None;
            }
        }
        self.depth = self.depth.saturating_sub(1);
        Some(left)
    }

    fn list(&mut self, close: &str) -> Option<Vec<Expr>> {
        let mut out = Vec::new();
        while !self.take(close) {
            if !out.is_empty() && !self.take(",") {
                return None;
            }
            if self.take(close) {
                break;
            }
            out.push(self.expr()?);
        }
        Some(out)
    }

    fn one(&mut self) -> Option<Expr> {
        self.space();
        let c = self.rest.chars().next()?;
        if matches!(c, '"' | '\'' | '`') {
            return self.quoted(c).map(|t| Expr::Lit(Val::Text(t)));
        }
        if self.take("(") {
            let e = self.expr()?;
            return self.take(")").then_some(e);
        }
        if self.take("[") {
            return self.list("]").map(Expr::List);
        }
        if c.is_ascii_digit() || c == '-' {
            let end = self
                .rest
                .char_indices()
                .skip(1)
                .find(|(_, c)| !(c.is_ascii_digit() || *c == '.'))
                .map_or(self.rest.len(), |(i, _)| i);
            let (n, r) = self.rest.split_at(end);
            self.rest = r;
            return n.parse().ok().map(|n| Expr::Lit(Val::Number(n)));
        }
        let mut path = vec![self.word()?];
        if path == ["await"] {
            path = vec![self.word()?];
        }
        match path.first().map(String::as_str) {
            Some("true") => return Some(Expr::Lit(Val::Bool(true))),
            Some("false") => return Some(Expr::Lit(Val::Bool(false))),
            Some("null" | "undefined") => return Some(Expr::Lit(Val::Null)),
            Some("tp") => {}
            _ => return None,
        }
        loop {
            if self.take(".") {
                path.push(self.word()?);
            } else if self.rest.starts_with('[') && path.get(1).is_some_and(|p| p == "frontmatter") && path.len() == 2 {
                self.take("[");
                self.space();
                let quote = self.rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
                path.push(self.quoted(quote)?);
                if !self.take("]") {
                    return None;
                }
            } else {
                break;
            }
        }
        let args = if self.take("(") { Some(self.list(")")?) } else { None };
        Some(Expr::Path(path, args))
    }

    fn quoted(&mut self, quote: char) -> Option<String> {
        let mut out = String::new();
        let mut escaped = false;
        for (i, c) in self.rest.char_indices().skip(1) {
            if escaped {
                out.push(match c {
                    'n' => '\n',
                    't' => '\t',
                    c => c,
                });
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == quote {
                self.rest = self.rest.get(i + c.len_utf8()..)?;
                return Some(out);
            } else if c == '$' && quote == '`' {
                // `${…}` computes: that is JavaScript.
                return None;
            } else {
                out.push(c);
            }
        }
        None
    }
}

fn read(command: &str) -> Option<Expr> {
    let mut r = Reader { rest: command, depth: 0 };
    let e = r.expr()?;
    r.space();
    (r.rest.is_empty() || r.rest == ";").then_some(e)
}

/// What a template is filled with.
struct Filling<'a> {
    sight: &'a Sight,
    /// The note it goes in.
    note: Option<&'a Note>,
    title: String,
    selection: String,
    /// What the person answered, by the question.
    answers: &'a Map<String, Json>,
    /// What is still to be asked: each question, with what it offers.
    questions: BTreeMap<usize, Param>,
    /// The commands left as they are.
    left: Vec<String>,
    /// The places for the caret met, by their numbers.
    cursors: Vec<i64>,
    /// The templates another includes, to be read: their text comes from the host.
    include: &'a mut dyn FnMut(&str) -> Option<String>,
    included: usize,
}

impl Filling<'_> {
    /// A template's text, its commands replaced by what they say.
    fn fill(&mut self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find("<%") {
            out.push_str(rest.get(..start).unwrap_or(""));
            let after = rest.get(start + 2..).unwrap_or("");
            let Some(end) = after.find("%>") else {
                out.push_str(rest.get(start..).unwrap_or(""));
                return out;
            };
            let inner = after.get(..end).unwrap_or("");
            rest = after.get(end + 2..).unwrap_or("");
            // `<%_ … _%>` and `<%- … -%>` take the blanks around away: all of them, or one line's end.
            let (before, inner) = match inner.chars().next() {
                Some(c @ ('_' | '-')) => (Some(c), inner.get(1..).unwrap_or("")),
                _ => (None, inner),
            };
            let (behind, inner) = match inner.chars().last() {
                Some(c @ ('_' | '-')) => (Some(c), inner.get(..inner.len() - 1).unwrap_or("")),
                _ => (None, inner),
            };
            match before {
                Some('_') => out.truncate(out.trim_end().len()),
                Some(_) if out.ends_with('\n') => out.truncate(out.len() - 1),
                _ => {}
            }
            // `<%+`: when it is shown rather than written; here it is written.
            let command = inner.strip_prefix('+').unwrap_or(inner).trim();
            let said = if command.starts_with('*') { None } else { read(command).and_then(|e| self.eval(&e)) };
            match said {
                Some(v) => out.push_str(&v.text()),
                None => {
                    self.left.push(command.chars().take(80).collect());
                    out.push_str(&format!("<%{inner}%>"));
                }
            }
            match behind {
                Some('_') => rest = rest.trim_start(),
                Some(_) => rest = rest.strip_prefix('\n').unwrap_or(rest),
                None => {}
            }
        }
        out.push_str(rest);
        out
    }

    fn eval(&mut self, e: &Expr) -> Option<Val> {
        Some(match e {
            Expr::Lit(v) => v.clone(),
            Expr::List(l) => Val::List(l.iter().map(|e| self.eval(e)).collect::<Option<_>>()?),
            Expr::Add(a, b) => match (self.eval(a)?, self.eval(b)?) {
                (Val::Number(a), Val::Number(b)) => Val::Number(a + b),
                (a, b) => Val::Text(a.text() + &b.text()),
            },
            Expr::Path(path, args) => {
                let args = args.as_ref().map(|a| a.iter().map(|e| self.eval(e)).collect::<Option<Vec<_>>>());
                let args = match args {
                    Some(a) => Some(a?),
                    None => None,
                };
                let path: Vec<&str> = path.iter().map(String::as_str).collect();
                self.said(&path, args.as_deref())?
            }
        })
    }

    /// What a name of the language says.
    fn said(&mut self, path: &[&str], args: Option<&[Val]>) -> Option<Val> {
        let a = |i: usize| args.and_then(|a| a.get(i));
        let word = |i: usize, default: &str| match a(i) {
            Some(Val::Text(t)) => t.clone(),
            _ => default.to_string(),
        };
        let today = self.sight.today();
        let text = |t: String| Some(Val::Text(t));
        match path {
            ["tp", "date", what] => {
                args?;
                let format = word(0, "YYYY-MM-DD");
                let from = |i: usize| match (a(i), a(i + 1)) {
                    (Some(Val::Text(t)), Some(Val::Text(f))) => parse_day(f, t).map(|(y, m, d)| day(y, m, d)),
                    (Some(Val::Text(t)), _) => parse_day("YYYY-MM-DD", t).map(|(y, m, d)| day(y, m, d)),
                    _ => Some(self.sight.now),
                };
                let at = match *what {
                    "now" => {
                        let from = from(2)?;
                        match a(1) {
                            Some(Val::Number(n)) => from.checked_add((*n as i64).checked_mul(MS_DAY)?)?,
                            Some(Val::Text(t)) if !t.is_empty() => add_duration(from, iso_duration(t)?),
                            _ => from,
                        }
                    }
                    "tomorrow" => today + MS_DAY,
                    "yesterday" => today - MS_DAY,
                    "weekday" => {
                        let Some(Val::Number(n)) = a(1) else { return None };
                        monday(from(2)?).checked_add((*n as i64).checked_mul(MS_DAY)?)?
                    }
                    _ => return None,
                };
                text(date_format(&format, &civil(at)))
            }
            ["tp", "file", "title"] => text(self.title.clone()),
            ["tp", "file", "content"] => None,
            ["tp", "file", "tags"] => Some(Val::List(
                self.note.map_or(Vec::new(), |n| n.tags.iter().map(|t| Val::Text(format!("#{t}"))).collect()),
            )),
            ["tp", "file", "selection"] => text(self.selection.clone()),
            ["tp", "file", "folder"] => {
                let folder = self.note.map_or("", |n| n.folder());
                let whole = matches!(a(0), Some(Val::Bool(true)));
                text(if whole { folder } else { folder.rsplit('/').next().unwrap_or("") }.to_string())
            }
            ["tp", "file", "path"] => text(self.note.map_or(String::new(), |n| n.path.to_string())),
            ["tp", "file", "creation_date"] => {
                self.file_date(self.note.and_then(|n| n.created), &word(0, "YYYY-MM-DD HH:mm"))
            }
            ["tp", "file", "last_modified_date"] => {
                self.file_date(self.note.and_then(|n| n.modified), &word(0, "YYYY-MM-DD HH:mm"))
            }
            ["tp", "file", "cursor"] => {
                let n = if let Some(Val::Number(n)) = a(0) { *n as i64 } else { 0 };
                self.cursors.push(n);
                text(CURSOR.to_string())
            }
            ["tp", "file", "exists"] => {
                let path = word(0, "");
                Some(Val::Bool(self.sight.vault.note(&path).is_some()))
            }
            ["tp", "file", "include"] => {
                let link = word(0, "");
                let name = link.strip_prefix("[[").and_then(|l| l.strip_suffix("]]")).unwrap_or(&link).to_string();
                self.included += 1;
                if self.included > MAX_INCLUDED {
                    return None;
                }
                let inner = (self.include)(&name)?;
                Some(Val::Text(self.fill(&inner)))
            }
            ["tp", "frontmatter", name] => {
                let value = self.note.and_then(|n| n.properties.get(*name));
                Some(value.map_or(Val::Null, |v| Val::Text(v.items().join(", "))))
            }
            ["tp", "system", "prompt"] => {
                let question = word(0, tr("A value"));
                let kind = if matches!(a(3), Some(Val::Bool(true))) { ParamKind::Lines } else { ParamKind::Text };
                Some(self.ask(question, kind, word(1, "")))
            }
            ["tp", "system", "suggester"] => {
                // The names shown, and the value each stands for.
                let list = |i: usize| match a(i) {
                    Some(Val::List(l)) => Some(l.iter().map(Val::text).collect::<Vec<_>>()),
                    _ => None,
                };
                let (names, values) = (list(0)?, list(1)?);
                let question = Some(word(3, "")).filter(|q| !q.is_empty()).unwrap_or_else(|| tr("A value").to_string());
                let first = names.first().cloned().unwrap_or_default();
                let Val::Text(chosen) = self.ask(question, ParamKind::Choice(names.clone()), first) else {
                    return None;
                };
                let at = names.iter().position(|n| *n == chosen);
                text(at.and_then(|i| values.get(i)).cloned().unwrap_or(chosen))
            }
            _ => None,
        }
    }

    fn file_date(&self, ms: Option<i64>, format: &str) -> Option<Val> {
        Some(Val::Text(date_format(format, &civil(ms.unwrap_or(self.sight.now)))))
    }

    /// The answer to a question, or the question kept to be asked.
    fn ask(&mut self, question: String, kind: ParamKind, default: String) -> Val {
        if let Some(answer) = self.answers.get(&question) {
            return Val::Text(answer.as_str().map_or_else(|| answer.to_string(), str::to_string));
        }
        if !self.questions.values().any(|q| q.name == question) {
            let n = self.questions.len();
            self.questions.insert(n, Param { name: question, description: String::new(), kind, required: false });
        }
        Val::Text(default)
    }
}

/// `P-1M`, `P1Y2M10DT2H`: a length of time as ISO 8601 writes it.
fn iso_duration(t: &str) -> Option<Duration> {
    let (sign, t) = t.strip_prefix('-').map_or((1.0, t), |r| (-1.0, r));
    let mut rest = t.strip_prefix('P')?;
    let mut time = false;
    let mut out = Duration::default();
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('T') {
            (rest, time) = (r, true);
            continue;
        }
        let end = rest.find(|c: char| c.is_ascii_alphabetic())?;
        let n: f64 = rest.get(..end)?.parse().ok()?;
        let unit = match (rest.get(end..end + 1)?, time) {
            ("Y", _) => Duration { months: 12, ms: 0 },
            ("M", false) => Duration { months: 1, ms: 0 },
            ("W", _) => Duration { months: 0, ms: 7 * MS_DAY },
            ("D", _) => Duration { months: 0, ms: MS_DAY },
            ("H", _) => Duration { months: 0, ms: pyrite_value::MS_HOUR },
            ("M", true) => Duration { months: 0, ms: pyrite_value::MS_MINUTE },
            ("S", _) => Duration { months: 0, ms: pyrite_value::MS_SECOND },
            _ => return None,
        };
        out = out.plus(unit.scale(n * sign));
        rest = rest.get(end + 1..)?;
    }
    Some(out)
}

impl Module for Templater {
    fn about(&self) -> About {
        About {
            id: "templater".into(),
            name: "Templater".into(),
            description:
                "Templates written for the Templater plugin, without their JavaScript: dates, titles, questions".into(),
            on: false,
        }
    }

    fn contributes(&self) -> Contributes {
        let answers = || Param {
            name: "answers".into(),
            description: "What the template asks, by its questions.".into(),
            kind: ParamKind::Any,
            required: false,
        };
        Contributes {
            commands: vec![
                Command {
                    name: "insert".into(),
                    label: "Insert a Templater template".into(),
                    description: "at the caret; without answers to its questions, answers them to be asked".into(),
                    icon: "template".into(),
                    params: vec![
                        Param {
                            name: "template".into(),
                            description:
                                "A note of the vault: its path or its name; without it, answers those there are.".into(),
                            ..Param::default()
                        },
                        answers(),
                    ],
                    changes: Changes::Note,
                    ..Command::default()
                },
                Command {
                    name: "replace".into(),
                    label: "Replace the templates in the open note".into(),
                    description: "the <% … %> the open note holds".into(),
                    icon: "template".into(),
                    params: vec![answers()],
                    changes: Changes::Note,
                    ..Command::default()
                },
            ],
            ..Contributes::default()
        }
    }

    fn run(&self, name: &str, params: &Json, host: &mut dyn Host) -> Result<Json, Refused> {
        let sight = host.sight();
        let state = host.call("document.inspect", json!({}))?;
        let answers = params.get("answers").and_then(Json::as_object).cloned().unwrap_or_default();
        let template = match text_param(params, "template") {
            "" => answers.get(tr("Template")).and_then(Json::as_str).unwrap_or(""),
            given => given,
        };
        if name == "insert" && template.is_empty() {
            return Ok(asking(vec![which(host)?], json!({})));
        }
        let source = if name == "insert" {
            let found = named(template, host);
            let found = found.ok_or_else(|| Refused(format!("no template “{template}” in the vault")))?;
            host.read(&found)?
        } else {
            let note = sight.note.as_deref().ok_or("the open note has no file yet")?;
            host.read(note)?
        };
        // Only for who asks what no path says (a file's dates, another note): the whole vault is read.
        let afar = ["tp.file.creation_date", "tp.file.last_modified_date", "tp.file.exists", "tp.file.include"];
        let vault = if afar.iter().any(|f| source.contains(f)) { host.vault() } else { Arc::default() };
        let sight = Sight { vault: Arc::clone(&vault), ..sight };
        let open = sight.note.as_deref().and_then(|p| match vault.note(p) {
            Some(n) => Some(Arc::clone(n)),
            None => host.read(p).ok().map(|text| Arc::new(Note::of(p, &text))),
        });
        let word = |key: &str| state.get(key).and_then(Json::as_str).unwrap_or("").to_string();
        let title = open.as_ref().map_or_else(|| word("title"), |n| n.name().to_string());
        let mut include = |link: &str| host.find(link).and_then(|path| host.read(&path).ok());
        let mut f = Filling {
            sight: &sight,
            note: open.as_deref(),
            title,
            selection: word("selectedText"),
            answers: &answers,
            questions: BTreeMap::new(),
            left: Vec::new(),
            cursors: Vec::new(),
            include: &mut include,
            included: 0,
        };
        let text = f.fill(&source);
        let (questions, left, cursors) =
            (std::mem::take(&mut f.questions), std::mem::take(&mut f.left), f.cursors.clone());
        // Everything is asked at once, before anything is written.
        // The template just chosen answers none of its own questions.
        let chosen = text_param(params, "template").is_empty() && name == "insert";
        if !questions.is_empty() && (chosen || params.get("answers").is_none()) {
            let given = if name == "insert" { json!({"template": template}) } else { json!({}) };
            return Ok(asking(questions.into_values().collect(), given));
        }
        write(host, name, &text, &cursors, sight.note.as_deref())?;
        if !left.is_empty() {
            let said = tr("Pyrite runs no script: these lines are left out: {lines}");
            host.say(&fill(said, &[("lines", &left.join(" · "))]));
        }
        Ok(json!({"left": left}))
    }
}

/// The template called so: by its path, its name, or its path in the templates' folder.
fn named(template: &str, host: &mut dyn Host) -> Option<String> {
    if let Some(path) = host.find(template) {
        return Some(path);
    }
    let end = format!("/{template}");
    let vault = host.vault();
    let inside = |n: &&Arc<Note>| n.path.trim_end_matches(".md").ends_with(&end);
    vault.notes().iter().find(inside).map(|n| n.path.to_string())
}

/// Which template: those of the folder the settings give the templates, else any note.
fn which(host: &mut dyn Host) -> Result<Param, Refused> {
    let there = host.call("tools.insertTemplate", json!({})).unwrap_or_default();
    let named = |l: &Vec<Json>| l.iter().filter_map(|t| t.as_str().map(str::to_string)).collect();
    let mut of: Vec<String> = there.get("templates").and_then(Json::as_array).map(named).unwrap_or_default();
    if of.is_empty() {
        of = host.vault().notes().iter().map(|n| n.path.to_string()).collect();
    }
    if of.is_empty() {
        return Err(Refused::new("the vault has no note to make a template of"));
    }
    Ok(Param { name: tr("Template").into(), kind: ParamKind::Choice(of), required: true, ..Param::default() })
}

/// Write a filled template, the caret where its first `cursor` is.
fn write(host: &mut dyn Host, name: &str, text: &str, cursors: &[i64], note: Option<&str>) -> Result<(), Refused> {
    // The lowest number is the first place; the others only lose their mark.
    let first = cursors.iter().enumerate().min_by_key(|(_, n)| **n).map(|(i, _)| i);
    let clean: String = text.chars().filter(|c| *c != CURSOR).collect();
    let before: Option<String> = first.map(|nth| {
        let mark = text.char_indices().filter(|(_, c)| *c == CURSOR).nth(nth).map_or(text.len(), |(i, _)| i);
        text.get(..mark).unwrap_or("").chars().filter(|c| *c != CURSOR).collect()
    });
    if name == "replace" {
        if let Some(note) = note {
            host.call("note.write", json!({"path": note, "text": clean}))?;
        }
        return Ok(());
    }
    // The properties a template starts with join the note's.
    let front = pyrite_extend::first_line(&clean);
    let (head, body): (Vec<&str>, Vec<&str>) = {
        let lines: Vec<&str> = clean.split('\n').collect();
        (lines.iter().take(front).copied().collect(), lines.iter().skip(front).copied().collect())
    };
    let body = body.join("\n");
    let at = host.call("document.inspect", json!({}))?;
    let place = |key: &str| {
        let p = at.pointer(&format!("/selection/{key}"));
        let n = |k: &str| p.and_then(|p| p.get(k)).and_then(Json::as_u64).unwrap_or(0);
        (n("block"), n("off"))
    };
    let start = place("anchor").min(place("focus"));
    host.call("text.insert", json!({"text": body}))?;
    if front > 0 {
        let properties = pyrite_formats::text_properties(&format!("{}\n", head.join("\n")));
        for (key, value) in properties {
            // One the note has is its own.
            let value = json!(value.items().join(", "));
            let _ = host.call("props.addProperty", json!({"key": key, "value": value}));
        }
    }
    if let Some(before) = before {
        let head_len: usize = head.iter().map(|l| l.len() + 1).sum();
        let before = before.get(head_len..).unwrap_or("");
        let lines = before.matches('\n').count() as u64;
        let last = before.rsplit('\n').next().unwrap_or("").len() as u64;
        let at = json!({"block": start.0 + lines, "off": if lines == 0 { start.1 + last } else { last }});
        host.call("select.set", json!({"anchor": at, "focus": at}))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {

    use pyrite_extend::Vault;

    use super::*;

    fn filled(text: &str, answers: Json) -> (String, Vec<Param>, Vec<String>) {
        let notes = [
            ("Work/2026-12-20.md", "---\nmood: calm\n---\n#log\n"),
            ("Foot.md", "made on <% tp.date.now(\"DD/MM\") %>"),
        ];
        let vault = Arc::new(Vault::new(notes.iter().map(|(p, t)| Arc::new(Note::of(p, t))).collect()));
        let sight = Sight { vault: Arc::clone(&vault), now: day(2026, 12, 24) + 37_800_000, ..Sight::default() };
        let note = vault.note("Work/2026-12-20.md").cloned();
        let answers = answers.as_object().cloned().unwrap_or_default();
        let mut include = |l: &str| notes.iter().find(|(p, _)| *p == format!("{l}.md")).map(|(_, t)| t.to_string());
        let mut f = Filling {
            sight: &sight,
            note: note.as_deref(),
            title: "2026-12-20".into(),
            selection: "chosen".into(),
            answers: &answers,
            questions: BTreeMap::new(),
            left: Vec::new(),
            cursors: Vec::new(),
            include: &mut include,
            included: 0,
        };
        let out = f.fill(text);
        (out, f.questions.into_values().collect(), f.left)
    }

    /// The reference's own examples.
    #[test]
    fn the_reference_s_dates_and_files() {
        for (t, is) in [
            ("<% tp.date.now() %>", "2026-12-24"),
            ("<% tp.date.now(\"Do MMMM YYYY\") %>", "24th December 2026"),
            ("<% tp.date.now(\"YYYY-MM-DD\", -7) %>", "2026-12-17"),
            ("<% tp.date.now(\"YYYY-MM-DD\", \"P-1M\") %>", "2026-11-24"),
            ("<% tp.date.now(\"YYYY-MM-DD\", \"P1Y\") %>", "2027-12-24"),
            ("<% tp.date.now(\"YYYY-MM-DD\", 1, tp.file.title, \"YYYY-MM-DD\") %>", "2026-12-21"),
            ("<% tp.date.tomorrow() %>/<% tp.date.yesterday(\"DD\") %>", "2026-12-25/23"),
            ("<% tp.date.weekday(\"YYYY-MM-DD\", 0) %>", "2026-12-21"),
            ("<% tp.date.weekday(\"YYYY-MM-DD\", -7, tp.file.title, \"YYYY-MM-DD\") %>", "2026-12-07"),
            ("<% tp.file.title %> in <% tp.file.folder() %>", "2026-12-20 in Work"),
            (
                "<% tp.file.selection() %> <% tp.file.tags %> <% tp.frontmatter.mood %><% tp.frontmatter[\"none\"] %>",
                "chosen #log calm",
            ),
            ("[[<% 'Log of ' + tp.file.title %>]]", "[[Log of 2026-12-20]]"),
            ("<% tp.file.include(\"[[Foot]]\") %>.", "made on 24/12."),
            ("a\n<%_ tp.date.now(\"D\") _%>  \n b", "a24b"),
            ("a\n<% tp.date.now(\"D\") -%>\nb", "a\n24b"),
        ] {
            let (out, _, left) = filled(t, json!({}));
            assert_eq!((out.as_str(), left.len()), (is, 0), "{t} {left:?}");
        }
    }

    #[test]
    fn what_runs_code_is_left_as_it_is() {
        for t in [
            "<%* let x = 1 %>",
            "<% tp.user.mine() %>",
            "<% `a${1}` %>",
            "<% (await tp.web.daily_quote()) %>",
            "<% window.location %>",
            "<% tp.date.now( %>",
            "<% tp.file.title.toUpperCase() %>",
        ] {
            let (out, _, left) = filled(t, json!({}));
            assert_eq!((out.as_str(), left.len()), (t, 1));
        }
        assert_eq!(filled("a <% b", json!({})).0, "a <% b");
    }

    #[test]
    fn questions_are_gathered_then_answered() {
        let t = "<% await tp.system.prompt(\"Your mood?\", \"happy\") %> <% tp.system.suggester([\"Red\", \"Blue\"], [\"r\", \"b\"], false, \"Colour\") %> <% tp.system.prompt(\"Your mood?\") %>";
        let (_, questions, _) = filled(t, json!({}));
        assert_eq!(questions.iter().map(|q| q.name.as_str()).collect::<Vec<_>>(), ["Your mood?", "Colour"]);
        assert_eq!(questions[1].kind, ParamKind::Choice(vec!["Red".into(), "Blue".into()]));
        assert_eq!(filled(t, json!({"Your mood?": "calm", "Colour": "Blue"})).0, "calm b calm");
    }

    proptest::proptest! {
        #[test]
        fn no_template_brings_the_module_down(t in "(<%|%>|_|-|\\*|tp|\\.|date|now|file|title|cursor|\\(|\\)|\\[|\"|'|,|\\+|[0-9]|P1M| |é|\n){0,30}") {
            let _ = filled(&t, json!({}));
        }
    }
}
