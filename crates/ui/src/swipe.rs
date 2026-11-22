//! A finger swiped sideways (#35, M42), as in Obsidian on a phone: swiped right over the note,
//! it pulls the left side panel out; swiped left, the right one; swiped back, it pushes the
//! open one away. On a phone the panels are drawers; on a computer's touch screen, docked.
//!
//! Pulled down over a note shown from its top, it runs the quick action (#35, M3), as Obsidian's.
//!
//! Only a finger counts (egui's touch events, which a mouse never sends), and only one: two are
//! a pinch. A finger that goes up or down first scrolls, and the swipe is off until it lifts.

use egui::{Event, Pos2, Rect, TouchId, TouchPhase};

/// How far a finger travels sideways before it is a swipe, in points.
const DISTANCE: f32 = 60.0;
/// How far it may stray up or down before that: farther, it scrolls.
const DRIFT: f32 = 30.0;
/// How far a finger pulls a note down before the quick action runs, in points.
const PULL: f32 = 80.0;

/// Which way the finger went, on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Toward {
    Left,
    Right,
    /// Pulled down over a note at its top.
    Down,
}

/// The fingers on the screen, and the one that may still be a swipe.
#[derive(Default)]
pub(crate) struct Swipe {
    down: Vec<TouchId>,
    /// The finger, where it started, and whether it may pull the note down.
    track: Option<(TouchId, Pos2, bool)>,
    /// Where a swipe may start (a note, a side panel; not a canvas or a graph, which a finger
    /// pans): drawn at a frame, read at the next one's touches.
    pub rooms: Vec<Rect>,
    /// Where a pull down may start: the note, when it shows from its top (last frame's).
    pub pull_room: Option<Rect>,
}

impl Swipe {
    /// This frame's touches; the swipe they finish, if any (once per finger).
    pub fn read(&mut self, events: &[Event]) -> Option<Toward> {
        let mut swiped = None;
        for event in events {
            let Event::Touch { id, phase, pos, .. } = *event else { continue };
            match phase {
                TouchPhase::Start => {
                    self.down.retain(|d| *d != id);
                    self.down.push(id);
                    let alone = self.down.len() == 1;
                    let pulls = self.pull_room.is_some_and(|r| r.contains(pos));
                    self.track = (alone && self.rooms.iter().any(|r| r.contains(pos))).then_some((id, pos, pulls));
                }
                TouchPhase::Move => {
                    let Some((tracked, from, pulls)) = self.track else { continue };
                    if tracked != id {
                        continue;
                    }
                    let d = pos - from;
                    if pulls && d.y > DRIFT && d.x.abs() <= DRIFT {
                        if d.y >= PULL {
                            self.track = None;
                            swiped = Some(Toward::Down);
                        }
                    } else if d.y.abs() > DRIFT {
                        self.track = None;
                    } else if d.x.abs() >= DISTANCE {
                        self.track = None;
                        swiped = Some(if d.x > 0.0 { Toward::Right } else { Toward::Left });
                    }
                }
                TouchPhase::End | TouchPhase::Cancel => {
                    self.down.retain(|d| *d != id);
                    if self.track.is_some_and(|(t, _, _)| t == id) {
                        self.track = None;
                    }
                }
            }
        }
        swiped
    }

    /// Whether a finger is on the screen.
    pub fn finger_down(&self) -> bool {
        !self.down.is_empty()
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
        Toward::Down => return None,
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

    #[test]
    fn a_finger_swiped_sideways_once() {
        let mut s = swipe();
        assert_eq!(s.read(&[touch(1, TouchPhase::Start, 100.0, 300.0)]), None);
        assert!(s.finger_down());
        assert_eq!(s.read(&[touch(1, TouchPhase::Move, 140.0, 305.0)]), None);
        assert_eq!(s.read(&[touch(1, TouchPhase::Move, 170.0, 310.0)]), Some(Toward::Right));
        assert_eq!(s.read(&[touch(1, TouchPhase::Move, 260.0, 310.0)]), None, "once");
        s.read(&[touch(1, TouchPhase::End, 260.0, 310.0)]);
        assert!(!s.finger_down());
        s.read(&[touch(2, TouchPhase::Start, 300.0, 300.0)]);
        assert_eq!(s.read(&[touch(2, TouchPhase::Move, 230.0, 300.0)]), Some(Toward::Left));
    }

    #[test]
    fn scrolling_pinching_or_starting_elsewhere_is_no_swipe() {
        let mut s = swipe();
        s.read(&[touch(1, TouchPhase::Start, 100.0, 300.0), touch(1, TouchPhase::Move, 105.0, 360.0)]);
        assert_eq!(s.read(&[touch(1, TouchPhase::Move, 200.0, 360.0)]), None, "it scrolled first");
        s.read(&[touch(1, TouchPhase::End, 200.0, 360.0)]);
        s.read(&[touch(1, TouchPhase::Start, 100.0, 300.0), touch(2, TouchPhase::Start, 200.0, 300.0)]);
        assert_eq!(s.read(&[touch(2, TouchPhase::Move, 300.0, 300.0)]), None, "a pinch");
        s.read(&[touch(1, TouchPhase::End, 0.0, 0.0), touch(2, TouchPhase::End, 0.0, 0.0)]);
        s.read(&[touch(3, TouchPhase::Start, 500.0, 300.0)]);
        assert_eq!(s.read(&[touch(3, TouchPhase::Move, 600.0, 300.0)]), None, "outside the rooms");
    }

    #[test]
    fn a_note_at_its_top_is_pulled_down() {
        let mut s = swipe();
        s.pull_room = Some(Rect::from_min_max(pos2(0.0, 100.0), pos2(400.0, 800.0)));
        s.read(&[touch(1, TouchPhase::Start, 200.0, 200.0), touch(1, TouchPhase::Move, 205.0, 250.0)]);
        assert_eq!(s.read(&[touch(1, TouchPhase::Move, 210.0, 290.0)]), Some(Toward::Down));
        s.read(&[touch(1, TouchPhase::End, 210.0, 290.0)]);
        // Sideways on the way, it is neither.
        s.read(&[touch(2, TouchPhase::Start, 200.0, 200.0), touch(2, TouchPhase::Move, 205.0, 250.0)]);
        assert_eq!(s.read(&[touch(2, TouchPhase::Move, 260.0, 300.0)]), None);
        s.read(&[touch(2, TouchPhase::End, 0.0, 0.0)]);
        // Scrolled down (no pull room there), it scrolls.
        s.read(&[touch(3, TouchPhase::Start, 200.0, 50.0)]);
        assert_eq!(s.read(&[touch(3, TouchPhase::Move, 200.0, 150.0)]), None);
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
