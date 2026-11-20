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
