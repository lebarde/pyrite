//! A picture's corner, dragged in a note being edited, makes it wider or narrower (Obsidian
//! 1.12): the handle shows while the pointer is on the picture, an outline follows the drag,
//! and letting go writes the width in the embed (`embed.resizeImage`, one undo step).

use egui::{Rect, Sense, Stroke, Vec2, vec2};
use pyrite_engine::cmd::pictures::MIN_WIDTH;
use pyrite_engine::render::Mode;

use super::layout::Line;
use super::{Action, Editor, View};
use crate::embeds::Shown;

/// The handle's side, in points.
const HANDLE: f32 = 10.0;

impl Editor {
    /// The corners of the pictures in view: dragged, they resize their picture.
    pub(super) fn picture_handles(&self, ui: &egui::Ui, lines: &[Line], view: View<'_>, mode: Mode) -> Option<Action> {
        if !view.active || view.preview || mode == Mode::Reading {
            return None;
        }
        let pointer = ui.ctx().pointer_latest_pos();
        let ink = ui.visuals().selection.stroke.color;
        let mut asked = None;
        for line in lines {
            let pictures = line.embeds.iter().filter(|(_, shown)| matches!(shown, Shown::Image(..)));
            for (nth, (picture, _)) in pictures.enumerate() {
                let corner = Rect::from_min_size(picture.right_bottom() - Vec2::splat(HANDLE), Vec2::splat(HANDLE));
                let resp = ui.interact(corner, ui.id().with(("picture-corner", line.block, nth)), Sense::drag());
                let over = pointer.is_some_and(|p| picture.contains(p));
                if !(over || resp.dragged() || resp.drag_stopped()) {
                    continue;
                }
                if resp.hovered() || resp.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                }
                let room = line.frame.width().max(MIN_WIDTH as f32);
                // The corner keeps its place under the pointer: the width grows by how far it went
                // (kept from frame to frame: once let go, the button's place is gone).
                let id = resp.id.with("width");
                let origin = ui.input(|i| i.pointer.press_origin());
                if resp.dragged()
                    && let (Some(p), Some(o)) = (pointer, origin)
                {
                    let width = (picture.width() + p.x - o.x).clamp(MIN_WIDTH as f32, room);
                    ui.data_mut(|d| d.insert_temp(id, width));
                }
                let width = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(picture.width());
                let painter = ui.painter();
                if resp.dragged() && picture.width() > 0.0 {
                    let outline =
                        Rect::from_min_size(picture.min, vec2(width, picture.height() * width / picture.width()));
                    painter.rect_stroke(outline, 0.0, Stroke::new(1.5, ink), egui::StrokeKind::Inside);
                }
                painter.rect_filled(corner, 2.0, ink);
                painter.rect_stroke(
                    corner,
                    2.0,
                    Stroke::new(1.0, ui.visuals().extreme_bg_color),
                    egui::StrokeKind::Inside,
                );
                if resp.drag_stopped() {
                    ui.data_mut(|d| d.remove::<f32>(id));
                    // A click on the corner changes nothing.
                    if (width - picture.width()).abs() < 0.5 {
                        continue;
                    }
                    let params = serde_json::json!({"line": line.block, "nth": nth, "width": width.round() as u32});
                    asked = Some(Action::Run("embed.resizeImage", params));
                }
            }
        }
        asked
    }
}
