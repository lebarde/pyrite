//! The caret: painted, brought into view, told to the input method; and the rows on screen it
//! moves through (Up and Down keep its column, Home and End go to its row's ends).

use egui::{Rect, Stroke, pos2};
use pyrite_engine::model::{Document, Pos};
use pyrite_engine::style::ComputedStyle;

use super::hit::hit_lines;
use super::layout::Line;
use super::{Editor, View};
use crate::look::tint;

/// How much of the caret's colour a block caret takes: the character under it must still read.
const BLOCK_CARET_OPACITY: f32 = 0.45;

impl Editor {
    /// The first and last lines of the note in view, at the last frame.
    pub fn lines_in_view(&self) -> Option<(usize, usize)> {
        let view = self.view_rect?;
        let shown = || self.lines.iter().filter(|l| l.screen_rect().intersects(view)).map(|l| l.block);
        Some((shown().min()?, shown().max()?))
    }

    /// Where the rows on screen below and above `at` begin, at its column (a keymap's `gj`
    /// and `gk`): what Down and Up do, without changing the column they keep.
    pub fn rows_around(&mut self, doc: &Document, at: Pos) -> (Option<Pos>, Option<Pos>) {
        let (kept, ahead) = (self.goal_x.take(), self.ahead);
        let down = self.vertical(doc, at, true, false);
        self.goal_x = None;
        self.ahead = ahead;
        let up = self.vertical(doc, at, false, false);
        (self.goal_x, self.ahead) = (kept, ahead);
        (down, up)
    }

    /// About how many rows of the note the view shows (0 before the first frame): a keymap's
    /// `<C-d>` scrolls half of them.
    pub fn rows_in_view(&self) -> usize {
        if self.row_h < 1.0 { 0 } else { (self.viewport_h / self.row_h) as usize }
    }

    /// The caret (the active pane, outside Reading view): painted, brought into view when
    /// asked ([`Editor::reveal`]), and told to the input method (where its window goes).
    pub(super) fn caret(
        &mut self,
        ui: &egui::Ui,
        lines: &[Line],
        view: View<'_>,
        content: Rect,
        editor_style: &ComputedStyle,
    ) {
        let focus = view.sel.focus;
        let Some(line) = lines.iter().find(|l| l.block == focus.block) else { return };
        let caret_width = editor_style.var_length("--caret-width").unwrap_or(2.0).clamp(1.0, 8.0);
        let text = view.doc.block(line.block).map_or("", |b| b.text.as_str());
        // The soft keyboard decides its capitals from the words before the caret (Android keeps
        // no text of its own until the caret is touched).
        crate::set_caret_context(ui.ctx(), crate::text_before_caret(text, focus.off));
        let r = line.caret_rect_ahead(text, focus.off, self.ahead == Some(focus));
        self.row_h = r.height();
        let ls = &line.layout.style;
        if self.block_caret && view.sel.is_collapsed() {
            // Over the character, which shows through: as wide as it is (half the row's height
            // on an empty line or where it wraps to the next row).
            let next = text.get(focus.off..).and_then(|t| t.chars().next()).map(|c| focus.off + c.len_utf8());
            let right = next.map(|n| line.caret_rect(text, n)).filter(|n| (n.top() - r.top()).abs() < 1.0);
            let width = right.map_or(r.height() * 0.5, |n| (n.left() - r.left()).max(1.0));
            let block = Rect::from_min_size(r.left_top(), egui::vec2(width, r.height()));
            ui.painter().rect_filled(block, 0.0, tint(ls.caret(), ls).gamma_multiply(BLOCK_CARET_OPACITY));
        } else {
            ui.painter().line_segment([r.left_top(), r.left_bottom()], Stroke::new(caret_width, tint(ls.caret(), ls)));
        }
        // The other cursors: those whose lines are in view.
        for c in view.others {
            if let Some(line) = lines.iter().find(|l| l.block == c.focus.block) {
                let text = view.doc.block(line.block).map_or("", |b| b.text.as_str());
                let r = line.caret_rect(text, c.focus.off);
                let ls = &line.layout.style;
                ui.painter()
                    .line_segment([r.left_top(), r.left_bottom()], Stroke::new(caret_width, tint(ls.caret(), ls)));
            }
        }
        if self.reveal {
            let align = if self.typewriter { Some(egui::Align::Center) } else { None };
            ui.scroll_to_rect(r.expand(24.0), align);
            self.reveal = false;
        }
        if self.keyboard_on_touch && !self.touched || self.keyboard_taken {
            return;
        }
        // Asked off and on again: the system shows its keyboard, which Back may have hidden
        // (not when it shows: it would hide and show, the window jumping).
        let again = std::mem::take(&mut self.touched_now) && self.keyboard_on_touch && !self.keyboard_shown;
        ui.ctx().output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Normal,
                rect: content,
                cursor_rect: r,
                should_interrupt_composition: again,
            });
        });
    }

    /// The position one visual row up or down from `from` (or a page, `page: true`), keeping
    /// the caret's x. `None` when the layout doesn't know the position yet.
    pub fn vertical(&mut self, doc: &Document, from: Pos, down: bool, page: bool) -> Option<Pos> {
        let li = self.lines.iter().position(|l| l.block == from.block)?;
        let line = self.lines.get(li)?;
        let text = doc.block(from.block).map_or("", |b| b.text.as_str());
        let caret = line.caret_rect_ahead(text, from.off, self.ahead == Some(from));
        let x = *self.goal_x.get_or_insert(caret.left());
        let step = if page { (self.viewport_h - 40.0).max(40.0) } else { caret.height().max(1.0) * 0.5 + 2.0 };
        // A point just past the caret's row, then the row there.
        let mut y = if down {
            caret.bottom() + if page { step } else { 2.0 }
        } else {
            caret.top() - if page { step } else { 2.0 }
        };
        if !page {
            // Within this galley, find the next row's middle (a table row's cells have their
            // rows side by side: the nearest one).
            let row_y = |l: &Line, r: &egui::epaint::text::PlacedRow| l.origin.y + r.pos.y + r.row.size.y / 2.0;
            let rows = line.galley().rows.iter().map(|r| row_y(line, r));
            let next = if down {
                rows.filter(|ry| *ry > caret.bottom()).reduce(f32::min)
            } else {
                rows.filter(|ry| *ry < caret.top()).reduce(f32::max)
            };
            y = match next {
                Some(ry) => ry,
                None => {
                    // The next line placed, if it follows this one (lines are placed in runs).
                    let other = if down {
                        self.lines.get(li.saturating_add(1))
                    } else {
                        li.checked_sub(1).and_then(|j| self.lines.get(j))
                    }
                    .filter(|o| o.run == line.run);
                    let Some(o) = other else {
                        return Some(if down { doc.end() } else { doc.start() });
                    };
                    let r = if down { o.galley().rows.first() } else { o.galley().rows.last() };
                    r.map_or(o.rect().center().y, |r| row_y(o, r))
                }
            };
        }
        // Past the first or the last line of the note (the lines placed may be only some).
        let first = self.lines.first()?;
        let last = self.lines.last()?;
        let shown = self.structure.as_ref().map_or(0, |st| st.entries.len());
        let ends = (0..first.seq).all(|k| self.heights.h.get(k).is_some_and(|h| *h == 0.0));
        if y < first.rect().top() && ends {
            return Some(doc.start());
        }
        let ends = (last.seq + 1..shown).all(|k| self.heights.h.get(k).is_some_and(|h| *h == 0.0));
        if y > last.rect().bottom() && ends {
            return Some(doc.end());
        }
        let to = hit_lines(&self.lines, doc, pos2(x, y))?;
        self.ahead = self.shows_ahead(doc, to, y).then_some(to);
        Some(to)
    }

    /// Whether `to`, where a move to the row at `y` went, is the start of that row, and the end
    /// of the row before in the text (where a line wraps): the caret shows on the row at `y`.
    fn shows_ahead(&self, doc: &Document, to: Pos, y: f32) -> bool {
        let Some(line) = self.lines.iter().find(|l| l.block == to.block) else { return false };
        let text = doc.block(to.block).map_or("", |b| b.text.as_str());
        let (ahead, behind) = (line.caret_rect_ahead(text, to.off, true), line.caret_rect(text, to.off));
        ahead.top() != behind.top() && ahead.y_range().contains(y)
    }

    /// The row on screen the caret at `at` is on, as where it starts and ends in its line
    /// (bytes): Home and End go to its ends (`caret.lineStart`, `caret.lineEnd`). The first
    /// row starts at the line's start and the last ends at its end, whatever marks the view
    /// hides there. `None` if the line isn't laid out.
    pub fn caret_row(&self, doc: &Document, at: Pos) -> Option<std::ops::Range<usize>> {
        let line = self.lines.iter().find(|l| l.block == at.block)?;
        let text = doc.block(at.block)?.text.as_str();
        let galley = line.galley();
        let (start, row) = crate::rows::caret_row(galley, line.cursor_of(text, at.off))?;
        let first = std::ptr::eq(row, galley.rows.first()?);
        let last = std::ptr::eq(row, galley.rows.last()?);
        let from = if first { 0 } else { line.offset_of(text, start) };
        let to = if last { text.len() } else { line.offset_of(text, start.saturating_add(row.row.glyphs.len())) };
        Some(from..to)
    }
}
