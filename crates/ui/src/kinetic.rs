//! A view scrolled by a finger, as on a phone (#35, the owner's requests of 2026-11-24 and
//! 2026-12-16): it follows the finger to the point; let go, it glides on and slows down; flung
//! again the same way while it glides, it goes faster ("each kick of the scooter"); touched
//! while it glides, it stops there, and the row under the finger isn't chosen. Every list of the
//! window, and the note, scroll this way on a touch screen ([`show`], [`show_viewport`],
//! [`show_viewport_salted`]); with a mouse, as egui's scroll areas do.
//!
//! What makes a scroll look smooth, after the platforms and the studies of touch latency
//! (Jota, Ng, Dietz and Wigdor, « How fast is fast enough? », CHI 2013; Apple's UIScrollView;
//! Android's VelocityTracker and OverScroller; Flutter's scroll physics):
//!
//! - **Under the finger, the content sticks to it**, point for point. The few points a finger
//!   travels before it is a scroll (the slop) are not caught up in one jump: the scroll starts
//!   from where the finger is when it becomes one, as Android's lists do.
//! - **The speed it is let go at is the finger's**, measured over its last tenth of a second
//!   by a least-squares fit of its positions (a curve of the second degree, as Android's and
//!   Flutter's trackers), not from two points: a finger's points come unevenly, and the last
//!   two alone give a speed far off. A finger held still before it lifts flings nothing.
//! - **It slows down as by a viscous friction**: its speed is divided by e every [`GLIDE`]
//!   seconds, as UIScrollView's (0.998 a millisecond, half a second) and Android's fling: fast
//!   at first, then gently to a stop. egui's own glide loses the same speed every second (a
//!   dry friction): it seems to go at one speed, then stops short.
//! - **Its place is a function of the clock**, not added up frame by frame: a frame that comes
//!   late puts the view where it would be anyway, and the motion keeps its pace however
//!   irregular the frames.
//!
//! egui's own drag-to-scroll does neither, keeps its speed to itself (a glide can't be added
//! to) and lets a touch that stops a glide click the row under it: a view here takes the finger
//! from it. A widget inside that takes the finger's drag itself (a selection's handle, a
//! picture's corner) keeps it: the view doesn't scroll under it.

use std::collections::VecDeque;

use egui::{Id, Pos2, Rect, ScrollArea, Sense, Ui, scroll_area::ScrollAreaOutput};

/// How fast a glide slows down: its speed is divided by e every `GLIDE` seconds, and it goes
/// on for its speed times `GLIDE` in all. UIScrollView's is half a second; a little longer
/// reads a long list with fewer flings (approved by the owner on a phone, 2026-11-24).
const GLIDE: f32 = 0.65;
/// Under this speed (points a second) a glide has stopped: it moves less than a pixel in the
/// next second's frames put together.
const STOP: f32 = 15.0;
/// Over this speed a glide touched is stopped, not chosen in.
const CATCH: f32 = 60.0;
/// The fastest one fling goes (points a second): Android's greatest fling speed, 8,000 dp a
/// second. A wild sample can't send the view flying.
const FLING: f32 = 8_000.0;
/// The fastest a view goes, however often flung again while it glides (points a second).
const FASTEST: f32 = 25_000.0;
/// How far back the finger's positions count for its speed, in seconds (Android's and
/// Flutter's horizon).
const HORIZON: f64 = 0.1;
/// How long a finger stays put, its last position unchanged, before it counts as still: let
/// go then, it flings nothing (Android and Flutter assume a pointer stopped after 40 ms; a
/// little more here, as its positions are read once a frame, and a frame may come late).
const STILL: f64 = 0.06;
/// The most positions kept (a finger read at 120 Hz over the horizon is 12).
const SAMPLES: usize = 20;

/// The finger's positions along the scroll, and its speed from them.
#[derive(Clone, Default)]
struct Tracker {
    /// When (seconds) and where (points, along the scroll).
    samples: VecDeque<(f64, f32)>,
}

impl Tracker {
    fn clear(&mut self) {
        self.samples.clear();
    }

    /// The finger at `y` at `time`; the positions older than the horizon go. A frame drawn
    /// while the finger reported no new position (another part of the window moves) adds
    /// nothing: the finger is read where it reports, as Android's tracker reads its events, and
    /// a frame between two reports would show it stopped.
    fn add(&mut self, time: f64, y: f32) {
        if self.samples.back().is_some_and(|&(_, last)| last == y) {
            return;
        }
        if self.samples.back().is_some_and(|&(t, _)| t >= time) {
            // Two reads in one frame: the later one stands.
            self.samples.pop_back();
        }
        self.samples.push_back((time, y));
        while self.samples.len() > SAMPLES || self.samples.front().is_some_and(|&(t, _)| t < time - HORIZON) {
            self.samples.pop_front();
        }
    }

    /// The finger's speed at `now` (points a second): the slope at its last position of the
    /// curve of the second degree nearest its positions over the horizon (a line through two),
    /// none if it has been still since.
    fn speed(&self, now: f64) -> f32 {
        let Some(&(last, y0)) = self.samples.back() else { return 0.0 };
        if now - last > STILL {
            return 0.0;
        }
        // Times and places from the last position: small numbers, and the slope there is `b`.
        let points: Vec<(f64, f64)> = self
            .samples
            .iter()
            .filter(|&&(t, _)| t >= last - HORIZON)
            .map(|&(t, y)| (t - last, f64::from(y - y0)))
            .collect();
        let speed = match points.len() {
            0 | 1 => 0.0,
            2 => line_slope(&points),
            _ => parabola_slope(&points).unwrap_or_else(|| line_slope(&points)),
        };
        if speed.is_finite() { speed as f32 } else { 0.0 }
    }
}

/// The slope of the least-squares line through `points` (time, place).
fn line_slope(points: &[(f64, f64)]) -> f64 {
    let n = points.len() as f64;
    let (st, sy) = points.iter().fold((0.0, 0.0), |(st, sy), &(t, y)| (st + t, sy + y));
    let (mt, my) = (st / n, sy / n);
    let (num, den) =
        points.iter().fold((0.0, 0.0), |(num, den), &(t, y)| (num + (t - mt) * (y - my), den + (t - mt).powi(2)));
    if den > f64::EPSILON { num / den } else { 0.0 }
}

/// The slope at time 0 of the least-squares parabola `y = a + b t + c t²` through `points`:
/// `b`, by Cramer's rule on the normal equations; none when they have no single solution
/// (positions at too few distinct times).
fn parabola_slope(points: &[(f64, f64)]) -> Option<f64> {
    let mut s = [0.0f64; 5]; // Σ tᵏ, k = 0..4
    let mut r = [0.0f64; 3]; // Σ y tᵏ, k = 0..2
    for &(t, y) in points {
        let mut tk = 1.0;
        for (k, sk) in s.iter_mut().enumerate() {
            *sk += tk;
            if let Some(rk) = r.get_mut(k) {
                *rk += y * tk;
            }
            tk *= t;
        }
    }
    let [s0, s1, s2, s3, s4] = s;
    let [r0, r1, r2] = r;
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let whole = det([[s0, s1, s2], [s1, s2, s3], [s2, s3, s4]]);
    // The times are within a tenth of a second: their fourth powers are tiny, and so is a
    // sound determinant; one that is nothing but rounding has no solution.
    if whole.abs() <= 1e-18 {
        return None;
    }
    Some(det([[s0, r0, s2], [s1, r1, s3], [s2, r2, s4]]) / whole)
}

/// A glide: from where it was let go, at what speed, when; its place and speed are those of a
/// viscous friction at any later time.
#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    speed: f32,
    since: f64,
}

impl Glide {
    /// The share of its first speed left at `now`.
    fn left(&self, now: f64) -> f32 {
        let t = (now - self.since).max(0.0) as f32;
        (-t / GLIDE).exp()
    }

    fn offset(&self, now: f64) -> f32 {
        self.from + self.speed * GLIDE * (1.0 - self.left(now))
    }

    fn speed(&self, now: f64) -> f32 {
        self.speed * self.left(now)
    }
}

/// A view's motion, from one frame to the next.
#[derive(Clone, Default)]
struct Motion {
    /// How far the view is scrolled, and how far it can be.
    offset: f32,
    max: f32,
    /// Where it shows on the screen.
    rect: Option<Rect>,
    /// The finger on it, if any.
    held: Option<Held>,
    /// Let go, it glides.
    glide: Option<Glide>,
    tracker: Tracker,
}

/// A finger on the view.
#[derive(Clone, Copy)]
struct Held {
    /// Where the finger was, and the offset then: from where it became a scroll, the view
    /// follows it point for point.
    from: Pos2,
    offset: f32,
    /// The glide's speed it caught (stopped there, and added to if flung again the same way).
    caught: f32,
    /// Up or down: it scrolls; sideways first (a drawer's swipe), or taken by a widget inside
    /// that drags (a handle): not this view's.
    scrolls: Option<bool>,
}

impl Motion {
    /// Read this frame's finger; the glide's place now.
    fn step(&mut self, ui: &Ui) {
        let (pressed, down, released, at, now) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.time,
            )
        });
        if pressed
            && let (Some(at), Some(rect)) = (at, self.rect)
            && rect.contains(at)
        {
            let caught = self.glide.take().map_or(0.0, |g| g.speed(now));
            self.held = Some(Held { from: at, offset: self.offset, caught, scrolls: None });
            self.tracker.clear();
        }
        if let Some(mut held) = self.held {
            if let Some(at) = at.filter(|_| down) {
                let d = at - held.from;
                let click = ui.ctx().options(|o| o.input_options.max_click_dist);
                if held.scrolls.is_none() && d.length() > click {
                    let scrolls = d.y.abs() >= d.x.abs() && !self.taken_inside(ui);
                    held.scrolls = Some(scrolls);
                    if scrolls {
                        // From here, point for point: no jump of the slop's points.
                        held.from = at;
                        held.offset = self.offset;
                    }
                }
                if held.scrolls == Some(true) {
                    self.offset = held.offset - (at.y - held.from.y);
                    self.tracker.add(now, at.y);
                }
                self.held = Some(held);
            }
            if released || !down {
                self.held = None;
                if held.scrolls == Some(true) {
                    self.let_go(-self.tracker.speed(now), held.caught, now);
                }
            }
        } else if let Some(glide) = self.glide {
            self.offset = glide.offset(now);
            if glide.speed(now).abs() < STOP {
                self.glide = None;
            }
        }
        // At either end it stops.
        let clamped = self.offset.clamp(0.0, self.max);
        if clamped != self.offset {
            self.offset = clamped;
            self.glide = None;
        }
        if self.glide.is_some() {
            ui.ctx().request_repaint();
        }
    }

    /// Let go at `speed` (toward the end positive), having caught a glide at `caught`.
    fn let_go(&mut self, speed: f32, caught: f32, now: f64) {
        let mut speed = speed.clamp(-FLING, FLING);
        // Flung again the way it glided: faster.
        if speed * caught > 0.0 {
            speed += caught;
        }
        let speed = speed.clamp(-FASTEST, FASTEST);
        self.glide = (speed.abs() >= STOP).then_some(Glide { from: self.offset, speed, since: now });
    }

    /// Whether a widget inside the view drags under the finger (a handle, a corner): the
    /// finger is its, not the view's. A ground that covers the whole view (a drawer's, the
    /// note's own text area) isn't inside it: under it, the view scrolls.
    fn taken_inside(&self, ui: &Ui) -> bool {
        let Some(rect) = self.rect else { return false };
        let ctx = ui.ctx();
        let dragged = ctx.dragged_id().and_then(|id| ctx.read_response(id));
        dragged.is_some_and(|r| rect.intersects(r.rect) && !r.rect.contains_rect(rect))
    }

    /// Whether the view moves by the finger this frame (else as egui moves it: the wheel, the
    /// scroll bar, a line revealed).
    fn moving(&self) -> bool {
        self.held.is_some_and(|h| h.scrolls == Some(true)) || self.glide.is_some()
    }

    /// Whether a touch now must not choose a row: it stops a glide.
    fn catching(&self, now: f64) -> bool {
        self.glide.is_some_and(|g| g.speed(now).abs() > CATCH) || self.held.is_some_and(|h| h.caught.abs() > CATCH)
    }
}

/// [`ScrollArea::show_viewport`], scrolled by a finger as on a phone on a touch screen.
pub(crate) fn show_viewport<R>(
    ui: &mut Ui,
    area: ScrollArea,
    add: impl FnOnce(&mut Ui, Rect) -> R,
) -> ScrollAreaOutput<R> {
    let key = ui.next_auto_id().with("kinetic");
    show_keyed(ui, area, key, add)
}

/// [`show_viewport`] for a view that keeps a scroll of its own for each `salt` (a note's, for
/// each tab), given to the scroll area: each keeps its own motion too.
pub(crate) fn show_viewport_salted<R>(
    ui: &mut Ui,
    area: ScrollArea,
    salt: u64,
    add: impl FnOnce(&mut Ui, Rect) -> R,
) -> ScrollAreaOutput<R> {
    let key = ui.make_persistent_id(salt).with("kinetic");
    show_keyed(ui, area.id_salt(salt), key, add)
}

/// [`ScrollArea::show`], scrolled by a finger as on a phone on a touch screen.
pub(crate) fn show<R>(ui: &mut Ui, area: ScrollArea, add: impl FnOnce(&mut Ui) -> R) -> ScrollAreaOutput<R> {
    show_viewport(ui, area, |ui, _viewport| add(ui))
}

/// The scroll area, its motion kept under `key`.
fn show_keyed<R>(ui: &mut Ui, area: ScrollArea, key: Id, add: impl FnOnce(&mut Ui, Rect) -> R) -> ScrollAreaOutput<R> {
    if !ui.input(|i| i.has_touch_screen()) {
        return area.show_viewport(ui, add);
    }
    let mut motion: Motion = ui.data(|d| d.get_temp(key)).unwrap_or_default();
    motion.step(ui);
    let catching = motion.catching(ui.input(|i| i.time));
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
        let _ = ui.interact(out.inner_rect, key.with("catch"), Sense::click());
    }
    motion.offset = out.state.offset.y;
    motion.max = (out.content_size.y - out.inner_rect.height()).max(0.0);
    motion.rect = Some(out.inner_rect);
    ui.data_mut(|d| d.insert_temp(key, motion));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, RawInput, TouchDeviceId, TouchId, TouchPhase, pos2, vec2};

    /// A finger read every `dt` seconds going at `speed`, from 0.
    fn tracked(speed: f32, dt: f64, n: usize) -> (Tracker, f64) {
        let mut t = Tracker::default();
        let mut now = 0.0;
        for k in 0..n {
            now = k as f64 * dt;
            t.add(now, speed * now as f32);
        }
        (t, now)
    }

    #[test]
    fn the_speed_is_the_fingers_however_unevenly_it_is_read() {
        let (t, now) = tracked(1200.0, 1.0 / 60.0, 10);
        assert!((t.speed(now) - 1200.0).abs() < 1.0, "{}", t.speed(now));
        // Read at uneven times, with a frame's worth of noise on each place.
        let mut t = Tracker::default();
        let times = [0.0, 0.011, 0.034, 0.041, 0.067, 0.072, 0.095, 0.118];
        for (k, time) in times.iter().enumerate() {
            let noise = if k % 2 == 0 { 0.5 } else { -0.5 };
            t.add(*time, 2000.0 * *time as f32 + noise);
        }
        let speed = t.speed(0.118);
        assert!((speed - 2000.0).abs() < 150.0, "{speed}");
        // Slowing down: the speed at its end, not the mean over the horizon.
        let mut t = Tracker::default();
        for k in 0..7 {
            let time = k as f64 / 60.0;
            t.add(time, (3000.0 * time - 12_000.0 * time * time) as f32);
        }
        let at_end = 3000.0 - 24_000.0 * 6.0 / 60.0;
        assert!((t.speed(6.0 / 60.0) - at_end as f32).abs() < 1.0, "{} against {at_end}", t.speed(0.1));
    }

    #[test]
    fn a_finger_still_or_alone_has_no_speed() {
        let (t, now) = tracked(1200.0, 1.0 / 60.0, 10);
        assert_eq!(t.speed(now + 0.2), 0.0, "still since");
        let (t, now) = tracked(1200.0, 1.0 / 60.0, 1);
        assert_eq!(t.speed(now), 0.0, "one position");
        let (t, now) = tracked(1200.0, 1.0 / 60.0, 2);
        assert!((t.speed(now) - 1200.0).abs() < 1.0, "two: a line");
        // Its positions older than the horizon don't count: it moved, then stopped.
        let mut t = Tracker::default();
        for k in 0..30 {
            let time = k as f64 / 60.0;
            t.add(time, if k < 20 { 1000.0 * time as f32 } else { 1000.0 * 19.0 / 60.0 });
        }
        assert!(t.speed(29.0 / 60.0).abs() < 1.0, "{}", t.speed(29.0 / 60.0));
    }

    #[test]
    fn a_glide_slows_down_as_by_a_viscous_friction_and_its_place_is_the_clocks() {
        let g = Glide { from: 100.0, speed: 2000.0, since: 1.0 };
        assert_eq!(g.offset(1.0), 100.0);
        // After GLIDE seconds, its speed is divided by e; all in all it goes speed × GLIDE.
        assert!((g.speed(1.0 + f64::from(GLIDE)) - 2000.0 / std::f32::consts::E).abs() < 0.5);
        assert!((g.offset(100.0) - (100.0 + 2000.0 * GLIDE)).abs() < 0.5);
        // Each next stretch of the same length is shorter: it slows down from the start.
        let stretch = |a: f64| g.offset(a + 0.1) - g.offset(a);
        assert!(stretch(1.0) > stretch(1.1) && stretch(1.1) > stretch(1.2));
        // In steps of any size, the same place: a late frame changes nothing.
        let mut at = 1.0;
        for dt in [0.016, 0.050, 0.008, 0.120] {
            at += dt;
        }
        assert!((g.offset(at) - g.offset(1.0 + 0.194)).abs() < 1e-3);
    }

    /// A list of 400 rows 20 points high in a 300-point area, and a finger on it.
    struct Phone {
        ctx: egui::Context,
        time: f64,
        /// How long each frame takes, in seconds.
        dt: f64,
        offset: f32,
        clicked: Vec<usize>,
    }

    impl Phone {
        /// The list, and a first touch (a tap at its top): egui knows the screen is touched.
        fn new() -> Phone {
            Phone::at(1.0 / 60.0)
        }

        fn at(dt: f64) -> Phone {
            let mut p = Phone { ctx: egui::Context::default(), time: 0.0, dt, offset: 0.0, clicked: Vec::new() };
            p.frame(vec![]);
            p.flick(10.0, 0.0, 1);
            p.wait(5);
            p.clicked.clear();
            p
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += self.dt;
            let input = RawInput {
                time: Some(self.time),
                predicted_dt: self.dt as f32,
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

        /// Frames until `seconds` have gone by.
        fn wait_for(&mut self, seconds: f64) {
            let until = self.time + seconds;
            while self.time + self.dt / 2.0 < until {
                self.frame(vec![]);
            }
        }
    }

    #[test]
    fn the_list_follows_the_finger_to_the_point_without_a_jump() {
        let mut p = Phone::new();
        p.finger(TouchPhase::Start, pos2(100.0, 250.0));
        let mut became = None;
        for k in 1..=40 {
            p.finger(TouchPhase::Move, pos2(100.0, 250.0 - 3.0 * k as f32));
            if p.offset > 0.0 && became.is_none() {
                became = Some(k);
                // It starts moving by no more than the finger's step: the slop isn't caught up.
                assert!(p.offset <= 3.0 + 0.01, "a jump of {}", p.offset);
            }
            if let Some(b) = became {
                assert!((p.offset - 3.0 * (k - b + 1) as f32).abs() < 0.01 || p.offset == 0.0, "{k}: {}", p.offset);
            }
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

    /// The owner's bug (2026-12-16, on the phone): a scroll seemed to go at one speed. Flung at
    /// a speed, the glide goes the finger's speed times `GLIDE` in all, slowing down from the
    /// start, whatever the frame rate.
    #[test]
    fn a_fling_glides_as_far_and_as_smoothly_at_any_frame_rate() {
        let mut far = Vec::new();
        for dt in [1.0 / 120.0, 1.0 / 60.0, 1.0 / 30.0] {
            let mut p = Phone::at(dt);
            // 1,200 points a second, over 0.1 s of frames.
            let frames = (0.1 / dt).round() as u32;
            p.flick(250.0, -120.0, frames);
            let from = p.offset;
            // Its steps, a tenth of a second each: every one shorter than the one before.
            let mut steps = Vec::new();
            for _ in 0..6 {
                let a = p.offset;
                p.wait_for(0.1);
                steps.push(p.offset - a);
            }
            assert!(steps.windows(2).all(|w| w[1] < w[0]), "at {dt}: {steps:?}");
            p.wait_for(5.0);
            let gone = p.offset - from;
            assert!((gone - 1200.0 * GLIDE).abs() < 0.12 * 1200.0 * GLIDE, "at {dt}: {gone}");
            far.push(gone);
        }
        let (lo, hi) = far.iter().fold((f32::MAX, 0.0f32), |(lo, hi), &f| (lo.min(f), hi.max(f)));
        assert!(hi - lo < 0.1 * hi, "as far at every rate: {far:?}");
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
