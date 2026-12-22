//! The handles beside the note's lines, shown while the pointer is near: the fold arrows in the
//! margin, a table's `+`.

use egui::epaint::text::cursor::CCursor;
use egui::{Rect, Sense, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::model::line::Direction;
use pyrite_engine::render::Mode;
use pyrite_engine::style::Node;

use super::layout::Line;
use super::place::{Note, table_way};
use super::structure::Structure;
use super::{Action, EDITOR, View, paint};
use crate::look::{Look, button_state, paint_box};

/// The handles beside the active note's lines: the fold arrows in the margin, a table's `+`
/// under it and at its right (Live Preview, the pointer over it). What a click on one asks.
pub(super) fn handles(ui: &mut egui::Ui, look: &mut Look, note: &Note<'_>, lines: &[Line]) -> Option<Action> {
    let Note { s, st, view, mode } = *note;
    if !view.active {
        return None;
    }
    let fold = if view.preview { None } else { fold_arrows(ui, look, s, lines, view) };
    let table = if mode == Mode::LivePreview { table_handles(ui, look, st, lines, view) } else { None };
    table.or(fold)
}

/// The fold arrows in the margin, as Obsidian has them: beside a heading or a list item that
/// folds (Settings › Editor › Fold headings, Fold indent), while the pointer is over its line,
/// and always beside one that is folded; a click folds or unfolds it (`format.toggleFold`).
/// Just before the text (a list item's: before its bullet), on its first row; a right-to-left
/// line's after it.
fn fold_arrows(ui: &mut egui::Ui, look: &mut Look, s: &Session, lines: &[Line], view: View<'_>) -> Option<Action> {
    /// Between the arrow and the text or bullet it stands before, in points.
    const GAP: f32 = 4.0;
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let (clip, room) = (ui.clip_rect(), ui.max_rect());
    let mut asked = None;
    for line in lines.iter().filter(|l| !l.hide_text && l.frame.intersects(clip)) {
        let Some(block) = view.doc.block(line.block) else { continue };
        let over = pointer.is_some_and(|p| line.frame.y_range().contains(p.y) && room.x_range().contains(p.x));
        if !(block.folded || over) || !pyrite_engine::cmd::format::folds(view.doc, &s.options, line.block) {
            continue;
        }
        let Some(row) = line.galley().rows.first().map(|r| r.rect().translate(line.origin.to_vec2())) else {
            continue;
        };
        let size = (row.height() * 0.75).clamp(10.0, 18.0);
        let rtl = view.doc.direction(line.block) == Direction::Rtl;
        // Where the line's text begins: its bullet, else its first character that isn't blank.
        let text_edge = match line.layout.bullets.first() {
            Some(b) => {
                let half = (b.style.font_size * 0.85).max(8.0) / 2.0;
                let c = paint::bullet_center(line, b).x;
                if rtl { c + half } else { c - half }
            }
            None => {
                let g = line.galley();
                let blank = g.job.text.chars().take_while(|c| c.is_whitespace()).count();
                let at = g.pos_from_cursor(CCursor::new(blank)).translate(line.origin.to_vec2());
                if rtl { at.right() } else { at.left() }
            }
        };
        let x = if rtl { text_edge + GAP + size / 2.0 } else { text_edge - GAP - size / 2.0 };
        let r = Rect::from_center_size(pos2(x, row.center().y), vec2(size, size));
        let resp = ui.interact(r, ui.id().with(("fold-arrow", line.block)), Sense::click());
        let label = pyrite_i18n::tr("Toggle Fold");
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        let classes: &[&str] = if block.folded { &["fold", "is-active"] } else { &["fold"] };
        let style = look.style_of(resp.id, &[EDITOR, Node::with("button", classes).state(button_state(&resp, true))]);
        let icon = match (block.folded, rtl) {
            (false, _) => "chevron-down",
            (true, false) => "chevron-right",
            (true, true) => "chevron-left",
        };
        crate::icons::paint_styled(icon, ui.painter(), r, &style);
        if resp.on_hover_text(label).clicked() {
            asked = Some(Action::Run("format.toggleFold", serde_json::json!({"block": line.block})));
        }
    }
    asked
}

/// The `+` of each rendered table in view (owner's request, 2026-11-03): under its last row it
/// adds a row, at its right a column (`table.addRow`, `table.addColumn`). They show while the
/// pointer is over the table or them; their look is `editor button.table-add`.
fn table_handles(ui: &mut egui::Ui, look: &mut Look, st: &Structure, lines: &[Line], view: View<'_>) -> Option<Action> {
    // Each table's box on screen, with one of its lines.
    let mut boxes: Vec<(usize, Rect, usize)> = Vec::new();
    for line in lines {
        let Some(&e) = st.entries.get(line.seq) else { continue };
        let info = st.line(view.doc, e, view.sel, view.active);
        let Some(t) = info.table.filter(|_| !info.active) else { continue };
        match boxes.iter_mut().find(|b| b.0 == t) {
            Some(b) => b.1 = b.1.union(line.frame),
            None => boxes.push((t, line.frame, line.block)),
        }
    }
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mut asked = None;
    for (t, rect, block) in boxes {
        let side = 16.0;
        // A right-to-left table's columns go on at its left.
        let x = match st.table(t).map(|tb| table_way(view.doc, tb)) {
            Some(Direction::Rtl) => rect.left() - 4.0 - side,
            _ => rect.right() + 4.0,
        };
        let right = Rect::from_min_max(pos2(x, rect.top()), pos2(x + side, rect.bottom()));
        let under =
            Rect::from_min_max(pos2(rect.left(), rect.bottom() + 2.0), pos2(rect.right(), rect.bottom() + 2.0 + side));
        let near = rect.union(right).union(under).expand(4.0);
        if !pointer.is_some_and(|p| near.contains(p)) {
            continue;
        }
        for (r, id, label) in [(under, "table.addRow", "Add row"), (right, "table.addColumn", "Add column")] {
            let resp = ui.interact(r, ui.id().with(("table-add", t, id)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
            let state = button_state(&resp, true);
            let style = look.style_of(resp.id, &[EDITOR, Node::with("button", &["table-add"]).state(state)]);
            paint_box(ui.painter(), r, &style);
            let icon = Rect::from_center_size(r.center(), vec2(side - 4.0, side - 4.0));
            crate::icons::paint_styled("plus", ui.painter(), icon, &style);
            if resp.on_hover_text(pyrite_i18n::tr(label)).clicked() {
                asked = Some(Action::Run(id, serde_json::json!({"block": block})));
            }
        }
    }
    asked
}
