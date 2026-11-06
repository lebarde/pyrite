//! Spelling in the editor: what each line has misspelled, kept until the line or the spell
//! checker changes; the wavy line under a word; the words of the context menu. Suggestions take
//! up to a quarter of a second: they come from another thread, into the open menu.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use egui::{Color32, Pos2, Stroke, pos2};
use pyrite_engine::model::{Block, Document, Pos};
use pyrite_engine::{Selection, Session};
use pyrite_i18n::tr;
use serde_json::json;

use super::Action;
use super::layout::Line;
use crate::look::Look;

/// Suggestions the menu offers.
const MENU_SUGGESTIONS: usize = 5;
/// Lines remembered at most (a view holds some hundreds): over it they are read again.
const MAX_LINES: usize = 4096;
/// The wave: its width and height, in points.
const WAVE: (f32, f32) = (3.0, 1.2);

/// A line's misspelled words, as byte ranges.
pub(super) type Words = Arc<Vec<Range<usize>>>;

/// The misspelled word a menu is open on.
struct Menu {
    word: String,
    at: Selection,
    /// The suggestions, until they arrive.
    coming: Option<Receiver<Vec<String>>>,
    found: Vec<String>,
}

/// What the editor keeps about spelling.
#[derive(Default)]
pub(super) struct Spelling {
    /// By block address, the block kept so that the address stays its own.
    lines: HashMap<usize, (Arc<Block>, Words)>,
    version: u64,
    none: Words,
    menu: Option<Menu>,
}

impl Spelling {
    /// The misspelled words of a line, from what is kept when nothing changed.
    pub(super) fn of(&mut self, s: &Session, block: &Arc<Block>, checked: bool) -> Words {
        if !checked || !s.spell.is_active() {
            return Arc::clone(&self.none);
        }
        if self.version != s.spell.version() || self.lines.len() > MAX_LINES {
            self.version = s.spell.version();
            self.lines.clear();
        }
        let addr = Arc::as_ptr(block) as usize;
        if let Some((kept, words)) = self.lines.get(&addr)
            && Arc::ptr_eq(kept, block)
        {
            return Arc::clone(words);
        }
        let words: Words = Arc::new(s.spell.misspelled(block));
        self.lines.insert(addr, (Arc::clone(block), Arc::clone(&words)));
        words
    }

    /// A right click at `pos`: on a misspelled word, ask for its suggestions.
    pub(super) fn right_click(&mut self, ctx: &egui::Context, s: &Session, lines: &[Line], doc: &Document, pos: Pos) {
        self.menu = None;
        let Some(line) = lines.iter().find(|l| l.block == pos.block) else { return };
        let Some(r) = line.misspelled.iter().find(|r| r.start <= pos.off && pos.off <= r.end) else { return };
        let Some(word) = doc.block(pos.block).and_then(|b| b.text.get(r.clone())).map(str::to_string) else { return };
        let at = Selection { anchor: Pos::new(pos.block, r.start), focus: Pos::new(pos.block, r.end) };
        let (send, receive) = channel();
        let (dictionaries, asked, ctx) = (s.spell.dictionaries(), word.clone(), ctx.clone());
        let work = move || {
            let _ = send.send(pyrite_engine::spell::suggest(&dictionaries, &asked, MENU_SUGGESTIONS));
            ctx.request_repaint();
        };
        // (The web has no threads to give it: the menu takes the time.)
        #[cfg(target_arch = "wasm32")]
        work();
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(work);
        self.menu = Some(Menu { word, at, coming: Some(receive), found: Vec::new() });
    }

    /// The menu's rows for the word it was opened on: the suggestions, then Add to dictionary.
    pub(super) fn menu_rows(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Action> {
        let menu = self.menu.as_mut()?;
        if let Some(found) = menu.coming.as_ref().and_then(|c| c.try_recv().ok()) {
            menu.found = found;
            menu.coming = None;
        }
        let mut asked = None;
        let waiting = menu.coming.is_some();
        for word in &menu.found {
            if crate::menu::item(ui, look, "spell", word, "", &[], true).clicked() {
                asked = Some(Action::ReplaceWord(menu.at, word.clone()));
            }
        }
        if waiting || menu.found.is_empty() {
            let text = if waiting { tr("Looking for suggestions…") } else { tr("No suggestions") };
            crate::menu::item(ui, look, "spell", text, "", &[], false);
        }
        if crate::menu::command(ui, look, s, "spell.addWord", None) {
            asked = Some(Action::Run("spell.addWord", json!({"word": menu.word})));
        }
        ui.separator();
        asked
    }
}

/// The wavy line under the characters `range` of a line's source, one piece a row.
pub(super) fn paint_wave(painter: &egui::Painter, line: &Line, text: &str, range: &Range<usize>, color: Color32) {
    let (a, b) = (line.cursor_of(text, range.start), line.cursor_of(text, range.end));
    let mut index = 0usize;
    for row in &line.galley().rows {
        let start = index;
        let end = start.saturating_add(row.char_count_excluding_newline().0);
        index = index.saturating_add(row.char_count_including_newline().0);
        let (from, to) = (a.max(start), b.min(end));
        if from >= to {
            continue;
        }
        let x = |at: usize| row.pos.x + row.x_offset(at.saturating_sub(start).into());
        let y = row.pos.y + row.row.size.y;
        let origin = line.origin.to_vec2();
        painter.add(egui::Shape::line(
            wave(x(from), x(to), y).into_iter().map(|p| p + origin).collect(),
            Stroke::new(1.0, color),
        ));
    }
}

/// The points of a wave from `x0` to `x1`, around height `y`.
fn wave(x0: f32, x1: f32, y: f32) -> Vec<Pos2> {
    let steps = (((x1 - x0) / WAVE.0).ceil().max(1.0)) as usize;
    let step = (x1 - x0) / steps as f32;
    (0..=steps).map(|i| pos2(x0 + step * i as f32, y + if i % 2 == 0 { -WAVE.1 } else { WAVE.1 })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wave_spans_its_word() {
        let w = wave(10.0, 22.0, 5.0);
        assert_eq!(w.len(), 5);
        assert_eq!((w.first().map(|p| p.x), w.last().map(|p| p.x)), (Some(10.0), Some(22.0)));
        assert_eq!(wave(4.0, 4.5, 0.0).len(), 2, "a tiny word still shows");
    }
}
