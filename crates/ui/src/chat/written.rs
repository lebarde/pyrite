//! The conversation written as a note, for the chat to show in Reading view: what the person and
//! the model said, in Markdown; and lines kept for what the chat draws over them itself, which
//! the theme styles: the model's steps, summed up on a line that unfolds them, and what each turn
//! cost.

use std::collections::BTreeSet;
use std::ops::Range;
use std::time::Duration;

use pyrite_assistant::say::{MAX_SHOWN, given, note_name, one_line, place, title};
use pyrite_assistant::{can_put_back, dream};
use pyrite_harness::{Call, Decision, Failure, Outcome, Record, Returned, Spent};
use pyrite_i18n::{fill, tr, trn};
use serde_json::Value;

/// Characters of what was searched, in the line that sums up the steps: the line is short.
const MAX_WORDS: usize = 40;

/// The text of a line kept for the chat to draw over: a paragraph of its own, that shows
/// nothing.
const KEPT: &str = "\u{a0}\n";

/// What the person can unfold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Fold {
    /// The steps the model took between two things it said: from this record on.
    Steps(usize),
    /// One of them: this record.
    Step(usize),
}

/// A line the chat draws itself, over the one kept for it in the note.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Drawn {
    /// Its line in the note.
    pub line: usize,
    pub kind: Kind,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Kind {
    /// The model's steps summed up, or one of them: a click shows or hides what is under it.
    /// `failed`: a call that didn't run as asked.
    Fold { fold: Fold, open: bool, failed: bool },
    /// What a turn cost; `more` says it in full.
    Spent { more: String },
    /// A note the model changed by the call `id`: `may` it be put back now, or was it.
    Change { id: String, may: bool, back: bool },
    /// A change the model proposed, which waits for the person or was refused; a click shows them
    /// all.
    Proposed,
}

/// The tools that change notes, or what the assistant remembers, which a line under the steps names, with a way to
/// put back what they did.
const CHANGES: [&str; 5] = ["edit_note", "create_note", "move_note", "delete_note", "remember"];

/// The conversation as a note.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Written {
    pub text: String,
    /// In the order of their lines.
    pub drawn: Vec<Drawn>,
    /// While a turn is under way, the line kept for what shows the model at work: where it
    /// will speak.
    pub waiting: Option<usize>,
}

/// The conversation, written: the steps those in `open` unfold show. `busy`: a turn is under
/// way.
pub(super) fn written(records: &[Record], open: &BTreeSet<Fold>, busy: bool) -> Written {
    let mut w = Writer { records, open, busy, out: Written::default(), lines: 0 };
    let mut i = 0;
    while let Some(record) = records.get(i) {
        let steps = records.iter().skip(i).take_while(|r| is_step(r)).count();
        if steps > 0 {
            w.steps(i..i.saturating_add(steps));
            w.changes(i..i.saturating_add(steps));
            w.blank();
            i = i.saturating_add(steps);
            continue;
        }
        match record {
            Record::User(text) | Record::Command { typed: text, .. } => {
                for line in text.lines() {
                    w.push(&format!("> {line}\n"));
                }
            }
            Record::Assistant(text) => w.push(&format!("{}\n", closed(text.trim()))),
            Record::Failed(failure) => w.push(&format!("> [!failure] {}\n", said_of_failure(failure))),
            Record::Spent(spent) => {
                let (line, more) = said_of_spent(spent);
                w.draw(Kind::Spent { more }, line);
            }
            Record::Compacted { summary, .. } => w.summed_up(i, summary),
            // Steps, above; a change put back says so on its own line.
            Record::Thought(_)
            | Record::Called(_)
            | Record::Returned(_)
            | Record::PutBack(_)
            | Record::Decided { .. } => {}
        }
        w.blank();
        i = i.saturating_add(1);
    }
    if busy {
        w.out.waiting = Some(w.lines);
        w.push(KEPT);
    }
    w.out
}

/// What the model does on its way to an answer: what it thinks, and what its tools give it.
fn is_step(record: &Record) -> bool {
    matches!(record, Record::Thought(_) | Record::Called(_) | Record::Returned(_))
}

struct Writer<'a> {
    records: &'a [Record],
    open: &'a BTreeSet<Fold>,
    busy: bool,
    out: Written,
    /// Lines in `out.text`.
    lines: usize,
}

impl Writer<'_> {
    /// Lines of Markdown, each with its line break.
    fn push(&mut self, markdown: &str) {
        self.lines = self.lines.saturating_add(markdown.matches('\n').count());
        self.out.text.push_str(markdown);
    }

    /// A blank line, unless one ends the text: what follows is a block of its own.
    fn blank(&mut self) {
        if !self.out.text.is_empty() && !self.out.text.ends_with("\n\n") {
            self.push("\n");
        }
    }

    /// A line for the chat to draw.
    fn draw(&mut self, kind: Kind, text: String) {
        self.out.drawn.push(Drawn { line: self.lines, kind, text });
        self.push(KEPT);
    }

    /// Lines of Markdown in a quote: what a step holds, under it.
    fn quote(&mut self, lines: &[String]) {
        for line in lines {
            self.push(&if line.is_empty() { ">\n".to_string() } else { format!("> {line}\n") });
        }
        self.blank();
    }

    /// The notes the calls among `range`'s records changed, a line each, which may put the
    /// change back between two turns.
    fn changes(&mut self, range: Range<usize>) {
        let records = self.records;
        for record in records.iter().skip(range.start).take(range.len()) {
            let Record::Called(call) = record else { continue };
            if !CHANGES.contains(&call.tool.as_str()) {
                continue;
            }
            let decision = dream::decision(records, &call.id);
            if let Some(None | Some(Decision::Refused(_))) = decision {
                let change = title(call);
                let said = if decision == Some(None) { tr("Proposes: {change}") } else { tr("{change}, refused") };
                self.draw(Kind::Proposed, fill(said, &[("change", &change)]));
                continue;
            }
            if let Some(Some(Decision::Accepted { back, .. })) = decision {
                let returned = Returned { back: back.clone(), ..Returned::new(&call.id, Outcome::Done(String::new())) };
                let put_back = records.iter().any(|r| matches!(r, Record::PutBack(id) if *id == call.id));
                let may = !put_back && !self.busy && can_put_back(call, &returned);
                let said = if put_back { tr("{change}, put back") } else { tr("{change}, accepted") };
                let said = fill(said, &[("change", &title(call))]);
                self.draw(Kind::Change { id: call.id.clone(), may, back: put_back }, said);
                continue;
            }
            let returned = records.iter().find_map(|r| match r {
                Record::Returned(r) if r.id == call.id && r.outcome.is_done() => Some(r),
                _ => None,
            });
            let Some(returned) = returned else { continue };
            let back = records.iter().any(|r| matches!(r, Record::PutBack(id) if *id == call.id));
            let note = note_name(given(call, "path"));
            let said = match call.tool.as_str() {
                "create_note" => fill(tr("Created {note}"), &[("note", &note)]),
                "move_note" => {
                    fill(tr("Moved {note} to {place}"), &[("note", &note), ("place", &place(given(call, "to")))])
                }
                "delete_note" => fill(tr("Deleted {note}"), &[("note", &note)]),
                "remember" => title(call),
                _ => fill(tr("Changed {note}"), &[("note", &note)]),
            };
            let said = if back { fill(tr("{change}, put back"), &[("change", &said)]) } else { said };
            self.draw(
                Kind::Change { id: call.id.clone(), may: !back && !self.busy && can_put_back(call, returned), back },
                said,
            );
        }
    }

    /// What came before was summed up for the model: on a line, and unfolded, what it is told.
    fn summed_up(&mut self, at: usize, summary: &str) {
        let fold = Fold::Steps(at);
        let open = self.open.contains(&fold);
        self.draw(Kind::Fold { fold, open, failed: false }, tr("Summed up for the model").into());
        if open {
            self.quote(&summary.trim().lines().map(as_read).collect::<Vec<_>>());
        }
    }

    /// The steps among `range`'s records, summed up; unfolded, each of them on a line, and
    /// under those unfolded, what they hold.
    fn steps(&mut self, range: Range<usize>) {
        let first = range.start;
        let steps: Vec<(usize, &Record)> = self
            .records
            .iter()
            .enumerate()
            .skip(first)
            .take(range.len())
            .filter(|(_, r)| !matches!(r, Record::Returned(_)))
            .collect();
        let all = Fold::Steps(first);
        let open = self.open.contains(&all);
        let line = summary(steps.iter().map(|(_, r)| *r), self.records);
        self.draw(Kind::Fold { fold: all, open, failed: false }, line);
        if !open {
            return;
        }
        for (i, record) in steps {
            let fold = Fold::Step(i);
            let open = self.open.contains(&fold);
            match record {
                Record::Thought(text) => {
                    let thinking = self.busy && i.saturating_add(1) == self.records.len();
                    let title = if thinking { tr("Thinking…").to_string() } else { title_of_thought(text) };
                    self.draw(Kind::Fold { fold, open, failed: false }, title);
                    if open {
                        self.quote(&text.trim().lines().map(as_read).collect::<Vec<_>>());
                    }
                }
                Record::Called(call) => {
                    let returned = self.records.iter().skip(i).find_map(|r| match r {
                        Record::Returned(r) if r.id == call.id => Some(&r.outcome),
                        _ => None,
                    });
                    let failed = returned.is_some_and(|o| !o.is_done());
                    self.draw(Kind::Fold { fold, open, failed }, title(call));
                    if open {
                        self.quote(&call_body(call, returned));
                    }
                }
                _ => {}
            }
        }
    }
}

/// What the model said: a block of code left open (the answer was cut) would take in all that
/// follows.
fn closed(text: &str) -> String {
    let mut text = text.to_string();
    if text.lines().filter(|l| l.trim_start().starts_with("```")).count() % 2 == 1 {
        text.push_str("\n```");
    }
    text
}

/// A kind of step, in the line that sums them up.
#[derive(Clone, Copy, PartialEq)]
enum Did {
    Thought,
    Searched,
    Read,
    ReadOpen,
    Followed,
    Listed,
    Edited,
    Created,
    Moved,
    Deleted,
    Proposed,
    Tried,
    Called,
}

/// Steps on a line, as Claude Desktop sums them up: each kind of step in the order the model
/// first took it, with what it was about when it took it once (`Thought, searched for
/// “concert”, read 2 notes`). A change that wasn't made is said so.
fn summary<'a>(steps: impl Iterator<Item = &'a Record>, records: &[Record]) -> String {
    let changed = |call: &Call, did: Did| {
        let returned = records.iter().find_map(|r| match r {
            Record::Returned(r) if r.id == call.id => Some(&r.outcome),
            _ => None,
        });
        match returned {
            // Not yet: the person is asked.
            Some(Outcome::Proposed) | None => Did::Proposed,
            Some(Outcome::Failed(_) | Outcome::Refused | Outcome::Cancelled) => Did::Tried,
            Some(Outcome::Done(_)) => did,
        }
    };
    let mut did: Vec<(Did, Vec<String>)> = Vec::new();
    for step in steps {
        let (kind, about) = match step {
            Record::Thought(_) => (Did::Thought, String::new()),
            Record::Called(call) => match call.tool.as_str() {
                "search" => (Did::Searched, one_line(given(call, "query"), MAX_WORDS)),
                "read_note" => (Did::Read, note_name(given(call, "path"))),
                "current_note" | "open_note" => (Did::ReadOpen, String::new()),
                "links" => (Did::Followed, note_name(given(call, "path"))),
                "list_notes" => (Did::Listed, String::new()),
                "edit_note" => (changed(call, Did::Edited), note_name(given(call, "path"))),
                "create_note" => (changed(call, Did::Created), note_name(given(call, "path"))),
                "move_note" => (changed(call, Did::Moved), note_name(given(call, "path"))),
                "delete_note" => (changed(call, Did::Deleted), note_name(given(call, "path"))),
                "remember" => (changed(call, Did::Edited), tr("its memory").to_string()),
                tool => (Did::Called, one_line(tool, MAX_SHOWN)),
            },
            _ => continue,
        };
        match did.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, all)) => all.push(about),
            None => did.push((kind, vec![about])),
        }
    }
    let parts: Vec<String> = did.iter().map(|(kind, about)| said_of_steps(*kind, about)).collect();
    capitalized(&parts.join(", "))
}

/// Steps of one kind, in a few words.
fn said_of_steps(kind: Did, about: &[String]) -> String {
    let n = about.len();
    let mut distinct: Vec<&str> = Vec::new();
    for a in about {
        if !distinct.contains(&a.as_str()) {
            distinct.push(a);
        }
    }
    let first = about.first().map_or("", String::as_str);
    match kind {
        Did::Thought => tr("thought").to_string(),
        Did::Searched if n == 1 => fill(tr("searched for “{words}”"), &[("words", &first)]),
        Did::Searched => fill(trn("searched {n} time", "searched {n} times", n as u64), &[("n", &n)]),
        Did::Read if distinct.len() == 1 => fill(tr("read {note}"), &[("note", &first)]),
        Did::Read => {
            let notes = distinct.len();
            fill(trn("read {n} note", "read {n} notes", notes as u64), &[("n", &notes)])
        }
        Did::ReadOpen => tr("read the open note").to_string(),
        Did::Followed => fill(tr("followed the links of {notes}"), &[("notes", &distinct.join(", "))]),
        Did::Listed => tr("listed the notes").to_string(),
        // The notes changed are named, however many: each matters.
        Did::Edited => fill(tr("edited {notes}"), &[("notes", &distinct.join(", "))]),
        Did::Created => fill(tr("created {notes}"), &[("notes", &distinct.join(", "))]),
        Did::Moved => fill(tr("moved {notes}"), &[("notes", &distinct.join(", "))]),
        Did::Deleted => fill(tr("deleted {notes}"), &[("notes", &distinct.join(", "))]),
        Did::Proposed => fill(tr("proposed changes to {notes}"), &[("notes", &distinct.join(", "))]),
        Did::Tried => fill(tr("didn't change {notes}"), &[("notes", &distinct.join(", "))]),
        Did::Called => fill(tr("called {tool}"), &[("tool", &distinct.join(", "))]),
    }
}

/// Its first letter in capitals, in the scripts that have them.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// A thought, on a line: its first words after the word for it, as a title rather than Markdown.
fn title_of_thought(text: &str) -> String {
    let first = text.trim().lines().next().unwrap_or_default();
    let first = first.trim_start_matches('#').replace(['*', '_', '`'], "");
    match first.trim() {
        "" => tr("Reasoning").to_string(),
        first => format!("{} — {}", tr("Reasoning"), one_line(first, MAX_SHOWN)),
    }
}

/// A change as a block of differences: the lines it removes, then those it writes.
pub(super) fn diff_lines(call: &Call) -> Vec<String> {
    let (old, new) = match call.tool.as_str() {
        "edit_note" => (given(call, "old"), given(call, "new")),
        "create_note" => ("", given(call, "text")),
        _ => return Vec::new(),
    };
    let mut lines = vec!["```diff".to_string()];
    lines.extend(old.lines().map(|l| format!("- {}", l.replace("```", "`\u{200b}``"))));
    lines.extend(new.lines().map(|l| format!("+ {}", l.replace("```", "`\u{200b}``"))));
    lines.push("```".to_string());
    lines
}

/// A call whole, to be read, in lines of Markdown: what the model gave the tool, when its title
/// doesn't say it, and what the tool gave back, laid out as fits the tool. The model is given
/// the same, as it came.
fn call_body(call: &Call, returned: Option<&Outcome>) -> Vec<String> {
    let mut lines = match call.tool.as_str() {
        "read_note" | "search" | "current_note" | "open_note" | "list_notes" | "move_note" | "delete_note"
        | "remember" => Vec::new(),
        "edit_note" | "create_note" => diff_lines(call),
        _ => fields(&call.parameters, ""),
    };
    let said = |text: &str| format!("*{text}*");
    match returned {
        Some(Outcome::Done(text)) => lines.extend(result(&call.tool, text)),
        Some(Outcome::Failed(text)) => {
            lines.push(said(tr("The tool failed:")));
            lines.extend(text.lines().map(escaped));
        }
        Some(Outcome::Refused) => lines.push(said(tr("Not allowed"))),
        // Its line says what became of it.
        Some(Outcome::Proposed) => {}
        Some(Outcome::Cancelled) => lines.push(said(tr("Cancelled before it ran"))),
        None => {}
    }
    lines
}

/// What a tool gave back, as fits it: the notes found or listed as links, a note's text as it
/// reads in the note, JSON as its fields.
fn result(tool: &str, text: &str) -> Vec<String> {
    let json = serde_json::from_str::<Value>(text).ok();
    let laid_out = match (tool, &json) {
        ("list_notes", _) => Some(text.lines().map(listed).collect()),
        ("search", Some(found)) => found_notes(found),
        ("current_note" | "open_note", Some(note)) => open_note(note),
        ("read_note", _) => Some(text.lines().map(as_read).collect()),
        _ => None,
    };
    laid_out.unwrap_or_else(|| match &json {
        Some(json @ (Value::Object(_) | Value::Array(_))) => fields(json, ""),
        _ => text.lines().map(escaped).collect(),
    })
}

/// A JSON value as lines of `name: value`, a part named after its place in it (`place.city`,
/// `tags.2`); a list of plain values on one line.
fn fields(value: &Value, name: &str) -> Vec<String> {
    let inner = |part: &str| if name.is_empty() { part.to_string() } else { format!("{name}.{part}") };
    let plain = |v: &Value| match v {
        Value::String(text) => Some(text.clone()),
        Value::Number(_) | Value::Bool(_) | Value::Null => Some(v.to_string()),
        Value::Array(_) | Value::Object(_) => None,
    };
    // Its lines, escaped, the first one after its name.
    let named = |mut lines: Vec<String>| {
        match lines.first_mut() {
            Some(first) if !name.is_empty() => *first = format!("*{}:* {first}", escaped(name)),
            None if !name.is_empty() => lines.push(format!("*{}:*", escaped(name))),
            _ => {}
        }
        lines
    };
    match value {
        Value::Object(map) => map.iter().flat_map(|(k, v)| fields(v, &inner(k))).collect(),
        Value::Array(items) => match items.iter().map(plain).collect::<Option<Vec<String>>>() {
            Some(all) => named(vec![all.iter().map(|v| escaped(v)).collect::<Vec<_>>().join(", ")]),
            None => items.iter().enumerate().flat_map(|(i, v)| fields(v, &inner(&(i + 1).to_string()))).collect(),
        },
        Value::Null if name.is_empty() => Vec::new(),
        other => named(plain(other).unwrap_or_default().lines().map(escaped).collect()),
    }
}

/// A line of `list_notes`: a note, or where the list was cut.
fn listed(line: &str) -> String {
    if line.starts_with("[cut at ") { format!("*{}*", literal(line)) } else { note_link(line) }
}

/// A search's notes, one a line: its link, the first line found in it, and how many more.
fn found_notes(found: &Value) -> Option<Vec<String>> {
    let notes = found.get("results")?.as_array()?;
    if notes.is_empty() {
        return Some(vec![format!("*{}*", tr("No results"))]);
    }
    let line = |note: &Value| {
        let link = note_link(note.get("path").and_then(Value::as_str).unwrap_or_default());
        let lines = note.get("lines").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        let first = lines.first().and_then(Value::as_str).unwrap_or_default().trim();
        let more = note.get("more").and_then(Value::as_u64).unwrap_or(0);
        let more = more.saturating_add(lines.len().saturating_sub(1) as u64);
        let more = if more > 0 { format!(" (+{more})") } else { String::new() };
        if first.is_empty() { format!("{link}{more}") } else { format!("{link} — {}{more}", as_read(first)) }
    };
    Some(notes.iter().map(line).collect())
}

/// The open note: its link, what is selected in it, and its text.
fn open_note(note: &Value) -> Option<Vec<String>> {
    let text = note.get("text")?.as_str()?;
    let mut lines: Vec<String> = note.get("path").and_then(Value::as_str).map(note_link).into_iter().collect();
    let selected = note.get("selected").and_then(Value::as_str).unwrap_or_default();
    if !selected.trim().is_empty() {
        lines.push(format!("*{}*", tr("Selected text:")));
        lines.extend(selected.lines().map(as_read));
        lines.push(String::new());
    }
    lines.extend(text.lines().map(as_read));
    Some(lines)
}

/// A link to a note of the vault, or its name when a link couldn't hold it.
fn note_link(path: &str) -> String {
    let name = path.strip_suffix(".md").unwrap_or(path);
    let plain = !name.is_empty() && !name.contains(['[', ']', '|', '#', '^', '*', '\n']);
    if plain { format!("[[{name}]]") } else { literal(name) }
}

fn said_of_failure(failure: &Failure) -> String {
    match failure {
        Failure::Model(error) => fill(tr("The model gave no answer: {error}"), &[("error", &verbatim(&reason(error)))]),
        Failure::TooManyCalls => tr("The model called its tools too many times").to_string(),
        Failure::TooLong => tr("The model's answer is too long").to_string(),
    }
}

/// What a server's error says, without the JSON it says it in.
fn reason(error: &str) -> String {
    let json = error.find('{').and_then(|at| error.get(at..));
    let said = json.and_then(|j| serde_json::from_str::<Value>(j).ok());
    let message = said.as_ref().and_then(|v| v.pointer("/error/message").or_else(|| v.get("message")));
    message.and_then(Value::as_str).unwrap_or(error).to_string()
}

/// What a turn cost, on a line (`gemma4:12b · 14 s · 5820 → 312 tokens · 24 tokens/s`), and in
/// full.
fn said_of_spent(spent: &Spent) -> (String, String) {
    let mut line = vec![one_line(&spent.model, MAX_SHOWN), duration(spent.waited.saturating_add(spent.wrote))];
    if let (Some(read), Some(written)) = (spent.read, spent.written) {
        let tokens = trn("{read} → {written} token", "{read} → {written} tokens", written);
        line.push(fill(tokens, &[("read", &read), ("written", &written)]));
        if let Some(speed) = speed(written, spent.wrote) {
            line.push(fill(tr("{n} tokens/s"), &[("n", &speed)]));
        }
    }
    let calls = trn("{n} call to the model", "{n} calls to the model", u64::from(spent.calls));
    let more = [
        fill(calls, &[("n", &spent.calls)]),
        fill(tr("Before the first word: {time}"), &[("time", &duration(spent.waited))]),
        fill(tr("Writing: {time}"), &[("time", &duration(spent.wrote))]),
    ];
    (line.join(" · "), more.join("\n"))
}

/// Tokens written in a second, when the model wrote long enough for it to mean something.
fn speed(written: u64, wrote: Duration) -> Option<u64> {
    const LONG_ENOUGH: Duration = Duration::from_millis(500);
    (wrote >= LONG_ENOUGH).then(|| (written as f64 / wrote.as_secs_f64()).round() as u64)
}

/// A time, in seconds; past a minute, in minutes and seconds.
pub(super) fn duration(time: Duration) -> String {
    let seconds = time.as_secs_f64().round() as u64;
    if seconds < 60 {
        fill(tr("{n} s"), &[("n", &seconds)])
    } else {
        fill(tr("{m} min {s} s"), &[("m", &(seconds / 60)), ("s", &(seconds % 60))])
    }
}

/// A text on one line, as code: every sign of it shows.
fn verbatim(text: &str) -> String {
    let sign = |c: char| if c == '`' { '\'' } else { c };
    format!("`{}`", one_line(text, MAX_SHOWN).chars().map(sign).collect::<String>().trim())
}

/// A line of a note, or of what the model thought, to show in a quote: its Markdown as it is
/// written, but what it embeds shows as a link (what it would show isn't what was read), and a
/// callout's sign, which would make the quote one, as it is.
fn as_read(line: &str) -> String {
    let line = line.replace("![", "[");
    if line.trim_start().starts_with("[!") { format!("\\{}", line.trim_start()) } else { line }
}

/// A text on one line, whose Markdown signs mean nothing.
fn literal(text: &str) -> String {
    escaped(&text.chars().take(MAX_SHOWN).collect::<String>())
}

/// Signs that make Markdown wherever they are in a line.
const MARKDOWN: &[char] = &['\\', '`', '*', '_', '~', '=', '[', ']', '<', '>', '$', '%', '#', '|', '!'];

/// A line of text whose Markdown signs mean nothing: each shows as it is. Only those that would
/// mean something are escaped, for Pyrite shows the backslash, faint.
fn escaped(text: &str) -> String {
    let text = text.trim_start();
    // A list's sign at the line's start: `-`, `+`, or the `.` or `)` after a number.
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    let list = match text.chars().nth(digits) {
        Some('-' | '+') if digits == 0 => Some(0),
        Some('.' | ')') if digits > 0 => Some(digits),
        _ => None,
    };
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.chars().enumerate() {
        if MARKDOWN.contains(&c) || list == Some(i) {
            out.push('\\');
        }
        out.push(if c.is_whitespace() { ' ' } else { c });
    }
    out
}

#[cfg(test)]
mod tests;
