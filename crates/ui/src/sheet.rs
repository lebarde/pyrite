//! A sheet: the menus of a narrow window (a phone), risen from the foot of the window as
//! Obsidian's (2026-12-16). It rises in [`RISE`] seconds with an ease-out, over the window
//! dimmed behind it; a tap on the dimmed part, Back, or a swipe down on its grip closes it. Its
//! rows come in cards when they come in groups ([`card`]).
//!
//! The sheet is an `egui::Popup`, so its open state, Escape and the sizes of its rows are
//! egui's; this module only places it, paints it and animates it.

use egui::{Color32, CornerRadius, Frame, Popup, PopupAnchor, PopupCloseBehavior, Rect, RectAlign, Sense, Shape};
use egui::{UiBuilder, Vec2, pos2, vec2};

/// The least a touched row is tall, in points: Android's 48 dp.
pub const ROW: f32 = 48.0;
/// How long a sheet takes to rise, in seconds (Obsidian's is 200 to 250 ms).
const RISE: f32 = 0.22;
/// The most of the window's height a sheet takes.
pub(crate) const MAX_HEIGHT: f32 = 0.75;
/// The sheet's content is inset from the window's sides and from its foot, in points.
pub(crate) const INSET: f32 = 8.0;
/// The strip at the top of a sheet, where its grip is: a drag in it can close the sheet.
const GRIP: f32 = 24.0;
/// The grip's size, in points.
const GRIP_SIZE: Vec2 = vec2(32.0, 4.0);
/// How far down the grip is dragged to close the sheet, in points.
const SWIPE: f32 = 60.0;
/// The radius of the sheet's top corners, and of a card's corners, in points.
const RADIUS: u8 = 16;
const CARD_RADIUS: u8 = 12;
/// The darkest the window behind a sheet gets: its alpha, out of 255.
const DIM: f32 = 96.0;

/// Shows `popup` as a sheet, filled by `content`: when it is open, from the frame it opened. A
/// sheet that is `hidden` (a submenu rises over it) lays its rows out but shows nothing of
/// them. Returns what `content` answered, when the sheet is open.
pub(crate) fn show<R>(popup: Popup<'_>, hidden: bool, content: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    let ctx = popup.ctx().clone();
    let id = popup.get_id();
    let screen = ctx.content_rect();
    // The rise follows the open state the frame before: a sheet that opens this frame starts shut.
    let opened = Popup::is_id_open(&ctx, id);
    let risen = ctx.animate_bool_with_time(id.with("rise"), opened, RISE);
    let t = 1.0 - (1.0 - risen).powi(3);
    // Its height from the frame before, so that it stands on the foot of the window while it rises.
    let height_key = id.with("height");
    let last = ctx.data(|d| d.get_temp::<f32>(height_key)).unwrap_or(screen.height() * MAX_HEIGHT);
    let below = (1.0 - t) * last;
    let popup = popup
        .anchor(PopupAnchor::Position(screen.left_top()))
        .align(RectAlign::BOTTOM_START)
        .align_alternatives(&[])
        .gap(0.0)
        .width(screen.width())
        .frame(Frame::NONE)
        .close_behavior(PopupCloseBehavior::IgnoreClicks);
    let shown = popup.show(|ui| {
        if hidden {
            // Under a submenu: the rows keep their room, and are not read out either.
            ui.set_invisible();
        } else {
            // The dimmed window: a tap there closes the sheet. Drawn first, so the rows win a tap.
            let dim = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha((DIM * t) as u8));
            if dim.clicked() {
                ui.close();
            }
        }
        let top = screen.bottom() - last + below;
        let body =
            Rect::from_min_max(pos2(screen.left() + INSET, top), pos2(screen.right() - INSET, screen.bottom() + below));
        // The sheet's background goes behind what is laid out after it.
        let back = ui.painter().add(Shape::Noop);
        let laid = ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
            ui.set_width(body.width());
            let (band, grip) = ui.allocate_exact_size(vec2(body.width(), GRIP), Sense::drag());
            let ink = ui.visuals().weak_text_color();
            ui.painter().rect_filled(Rect::from_center_size(band.center(), GRIP_SIZE), 2.0, ink);
            // How far down the grip went, kept while it is dragged (egui forgets it at the release).
            let travel_id = grip.id.with("travel");
            let before = ui.ctx().data(|d| d.get_temp::<f32>(travel_id)).unwrap_or(0.0);
            let travel = if grip.dragged() { before + grip.drag_delta().y } else { before };
            let swiped = grip.drag_stopped() && travel > SWIPE;
            ui.ctx().data_mut(|d| {
                if grip.drag_stopped() {
                    d.remove::<f32>(travel_id);
                } else {
                    d.insert_temp(travel_id, travel);
                }
            });
            let answer = rows(ui, screen.height() * MAX_HEIGHT, content);
            (swiped, answer)
        });
        let (swiped, answer) = laid.inner;
        if swiped {
            ui.close();
        }
        if !hidden {
            let panel =
                Rect::from_min_max(pos2(screen.left(), top), pos2(screen.right(), laid.response.rect.bottom() + INSET));
            let fill = ui.visuals().window_fill;
            let corners = CornerRadius { nw: RADIUS, ne: RADIUS, sw: 0, se: 0 };
            ui.painter().set(back, Shape::rect_filled(panel, corners, fill));
            ctx.data_mut(|d| d.insert_temp(height_key, panel.bottom() - top));
        }
        answer
    });
    // Shown and still rising: the next frame goes on with it (a shut sheet asks for nothing).
    if shown.is_some() && t < 1.0 {
        ctx.request_repaint();
    }
    shown.map(|s| s.inner)
}

/// A group of rows in a card (Obsidian's sheets group their commands so): a rounded panel of its
/// own, as wide as the sheet.
pub(crate) fn card<R>(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let fill = ui.visuals().faint_bg_color;
    let corners = CornerRadius::same(CARD_RADIUS);
    Frame::new()
        .fill(fill)
        .corner_radius(corners)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui)
        })
        .inner
}

/// The sheet's rows, scrolled when they are taller than `height`.
pub(crate) fn rows<R>(ui: &mut egui::Ui, height: f32, content: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let area = egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height);
    crate::kinetic::show(ui, area, |ui| ui.scope_builder(UiBuilder::new().closable(), content).inner).inner
}
