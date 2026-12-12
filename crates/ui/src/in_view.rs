//! A long list drawn by the rows in view only: the others are skipped over by their height
//! (known from the rows of their kind drawn before), so a vault of 20,000 notes or the Quick
//! Switcher's every note costs the rows on screen, not the list. The palette and the file
//! explorer walk their rows with it, inside a scroll area's viewport.

/// The walk down a list in a scroll area: where the next row is, and the room skipped since
/// the last row drawn.
pub(crate) struct InView {
    /// The part of the list in view, in the list's own coordinates.
    view: egui::Rect,
    /// Where the next row starts, from the list's top.
    y: f32,
    /// The height of the rows skipped since the last one drawn: left as empty room before the
    /// next one drawn, or at the end.
    skipped: f32,
}

impl InView {
    pub(crate) fn new(view: egui::Rect) -> InView {
        InView { view, y: 0.0, skipped: 0.0 }
    }

    /// Whether the next row, `pitch` tall (unknown: drawn, to learn it), is to be drawn: in
    /// view, or `always` (the row to scroll to). Out of view, its room is skipped.
    pub(crate) fn shows(&mut self, ui: &mut egui::Ui, pitch: Option<f32>, always: bool) -> bool {
        if let Some(p) = pitch
            && !always
            && (self.y + p < self.view.min.y || self.y > self.view.max.y)
        {
            self.y += p;
            self.skipped += p;
            return false;
        }
        self.leave_room(ui);
        true
    }

    /// A row drawn from `top` (the cursor's height before it): its height, which is the pitch
    /// of its kind.
    pub(crate) fn drawn(&mut self, ui: &egui::Ui, top: f32) -> f32 {
        let height = ui.cursor().min.y - top;
        self.y += height;
        height
    }

    /// The end of the list: the rows skipped last are room still.
    pub(crate) fn end(mut self, ui: &mut egui::Ui) {
        self.leave_room(ui);
    }

    fn leave_room(&mut self, ui: &mut egui::Ui) {
        if self.skipped > 0.0 {
            ui.add_space(self.skipped);
            self.skipped = 0.0;
        }
    }
}
