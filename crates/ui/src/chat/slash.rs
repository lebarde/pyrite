//! The commands offered in the chat for a `/name` being typed (`pyrite_engine::slash`). The
//! field keeps the keyboard and what is typed: the rows go up from it, the best one next to it,
//! as the palette's do. Up and Down go through them, Tab completes the name, Enter takes the
//! command, Escape puts the list away and nothing else.

use egui::{Key, Modifiers};
use pyrite_engine::Session;
use pyrite_engine::slash::Offered;
use pyrite_i18n::{fill, tr};

use crate::look::Look;
use crate::shell::{BACKLINKS, row};

/// The list for what is typed.
#[derive(Default)]
pub(super) struct Slash {
    /// The name it was made for; `None` when what is typed isn't one.
    typed: Option<String>,
    items: Vec<Offered>,
    selected: usize,
    /// Escape put it away, until another name is begun.
    away: bool,
}

/// What a key or a click asked of the list.
pub(super) enum Taken {
    /// Write this in the field, to go on typing after it.
    Write(String),
    /// Send this.
    Send(String),
}

/// The name being typed: the text is a `/` and what may be one, nothing after it yet.
fn name(text: &str) -> Option<&str> {
    text.strip_prefix('/').filter(|n| !n.contains(char::is_whitespace) && !n.contains('/'))
}

impl Slash {
    /// Follow what is typed.
    pub fn follow(&mut self, s: &Session, text: &str) {
        let now = name(text);
        if now == self.typed.as_deref() {
            return;
        }
        // Another name begins with its `/`.
        self.away &= now.is_some_and(|n| !n.is_empty());
        self.typed = now.map(String::from);
        self.selected = 0;
        self.items = now.map(|n| s.slash_commands(n)).unwrap_or_default();
        self.items.truncate(s.options.command_rows);
    }

    pub fn is_open(&self) -> bool {
        !self.away && !self.items.is_empty()
    }

    /// The keys that are the list's while it shows: taken before the field sees them.
    pub fn keys(&mut self, ui: &egui::Ui) -> Option<Taken> {
        if !self.is_open() {
            return None;
        }
        let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let last = self.items.len().saturating_sub(1);
        if pressed(Key::ArrowUp) {
            self.selected = if self.selected >= last { 0 } else { self.selected.saturating_add(1) };
        }
        if pressed(Key::ArrowDown) {
            self.selected = self.selected.checked_sub(1).unwrap_or(last);
        }
        if pressed(Key::Escape) {
            self.away = true;
            return None;
        }
        if pressed(Key::Tab) {
            return self.items.get(self.selected).map(|o| Taken::Write(format!("/{} ", o.name)));
        }
        if pressed(Key::Enter) {
            return self.items.get(self.selected).map(take);
        }
        None
    }

    /// The rows, each with its command's own name or the file that defines it at its end.
    pub fn show(&self, ui: &mut egui::Ui, look: &mut Look) -> Option<Taken> {
        if !self.is_open() {
            return None;
        }
        let mut taken = None;
        for (i, o) in self.items.iter().enumerate().rev() {
            let classes: &[&str] = if i == self.selected { &["action", "is-selected"] } else { &["action"] };
            let what = if o.built_in { tr(&o.description) } else { o.description.as_str() };
            let resp = row(ui, look, BACKLINKS, classes, 0.0, &format!("/{}  {what}", o.name), &o.from, None);
            let hover = match &o.hides {
                Some(file) => fill(tr("Pyrite's own; the one in {file} is hidden"), &[("file", file)]),
                None => what.to_string(),
            };
            if resp.on_hover_text(hover).clicked() {
                taken = Some(take(o));
            }
        }
        taken
    }
}

/// A command chosen: one of the vault's that has a place for more waits for it.
fn take(o: &Offered) -> Taken {
    if o.argument && !o.built_in { Taken::Write(format!("/{} ", o.name)) } else { Taken::Send(format!("/{}", o.name)) }
}
