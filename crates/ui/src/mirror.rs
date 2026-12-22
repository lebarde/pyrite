//! What goes from the right: the window in a right-to-left language (Arabic, Hebrew), a note's
//! properties with the editor's right-to-left setting, as in Obsidian 1.15.1.
//!
//! egui lays out a row from the right when the ui it is in prefers it (a top-down layout
//! aligned at the right, or a right-to-left one): [`from_right`] makes a ui prefer it, and
//! `ui.horizontal` (and its kin) then go right to left on their own. What is placed by hand
//! measures along the row with [`along`].

use egui::{Align, Layout, Ui};

/// The window goes right to left: its language does.
pub(crate) fn window() -> bool {
    pyrite_i18n::language().rtl()
}

/// `add` laid out from the right when `rtl` (its rows right to left, its lines at the right).
pub(crate) fn from_right<R>(ui: &mut Ui, rtl: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    if rtl { ui.with_layout(Layout::top_down(Align::Max), add).inner } else { add(ui) }
}

/// How far the cursor has come along the row it is in, the way the row goes: what is placed
/// next starts there.
pub(crate) fn along(ui: &Ui) -> f32 {
    if ui.layout().prefer_right_to_left() { -ui.cursor().right() } else { ui.cursor().left() }
}

/// `r`, laid out left to right in `room`, at its place in the window: turned in a
/// right-to-left one, its left as far from the room's right.
pub(crate) fn turned(r: egui::Rect, room: egui::Rect) -> egui::Rect {
    if !window() {
        return r;
    }
    let across = room.left() + room.right();
    egui::Rect::from_x_y_ranges((across - r.right())..=(across - r.left()), r.y_range())
}

/// Where a row's text may start and end, inside its box: from its left, or from its right in a
/// right-to-left window.
pub(crate) fn ends(row: egui::Rect, style: &pyrite_engine::style::ComputedStyle) -> (f32, f32) {
    let left = row.left() + style.padding.left + style.border_width.left;
    let right = row.right() - style.padding.right - style.border_width.right;
    if window() { (right, left) } else { (left, right) }
}

/// A panel along the window's start (its left, its right in a right-to-left window), or along
/// its end.
pub(crate) fn side(id: &'static str, start: bool) -> egui::Panel {
    if start != window() { egui::Panel::left(id) } else { egui::Panel::right(id) }
}

/// A row going toward the end of the row it is in (from the right end in a left-to-right
/// window): what sits at a row's end.
pub(crate) fn toward_end(align: Align) -> Layout {
    if window() { Layout::left_to_right(align) } else { Layout::right_to_left(align) }
}

/// A row going the window's way.
pub(crate) fn row(align: Align) -> Layout {
    if window() { Layout::right_to_left(align) } else { Layout::left_to_right(align) }
}

/// A column, its items on the window's start side (`ui.vertical` keeps them on the left).
pub(crate) fn column() -> Layout {
    Layout::top_down(if window() { Align::Max } else { Align::Min })
}

/// A text field whose text starts at the window's start (its right in a right-to-left window).
pub(crate) fn field(edit: egui::TextEdit<'_>) -> egui::TextEdit<'_> {
    if window() { edit.horizontal_align(Align::Max) } else { edit }
}
