//! A list scrolled by a finger, as on a phone (#35, the owner's requests of 2026-11-24): it
//! follows the finger to the point; let go, it glides on and slows down; flung again the same
//! way while it glides, it goes faster ("each kick of the scooter"); touched while it glides, it
//! stops there, and the row under the finger isn't chosen. Every list of the window scrolls this
//! way on a touch screen ([`show`], [`show_viewport`]); with a mouse, as egui's lists do.
//!
//! egui's own drag-to-scroll keeps its speed to itself (a glide can't be added to) and lets a
//! touch that stops a glide click the row under it: a list here takes the finger from it.

use egui::{Rect, ScrollArea, Sense, Ui, scroll_area::ScrollAreaOutput};

/// How fast a glide slows down: its speed is divided by e every `GLIDE` seconds (it goes on for
/// its speed times `GLIDE`, as a phone's lists do).
const GLIDE: f32 = 0.65;
/// Under this speed (points a second) a glide has stopped.
const STOP: f32 = 15.0;
/// Over this speed a glide touched is stopped, not chosen in.
const CATCH: f32 = 60.0;
/// The fastest a list goes, however often flung (points a second).
const FASTEST: f32 = 25_000.0;

/// A list's motion, from one frame to the next.
#[derive(Clone, Copy, Default)]
struct Motion {
    /// How far the list is scrolled, and how far it can be.
    offset: f32,
    max: f32,
    /// Its speed while it glides (points a second, toward its end positive).
    speed: f32,
    /// Where it shows on the screen.
    rect: Option<Rect>,
    /// The finger on it, if any.
    held: Option<Held>,
}

/// A finger on the list.
#[derive(Clone, Copy)]
struct Held {
    /// Where it touched, and the offset then.
    from: egui::Pos2,
    offset: f32,
    /// The glide it caught (stopped there, and added to if flung again the same way).
    caught: f32,
    /// Up or down: it scrolls; sideways first: not this list's (a drawer's swipe).
    scrolls: Option<bool>,
}

impl Motion {
    /// Read this frame's finger; a step of the glide.
    fn step(&mut self, ui: &Ui) {
        let (pressed, down, released, at, velocity, dt) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.pointer.velocity(),
                i.stable_dt,
            )
        });
        if pressed
            && let (Some(at), Some(rect)) = (at, self.rect)
            && rect.contains(at)
        {
            self.held = Some(Held { from: at, offset: self.offset, caught: self.speed, scrolls: None });
            self.speed = 0.0;
        }
        if let Some(mut held) = self.held {
            if let Some(at) = at.filter(|_| down) {
                let d = at - held.from;
                let click = ui.ctx().options(|o| o.input_options.max_click_dist);
                if held.scrolls.is_none() && d.length() > click {
                    held.scrolls = Some(d.y.abs() >= d.x.abs());
                }
                if held.scrolls == Some(true) {
                    self.offset = held.offset - d.y;
                }
                self.held = Some(held);
            }
            if released || !down {
                self.held = None;
                if held.scrolls == Some(true) {
                    let mut speed = -velocity.y;
                    // Flung again the way it glided: faster.
                    if speed * held.caught > 0.0 {
                        speed += held.caught;
                    }
                    self.speed = speed.clamp(-FASTEST, FASTEST);
                }
            }
        } else if self.speed != 0.0 {
            self.offset += self.speed * dt;
            self.speed *= (-dt / GLIDE).exp();
            if self.speed.abs() < STOP {
                self.speed = 0.0;
            }
        }
        // At either end it stops.
        let clamped = self.offset.clamp(0.0, self.max);
        if clamped != self.offset {
            self.offset = clamped;
            self.speed = 0.0;
        }
        if self.speed != 0.0 {
            ui.ctx().request_repaint();
        }
    }

    /// Whether the list moves by the finger this frame (else as egui moves it: the wheel, the
    /// scroll bar, a row revealed).
    fn moving(&self) -> bool {
        self.held.is_some_and(|h| h.scrolls == Some(true)) || self.speed != 0.0
    }

    /// Whether a touch now must not choose a row: it stops a glide.
    fn catching(&self) -> bool {
        self.speed.abs() > CATCH || self.held.is_some_and(|h| h.caught.abs() > CATCH)
    }
}

/// [`ScrollArea::show_viewport`], scrolled by a finger as on a phone on a touch screen.
pub(crate) fn show_viewport<R>(
    ui: &mut Ui,
    area: ScrollArea,
    add: impl FnOnce(&mut Ui, Rect) -> R,
) -> ScrollAreaOutput<R> {
    if !ui.input(|i| i.has_touch_screen()) {
        return area.show_viewport(ui, add);
    }
    let id = ui.next_auto_id().with("kinetic");
    let mut motion: Motion = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    motion.step(ui);
    let catching = motion.catching();
    let mut area = area.scroll_source(egui::scroll_area::ScrollSource {
        drag: egui::scroll_area::DragScroll::Never,
        ..Default::default()
    });
    if motion.moving() {
        area = area.vertical_scroll_offset(motion.offset);
    }
    let out = area.show_viewport(ui, add);
    // Over the rows while a glide is touched: the touch stops it and chooses nothing.
    if catching {
        let _ = ui.interact(out.inner_rect, id.with("catch"), Sense::click());
    }
    motion.offset = out.state.offset.y;
    motion.max = (out.content_size.y - out.inner_rect.height()).max(0.0);
    motion.rect = Some(out.inner_rect);
    ui.data_mut(|d| d.insert_temp(id, motion));
    out
}

/// [`ScrollArea::show`], scrolled by a finger as on a phone on a touch screen.
pub(crate) fn show<R>(ui: &mut Ui, area: ScrollArea, add: impl FnOnce(&mut Ui) -> R) -> ScrollAreaOutput<R> {
    show_viewport(ui, area, |ui, _viewport| add(ui))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, Pos2, RawInput, TouchDeviceId, TouchId, TouchPhase, pos2, vec2};

    /// A list of 400 rows 20 points high in a 300-point area, and a finger on it.
    struct Phone {
        ctx: egui::Context,
        time: f64,
        offset: f32,
        clicked: Vec<usize>,
    }

    impl Phone {
        /// The list, and a first touch (a tap at its top): egui knows the screen is touched.
        fn new() -> Phone {
            let mut p = Phone { ctx: egui::Context::default(), time: 0.0, offset: 0.0, clicked: Vec::new() };
            p.frame(vec![]);
            p.flick(10.0, 0.0, 1);
            p.wait(5);
            p.clicked.clear();
            p
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let input = RawInput {
                time: Some(self.time),
                predicted_dt: 1.0 / 60.0,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 400.0))),
                events,
                ..Default::default()
            };
            let (mut offset, mut clicked) = (0.0, Vec::new());
            let mut out = self.ctx.run_ui(input, |ui| {
                let area = ScrollArea::vertical().max_height(300.0).auto_shrink([false, false]);
                let shown = show_viewport(ui, area, |ui, _| {
                    for i in 0..400 {
                        let (_, r) = ui.allocate_exact_size(vec2(300.0, 20.0), Sense::click());
                        if r.clicked() {
                            clicked.push(i);
                        }
                    }
                });
                offset = shown.state.offset.y;
            });
            out.textures_delta.clear();
            self.offset = offset;
            self.clicked.extend(clicked);
        }

        fn finger(&mut self, phase: TouchPhase, at: Pos2) {
            let touch = Event::Touch { device_id: TouchDeviceId(0), id: TouchId(1), phase, pos: at, force: None };
            let mut events = vec![touch, Event::PointerMoved(at)];
            match phase {
                TouchPhase::Start | TouchPhase::End => events.push(Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed: phase == TouchPhase::Start,
                    modifiers: Default::default(),
                }),
                _ => {}
            }
            if phase == TouchPhase::End {
                events.push(Event::PointerGone);
            }
            self.frame(events);
        }

        /// A finger dragged from `y` by `dy` in `frames` frames, let go.
        fn flick(&mut self, y: f32, dy: f32, frames: u32) {
            self.finger(TouchPhase::Start, pos2(100.0, y));
            for k in 1..=frames {
                self.finger(TouchPhase::Move, pos2(100.0, y + dy * k as f32 / frames as f32));
            }
            self.finger(TouchPhase::End, pos2(100.0, y + dy));
        }

        fn wait(&mut self, frames: u32) {
            for _ in 0..frames {
                self.frame(vec![]);
            }
        }
    }

    #[test]
    fn the_list_follows_the_finger_to_the_point() {
        let mut p = Phone::new();
        p.finger(TouchPhase::Start, pos2(100.0, 250.0));
        for k in 1..=40 {
            p.finger(TouchPhase::Move, pos2(100.0, 250.0 - 3.0 * k as f32));
            assert!((p.offset - 3.0 * k as f32).abs() < 0.5 || k < 3, "{k}: {}", p.offset);
        }
        // Held still a while, let go: it stays.
        for _ in 0..20 {
            p.finger(TouchPhase::Move, pos2(100.0, 130.0));
        }
        p.finger(TouchPhase::End, pos2(100.0, 130.0));
        let at = p.offset;
        p.wait(30);
        assert_eq!(p.offset, at, "no glide");
        assert!(p.clicked.is_empty());
    }

    #[test]
    fn flung_it_glides_slows_down_and_goes_faster_flung_again() {
        let mut p = Phone::new();
        p.flick(250.0, -120.0, 6);
        let let_go = p.offset;
        p.wait(10);
        let glided = p.offset - let_go;
        assert!(glided > 50.0, "it glides: {glided}");
        let a = p.offset;
        p.wait(10);
        let later = p.offset - a;
        assert!(later < glided, "slower: {later} after {glided}");

        // Alone, a flick glides so far; flung again while it glides, farther.
        let mut once = Phone::new();
        once.flick(250.0, -120.0, 6);
        let from = once.offset;
        once.wait(120);
        let alone = once.offset - from;
        let mut twice = Phone::new();
        twice.flick(250.0, -120.0, 6);
        twice.wait(3);
        twice.flick(250.0, -120.0, 6);
        let from = twice.offset;
        twice.wait(120);
        assert!(twice.offset - from > alone * 1.5, "faster: {} against {alone}", twice.offset - from);
        assert!(p.clicked.is_empty() && twice.clicked.is_empty());
    }

    #[test]
    fn a_glide_touched_stops_and_chooses_no_row() {
        let mut p = Phone::new();
        p.flick(250.0, -120.0, 6);
        p.wait(2);
        // A tap on a row while it glides.
        p.finger(TouchPhase::Start, pos2(100.0, 150.0));
        p.finger(TouchPhase::End, pos2(100.0, 150.0));
        let at = p.offset;
        p.wait(20);
        assert_eq!(p.offset, at, "stopped");
        assert!(p.clicked.is_empty(), "{:?}", p.clicked);
        // Still, a tap chooses its row.
        p.finger(TouchPhase::Start, pos2(100.0, 150.0));
        p.finger(TouchPhase::End, pos2(100.0, 150.0));
        assert_eq!(p.clicked.len(), 1);
    }
}
