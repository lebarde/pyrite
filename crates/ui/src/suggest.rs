//! Suggestions under the caret. Typing `[[` lists the vault's notes for what follows
//! (`link.suggest`): Enter or Tab writes the link (`link.completeWikilink`). Typing `/` at the
//! start of a word lists the commands that change the note (slash commands): Enter or Tab
//! removes what was typed and runs the command, asking for its parameters if it has some. Up
//! and Down choose, Escape closes the list until another one is started. Themed as the palette
//! (`palette > item`).

use egui::{Align2, Color32, Key, Modifiers, Sense, vec2};
use pyrite_engine::model::Pos;
use pyrite_engine::style::{Node, State};
use serde_json::{Value, json};

use crate::look::color;
use crate::{App, params};

/// Rows shown at once.
pub const SHOWN: usize = 10;

/// One suggestion: a note or a command.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// What the row says.
    pub name: String,
    /// The faint text after it: a note's folder, a command's key.
    pub folder: String,
    /// The text the link is written with, or the command's id.
    pub link: String,
    /// A line of the linked note that needs a block id written when this is chosen.
    pub block: Option<u64>,
}

/// The open list: for the link starting at `start` with `query` typed so far.
#[derive(Clone, Debug, Default)]
pub struct Suggest {
    start: Option<Pos>,
    query: String,
    /// What fits what is typed, the best first.
    pub items: Vec<Item>,
    /// The row Enter takes.
    pub selected: usize,
    /// Escape closed the list for what starts here.
    dismissed: Option<Pos>,
    /// It lists commands, not notes.
    commands: bool,
}

impl Suggest {
    /// Whether the list shows (and so takes Up, Down, Enter, Tab and Escape).
    pub fn is_open(&self) -> bool {
        self.start.is_some() && self.dismissed != self.start && !self.items.is_empty()
    }
}

impl App {
    /// Follow the caret: ask for suggestions when what is being typed changed.
    pub(crate) fn refresh_suggestions(&mut self) {
        let link = pyrite_engine::cmd::links::typing_link(&self.session);
        let slash = pyrite_engine::cmd::text::typing_slash(&self.session);
        let (typing, commands) = (link.clone().or(slash), link.is_none());
        let Some((start, query)) = typing else {
            self.suggest = Suggest::default();
            return;
        };
        // A new list opens where the note was just written, never where the caret only lands
        // (owner's bug of 2026-11-13: after `/b` at a line's end, the list took Down and Enter).
        if self.suggest.start != Some(start) && !self.session.caret_after_edit() {
            self.suggest = Suggest::default();
            return;
        }
        if self.suggest.start == Some(start) && self.suggest.query == query && self.suggest.commands == commands {
            return;
        }
        let items = if commands { self.command_items(&query) } else { self.note_items() };
        let dismissed = self.suggest.dismissed.filter(|d| *d == start);
        self.suggest = Suggest { start: Some(start), query, items, selected: 0, dismissed, commands };
    }

    /// The notes for the link being typed.
    fn note_items(&mut self) -> Vec<Item> {
        let r = self.session.run("link.suggest", &json!({"limit": SHOWN})).unwrap_or_else(|_| json!({}));
        r.get("notes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|n| {
                let s = |k: &str| n.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                Item {
                    name: s("name"),
                    folder: s("folder"),
                    link: s("link"),
                    block: n.get("block").and_then(Value::as_u64),
                }
            })
            .collect()
    }

    /// The commands for `query`, best first: those that change the note and can run now, but
    /// not the editing keys (undo, the clipboard…), which are no use from a list.
    fn command_items(&self, query: &str) -> Vec<Item> {
        self.palette_commands(query)
            .into_iter()
            .filter(|spec| {
                let enabled = self.session.why_off(spec).is_none();
                let key = crate::palette::SEARCHED_ONLY.contains(&spec.location) || spec.id.starts_with("edit.");
                spec.edits_note() && enabled && !key
            })
            .take(SHOWN)
            .map(|spec| Item {
                name: pyrite_i18n::tr(spec.label).to_string(),
                folder: crate::bars::key_label(self.session.shortcut(spec)),
                link: spec.id.to_string(),
                block: None,
            })
            .collect()
    }

    /// A key while the list is open. `true` if it was the list's.
    pub(crate) fn suggestion_key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        if !self.suggest.is_open() || modifiers.any() {
            return false;
        }
        let last = self.suggest.items.len().saturating_sub(1);
        match key {
            Key::ArrowDown => {
                self.suggest.selected = if self.suggest.selected >= last { 0 } else { self.suggest.selected + 1 }
            }
            Key::ArrowUp => self.suggest.selected = self.suggest.selected.checked_sub(1).unwrap_or(last),
            Key::Escape => self.suggest.dismissed = self.suggest.start,
            Key::Enter | Key::Tab => self.accept_suggestion(self.suggest.selected),
            _ => return false,
        }
        true
    }

    fn accept_suggestion(&mut self, i: usize) {
        let Some(item) = self.suggest.items.get(i).cloned() else { return };
        if self.suggest.commands {
            self.run_slash_command(&item.link);
        } else {
            self.run("link.completeWikilink", json!({"target": item.link, "block": item.block}));
        }
        self.suggest = Suggest::default();
        self.editor.reveal = true;
    }

    /// What was typed goes, then the command runs. Two undo steps: the first takes the
    /// command back, the second gives the typed text back.
    fn run_slash_command(&mut self, id: &str) {
        let Some(start) = self.suggest.start else { return };
        let caret = self.session.tab.sel.focus;
        self.run("select.set", json!({"anchor": start, "focus": caret}));
        self.run("text.backspace", json!({}));
        let Some(spec) = self.session.registry().get(id) else { return };
        let (id, example, asks) = (spec.id, spec.example, params::needs_params(spec.shape.as_ref()));
        if asks {
            self.ask_params(id, example);
        } else {
            self.run(id, json!({}));
        }
    }

    /// The list under the caret.
    pub(crate) fn suggestions(&mut self, ctx: &egui::Context) {
        if !self.suggest.is_open() || self.palette.is_some() || self.settings.is_some() {
            return;
        }
        let Some(at) = self.editor.point_of(&self.session.tab.doc, self.session.tab.sel.focus) else { return };
        let frame = self.look.style(&[Node::new("palette")]);
        let loc = self.look.style(&[Node::new("palette"), Node::new("item"), Node::with("span", &["location"])]);
        let line = self.look.style(&[Node::new("palette"), Node::new("item")]);
        let row_h = line.font_size * line.line_height + line.padding.top + line.padding.bottom;
        let mut chosen = None;
        let items = self.suggest.items.clone();
        egui::Area::new(egui::Id::new("link-suggestions"))
            .order(egui::Order::Foreground)
            .fixed_pos(at + vec2(0.0, row_h * 0.75))
            .show(ctx, |ui| {
                let shown = crate::look::frame(&frame).show(ui, |ui| {
                    ui.set_width(320.0);
                    for (i, item) in items.iter().enumerate() {
                        let (rect, resp) = ui.allocate_exact_size(vec2(320.0, row_h), Sense::click());
                        let classes: &[&str] = if i == self.suggest.selected { &["is-selected"] } else { &[] };
                        let state = if resp.hovered() { State::HOVER } else { 0 };
                        let style = self.look.style(&[Node::new("palette"), Node::with("item", classes).state(state)]);
                        crate::look::paint_box(ui.painter(), rect, &style);
                        let left = rect.left_center() + vec2(style.padding.left, 0.0);
                        let galley =
                            ui.painter().layout_no_wrap(item.name.clone(), self.look.font(&style), color(style.color));
                        let w = galley.size().x;
                        ui.painter().galley(left - vec2(0.0, galley.size().y / 2.0), galley, Color32::PLACEHOLDER);
                        ui.painter().text(
                            left + vec2(w + 10.0, 0.0),
                            Align2::LEFT_CENTER,
                            &item.folder,
                            self.look.font(&loc),
                            color(loc.color),
                        );
                        if resp.clicked() {
                            chosen = Some(i);
                        }
                    }
                });
                crate::look::paint_borders(ui.painter(), shown.response.rect, &frame);
            });
        if let Some(i) = chosen {
            self.accept_suggestion(i);
        }
    }
}
