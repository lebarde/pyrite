//! A text field (egui's `TextEdit`: a search, a rename, a property) holding right-to-left text.
//! Its text is put in order with every other ([`super::Plugin`]), but egui places its caret,
//! paints its selection and reads clicks by its own layout, left to right. The plugin mends
//! the field that has the focus, once the frame is painted:
//!
//! - its caret is moved where the character after it shows, its selection painted under the
//!   characters it holds ([`super::caret_rect`], [`super::selection`]); egui's caret is only
//!   moved, so it still blinks;
//! - a click, or a drag, puts the caret where it lands in the text as shown ([`super::hit`]),
//!   from the next frame on;
//! - in a field going right to left, Left and Right move the other way in the text, as on
//!   screen (the keys are swapped before egui reads them).

use std::sync::Arc;

use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{Galley, Id, Pos2, Rect, Shape};

use super::Bidi;

/// The field with the focus, as painted at the last frame.
pub(super) struct Field {
    id: Id,
    /// Its galley in order, and where its top-left is on screen.
    galley: Arc<Galley>,
    pos: Pos2,
    bidi: Arc<Bidi>,
    /// Where a drag in it started (a character).
    anchor: Option<usize>,
}

/// The mending of one frame: the focused field, found among the shapes as they are visited.
pub(super) struct Frame {
    focus: Option<(Id, Rect, CCursorRange)>,
    found: Option<Field>,
    caret: Option<Rect>,
    last: Option<Field>,
}

impl Frame {
    pub(super) fn new(ctx: &egui::Context, last: Option<Field>) -> Frame {
        let focus = ctx.memory(|m| m.focused()).and_then(|id| {
            let range = TextEditState::load(ctx, id)?.cursor.char_range()?;
            Some((id, ctx.read_response(id)?.rect, range))
        });
        Frame { focus, found: None, caret: None, last }
    }

    /// A text shape put in order, at `pos`: when it is the focused field's text, what to paint
    /// under it (its selection).
    pub(super) fn text(
        &mut self,
        ctx: &egui::Context,
        pos: Pos2,
        galley: &Arc<Galley>,
        bidi: &Arc<Bidi>,
    ) -> Vec<Shape> {
        let Some((id, rect, range)) = self.focus else { return Vec::new() };
        let shown = Rect::from_min_size(pos + galley.rect.min.to_vec2(), galley.rect.size());
        if self.found.is_some()
            || !shown.intersects(rect)
            || !rect.contains(egui::pos2(rect.center().x, shown.center().y))
        {
            return Vec::new();
        }
        let (p, s) = (range.primary.index.0, range.secondary.index.0);
        let (a, b) = (p.min(s), p.max(s));
        self.caret = Some(super::caret_rect(galley, Some(bidi), range.primary.index.0, false).translate(pos.to_vec2()));
        let anchor = self.last.as_ref().filter(|f| f.id == id).and_then(|f| f.anchor);
        self.found = Some(Field { id, galley: Arc::clone(galley), pos, bidi: Arc::clone(bidi), anchor });
        if a == b {
            return Vec::new();
        }
        let fill = ctx.global_style().visuals.selection.bg_fill;
        super::selection(galley, Some(bidi), a, b, false)
            .into_iter()
            .map(|r| Shape::rect_filled(r.translate(pos.to_vec2()), 0.0, fill))
            .collect()
    }

    /// A line segment painted after the field's text: egui's caret, moved to where it shows.
    pub(super) fn caret(&self, shape: &mut Shape) {
        let (Some(c), Some((_, rect, _))) = (self.caret, self.focus) else { return };
        let Shape::LineSegment { points, .. } = shape else { return };
        let vertical = (points[0].x - points[1].x).abs() < 0.5;
        if vertical && rect.contains(points[0]) {
            let x = c.center().x;
            points[0].x = x;
            points[1].x = x;
        }
    }

    /// After the frame: a click or a drag in the field puts its caret where it lands. The field
    /// to remember for the next frame.
    pub(super) fn finish(self, ctx: &egui::Context) -> Option<Field> {
        let mut field = self.found?;
        let (pressed, down, double, origin, at) = ctx.input(|i| {
            let p = &i.pointer;
            (
                p.primary_pressed(),
                p.primary_down(),
                p.button_double_clicked(egui::PointerButton::Primary),
                p.press_origin(),
                p.interact_pos(),
            )
        });
        let rect = ctx.read_response(field.id).map(|r| r.rect);
        let hit = |p: Pos2| super::hit(&field.galley, Some(&field.bidi), p - field.pos.to_vec2());
        let range = match (pressed, origin, at) {
            // A double click selects a word: egui's choice is left as it is.
            _ if double => None,
            (true, Some(o), _) if rect.is_some_and(|r| r.contains(o)) => {
                let c = hit(o);
                field.anchor = Some(c);
                Some((c, c))
            }
            (false, _, Some(p)) if down && field.anchor.is_some() => field.anchor.map(|a| (a, hit(p))),
            _ => {
                field.anchor = None;
                None
            }
        };
        if let Some((a, c)) = range
            && let Some(mut state) = TextEditState::load(ctx, field.id)
        {
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(c))));
            state.store(ctx, field.id);
        }
        Some(field)
    }
}

/// Before a frame: Left and Right swapped while the focus is in a field going right to left.
pub(super) fn turn_arrows(ctx: &egui::Context, field: Option<&Field>, input: &mut egui::RawInput) {
    let Some(f) = field.filter(|f| f.bidi.base_rtl) else { return };
    if ctx.memory(|m| m.focused()) != Some(f.id) {
        return;
    }
    for e in &mut input.events {
        if let egui::Event::Key { key, .. } = e {
            *key = match *key {
                egui::Key::ArrowLeft => egui::Key::ArrowRight,
                egui::Key::ArrowRight => egui::Key::ArrowLeft,
                k => k,
            };
        }
    }
}
