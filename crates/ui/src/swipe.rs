//! A finger swiped sideways (#35, M42), as in Obsidian on a phone: swiped right over the note,
//! it pulls the left side panel out; swiped left, the right one; swiped back, it pushes the
//! open one away. On a phone the panels are drawers; on a computer's touch screen, docked.
//!
//! Pulled down over a note shown from its top, it runs the quick action (#35, M3), as Obsidian's.
//!
//! Only a finger counts (egui's touch events, which a mouse never sends), and only one: two are
//! a pinch. A finger that goes up or down first scrolls, and the swipe is off until it lifts.
//!
//! A finger a widget took is that widget's, not a swipe (the owner's bug on a phone,
//! 2026-12-18: a selection's handle dragged right pulled the left drawer out with it): one
//! that drags it (a handle, a corner, a slider), or one held still long enough to be a long
//! touch (which selects a word, or opens a menu).

use egui::{Event, Pos2, Rect, TouchId, TouchPhase};

/// How far a finger travels sideways before it is a swipe, in points: from there what it
/// drags follows it.
const SLOP: f32 = 16.0;
/// How far a swipe goes before it changes a docked panel, which doesn't follow the finger.
pub(crate) const DISTANCE: f32 = 60.0;
/// How far it may stray up or down before it is sideways: farther, it scrolls.
const DRIFT: f32 = 30.0;
/// How far a finger pulls a note down before the quick action runs, in points.
const PULL: f32 = 80.0;

/// Which way a finger went sideways, on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Toward {
    Left,
    Right,
}

/// What a finger did, read at a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Gesture {
    /// Pulled down over a note at its top (once per finger).
    Down,
    /// Dragged sideways, at every frame from the moment it is a swipe until it lets go: which
    /// way it first went, how far it is from where it started (points, toward the right
    /// positive) and, at the frame it let go, how fast it went (points a second, the same way).
    Side { toward: Toward, dx: f32, released: Option<f32> },
}

/// The finger that may still be a swipe.
#[derive(Clone, Copy)]
struct Track {
    id: TouchId,
    from: Pos2,
    at: Pos2,
    /// Whether it may pull the note down.
    pulls: bool,
    /// Sideways: the way it first went.
    side: Option<Toward>,
    /// Where it was sideways and when (seconds), and its speed then.
    last: (f32, f64),
    speed: f32,
}

/// The fingers on the screen, and the one that may still be a swipe.
#[derive(Default)]
pub(crate) struct Swipe {
    down: Vec<TouchId>,
    track: Option<Track>,
    /// Where a swipe may start (a note, a side panel; not a canvas or a graph, which a finger
    /// pans): drawn at a frame, read at the next one's touches.
    pub rooms: Vec<Rect>,
    /// Where a pull down may start: the note, when it shows from its top (last frame's).
    pub pull_room: Option<Rect>,
    /// Where a finger that starts there is not a swipe, though a room holds it: a bar that
    /// scrolls sideways itself, such as a phone's formatting toolbar, drawn over the note's room
    /// (last frame's). The bar scrolls; no drawer opens.
    pub bars: Vec<Rect>,
    /// Whether the finger on the screen is a widget's ([`Swipe::see_claims`]): while it hasn't
    /// gone sideways, it is no swipe, nor a pull, until it lifts.
    pub claimed: bool,
}

impl Swipe {
    /// This frame's touches (at `time`, in seconds): what the finger does.
    pub fn read(&mut self, events: &[Event], time: f64) -> Option<Gesture> {
        let mut pulled = false;
        let mut released = None;
        for event in events {
            let Event::Touch { id, phase, pos, .. } = *event else { continue };
            match phase {
                TouchPhase::Start => {
                    self.down.retain(|d| *d != id);
                    self.down.push(id);
                    // A second finger: a pinch, and a swipe under way lets go where it is.
                    if let Some(t) = self.track.take()
                        && let Some(toward) = t.side
                    {
                        released = Some(Gesture::Side { toward, dx: t.at.x - t.from.x, released: Some(0.0) });
                    }
                    let alone = self.down.len() == 1;
                    let on_bar = self.bars.iter().any(|r| r.contains(pos));
                    let pulls = !on_bar && self.pull_room.is_some_and(|r| r.contains(pos));
                    self.track = (alone && !on_bar && self.rooms.iter().any(|r| r.contains(pos))).then_some(Track {
                        id,
                        from: pos,
                        at: pos,
                        pulls,
                        side: None,
                        last: (pos.x, time),
                        speed: 0.0,
                    });
                }
                TouchPhase::Move => {
                    if self.claimed && self.track.is_some_and(|t| t.id == id && t.side.is_none()) {
                        self.track = None;
                    }
                    let Some(t) = self.track.as_mut().filter(|t| t.id == id) else { continue };
                    t.at = pos;
                    let d = pos - t.from;
                    if t.side.is_none() {
                        // Down over a note at its top: it may become a pull.
                        if t.pulls && d.y > 0.0 && d.x.abs() <= DRIFT {
                            if d.y >= PULL {
                                self.track = None;
                                pulled = true;
                            }
                            continue;
                        }
                        if d.y.abs() > DRIFT || d.y.abs() > d.x.abs() && d.y.abs() >= SLOP {
                            // Up or down first: it scrolls.
                            self.track = None;
                            continue;
                        }
                        if d.x.abs() >= SLOP {
                            t.side = Some(if d.x > 0.0 { Toward::Right } else { Toward::Left });
                        }
                    }
                    let (x, then) = t.last;
                    let dt = (time - then) as f32;
                    if dt > 0.0 {
                        // Smoothed over the last moves: a finger's points come unevenly.
                        t.speed = 0.5 * t.speed + 0.5 * (pos.x - x) / dt;
                        t.last = (pos.x, time);
                    }
                }
                TouchPhase::End | TouchPhase::Cancel => {
                    self.down.retain(|d| *d != id);
                    if let Some(t) = self.track.filter(|t| t.id == id) {
                        self.track = None;
                        if let Some(toward) = t.side {
                            // Still since its last move: no speed left.
                            let speed = if time - t.last.1 > 0.1 { 0.0 } else { t.speed };
                            let speed = if phase == TouchPhase::Cancel { 0.0 } else { speed };
                            released = Some(Gesture::Side { toward, dx: pos.x - t.from.x, released: Some(speed) });
                        }
                    }
                }
            }
        }
        if pulled {
            return Some(Gesture::Down);
        }
        // Held still into a long touch, which moves nothing.
        if self.claimed && self.track.is_some_and(|t| t.side.is_none()) {
            self.track = None;
        }
        released.or_else(|| {
            let t = self.track?;
            Some(Gesture::Side { toward: t.side?, dx: t.at.x - t.from.x, released: None })
        })
    }

    /// Whether a finger is on the screen.
    pub fn finger_down(&self) -> bool {
        !self.down.is_empty()
    }

    /// Whether the finger is a widget's at this frame, from egui's reading of it (before
    /// `read`, while `rooms` are still the last frame's): held still as long as a long touch,
    /// or dragging a widget. Not a widget that covers the room the finger started in (a ground,
    /// as a scroll area's), which a swipe crosses; nor a row picked up to be dropped elsewhere,
    /// which, dragged sideways, was a swipe (`App::swipe` lets it go).
    pub fn see_claims(&mut self, ctx: &egui::Context) {
        let options = ctx.options(|o| o.input_options);
        let (origin, long_touch) = ctx.input(|i| {
            let p = &i.pointer;
            let still = p.total_drag_delta().is_some_and(|d| d.length() <= options.max_click_dist);
            let held = p.press_start_time().is_some_and(|t| i.time - t > options.max_click_duration);
            (p.press_origin(), i.any_touches() && p.primary_down() && still && held)
        });
        let dragged = ctx
            .dragged_id()
            .filter(|_| !egui::DragAndDrop::has_any_payload(ctx))
            .and_then(|id| ctx.read_response(id))
            .map(|r| r.rect);
        self.claimed = long_touch || origin.zip(dragged).is_some_and(|(at, w)| self.takes(at, w));
    }

    /// Whether a widget dragged at `widget` takes a finger that started at `at`: unless it
    /// covers the room the finger started in.
    fn takes(&self, at: Pos2, widget: Rect) -> bool {
        !self.rooms.iter().any(|room| room.contains(at) && widget.contains_rect(*room))
    }
}

/// What a swipe does to the side panels, open now `(left, right)` (as on the screen): which
/// panel changes (`true`: the left one) and whether it opens. Toward the right, the finger
/// pushes the right panel away, else pulls the left one out; toward the left, the other way
/// round.
pub(crate) fn panels(toward: Toward, (left, right): (bool, bool)) -> Option<(bool, bool)> {
    // The panel on the side the finger goes to, and the one it comes from.
    let (ahead, behind, ahead_is_left) = match toward {
        Toward::Right => (right, left, false),
        Toward::Left => (left, right, true),
    };
    if ahead {
        Some((ahead_is_left, false))
    } else if !behind {
        Some((!ahead_is_left, true))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{TouchDeviceId, pos2};

    fn touch(id: u64, phase: TouchPhase, x: f32, y: f32) -> Event {
        Event::Touch { device_id: TouchDeviceId(0), id: TouchId(id), phase, pos: pos2(x, y), force: None }
    }

    fn swipe() -> Swipe {
        Swipe { rooms: vec![Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 800.0))], ..Default::default() }
    }

    fn side(toward: Toward, dx: f32, released: Option<f32>) -> Option<Gesture> {
        Some(Gesture::Side { toward, dx, released })
    }

    #[test]
    fn a_finger_dragged_sideways_is_followed_until_it_lets_go() {
        let mut s = swipe();
        assert_eq!(s.read(&[touch(1, TouchPhase::Start, 100.0, 300.0)], 0.0), None);
        assert!(s.finger_down());
        assert_eq!(s.read(&[touch(1, TouchPhase::Move, 110.0, 302.0)], 0.1), None, "not yet");
        assert_eq!(s.read(&[touch(1, TouchPhase::Move, 140.0, 305.0)], 0.2), side(Toward::Right, 40.0, None));
        assert_eq!(s.read(&[], 0.25), side(Toward::Right, 40.0, None), "held, still");
        // Back past where it started: it keeps the way it first went.
        assert_eq!(s.read(&[touch(1, TouchPhase::Move, 80.0, 310.0)], 0.3), side(Toward::Right, -20.0, None));
        let Some(Gesture::Side { released: Some(speed), .. }) = s.read(&[touch(1, TouchPhase::End, 80.0, 310.0)], 0.32)
        else {
            panic!("let go")
        };
        assert!(speed < 0.0, "going left: {speed}");
        assert!(!s.finger_down());
        assert_eq!(s.read(&[], 0.4), None, "once");
        // Let go after a pause: no speed.
        s.read(&[touch(2, TouchPhase::Start, 300.0, 300.0)], 1.0);
        assert_eq!(s.read(&[touch(2, TouchPhase::Move, 230.0, 300.0)], 1.1), side(Toward::Left, -70.0, None));
        assert_eq!(s.read(&[touch(2, TouchPhase::End, 230.0, 300.0)], 2.0), side(Toward::Left, -70.0, Some(0.0)));
    }

    #[test]
    fn scrolling_pinching_or_starting_elsewhere_is_no_swipe() {
        let mut s = swipe();
        s.read(&[touch(1, TouchPhase::Start, 100.0, 300.0), touch(1, TouchPhase::Move, 105.0, 360.0)], 0.0);
        assert_eq!(s.read(&[touch(1, TouchPhase::Move, 200.0, 360.0)], 0.1), None, "it scrolled first");
        s.read(&[touch(1, TouchPhase::End, 200.0, 360.0)], 0.2);
        s.read(&[touch(1, TouchPhase::Start, 100.0, 300.0), touch(2, TouchPhase::Start, 200.0, 300.0)], 0.3);
        assert_eq!(s.read(&[touch(2, TouchPhase::Move, 300.0, 300.0)], 0.4), None, "a pinch");
        s.read(&[touch(1, TouchPhase::End, 0.0, 0.0), touch(2, TouchPhase::End, 0.0, 0.0)], 0.5);
        s.read(&[touch(3, TouchPhase::Start, 500.0, 300.0)], 0.6);
        assert_eq!(s.read(&[touch(3, TouchPhase::Move, 600.0, 300.0)], 0.7), None, "outside the rooms");
        s.read(&[touch(3, TouchPhase::End, 0.0, 0.0)], 0.8);
        // A second finger while one swipes: it lets go there.
        s.read(&[touch(4, TouchPhase::Start, 100.0, 300.0), touch(4, TouchPhase::Move, 150.0, 300.0)], 1.0);
        assert_eq!(s.read(&[touch(5, TouchPhase::Start, 300.0, 300.0)], 1.1), side(Toward::Right, 50.0, Some(0.0)));
        assert_eq!(s.read(&[touch(4, TouchPhase::Move, 250.0, 300.0)], 1.2), None);
    }

    #[test]
    fn a_finger_a_widget_took_is_no_swipe_nor_pull() {
        let mut s = swipe();
        s.pull_room = s.rooms.first().copied();
        // A handle dragged: neither sideways nor down does anything.
        s.read(&[touch(1, TouchPhase::Start, 100.0, 300.0), touch(1, TouchPhase::Move, 108.0, 300.0)], 0.0);
        s.claimed = true;
        assert_eq!(s.read(&[touch(1, TouchPhase::Move, 200.0, 300.0)], 0.1), None, "the handle's");
        s.claimed = false;
        assert_eq!(s.read(&[touch(1, TouchPhase::Move, 300.0, 300.0)], 0.2), None, "until it lifts");
        s.read(&[touch(1, TouchPhase::End, 300.0, 300.0)], 0.3);
        s.read(&[touch(2, TouchPhase::Start, 100.0, 300.0)], 0.4);
        s.claimed = true;
        assert_eq!(s.read(&[touch(2, TouchPhase::Move, 100.0, 400.0)], 0.5), None, "no pull");
        s.claimed = false;
        s.read(&[touch(2, TouchPhase::End, 100.0, 400.0)], 0.6);
        // Held still into a long touch, a frame without a move: then sideways, nothing.
        s.read(&[touch(3, TouchPhase::Start, 100.0, 300.0)], 1.0);
        s.claimed = true;
        assert_eq!(s.read(&[], 2.0), None);
        s.claimed = false;
        assert_eq!(s.read(&[touch(3, TouchPhase::Move, 200.0, 300.0)], 2.1), None, "the long touch's");
        s.read(&[touch(3, TouchPhase::End, 200.0, 300.0)], 2.2);
        // A swipe under way stays one.
        s.read(&[touch(4, TouchPhase::Start, 100.0, 300.0), touch(4, TouchPhase::Move, 150.0, 300.0)], 3.0);
        s.claimed = true;
        assert_eq!(s.read(&[touch(4, TouchPhase::Move, 200.0, 300.0)], 3.1), side(Toward::Right, 100.0, None));
    }

    #[test]
    fn a_widget_takes_the_finger_unless_it_covers_its_room() {
        let s = swipe();
        let at = pos2(100.0, 300.0);
        assert!(s.takes(at, Rect::from_center_size(at, egui::vec2(40.0, 40.0))), "a handle");
        assert!(!s.takes(at, Rect::from_min_max(pos2(-1.0, -1.0), pos2(401.0, 801.0))), "a ground");
        assert!(s.takes(pos2(500.0, 300.0), Rect::from_min_max(pos2(-1.0, -1.0), pos2(401.0, 801.0))), "no room");
    }

    #[test]
    fn a_note_at_its_top_is_pulled_down() {
        let mut s = swipe();
        s.pull_room = Some(Rect::from_min_max(pos2(0.0, 100.0), pos2(400.0, 800.0)));
        s.read(&[touch(1, TouchPhase::Start, 200.0, 200.0), touch(1, TouchPhase::Move, 205.0, 250.0)], 0.0);
        assert_eq!(s.read(&[touch(1, TouchPhase::Move, 210.0, 290.0)], 0.1), Some(Gesture::Down));
        s.read(&[touch(1, TouchPhase::End, 210.0, 290.0)], 0.2);
        // Sideways on the way, it is neither.
        s.read(&[touch(2, TouchPhase::Start, 200.0, 200.0), touch(2, TouchPhase::Move, 205.0, 250.0)], 0.3);
        assert_eq!(s.read(&[touch(2, TouchPhase::Move, 260.0, 300.0)], 0.4), None);
        s.read(&[touch(2, TouchPhase::End, 0.0, 0.0)], 0.5);
        // Scrolled down (no pull room there), it scrolls.
        s.read(&[touch(3, TouchPhase::Start, 200.0, 50.0)], 0.6);
        assert_eq!(s.read(&[touch(3, TouchPhase::Move, 200.0, 150.0)], 0.7), None);
    }

    #[test]
    fn a_swipe_pulls_the_near_panel_or_pushes_the_far_one() {
        assert_eq!(panels(Toward::Right, (false, false)), Some((true, true)));
        assert_eq!(panels(Toward::Left, (false, false)), Some((false, true)));
        assert_eq!(panels(Toward::Right, (false, true)), Some((false, false)));
        assert_eq!(panels(Toward::Left, (true, false)), Some((true, false)));
        assert_eq!(panels(Toward::Right, (true, true)), Some((false, false)), "docked, both open");
        assert_eq!(panels(Toward::Right, (true, false)), None);
        assert_eq!(panels(Toward::Left, (false, true)), None);
    }
}
