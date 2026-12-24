//! The keyboard: keys become commands through the registry's shortcuts (`Mod+B`), typed text
//! becomes `text.insert`; Up, Down, Page Up and Page Down move by the editor's visual rows.
//!
//! One key means many things, and who is asked first is the whole of this file. From the nearest to
//! the farthest: a keymap (Vim), the suggestions while they show, the tab's own view (a base, a
//! board, the graph), the keys a view gives its commands, the note as it is laid out (a table's
//! cells, the rows on screen), and last the shortcuts anyone can change. Each answers whether the
//! key was its own; the first yes ends it. What is open over the note takes them all
//! (`a_window_over_the_note_keeps_the_keys_from_it`).

use egui::{Key, Modifiers};
use pyrite_engine::keymap::{Keymap, Mode as KeyMode};
use pyrite_engine::render::Mode;
use serde_json::{Value, json};

use crate::{App, canvas, params};

impl App {
    /// Keys become commands through the registry; typed text becomes `text.insert`. Up, Down,
    /// Page Up and Page Down move by the editor's visual rows (`select.set`).
    pub(crate) fn keyboard(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        for e in events {
            if self.keymap_key(&e) {
                continue;
            }
            match e {
                egui::Event::Text(text) | egui::Event::Ime(egui::ImeEvent::Commit(text)) if !text.is_empty() => {
                    self.typed("text.insert", json!({"text": text, "autoPair": true}));
                }
                // The clipboard commands, with the system clipboard on both ends.
                // On a base: its cells.
                egui::Event::Paste(text) if self.session.tab.base.is_some() => {
                    self.run("bases.pasteCells", json!({"text": text}));
                }
                egui::Event::Copy if self.session.tab.base.is_some() => self.run("bases.copyCells", json!({})),
                egui::Event::Paste(text) => {
                    let plain = ctx.input(|i| i.modifiers.command && i.modifiers.shift);
                    let html = self.clipboard_html.filter(|_| !plain).and_then(|read| read());
                    self.typed(
                        if plain { "edit.pastePlain" } else { "edit.paste" },
                        json!({"text": text, "html": html}),
                    )
                }
                egui::Event::Copy | egui::Event::Cut => {
                    // Nothing selected: nothing to copy (the clipboard keeps what it holds).
                    if !self.session.selected_text().is_empty() {
                        self.run(if matches!(e, egui::Event::Cut) { "edit.cut" } else { "edit.copy" }, json!({}));
                    }
                }
                // The mouse's thumb buttons walk the tab's road, as in a browser.
                egui::Event::PointerButton { button, pressed: true, .. }
                    if matches!(button, egui::PointerButton::Extra1 | egui::PointerButton::Extra2) =>
                {
                    self.walk_the_road(button == egui::PointerButton::Extra1);
                }
                // The link suggestions take their keys first while they show.
                egui::Event::Key { key, pressed: true, modifiers, .. } if !self.suggestion_key(key, modifiers) => {
                    self.key(ctx, key, modifiers)
                }
                _ => {}
            }
        }
    }

    /// While a text field outside a dialog has the keyboard (the note's title, a panel's search,
    /// a property), the window's shortcuts that leave the note as it is still run: the palette,
    /// the Quick Switcher, the settings, a new note… (owner's bug, 2026-12-02: Mod+P did nothing
    /// in the title, where a new note puts the keyboard). Those that change the note or move its
    /// caret stay away (they'd act on a note the person isn't typing in), and so do the keys
    /// the field uses itself (`FIELD_KEYS`).
    pub(crate) fn field_shortcuts(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        for e in events {
            let egui::Event::Key { key, pressed: true, modifiers, .. } = e else { continue };
            let (key, modifiers) = mac_keys(key, modifiers);
            if !modifiers.command {
                continue;
            }
            let name = shortcut_name(key, modifiers.command, modifiers.shift, modifiers.alt);
            if FIELD_KEYS.contains(&name.as_str()) {
                continue;
            }
            let Some(spec) = self.session.by_shortcut(&name).filter(|s| !s.mutates && !s.moves_caret) else { continue };
            let (id, example, asks) = (spec.id, spec.example, params::needs_params(spec.shape.as_ref()));
            self.title_left(ctx, true);
            if asks {
                self.ask_params(id, example);
            } else {
                self.run(id, json!({}));
            }
            ctx.request_repaint();
        }
    }

    /// After End, the caret's line laid out again: showing the syntax around the caret (Live
    /// Preview's `**`, a link's target) or hiding it can wrap the line elsewhere. Its row as
    /// shown now isn't the one End went to the end of: End goes again, to this one's (owner's
    /// bug, 2026-12-14: from before a bold run opening the line, End went to the middle of the row).
    pub(crate) fn settle_row(&mut self) {
        let Some((at, was, shift)) = self.row_move.take() else { return };
        if self.session.tab.sel.focus != at || !self.session.tab.others.is_empty() {
            return;
        }
        let Some(row) = self.editor.caret_row(&self.session.tab.doc, at) else { return };
        if row == was {
            return;
        }
        self.run("caret.lineEnd", json!({"extend": shift, "rowStart": row.start, "rowEnd": row.end}));
    }

    fn walk_the_road(&mut self, back: bool) {
        let id = if back { "nav.back" } else { "nav.forward" };
        if self.session.registry().get(id).is_some_and(|spec| self.session.why_off(spec).is_none()) {
            self.run(id, json!({}));
            self.editor.reveal = true;
        }
    }

    /// The table command a key runs, with its parameters, when the caret is in a table shown
    /// as one. Backspace and Delete (a word at a time with Mod) stay in the cell.
    fn table_key(&self, key: Key, m: Modifiers) -> Option<(&'static str, Value)> {
        let s = &self.session;
        if s.appearance.mode != Mode::LivePreview || m.alt {
            return None;
        }
        let collapsed = s.tab.sel.is_collapsed();
        let deleting = matches!(key, Key::Backspace | Key::Delete) && collapsed && !m.shift;
        if m.command && !deleting {
            return None;
        }
        let (id, params) = match (key, m.shift) {
            (Key::Tab, false) => ("table.nextCell", json!({})),
            (Key::Tab, true) => ("table.prevCell", json!({})),
            (Key::Enter, false) => ("table.nextRow", json!({})),
            (Key::ArrowLeft, false) if collapsed => ("table.caretLeft", json!({})),
            (Key::ArrowRight, false) if collapsed => ("table.caretRight", json!({})),
            (Key::Backspace, _) if deleting => ("table.deleteBackward", json!({"word": m.command})),
            (Key::Delete, _) if deleting => ("table.deleteForward", json!({"word": m.command})),
            _ => return None,
        };
        let spec = s.registry().get(id)?;
        s.why_off(spec).is_none().then_some((id, params))
    }

    /// Whether the note takes what is typed: Reading view shows it (switch back with Mod+E),
    /// an empty tab, a graph or a board has none.
    fn note_takes_typing(&self) -> bool {
        self.session.appearance.mode != Mode::Reading
            && !self.shows_empty_tab()
            && self.session.tab.graph_view.is_none()
            && self.session.tab.canvas.is_none()
            && self.session.tab.base.is_none()
            && self.session.tab.media.is_none()
    }

    /// A keymap other than the editor's own takes the note's keys first ([`Keymap`],
    /// `keys.press`): in normal and visual modes the keys typed are its commands, in insert
    /// mode only Escape is its own. Keys with Mod (`Mod+P`), the function keys and those it
    /// leaves (an Escape with nothing waiting) go on to the shortcuts. Whether it took `e`.
    fn keymap_key(&mut self, e: &egui::Event) -> bool {
        if self.session.options.keymap == Keymap::Default || !self.note_takes_typing() {
            return false;
        }
        let commands = self.session.keys.mode != KeyMode::Insert;
        // Vim's Control keys that Pyrite's shortcuts may hold (Mod+O, Mod+I, Mod+V): Pyrite's
        // win, as in Obsidian; a shortcut taken off in Settings › Hotkeys leaves Vim its key.
        if let egui::Event::Key { key, pressed: true, modifiers, .. } = e
            && modifiers.ctrl
            && matches!(key, Key::O | Key::I | Key::V | Key::Q)
            && self.session.by_shortcut(&shortcut_name(*key, true, modifiers.shift, modifiers.alt)).is_some()
        {
            return false;
        }
        let keys = match e {
            // In insert mode, text for Vim's insert mappings (`:imap jk <Esc>`).
            egui::Event::Text(text) | egui::Event::Ime(egui::ImeEvent::Commit(text))
                if commands || self.session.keys.takes_typed(text) =>
            {
                text.chars().map(|c| if c == '<' { "<lt>".to_string() } else { c.to_string() }).collect()
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } => match keymap_name(*key, *modifiers) {
                Some(name) if commands || name == "<Esc>" || name == "<C-[>" => name.to_string(),
                // A character's key: its text event follows, and is the command.
                None if commands && !modifiers.command && !modifiers.alt && typed_key(*key) => return true,
                _ => return false,
            },
            _ => return false,
        };
        self.editor.reset_goal();
        self.editor.reveal = true;
        let handled = self.run_with("keys.press", json!({"keys": keys}));
        handled.is_ok_and(|answer| answer.get("handled").and_then(Value::as_bool) != Some(false))
    }

    pub(crate) fn typed(&mut self, id: &str, params: Value) {
        if !self.note_takes_typing() {
            return;
        }
        self.editor.reset_goal();
        self.editor.reveal = true;
        let mut params = params;
        // In a table shown as one, what is typed or pasted goes into a cell: a caret on the
        // syntax between cells goes into one, a `|` is text there, and the lines of a paste are
        // joined (a line break would end the table); a paste's HTML, which would become
        // Markdown on several lines, is left for its text.
        let live = self.session.appearance.mode == Mode::LivePreview;
        let focus = self.session.tab.sel.focus;
        if let Some(p) = live.then(|| pyrite_engine::cmd::table::snap_typing(&self.session, focus)).flatten() {
            if p != focus && self.session.tab.sel.is_collapsed() {
                self.run("select.set", json!({"anchor": p, "focus": p}));
            }
            if let Some(text) = params.get_mut("text")
                && let Some(t) = text.as_str()
            {
                *text = Value::String(cell_text(t));
            }
            if let Some(html) = params.get_mut("html") {
                *html = Value::Null;
            }
        }
        self.run(id, params);
    }

    /// A key pressed in the window: the tab's own keys first (a base's, a picture's, a canvas's,
    /// the graph's), then the keys bound to commands, then the note's (a table's, the moves by
    /// rows on screen, Home and End), then the registry's shortcuts.
    pub(crate) fn key(&mut self, ctx: &egui::Context, key: Key, modifiers: Modifiers) {
        let (key, modifiers) = mac_keys(key, modifiers);
        let name = shortcut_name(key, modifiers.command, modifiers.shift, modifiers.alt);
        let graph = self.session.tab.graph_view.is_some();
        // Over a base, a picture or a canvas, the other keys without Mod do nothing: there is
        // no note to type in.
        let tab_keys = !modifiers.command && key != Key::F11;
        if !graph && self.session.tab.base.is_some() && (self.base_key(&name) || tab_keys) {
            return;
        }
        if !graph && self.session.tab.media.is_some() && (self.media_key(&name) || tab_keys) {
            return;
        }
        if !graph && self.session.tab.canvas.is_some() && (self.canvas_key(&name) || tab_keys) {
            return;
        }
        let graph_keys = graph && !modifiers.command && !modifiers.alt;
        // The time-lapse's keys, the window's own: Space plays or pauses it, Escape stops it.
        if graph_keys && key == Key::Space && self.graph.toggle_film() {
            return;
        }
        if graph_keys && key == Key::Escape && self.graph.film.take().is_some() {
            return;
        }
        // A view's keys, declared on their commands: Escape keeps one cursor, leaves Focus Mode
        // or closes the graph; + - 0 zoom the graph; Mod+1…9 go to a tab.
        if let Some((id, params)) = self.session.bound_key(&name) {
            return self.run(id, params);
        }
        // Over the graph, the note's editing keys do nothing.
        if graph_keys && key != Key::F11 {
            return;
        }
        if self.note_key(ctx, key, modifiers) {
            return;
        }
        // Ctrl+Tab and Ctrl+Shift+Tab (Control on macOS too) cycle tabs, besides their
        // registry shortcuts.
        if modifiers.ctrl && !modifiers.alt && key == Key::Tab {
            return self.run(if modifiers.shift { "workspace.prevTab" } else { "workspace.nextTab" }, json!({}));
        }
        // The clipboard keys arrive as Copy, Cut and Paste events too: handled there, once.
        if matches!(name.as_str(), "Mod+C" | "Mod+X" | "Mod+V" | "Mod+Shift+V") {
            return;
        }
        self.shortcut(ctx, key, modifiers, &name);
        ctx.request_repaint();
    }

    /// On a base: Enter edits the selected cell; Delete empties the selection; the table's keys
    /// (`bases.select`'s bindings). Whether the key was the base's.
    fn base_key(&mut self, name: &str) -> bool {
        match name {
            "Enter" | "F2" => self.base_view.edit_selected(&self.session),
            "Delete" | "Backspace" => self.run("bases.pasteCells", json!({"text": ""})),
            _ => match self.session.bound_key(name) {
                Some((id, params)) => self.run(id, params),
                None => return false,
            },
        }
        true
    }

    /// On a picture or a PDF: its keys (`media.*`'s bindings), a zoom step starting from the
    /// scale shown. Whether the key was the picture's.
    fn media_key(&mut self, name: &str) -> bool {
        let Some((id, mut params)) = self.session.bound_key(name) else { return false };
        if matches!(id, "media.zoomIn" | "media.zoomOut")
            && let Some(o) = params.as_object_mut()
        {
            o.insert("from".into(), json!(self.media_view.shown_scale));
        }
        self.run(id, params);
        true
    }

    /// On a canvas: Delete removes what is selected, Escape lets it go, Mod+D duplicates it,
    /// Shift+1 and Shift+2 show the whole board and the selection (Obsidian's keys), Mod+Z and
    /// Mod+Y undo and redo its changes. Whether the key was the canvas's.
    fn canvas_key(&mut self, name: &str) -> bool {
        match name {
            "Delete" | "Backspace" => {
                if let Some(canvas::CanvasAsk::Run(id, p)) = self.board.delete_selected() {
                    self.run(id, p);
                }
            }
            "Escape" => self.board.clear_selection(),
            "Mod+D" => {
                let ids = self.board.selected_cards();
                if !ids.is_empty() {
                    self.run("canvas.duplicate", json!({"ids": ids}));
                }
            }
            "Shift+1" => self.run("canvas.zoomToSelection", json!({})),
            "Shift+2" => {
                let ids = self.board.selected_cards();
                self.run("canvas.zoomToSelection", json!({"ids": ids}));
            }
            "Mod+Z" => self.run("canvas.undo", json!({})),
            "Mod+Y" | "Mod+Shift+Z" => self.run("canvas.redo", json!({})),
            _ => return false,
        }
        true
    }

    /// The note's keys that only the layout can answer: in a table (Live Preview shows it as
    /// one), Tab and Shift+Tab go from cell to cell, Enter down the column, Left and Right step
    /// over the pipes; Up, Down, Page Up and Page Down go by the rows on screen; Home and End
    /// to the ends of the caret's row. Whether the key was one of them.
    fn note_key(&mut self, ctx: &egui::Context, key: Key, modifiers: Modifiers) -> bool {
        if let Some((id, params)) = self.table_key(key, modifiers) {
            // Tab is the table's: egui doesn't move the focus to another widget with it.
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            self.editor.reset_goal();
            self.editor.reveal = true;
            self.run(id, params);
            return true;
        }
        if modifiers.command || modifiers.alt {
            return false;
        }
        let vertical = matches!(key, Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown);
        if vertical {
            let down = matches!(key, Key::ArrowDown | Key::PageDown);
            let page = matches!(key, Key::PageUp | Key::PageDown);
            // Several cursors extending their selections, or all moving (a setting), each go a
            // source line: only one could follow the rows on screen. A move without Shift
            // otherwise leaves one cursor; a page always does.
            let each = !modifiers.shift && self.session.options.move_all_cursors && !page;
            let alone = self.session.tab.others.is_empty() || !(modifiers.shift || each);
            let to =
                self.editor.vertical(&self.session.tab.doc, self.session.tab.sel.focus, down, page).filter(|_| alone);
            if let Some(to) = to {
                let anchor = if modifiers.shift { self.session.tab.sel.anchor } else { to };
                self.run("select.set", json!({"anchor": anchor, "focus": to}));
            } else {
                // No layout yet: the engine's paragraph-wise move.
                self.run(if down { "caret.down" } else { "caret.up" }, json!({"extend": modifiers.shift}));
            }
            self.editor.reveal = true;
            return true;
        }
        // Several cursors each go to their line's ends.
        let id = match key {
            Key::Home => "caret.lineStart",
            Key::End => "caret.lineEnd",
            _ => return false,
        };
        let focus = self.session.tab.sel.focus;
        let alone = self.session.tab.others.is_empty();
        let row = self.editor.caret_row(&self.session.tab.doc, focus).filter(|_| alone);
        let params = match &row {
            Some(row) => json!({"extend": modifiers.shift, "rowStart": row.start, "rowEnd": row.end}),
            None => json!({"extend": modifiers.shift}),
        };
        self.editor.reset_goal();
        self.run(id, params);
        self.editor.reveal = true;
        if let Some(row) = row.filter(|_| key == Key::End) {
            self.row_move = Some((self.session.tab.sel.focus, row, modifiers.shift));
            ctx.request_repaint();
        }
        true
    }

    /// The registry's shortcut `name`: its command runs, or asks for its parameters as from the
    /// palette (a key gives none). Shift and a caret's key with no shortcut of its own extends
    /// the selection.
    fn shortcut(&mut self, ctx: &egui::Context, key: Key, modifiers: Modifiers, name: &str) {
        self.editor.reset_goal();
        if let Some(spec) = self.session.by_shortcut(name) {
            let (id, example) = (spec.id, spec.example);
            // Tab is the note's: egui doesn't move the focus to another widget with it.
            if key == Key::Tab {
                ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            }
            if params::needs_params(spec.shape.as_ref()) && id != "file.rename" {
                self.ask_params(id, example);
            } else {
                self.run(id, json!({}));
            }
            self.editor.reveal = true;
        } else if modifiers.shift {
            let plain = shortcut_name(key, modifiers.command, false, modifiers.alt);
            if let Some(spec) = self.session.by_shortcut(&plain).filter(|s| s.moves_caret) {
                let id = spec.id;
                let extends = spec.shape.as_ref().is_some_and(|s| s.names().contains(&"extend"));
                self.run(id, if extends { json!({"extend": true}) } else { json!({}) });
                self.editor.reveal = true;
            }
        }
    }
}

/// A key a keymap knows by name, in Vim's notation: those that type no character, and the
/// Control keys Vim uses (`<C-r>` redoes). Control is Control on macOS too.
fn keymap_name(key: Key, m: Modifiers) -> Option<&'static str> {
    if m.ctrl && !m.alt && !m.mac_cmd {
        return match key {
            Key::R => Some("<C-r>"),
            // Half a page, as in Vim (in insert mode Mod+D adds the next occurrence still).
            Key::D => Some("<C-d>"),
            Key::U => Some("<C-u>"),
            Key::O => Some("<C-o>"),
            Key::I => Some("<C-i>"),
            Key::V => Some("<C-v>"),
            Key::Q => Some("<C-q>"),
            Key::OpenBracket => Some("<C-[>"),
            _ => None,
        };
    }
    if m.command || m.alt {
        return None;
    }
    Some(match key {
        Key::Escape => "<Esc>",
        Key::Tab => "<Tab>",
        Key::Enter => "<CR>",
        Key::Backspace => "<BS>",
        Key::Delete => "<Del>",
        Key::ArrowLeft => "<Left>",
        Key::ArrowRight => "<Right>",
        Key::ArrowUp => "<Up>",
        Key::ArrowDown => "<Down>",
        Key::Home => "<Home>",
        Key::End => "<End>",
        _ => return None,
    })
}

/// A key that types a character (its text event comes with it): letters, digits, marks,
/// the space bar.
fn typed_key(key: Key) -> bool {
    let name = key.symbol_or_name();
    name.chars().count() == 1 || key == Key::Space
}

/// On macOS, words are moved over and deleted with Option (`Alt`) and Cmd+Left/Right go to
/// the paragraph's ends: map them to the portable shortcuts (`Mod+Left`, `Home`).
pub(crate) fn mac_keys(key: Key, modifiers: Modifiers) -> (Key, Modifiers) {
    if !cfg!(target_os = "macos") {
        return (key, modifiers);
    }
    let wordy = matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::Backspace | Key::Delete);
    if wordy && modifiers.alt && !modifiers.command {
        return (key, Modifiers { alt: false, command: true, mac_cmd: true, ..modifiers });
    }
    if modifiers.command && !modifiers.alt && matches!(key, Key::ArrowLeft | Key::ArrowRight) {
        let to = if key == Key::ArrowLeft { Key::Home } else { Key::End };
        return (to, Modifiers { command: false, mac_cmd: false, ..modifiers });
    }
    (key, modifiers)
}
/// The portable shortcut name of a key press: `Mod+Shift+B`, `Enter`, `F4`.
pub fn shortcut_name(key: egui::Key, command: bool, shift: bool, alt: bool) -> String {
    // Mod with `+` is Mod+= (Zoom In), as in a browser: `+` is Shift+= on a QWERTY keyboard,
    // a key of its own on an AZERTY one (Shift with it there) and on the keypad.
    let (key, shift) = if command && key == egui::Key::Plus { (egui::Key::Equals, false) } else { (key, shift) };
    let mut s = String::new();
    if command {
        s.push_str("Mod+");
    }
    if alt {
        s.push_str("Alt+");
    }
    if shift {
        s.push_str("Shift+");
    }
    // Punctuation by its character, as the registry writes it (`Mod+,`, `Mod+Shift+'`); egui
    // writes Minus as the typographic `−` (U+2212), the registry as the key's own `-`.
    let symbol = match key {
        egui::Key::Quote => "'",
        egui::Key::Minus => "-",
        _ => key.symbol_or_name(),
    };
    let punct = symbol.len() == 1 && symbol.bytes().all(|b| b.is_ascii_punctuation());
    s.push_str(if punct { symbol } else { key.name() });
    s
}

/// The editor's events for an edit of a phone's soft keyboard (Android's, which writes in a
/// text field of its own): a Backspace for each character removed
/// before the caret, a Delete for each after, then the text written, a line break as Enter (so
/// a list goes on, as when the key is pressed).
pub fn from_keyboard(before: &str, after: &str, text: &str) -> Vec<egui::Event> {
    let key = |key| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let mut events: Vec<egui::Event> = before.chars().map(|_| key(egui::Key::Backspace)).collect();
    events.extend(after.chars().map(|_| key(egui::Key::Delete)));
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            events.push(key(egui::Key::Enter));
        }
        if !line.is_empty() {
            events.push(egui::Event::Text(line.to_string()));
        }
    }
    events
}

/// The keys with Mod a text field uses itself: select all, the clipboard, undo and redo, moving
/// and deleting by words.
const FIELD_KEYS: &[&str] = &[
    "Mod+A",
    "Mod+C",
    "Mod+X",
    "Mod+V",
    "Mod+Shift+V",
    "Mod+Z",
    "Mod+Shift+Z",
    "Mod+Y",
    "Mod+Left",
    "Mod+Right",
    "Mod+Shift+Left",
    "Mod+Shift+Right",
    "Mod+Home",
    "Mod+End",
    "Mod+Shift+Home",
    "Mod+Shift+End",
    "Mod+Backspace",
    "Mod+Delete",
];

/// What is typed or pasted into a table's cell, made to fit in it: its lines joined with a space
/// (a cell is on its row's line), a `|` written `\\|` (text, not a new cell).
fn cell_text(text: &str) -> String {
    let line = if text.contains(['\n', '\r']) {
        text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
    } else {
        text.to_string()
    };
    line.replace('|', "\\|")
}

#[cfg(test)]
mod keyboard_tests {
    use super::from_keyboard;

    /// A word glided replaces the one being written; a line break is Enter.
    #[test]
    fn a_keyboards_edit_is_the_editors_keys() {
        let keys = |e: &[egui::Event]| -> Vec<String> {
            e.iter()
                .map(|e| match e {
                    egui::Event::Key { key, .. } => format!("{key:?}"),
                    egui::Event::Text(t) => t.clone(),
                    _ => "?".into(),
                })
                .collect()
        };
        assert_eq!(
            keys(&from_keyboard("sabl", "", "sablé")),
            ["Backspace"; 4].iter().chain(&["sablé"]).copied().collect::<Vec<_>>()
        );
        assert_eq!(keys(&from_keyboard("", "x", "a\nb")), ["Delete", "a", "Enter", "b"]);
        assert_eq!(keys(&from_keyboard("é😀", "", "")), ["Backspace", "Backspace"]);
    }
}
