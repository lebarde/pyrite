//! Boards of cards kept in a note's Markdown, as the Kanban plugin writes them: a note whose
//! properties say `kanban-plugin`, a heading a column, a task a card, what is archived under
//! `***`. The board shows in the place of the text; Source mode shows the text.
//!
//! **What holds.** The note is the truth, and only what moves changes: a card takes its lines along,
//! and every other line, the plugin's own settings at the end among them, stays byte for byte
//! (`only_the_card_s_lines_move`).

use std::ops::Range;

use pyrite_extend::{
    About, Action, Card, Changes, Command, Contributes, Host, Lane, Module, Param, ParamKind, Refused, Setting,
    SettingKind, Sight, Widget, command_id, first_line,
};
use pyrite_i18n::tr;
use pyrite_model::BlockKind;
use pyrite_model::line::classify;
use serde_json::{Value as Json, json};

use crate::shared::{number_param, text_param};
use crate::tasks::ticking::{status, with_status};

const ID: &str = "kanban";
/// The property that makes a note a board.
const PROPERTY: &str = "kanban-plugin";
/// The line of a column whose cards are done.
const COMPLETE: &str = "**Complete**";

/// The module.
pub struct Kanban;

/// A column, by its lines in the note.
#[derive(Clone, Debug, PartialEq)]
struct Column {
    title: String,
    /// The most cards it should hold (`## Doing (3)`).
    limit: Option<usize>,
    heading: usize,
    /// Its cards are done.
    complete: bool,
    /// Each card's lines.
    cards: Vec<Range<usize>>,
    /// The line after its last one.
    end: usize,
}

/// A board: the note's lines, and what they are.
struct Board {
    lines: Vec<String>,
    /// What ends the file's lines.
    eol: &'static str,
    columns: Vec<Column>,
    /// The line of `***`, when there is an archive.
    archive: Option<usize>,
}

impl Board {
    fn read(text: &str) -> Board {
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let lines: Vec<String> = text.split('\n').map(|l| l.trim_end_matches('\r').to_string()).collect();
        let (mut columns, mut archive) = (Vec::<Column>::new(), None);
        for (n, line) in lines.iter().enumerate().skip(first_line(text)) {
            // The plugin's settings, or the archive: the board ends.
            if line.starts_with("%% kanban:settings") || line.trim() == "***" {
                if let Some(c) = columns.last_mut() {
                    c.end = c.end.min(n);
                }
                archive = (line.trim() == "***").then_some(n);
                break;
            }
            let info = classify(line);
            if info.kind == BlockKind::Heading2 {
                let (title, limit) = titled(line.get(info.prefix_len..).unwrap_or("").trim());
                if let Some(c) = columns.last_mut() {
                    c.end = n;
                }
                let column = Column { title, limit, heading: n, complete: false, cards: Vec::new(), end: lines.len() };
                columns.push(column);
                continue;
            }
            let Some(c) = columns.last_mut() else { continue };
            let nested = line.starts_with([' ', '\t']);
            match c.cards.last_mut() {
                _ if !nested && status(line).is_some() => c.cards.push(n..n + 1),
                Some(card) if nested && card.end == n => card.end = n + 1,
                None if line.trim() == COMPLETE => c.complete = true,
                _ => {}
            }
        }
        Board { lines, eol, columns, archive }
    }

    fn text(&self) -> String {
        self.lines.join(self.eol)
    }

    fn column(&self, at: usize) -> Result<&Column, Refused> {
        self.columns.get(at).ok_or_else(|| Refused(format!("the board has no column {at}")))
    }

    fn card(&self, column: usize, card: usize) -> Result<Range<usize>, Refused> {
        let found = self.column(column)?.cards.get(card).cloned();
        found.ok_or_else(|| Refused(format!("the column has no card {card}")))
    }

    /// The line a card put before card `before` of a column goes to (at its end, past them all).
    fn place(&self, column: usize, before: usize) -> Result<usize, Refused> {
        let c = self.column(column)?;
        if let Some(card) = c.cards.get(before) {
            return Ok(card.start);
        }
        if let Some(last) = c.cards.last() {
            return Ok(last.end);
        }
        // After the heading, the blank line under it and what the column says of itself. (The last of
        // the lines is what follows the file's last line break: not a blank line.)
        let mut at = c.heading + 1;
        if at + 1 < self.lines.len() && at < c.end && self.lines.get(at).is_some_and(|l| l.trim().is_empty()) {
            at += 1;
        }
        let own = self.lines.iter().enumerate().take(c.end).skip(at).find(|(_, l)| l.trim() == COMPLETE);
        Ok(own.filter(|_| c.complete).map_or(at, |(n, _)| n + 1))
    }

    /// Put `lines` at line `at`.
    fn insert(&mut self, at: usize, lines: Vec<String>) {
        let at = at.min(self.lines.len());
        self.lines.splice(at..at, lines);
    }

    fn take(&mut self, range: Range<usize>) -> Vec<String> {
        let end = range.end.min(self.lines.len());
        self.lines.drain(range.start.min(end)..end).collect()
    }
}

/// A heading's title and its limit: `Doing (3)`.
fn titled(heading: &str) -> (String, Option<usize>) {
    let limit = heading.strip_suffix(')').and_then(|h| h.rsplit_once('('));
    match limit.and_then(|(t, n)| Some((t.trim_end(), n.trim().parse().ok()?))) {
        Some((title, n)) if !title.is_empty() => (title.to_string(), Some(n)),
        _ => (heading.to_string(), None),
    }
}

/// A card's text on several lines, as the note keeps it: those after the first one tab in.
fn card_lines(c: char, text: &str) -> Vec<String> {
    let mut lines = text.trim().lines();
    let first = format!("- [{c}] {}", lines.next().unwrap_or(""));
    std::iter::once(first)
        .chain(lines.map(|l| if l.trim().is_empty() { String::new() } else { format!("\t{l}") }))
        .collect()
}

/// A card's text from its lines.
fn card_text(lines: &[String]) -> (Option<char>, String) {
    let first = lines.first().map_or("", String::as_str);
    let (c, text) = match status(first) {
        Some((at, c)) => (Some(c), first.get(at + c.len_utf8() + 1..).unwrap_or("").trim().to_string()),
        None => (None, first.to_string()),
    };
    let inner =
        |l: &String| l.strip_prefix('\t').or_else(|| l.strip_prefix("    ")).unwrap_or(l.trim_start()).to_string();
    let rest: Vec<String> = lines.iter().skip(1).map(inner).collect();
    (c, std::iter::once(text).chain(rest).collect::<Vec<_>>().join("\n"))
}

fn run_of(name: &str, params: Json) -> Action {
    Action::new(command_id(ID, name), params)
}

impl Module for Kanban {
    fn about(&self) -> About {
        About {
            id: ID.into(),
            name: "Kanban boards".into(),
            description: "Notes made by the Kanban plugin, shown as boards whose cards are moved with the mouse".into(),
            on: true,
        }
    }

    fn contributes(&self) -> Contributes {
        let number = |name: &str, description: &str, required: bool| Param {
            name: name.into(),
            description: description.into(),
            kind: ParamKind::Integer,
            required,
        };
        let text = |name: &str, description: &str| Param {
            name: name.into(),
            description: description.into(),
            required: true,
            ..Param::default()
        };
        let lines = || Param { kind: ParamKind::Lines, ..text("text", "The card, in Markdown.") };
        let lane = || number("lane", "The column, from 0.", false);
        let card = || number("card", "The card in its column, from 0.", true);
        let command = |name: &str, label: &str, icon: &str, params: Vec<Param>, hidden: bool| Command {
            name: name.into(),
            label: label.into(),
            icon: icon.into(),
            params,
            changes: Changes::Note,
            hidden,
            ..Command::default()
        };
        Contributes {
            commands: vec![
                Command {
                    changes: Changes::Files,
                    ..command("newBoard", "New Kanban board", "kanban", vec![text("name", "Its note's name.")], false)
                },
                command("addCard", "Add a card", "kanban", vec![lines(), lane()], false),
                command("addLane", "Add a column", "kanban", vec![text("title", "The column's name.")], false),
                command(
                    "move",
                    "Move a card",
                    "kanban",
                    vec![
                        number("from", "Its column, from 0.", true),
                        card(),
                        number("to", "The column it goes to.", true),
                        number("before", "The card it goes before; past them all, the end.", false),
                    ],
                    true,
                ),
                command("editCard", "Edit the card", "edit", vec![lines(), lane(), card()], true),
                command("tickCard", "Tick the card", "task-list", vec![lane(), card()], true),
                command("archiveCard", "Archive the card", "archive", vec![lane(), card()], true),
                command("deleteCard", "Delete the card", "trash", vec![lane(), card()], true),
                command(
                    "renameLane",
                    "Rename the column",
                    "edit",
                    vec![text("title", "The column's name."), lane()],
                    true,
                ),
                command(
                    "moveLane",
                    "Move the column",
                    "kanban",
                    vec![lane(), number("to", "Its new place, from 0.", true)],
                    true,
                ),
                command("deleteLane", "Delete the column", "trash", vec![lane()], true),
            ],
            notes: vec![PROPERTY.into()],
            settings: vec![Setting {
                name: "newFirst".into(),
                label: "New cards go first".into(),
                description: String::new(),
                kind: SettingKind::Toggle,
                default: json!(false),
            }],
            ..Contributes::default()
        }
    }

    fn run(&self, name: &str, params: &Json, host: &mut dyn Host) -> Result<Json, Refused> {
        if name == "newBoard" {
            return new_board(text_param(params, "name"), host);
        }
        let sight = host.sight();
        let note = sight.note.clone().ok_or("no board is open")?;
        let text = host.read(&note)?;
        if !sight.vault.note(&note).is_some_and(|n| n.properties.contains_key(PROPERTY)) && !text.contains(PROPERTY) {
            return Err(Refused::new("the open note isn't a board"));
        }
        let mut board = Board::read(&text);
        change(&mut board, name, params, sight.on("newFirst"))?;
        host.call("note.write", json!({"path": &*note, "text": board.text()}))?;
        Ok(json!({"note": &*note}))
    }

    fn note(&self, text: &str, _: &Sight) -> Result<Widget, Refused> {
        let board = Board::read(text);
        let titles: Vec<&str> = board.columns.iter().map(|c| c.title.as_str()).collect();
        let lanes = board.columns.iter().enumerate().map(|(n, c)| lane(&board, n, c, &titles)).collect();
        Ok(Widget::Board { lanes, moves: command_id(ID, "move") })
    }
}

/// A column as it is drawn.
fn lane(board: &Board, n: usize, c: &Column, titles: &[&str]) -> Lane {
    let card = |(i, r): (usize, &Range<usize>)| {
        let (status, text) = card_text(board.lines.get(r.clone()).unwrap_or_default());
        let at = json!({"lane": n, "card": i});
        let edit = run_of("editCard", json!({"lane": n, "card": i, "text": text})).asking(&["text"]);
        let mut menu = vec![(tr("Edit the card").to_string(), edit.clone())];
        for (to, title) in titles.iter().enumerate().filter(|(to, _)| *to != n) {
            let go = run_of("move", json!({"from": n, "card": i, "to": to}));
            menu.push((pyrite_i18n::fill(tr("Move to {name}"), &[("name", title)]), go));
        }
        menu.push((tr("Archive the card").to_string(), run_of("archiveCard", at.clone())));
        menu.push((tr("Delete the card").to_string(), run_of("deleteCard", at.clone())));
        // A box shows on a card that is ticked, or in a column of done ones.
        let status = status.filter(|c| *c != ' ');
        Card { status, toggle: status.is_some().then(|| run_of("tickCard", at)), text, open: Some(edit), menu }
    };
    let count = c.cards.len();
    let at = json!({"lane": n});
    let mut menu = vec![(
        tr("Rename the column").to_string(),
        run_of("renameLane", json!({"lane": n, "title": c.title})).asking(&["title"]),
    )];
    if n > 0 {
        menu.push((tr("Move the column left").to_string(), run_of("moveLane", json!({"lane": n, "to": n - 1}))));
    }
    if n + 1 < titles.len() {
        menu.push((tr("Move the column right").to_string(), run_of("moveLane", json!({"lane": n, "to": n + 1}))));
    }
    menu.push((tr("Add a column").to_string(), run_of("addLane", Json::Null)));
    menu.push((tr("Delete the column").to_string(), run_of("deleteLane", at.clone())));
    Lane {
        title: c.title.clone(),
        detail: c.limit.map_or_else(|| count.to_string(), |l| format!("{count}/{l}")),
        cards: c.cards.iter().enumerate().map(card).collect(),
        add: Some(run_of("addCard", at)),
        menu,
    }
}

/// A place given as a parameter.
fn place(params: &Json, name: &str) -> Result<usize, Refused> {
    let n = number_param(params, name).unwrap_or(0);
    usize::try_from(n).map_err(|_| Refused(format!("`{name}` is a place from 0")))
}

/// Do to the board what the command `name` says.
fn change(b: &mut Board, name: &str, params: &Json, new_first: bool) -> Result<(), Refused> {
    let lane = place(params, "lane")?;
    let of_done = |b: &Board, lane: usize| b.columns.get(lane).is_some_and(|c| c.complete);
    match name {
        "addCard" => {
            let c = if of_done(b, lane) { 'x' } else { ' ' };
            let at = b.place(lane, if new_first { 0 } else { usize::MAX })?;
            b.insert(at, card_lines(c, text_param(params, "text")));
        }
        "editCard" => {
            let r = b.card(lane, place(params, "card")?)?;
            let (c, _) = card_text(b.lines.get(r.clone()).unwrap_or_default());
            b.take(r.clone());
            b.insert(r.start, card_lines(c.unwrap_or(' '), text_param(params, "text")));
        }
        "tickCard" => {
            let r = b.card(lane, place(params, "card")?)?;
            if let Some(line) = b.lines.get_mut(r.start)
                && let Some((_, c)) = status(line)
                && let Some(new) = with_status(line, if c == ' ' { 'x' } else { ' ' })
            {
                *line = new;
            }
        }
        "deleteCard" => {
            let r = b.card(lane, place(params, "card")?)?;
            b.take(r);
        }
        "archiveCard" => archive(b, lane, place(params, "card")?)?,
        "move" => {
            let (from, to) = (place(params, "from")?, place(params, "to")?);
            let r = b.card(from, place(params, "card")?)?;
            let before = if params.get("before").is_some() { place(params, "before")? } else { usize::MAX };
            let mut at = b.place(to, before)?;
            let mut lines = b.take(r.clone());
            if at >= r.end {
                at -= r.len();
            }
            // Among the done ones, it is; out of them, it isn't.
            if of_done(b, from) != of_done(b, to)
                && let Some(first) = lines.first_mut()
                && let Some(new) = with_status(first, if of_done(b, to) { 'x' } else { ' ' })
            {
                *first = new;
            }
            b.insert(at, lines);
        }
        "addLane" => {
            let title = one_line(text_param(params, "title"))?;
            // Before the archive or the plugin's settings.
            let end = b.archive.or_else(|| b.lines.iter().position(|l| l.starts_with("%% kanban:settings")));
            let at = b.columns.last().map(|c| c.end).or(end).unwrap_or(b.lines.len());
            let mut lines = vec![format!("## {title}"), String::new(), String::new()];
            if at > 0 && b.lines.get(at - 1).is_some_and(|l| !l.trim().is_empty()) {
                lines.insert(0, String::new());
            }
            b.insert(at, lines);
        }
        "renameLane" => {
            let title = one_line(text_param(params, "title"))?;
            let c = b.column(lane)?.clone();
            let limit = c.limit.map_or(String::new(), |l| format!(" ({l})"));
            if let Some(line) = b.lines.get_mut(c.heading) {
                *line = format!("## {title}{limit}");
            }
        }
        "moveLane" => {
            let to = place(params, "to")?;
            let (c, target) = (b.column(lane)?.clone(), b.column(to)?.clone());
            if to != lane {
                let mut lines = b.take(c.heading..c.end);
                if lines.last().is_none_or(|l| !l.trim().is_empty()) {
                    lines.push(String::new());
                }
                let at = if to > lane { target.end - (c.end - c.heading) } else { target.heading };
                b.insert(at, lines);
            }
        }
        "deleteLane" => {
            let c = b.column(lane)?.clone();
            b.take(c.heading..c.end);
        }
        _ => return Err(Refused::new("no such command")),
    }
    Ok(())
}

/// A name on one line, not an empty one.
fn one_line(text: &str) -> Result<String, Refused> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() { Err(Refused::new("a name is expected")) } else { Ok(line) }
}

/// Put a card in the archive, made at the board's end if there is none.
fn archive(b: &mut Board, lane: usize, card: usize) -> Result<(), Refused> {
    let r = b.card(lane, card)?;
    let lines = b.take(r.clone());
    match b.archive.map(|n| n - r.len()) {
        Some(rule) => {
            // Under `## Archive`, first.
            let heading = b.lines.iter().enumerate().skip(rule).find(|(_, l)| l.starts_with("## ")).map(|(n, _)| n);
            let mut at = heading.map_or(rule + 1, |n| n + 1);
            if b.lines.get(at).is_some_and(|l| l.trim().is_empty()) {
                at += 1;
            }
            b.insert(at, lines);
        }
        None => {
            let settings = b.lines.iter().position(|l| l.starts_with("%% kanban:settings"));
            let at = settings.unwrap_or(b.lines.len());
            let mut new = vec!["***".to_string(), String::new(), "## Archive".to_string(), String::new()];
            if at > 0 && b.lines.get(at - 1).is_some_and(|l| !l.trim().is_empty()) {
                new.insert(0, String::new());
            }
            new.extend(lines);
            new.push(String::new());
            b.insert(at, new);
        }
    }
    Ok(())
}

/// A new note with a board of three columns.
fn new_board(name: &str, host: &mut dyn Host) -> Result<Json, Refused> {
    let name = name.trim().trim_end_matches(".md");
    if name.is_empty() {
        return Err(Refused::new("a name is expected"));
    }
    let path = format!("{name}.md");
    if host.read(&path).is_ok() {
        return Err(Refused(format!("there is a note “{name}” already")));
    }
    let columns = [tr("To do"), tr("Doing"), tr("Done")];
    let complete = format!("\n{COMPLETE}\n");
    let body: Vec<String> = columns
        .iter()
        .enumerate()
        .map(|(i, c)| format!("## {c}\n{}\n", if i == 2 { complete.as_str() } else { "" }))
        .collect();
    let text = format!("---\n\n{PROPERTY}: board\n\n---\n\n{}\n", body.join("\n"));
    host.call("note.create", json!({"path": path, "text": text}))?;
    host.call("file.open", json!({"path": path}))?;
    Ok(json!({"note": path}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOARD: &str = "---\n\nkanban-plugin: board\n\n---\n\n## To do (3)\n\n- [ ] paint\n\tthe wall\n- [ ] sweep\n\n\n## Done\n\n**Complete**\n- [x] buy\n\n\n***\n\n## Archive\n\n- [x] old\n\n%% kanban:settings\n```\n{\"kanban-plugin\":\"board\"}\n```\n%%";

    fn after(name: &str, params: Json) -> String {
        let mut b = Board::read(BOARD);
        change(&mut b, name, &params, false).unwrap();
        b.text()
    }

    #[test]
    fn a_board_is_read_from_its_note() {
        let b = Board::read(BOARD);
        let seen: Vec<_> = b.columns.iter().map(|c| (c.title.as_str(), c.limit, c.complete, c.cards.clone())).collect();
        assert_eq!(
            seen,
            [("To do", Some(3), false, vec![8..10, 10..11]), ("Done", None, true, std::iter::once(16..17).collect())]
        );
        assert_eq!(b.text(), BOARD, "unchanged, the same bytes");
        let Widget::Board { lanes, .. } = Kanban.note(BOARD, &Sight::default()).unwrap() else { panic!() };
        assert_eq!(lanes[0].cards[0].text, "paint\nthe wall");
        assert_eq!((lanes[0].detail.as_str(), lanes[1].cards[0].status), ("2/3", Some('x')));
    }

    #[test]
    fn only_the_card_s_lines_move() {
        assert_eq!(
            after("move", json!({"from": 0, "card": 0, "to": 1, "before": 0})),
            BOARD.replace("- [ ] paint\n\tthe wall\n", "").replace("- [x] buy", "- [x] paint\n\tthe wall\n- [x] buy"),
            "done where done ones are"
        );
        assert_eq!(
            after("move", json!({"from": 1, "card": 0, "to": 0})),
            BOARD.replace("- [x] buy\n", "").replace("- [ ] sweep\n", "- [ ] sweep\n- [ ] buy\n")
        );
        assert_eq!(
            after("move", json!({"from": 0, "card": 0, "to": 0, "before": 2})),
            BOARD.replace("- [ ] paint\n\tthe wall\n- [ ] sweep", "- [ ] sweep\n- [ ] paint\n\tthe wall")
        );
        assert_eq!(after("move", json!({"from": 0, "card": 1, "to": 0, "before": 1})), BOARD, "where it is");
    }

    #[test]
    fn cards_and_columns_come_and_go() {
        assert_eq!(
            after("addCard", json!({"lane": 0, "text": "one\ntwo"})),
            BOARD.replace("sweep\n", "sweep\n- [ ] one\n\ttwo\n")
        );
        assert_eq!(
            after("editCard", json!({"lane": 0, "card": 0, "text": "draw"})),
            BOARD.replace("paint\n\tthe wall", "draw")
        );
        assert_eq!(after("deleteCard", json!({"lane": 0, "card": 0})), BOARD.replace("- [ ] paint\n\tthe wall\n", ""));
        assert_eq!(after("tickCard", json!({"lane": 0, "card": 1})), BOARD.replace("[ ] sweep", "[x] sweep"));
        assert_eq!(
            after("archiveCard", json!({"lane": 0, "card": 1})),
            BOARD.replace("- [ ] sweep\n", "").replace("- [x] old", "- [ ] sweep\n- [x] old")
        );
        assert_eq!(after("renameLane", json!({"lane": 0, "title": "Later"})), BOARD.replace("To do (3)", "Later (3)"));
        assert_eq!(after("addLane", json!({"title": "Doing"})), BOARD.replace("***", "## Doing\n\n\n***"));
        let moved = after("moveLane", json!({"lane": 1, "to": 0}));
        let b = Board::read(&moved);
        assert_eq!(b.columns.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["Done", "To do"]);
        assert_eq!(after("moveLane", json!({"lane": 0, "to": 1})), moved, "one way or the other");
        assert_eq!(Board::read(&after("deleteLane", json!({"lane": 0}))).columns.len(), 1);
    }

    #[test]
    fn an_archive_is_made_when_there_is_none() {
        let mut b = Board::read("---\nkanban-plugin: board\n---\n## A\n- [ ] x\n");
        change(&mut b, "archiveCard", &json!({"lane": 0, "card": 0}), false).unwrap();
        assert_eq!(b.text(), "---\nkanban-plugin: board\n---\n## A\n\n***\n\n## Archive\n\n- [ ] x\n");
        let mut empty = Board::read("---\nkanban-plugin: board\n---\n");
        change(&mut empty, "addLane", &json!({"title": "A"}), false).unwrap();
        change_again(&empty.text());
    }

    fn change_again(text: &str) {
        let mut b = Board::read(text);
        change(&mut b, "addCard", &json!({"text": "x"}), false).unwrap();
        assert_eq!(Board::read(&b.text()).columns.first().map(|c| c.cards.len()), Some(1), "{}", b.text());
    }

    #[test]
    fn places_that_aren_t_there_are_refused() {
        for (name, params) in [
            ("move", json!({"from": 9, "card": 0, "to": 0})),
            ("move", json!({"from": 0, "card": 99, "to": 0})),
            ("move", json!({"from": 0, "card": 0, "to": 7})),
            ("addCard", json!({"lane": -1, "text": "x"})),
            ("renameLane", json!({"lane": 0, "title": " "})),
            ("deleteLane", json!({"lane": 5})),
        ] {
            let mut b = Board::read(BOARD);
            assert!(change(&mut b, name, &params, false).is_err(), "{name} {params}");
            assert_eq!(b.text(), BOARD, "{name}: nothing half done");
        }
    }

    proptest::proptest! {
        /// Whatever the note holds, a board is read, gives back its bytes, and takes changes.
        #[test]
        fn no_note_brings_the_board_down(
            text in "(---\n|kanban-plugin: board\n|## [a-z(3) ]{0,5}\n|- \\[[ x]\\] [a-zé]{0,4}\n|\t[a-z]{0,3}\n|\n|\\*\\*Complete\\*\\*\n|\\*\\*\\*\n|%% kanban:settings\n){0,14}",
            name in "(move|addCard|editCard|archiveCard|moveLane|deleteLane|addLane|deleteCard|tickCard)",
            a in 0usize..3, b in 0usize..3, c in 0usize..3,
        ) {
            let mut board = Board::read(&text);
            proptest::prop_assert_eq!(board.text(), text.clone());
            let _ = change(&mut board, &name, &json!({"lane": a, "from": a, "card": b, "to": c, "before": b, "text": "t", "title": "T"}), false);
            let _ = Kanban.note(&board.text(), &Sight::default());
        }
    }
}
