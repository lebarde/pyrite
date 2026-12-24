//! Tasks as the Tasks plugin writes them: dated, recurring, more or less pressing, wherever they are
//! in the vault, and the `tasks` blocks that list them. Written from its published reference, never
//! from its code. Ticking one writes the day it was done and, when it recurs, the next one.

mod format;
mod query;
mod recur;
pub mod ticking;

use std::collections::HashSet;

use pyrite_extend::{
    About, Action, Changes, Command, Contributes, Fence, Host, Item, Mark, MarkKind, Module, Refused, Setting,
    SettingKind, Sight, Widget,
};
use pyrite_i18n::{fill, tr, trn};
use pyrite_value::date_text;
use serde_json::{Value as Json, json};

use crate::shared::{change_line, number_param, text_param};
use format::{Day, When, dressed, parts, uses_fields, with_dates};
use query::{Around, Query, Task};
use recur::Rule;
use ticking::{appended, status, with_status};

const ID: &str = "tasks";
/// Most tasks a block lists.
const MAX_LISTED: usize = 5_000;

/// The module.
pub struct Tasks;

impl Module for Tasks {
    fn about(&self) -> About {
        About {
            id: ID.into(),
            name: "Tasks".into(),
            description: "Dated and recurring tasks, and the tasks blocks that list them from the whole vault".into(),
            on: true,
        }
    }

    fn contributes(&self) -> Contributes {
        let toggle = |name: &str, label: &str, description: &str, on: bool| Setting {
            name: name.into(),
            label: label.into(),
            description: description.into(),
            kind: SettingKind::Toggle,
            default: json!(on),
        };
        Contributes {
            commands: vec![
                Command { label: "Tick a listed task".into(), ..ticking::command() },
                Command {
                    name: "toggleDone".into(),
                    label: "Toggle the task done".into(),
                    description: "the task the caret is on: its done date written, and its next one when it recurs"
                        .into(),
                    icon: "task-list".into(),
                    changes: Changes::Note,
                    ..Command::default()
                },
                Command {
                    name: "query".into(),
                    label: "List tasks".into(),
                    description: "the tasks a `tasks` block of these lines lists".into(),
                    icon: "task-list".into(),
                    params: vec![pyrite_extend::Param {
                        name: "query".into(),
                        description: "The block's lines.".into(),
                        required: true,
                        ..Default::default()
                    }],
                    example: json!({"query": "not done"}),
                    hidden: true,
                    ..Command::default()
                },
            ],
            blocks: vec![ID.into()],
            settings: vec![
                toggle("doneDate", "Write the day a task is done", "", true),
                toggle("nextBelow", "Put a recurring task's next one below it", "", false),
            ],
            dresses: format::signs(),
            ..Contributes::default()
        }
    }

    fn run(&self, name: &str, params: &Json, host: &mut dyn Host) -> Result<Json, Refused> {
        let sight = host.sight();
        match name {
            ticking::NAME => {
                let line = usize::try_from(number_param(params, "line").unwrap_or(-1));
                let line = line.map_err(|_| Refused::new("`line` is from 0"))?;
                let was = Some(text_param(params, "text")).filter(|t| !t.is_empty());
                let mut done = Ok(());
                let changed = change_line(host, text_param(params, "note"), line, was, |l| {
                    ticked(l, &sight).map_err(|e| done = Err(e)).ok().flatten()
                })?;
                done?;
                if changed { Ok(json!({"changed": true})) } else { Err(Refused::new("this line is no task")) }
            }
            "toggleDone" => {
                let at = host.call("document.inspect", json!({}))?;
                let block = at.pointer("/selection/focus/block").and_then(Json::as_u64).unwrap_or(0);
                let block = usize::try_from(block).unwrap_or(0);
                let line = at.pointer(&format!("/blocks/{block}/text")).and_then(Json::as_str).unwrap_or("");
                let Some(new) = ticked(line, &sight)? else {
                    // Not a task yet: made one, as the usual command does.
                    return host.call("format.toggleTask", json!({"block": block}));
                };
                let place = |off: usize| json!({"block": block, "off": off});
                host.call("select.set", json!({"anchor": place(0), "focus": place(line.len())}))?;
                host.call("text.insert", json!({"text": new.join("\n")}))
            }
            "query" => {
                let (_, found, count) = find(text_param(params, "query"), &host.whole_sight())?;
                let row = |t: &Task| {
                    let date = |w: When| t.parts.date(w).and_then(Day::day).map(|d| date_text(d, false));
                    json!({
                        "note": &*t.note.path, "line": t.item().map(|i| i.line), "status": t.status.to_string(),
                        "text": t.parts.description, "due": date(When::Due), "scheduled": date(When::Scheduled),
                        "start": date(When::Start), "done": date(When::Done), "repeat": t.parts.repeat, "tags": t.parts.tags,
                    })
                };
                Ok(json!({"count": count, "tasks": found.iter().map(row).collect::<Vec<_>>()}))
            }
            _ => Err(Refused::new("no such command")),
        }
    }

    fn block(&self, fence: &Fence<'_>, sight: &Sight) -> Result<Widget, Refused> {
        show(fence.source, sight)
    }

    fn marks(&self, line: &str, sight: &Sight) -> Vec<Mark> {
        let Some((_, c)) = status(line) else { return Vec::new() };
        let over = format::StatusType::of(c).is_over();
        let kind = |date: Option<(When, Day)>| match date {
            _ if over => MarkKind::Detail,
            Some((When::Due, Day::On(d))) if d < sight.today() => MarkKind::Overdue,
            Some((_, Day::Invalid)) => MarkKind::Overdue,
            Some((When::Due | When::Scheduled | When::Start, _)) => MarkKind::Date,
            _ => MarkKind::Detail,
        };
        dressed(line).into_iter().map(|(range, date)| Mark::new(range, kind(date))).collect()
    }
}

/// A task's line ticked, or unticked: the lines that take its place, its next one among them when it
/// recurs. `None`: no task.
fn ticked(line: &str, sight: &Sight) -> Result<Option<Vec<String>>, Refused> {
    let Some((at, c)) = status(line) else { return Ok(None) };
    let today = sight.today();
    if format::StatusType::of(c).is_over() {
        // Undone: the day it was done goes.
        let open = with_status(line, ' ').unwrap_or_default();
        return Ok(Some(vec![with_dates(&open, |w, d| (!matches!(w, When::Done | When::Cancelled)).then_some(d))]));
    }
    let text = line.get(at..).and_then(|r| r.split_once(']')).map_or("", |(_, r)| r);
    let task = parts(&Item { text: text.to_string(), status: Some(c), ..Item::default() });
    let mut done = with_status(line, 'x').unwrap_or_default();
    // A plain checkbox stays one: the day is written on what the plugin's signs make a dated task.
    let dated = !task.dates.is_empty() || task.repeat.is_some() || task.priority != format::Priority::None;
    if dated && sight.on("doneDate") {
        let day = date_text(today, false);
        done = appended(&done, &if uses_fields(line) { format!("[completion:: {day}]") } else { format!("✅ {day}") });
    }
    let Some(rule) = &task.repeat else {
        return Ok(Some(if task.delete_when_done { Vec::new() } else { vec![done] }));
    };
    let next = next_line(line, &task, rule, today)?;
    let mut lines = if task.delete_when_done { Vec::new() } else { vec![done] };
    lines.insert(if sight.on("nextBelow") { lines.len() } else { 0 }, next);
    Ok(Some(lines))
}

/// The next of a task that recurs: its dates moved together, as far as the first of due, scheduled
/// and start goes.
fn next_line(line: &str, task: &format::Parts, rule: &str, today: i64) -> Result<String, Refused> {
    let said = |text: &str| Refused(fill(tr(text), &[("rule", &rule)]));
    let read =
        Rule::parse(rule).ok_or_else(|| said("“{rule}” isn't a rule Pyrite understands: the task stays as it is"))?;
    let from = [When::Due, When::Scheduled, When::Start].iter().find_map(|w| task.date(*w)?.day());
    let start = if read.when_done { today } else { from.unwrap_or(today) };
    let next = read.after(start).ok_or_else(|| said("“{rule}” never comes again: the task stays as it is"))?;
    let by = next - from.unwrap_or(next);
    let moved = with_dates(line, |w, d| match w {
        When::Due | When::Scheduled | When::Start => Some(d.saturating_add(by)),
        // The day it is written is today.
        When::Created => Some(today),
        When::Done | When::Cancelled => None,
    });
    // Its id names the one that is done.
    let without_id = match moved.split_once("🆔") {
        Some((before, after)) => {
            let after = after.trim_start_matches(['\u{fe0f}', ' ']);
            let end = after.find(char::is_whitespace).unwrap_or(after.len());
            format!("{}{}", before.trim_end(), after.get(end..).unwrap_or(""))
        }
        None => moved,
    };
    let without_block = match without_id.trim_end().rsplit_once(" ^") {
        Some((before, id)) if !id.contains(char::is_whitespace) => before.to_string(),
        _ => without_id,
    };
    Ok(with_status(&without_block, ' ').unwrap_or(without_block))
}

/// The tasks a block's lines find, with the block read and how many there were before its limit.
fn find(source: &str, sight: &Sight) -> Result<(Query, Vec<Task>, usize), Refused> {
    let all: Vec<Task> = sight.vault.notes().iter().flat_map(Task::of).collect();
    let undone = || all.iter().filter(|t| !t.kind().is_over());
    let around = Around {
        today: sight.today(),
        note: sight.note.clone(),
        open: undone().filter_map(|t| t.parts.id.clone()).collect(),
        awaited: undone().flat_map(|t| t.parts.depends_on.iter().cloned()).collect(),
    };
    let q = Query::parse(source, &around).map_err(Refused)?;
    let (found, count) = q.found(all, &around);
    Ok((q, found, count))
}

fn show(source: &str, sight: &Sight) -> Result<Widget, Refused> {
    let (q, mut found, count) = find(source, sight)?;
    let around =
        Around { today: sight.today(), note: sight.note.clone(), open: HashSet::new(), awaited: HashSet::new() };
    let mut parts = Vec::new();
    if !q.scripts.is_empty() {
        let text = tr("Pyrite runs no script: these lines are left out: {lines}");
        parts.push(Widget::error(fill(text, &[("lines", &q.scripts.join(", "))])));
    }
    if q.explain {
        // What was understood, line by line: a line that wasn't is an error above.
        let lines = source.lines().map(str::trim).filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case("explain"));
        parts.extend(lines.map(Widget::faint));
    }
    let left = found.len().saturating_sub(MAX_LISTED);
    found.truncate(MAX_LISTED);
    let shown = found.len();
    let mut last: Vec<String> = Vec::new();
    for (names, tasks) in q.grouped(found, &around) {
        for (level, name) in names.iter().enumerate() {
            // A heading shows where it, or one above it, changes.
            if last.get(..=level) != names.get(..=level) {
                parts.push(Widget::Heading { text: name.clone(), level: 4 + level.min(2) as u8 });
            }
        }
        last = names;
        let listed: Vec<Widget> = tasks.iter().filter_map(|t| line(t, &q)).collect();
        parts.push(Widget::column(listed));
    }
    if !q.hidden.contains("task count") {
        let all = fill(trn("{n} task", "{n} tasks", count as u64), &[("n", &count)]);
        parts.push(Widget::faint(if shown + left == count { all } else { format!("{shown} / {all}") }));
    }
    Ok(Widget::column(parts))
}

/// A task as a block lists it.
fn line(t: &Task, q: &Query) -> Option<Widget> {
    let item = t.item()?;
    let hidden = |what: &str| q.hidden.contains(what);
    let first = item.text.lines().next().unwrap_or("");
    let mut text = t.parts.description.clone();
    if hidden("tags") {
        text = text.split_whitespace().filter(|w| !w.starts_with('#')).collect::<Vec<_>>().join(" ");
    }
    if !hidden("priority") {
        text.push_str(match t.parts.priority {
            format::Priority::Highest => " 🔺",
            format::Priority::High => " ⏫",
            format::Priority::Medium => " 🔼",
            format::Priority::None => "",
            format::Priority::Low => " 🔽",
            format::Priority::Lowest => " ⏬",
        });
    }
    if let Some(rule) = t.parts.repeat.as_ref().filter(|_| !hidden("recurrence rule") && !hidden("dates")) {
        text.push_str(&format!(" 🔁 {rule}"));
    }
    for (when, sign, name) in [
        (When::Created, "➕", "created date"),
        (When::Start, "🛫", "start date"),
        (When::Scheduled, "⏳", "scheduled date"),
        (When::Due, "📅", "due date"),
        (When::Done, "✅", "done date"),
        (When::Cancelled, "❌", "cancelled date"),
    ] {
        if let Some(d) = t.parts.date(when).filter(|_| !hidden(name) && !hidden("dates")) {
            text.push_str(&format!(" {sign} {}", d.day().map_or_else(|| "?".into(), |d| date_text(d, false))));
        }
    }
    let toggle = Some(ticking::action(ID, &t.note.path, item.line, first));
    let open = Action::open(&t.note.path, Some(item.line));
    let from = (!hidden("backlink")).then(|| {
        let name = t.note.name();
        // Under a heading that says the same, the note's name is enough.
        let name = item.heading.as_deref().filter(|h| *h != name).map_or(name.to_string(), |h| format!("{name} › {h}"));
        (name, open)
    });
    let children = if q.tree { nested(t) } else { Vec::new() };
    Some(Widget::Task { status: t.status, text, toggle, from, children })
}

/// What is nested in a task, as it is written.
fn nested(t: &Task) -> Vec<Widget> {
    let below = t.note.read.items.iter().skip(t.at + 1).take_while(|i| i.parent.is_some_and(|p| p >= t.at));
    let line = |i: &Item| match i.status {
        Some(status) => {
            let first = i.text.lines().next().unwrap_or("");
            let toggle = Some(ticking::action(ID, &t.note.path, i.line, first));
            Widget::Task { status, text: i.text.clone(), toggle, from: None, children: Vec::new() }
        }
        None => Widget::List { items: vec![Widget::markdown(i.text.as_str())] },
    };
    below.map(line).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::shared::day;

    fn sight(settings: Json) -> Sight {
        let settings = settings.as_object().cloned().unwrap_or_default();
        Sight { now: day(2026, 12, 24), settings: Arc::new(settings), ..Sight::default() }
    }

    fn tick(line: &str, settings: Json) -> Vec<String> {
        ticked(line, &sight(settings)).unwrap().unwrap_or_default()
    }

    #[test]
    fn a_task_ticked_says_when_and_comes_back_when_it_recurs() {
        let on = json!({"doneDate": true});
        assert_eq!(tick("- [ ] plain", on.clone()), ["- [x] plain"], "a checkbox stays one");
        assert_eq!(tick("- [ ] a 📅 2026-12-20 ^id", on.clone()), ["- [x] a 📅 2026-12-20 ✅ 2026-12-24 ^id"]);
        assert_eq!(tick("- [ ] a 📅 2026-12-20", json!({})), ["- [x] a 📅 2026-12-20"]);
        assert_eq!(tick("- [x] a 📅 2026-12-20 ✅ 2026-12-24", on.clone()), ["- [ ] a 📅 2026-12-20"]);
        assert_eq!(
            tick("- [ ] mow 🔁 every week 🛫 2026-12-14 📅 2026-12-16", on.clone()),
            [
                "- [ ] mow 🔁 every week 🛫 2026-12-21 📅 2026-12-23",
                "- [x] mow 🔁 every week 🛫 2026-12-14 📅 2026-12-16 ✅ 2026-12-24",
            ],
            "the other date keeps its distance"
        );
        assert_eq!(
            tick(
                "\t- [ ] sweep 🔁 every week when done ⏳ 2026-12-01 🆔 a1",
                json!({"doneDate": true, "nextBelow": true})
            ),
            [
                "\t- [x] sweep 🔁 every week when done ⏳ 2026-12-01 🆔 a1 ✅ 2026-12-24",
                "\t- [ ] sweep 🔁 every week when done ⏳ 2026-12-31",
            ]
        );
        assert_eq!(
            tick("- [ ] mail [due:: 2026-12-24] [repeat:: every day]", on.clone()),
            [
                "- [ ] mail [due:: 2026-12-25] [repeat:: every day]",
                "- [x] mail [due:: 2026-12-24] [repeat:: every day] [completion:: 2026-12-24]",
            ]
        );
        assert_eq!(tick("- [ ] once 📅 2026-12-24 🏁 delete", on.clone()), Vec::<String>::new());
        assert!(ticked("- [ ] a 🔁 every blue moon 📅 2026-12-24", &sight(on)).is_err(), "said, not guessed");
    }

    #[test]
    fn overdue_dates_stand_out_until_the_task_is_done() {
        let kinds = |l: &str| Tasks.marks(l, &sight(json!({}))).iter().map(|m| m.kind).collect::<Vec<_>>();
        assert_eq!(kinds("- [ ] a 📅 2026-12-23 ⏳ 2026-12-24"), [MarkKind::Overdue, MarkKind::Date]);
        assert_eq!(kinds("- [x] a 📅 2026-12-23"), [MarkKind::Detail]);
        assert_eq!(kinds("a sentence 📅 2026-12-23"), []);
    }
}
