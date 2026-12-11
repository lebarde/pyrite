//! The theme's transitions at work: a widget whose style changes (hovered, chosen, switched on)
//! goes to its new one little by little, as the style's `transition` says, instead of jumping.
//!
//! egui draws everything again at each frame and remembers nothing of a widget but its id. So
//! [`Transitions`] remembers, by id, where each widget shown is and where it is going; a widget
//! asks at each frame what to paint ([`Transitions::style`]), and a view where a number it
//! drives is ([`Transitions::value`]). In both:
//!
//! - what was not shown at the last frame appears where it goes: only a change seen moves;
//! - a change of mind half-way starts again from what shows, without a jump, and going back
//!   takes as long as coming did;
//! - another frame is asked for only while something moves: a window left alone costs nothing.
//!
//! A widget whose style names an animation (`animation`, `@keyframes`) is animated after its
//! transition: its animation's clock starts at the first frame it is shown with it, and stops
//! when it isn't shown or names other keyframes (another animation starts from its beginning, as
//! in CSS); frames are asked for while the animation runs.
//!
//! The time is egui's, so that a test sets it.

use std::sync::Arc;

use egui::{Id, IdMap};
use pyrite_engine::style::ComputedStyle;
use pyrite_engine::style::transition::{Animate, Animated, Driven, Paint, Transition};

/// Where a number a view drives is at this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moved {
    /// The number to use.
    pub value: f32,
    /// It hasn't arrived yet.
    pub moving: bool,
}

/// A frame's time, in seconds.
#[derive(Clone, Copy, Default)]
struct Now {
    time: f64,
    /// Half a frame: how far gone a change already shows in the frame it is made in (else a click
    /// would show nothing until the next one). As egui's own animations do.
    lead: f64,
}

/// Every transition and animation of the window.
#[derive(Default)]
pub struct Transitions {
    now: Now,
    /// Something moves: the next frame must come.
    moving: bool,
    styles: IdMap<Track<Paint>>,
    values: IdMap<Track<Driven>>,
    clocks: IdMap<Clock>,
}

impl Transitions {
    /// A frame starts.
    pub fn start_frame(&mut self, ctx: &egui::Context) {
        self.now = ctx.input(|i| Now { time: i.time, lead: f64::from(i.predicted_dt) / 2.0 });
        self.moving = false;
    }

    /// The frame ends: what it didn't show is forgotten. Whether something still moves.
    pub fn end_frame(&mut self) -> bool {
        self.styles.retain(|_, t| std::mem::take(&mut t.seen));
        self.values.retain(|_, t| std::mem::take(&mut t.seen));
        self.clocks.retain(|_, c| std::mem::take(&mut c.seen));
        self.moving
    }

    /// The theme changed (or the text's size): nothing moves from what it said before. (An
    /// animation goes on: it doesn't go from a look to another, and a new name restarts it.)
    pub fn forget(&mut self) {
        self.styles.clear();
        self.values.clear();
    }

    /// What the widget `id` shows at this frame, its style being `style`: that, or a step of the
    /// way there from what it showed; then as its animation says.
    pub fn style(&mut self, id: Id, style: Arc<ComputedStyle>) -> Arc<ComputedStyle> {
        let to = Paint::of(&style);
        let track = self.styles.entry(id).or_insert_with(|| Track::at(to));
        let shown = match track.step(to, &style.transition, self.now) {
            Some(paint) => {
                self.moving = true;
                Arc::new(paint.over(&style))
            }
            None => style,
        };
        self.animate(id, shown)
    }

    /// What the widget `id` shows of its animation at this frame, `style` being what it shows
    /// without it.
    fn animate(&mut self, id: Id, style: Arc<ComputedStyle>) -> Arc<ComputedStyle> {
        let animation = &style.animation;
        if !animation.animates() {
            return style;
        }
        let now = self.now.time;
        let clock = self.clocks.entry(id).or_insert_with(|| Clock::start(&animation.names, now));
        let first = !std::mem::replace(&mut clock.seen, true);
        if clock.names != animation.names {
            // Two widgets of one id: the first has the clock (each restarting it would stop both).
            if !first {
                return style;
            }
            *clock = Clock { seen: true, ..Clock::start(&animation.names, now) };
        }
        let own = Paint::of(&style);
        let shown = animation.at(now - clock.since, own);
        self.moving |= shown.running;
        if shown.paint == own { style } else { Arc::new(shown.paint.over(&style)) }
    }

    /// Where the number `id` is at this frame, on its way to `target` as `style` says
    /// `property` changes.
    pub fn value(&mut self, id: Id, property: Animated, target: f32, style: &ComputedStyle) -> Moved {
        let to = Driven { property, value: target };
        let track = self.values.entry(id).or_insert_with(|| Track::at(to));
        match track.step(to, &style.transition, self.now) {
            Some(at) => {
                self.moving = true;
                Moved { value: at.value, moving: true }
            }
            None => Moved { value: target, moving: false },
        }
    }
}

/// When a widget's animation started.
struct Clock {
    /// The keyframes it goes through (`animation-name`): others start it again.
    names: Vec<String>,
    since: f64,
    /// Asked for at this frame.
    seen: bool,
}

impl Clock {
    fn start(names: &[String], now: f64) -> Clock {
        Clock { names: names.to_vec(), since: now, seen: false }
    }
}

/// Something that moves now and then.
struct Track<T> {
    /// Where it goes, or is.
    to: T,
    motion: Option<Motion<T>>,
    /// Asked for at this frame.
    seen: bool,
}

/// A way being gone along.
struct Motion<T> {
    from: T,
    /// What was last shown of it.
    shown: T,
    /// When it left.
    since: f64,
    /// How long the whole way takes, in seconds.
    length: f32,
    /// Where it would turn back to, and how much of the transition's time the way takes: all of
    /// it, or less when it is itself a way back (CSS's "reversing shortening factor").
    back: T,
    share: f32,
}

impl<T: Animate> Track<T> {
    fn at(to: T) -> Track<T> {
        Track { to, motion: None, seen: false }
    }

    /// What shows at `now`, on the way to `to`; `None` once there.
    fn step(&mut self, to: T, transition: &Transition, now: Now) -> Option<T> {
        // Two widgets of one id: the first has it (each turning it back would never end).
        if std::mem::replace(&mut self.seen, true) && to != self.to {
            return None;
        }
        if to != self.to {
            self.motion = Motion::start(self.motion.take(), self.to, to, transition, now);
            self.to = to;
        }
        let motion = self.motion.as_mut()?;
        let elapsed = motion.elapsed(now);
        if elapsed >= motion.length {
            self.motion = None;
            return None;
        }
        let done = |p| transition.of(p).map_or(1.0, |t| t.progress(elapsed / motion.share));
        motion.shown = motion.from.toward(to, done);
        Some(motion.shown)
    }
}

impl<T: Animate> Motion<T> {
    /// Leaving for `to`, having been at `was`, or on the way there (`before`); `None` when the
    /// change is a jump.
    fn start(before: Option<Motion<T>>, was: T, to: T, transition: &Transition, now: Now) -> Option<Motion<T>> {
        let from = before.as_ref().map_or(was, |m| m.shown);
        let share = match before {
            Some(m) if m.back == to => 1.0 - m.share + m.share * (m.elapsed(now) / m.length).clamp(0.0, 1.0),
            _ => 1.0,
        };
        let length = from.length(to, transition) * share;
        (length > 0.0).then_some(Motion { from, shown: from, since: now.time - now.lead, length, back: was, share })
    }

    /// Seconds since it left.
    fn elapsed(&self, now: Now) -> f32 {
        (now.time - self.since) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyrite_engine::style::{Node, Scheme, Theme, parse};

    /// A style of these declarations.
    fn style(css: &str) -> Arc<ComputedStyle> {
        let sheet = parse(&format!("{KEYFRAMES} p {{ {css} }}"));
        assert_eq!(sheet.diagnostics, vec![]);
        Arc::new(Theme::new(vec![("t".into(), Arc::new(sheet))], Scheme::Light).compute(&[Node::new("p")]))
    }

    const KEYFRAMES: &str = "@keyframes pulse { from { opacity: 0 } to { opacity: 1 } } \
                             @keyframes fade { from { opacity: 1 } to { opacity: 0 } }";

    /// The frame at `time`, in which `show` draws; whether another is asked for.
    fn frame<R>(t: &mut Transitions, time: f64, show: impl FnOnce(&mut Transitions) -> R) -> (R, bool) {
        t.now = Now { time, lead: 0.0 };
        t.moving = false;
        let shown = show(t);
        (shown, t.end_frame())
    }

    const ID: &str = "a widget";

    /// How red the widget is in the frame at `time`, black or red being its style.
    fn red(t: &mut Transitions, time: f64, on: bool) -> (u8, bool) {
        let css = format!("background: {}; transition: background 1s linear", if on { "#ff0000" } else { "#000000" });
        frame(t, time, |t| t.style(Id::new(ID), style(&css)).background.r)
    }

    #[test]
    fn a_style_goes_to_the_next_and_stops_there() {
        let mut t = Transitions::default();
        assert_eq!(red(&mut t, 0.0, false), (0, false), "it appears as it is");
        assert_eq!(red(&mut t, 5.0, true), (0, true));
        assert_eq!(red(&mut t, 5.4, true), (102, true));
        assert_eq!(red(&mut t, 6.1, true), (255, false));
        assert_eq!(red(&mut t, 7.0, true), (255, false));
    }

    #[test]
    fn it_turns_back_from_where_it_is_and_as_quickly_as_it_came() {
        let mut t = Transitions::default();
        red(&mut t, 0.0, false);
        red(&mut t, 1.0, true);
        assert_eq!(red(&mut t, 1.4, true), (102, true));
        assert_eq!(red(&mut t, 1.4, false), (102, true), "no jump");
        assert_eq!(red(&mut t, 1.6, false), (51, true), "half the way back, in half the time it came in");
        // And forth again, from there.
        assert_eq!(red(&mut t, 1.6, true), (51, true));
        assert!(red(&mut t, 2.3, true).1);
        assert_eq!(red(&mut t, 2.41, true), (255, false), "all the way but the fifth already gone");
    }

    #[test]
    fn what_was_not_shown_appears_where_it_goes_and_is_forgotten() {
        let mut t = Transitions::default();
        red(&mut t, 0.0, false);
        red(&mut t, 1.0, true);
        frame(&mut t, 1.1, |_| ());
        assert!(t.styles.is_empty(), "nothing is kept of it");
        assert_eq!(red(&mut t, 1.2, false), (0, false));
        assert_eq!(red(&mut t, 1.3, true), (0, true));
        // A new theme: no way from the old one's colours.
        t.forget();
        assert_eq!(red(&mut t, 1.4, false), (0, false));
    }

    /// Two widgets of one id, each with its look: the first one moves, the other jumps, and the
    /// window rests.
    #[test]
    fn two_widgets_of_one_id_rest() {
        let mut t = Transitions::default();
        for time in [0.0, 2.0, 4.0] {
            let (shown, again) = frame(&mut t, time, |t| {
                let pair = ["#000000", "#ff0000"].map(|c| style(&format!("background: {c}; transition: all 1s")));
                pair.map(|s| t.style(Id::new(ID), s).background.r)
            });
            assert_eq!((shown, again), ([0, 255], false));
        }
    }

    #[test]
    fn without_a_transition_it_jumps() {
        let mut t = Transitions::default();
        for (time, css, want) in [(0.0, "color: #000000", 0), (1.0, "color: #ff0000", 255)] {
            let (shown, again) = frame(&mut t, time, |t| t.style(Id::new(ID), style(css)).color.r);
            assert_eq!((shown, again), (want, false));
        }
    }

    /// Back and forth for as long as one likes: always a colour, and it ends.
    #[test]
    fn it_always_ends() {
        let mut t = Transitions::default();
        for i in 0..1000u32 {
            red(&mut t, f64::from(i) * 0.037, i % 7 < 3);
        }
        red(&mut t, 100.0, true);
        assert_eq!(red(&mut t, 102.0, true), (255, false));
    }

    /// How opaque the widget `id` is in the frame at `time`, in hundredths, its style naming
    /// `animation`; whether another frame is asked for.
    fn opaque(t: &mut Transitions, time: f64, id: &str, animation: &str) -> (i32, bool) {
        let s = style(&format!("animation: {animation}"));
        frame(t, time, |t| (t.style(Id::new(id), s).opacity * 100.0).round() as i32)
    }

    /// An animation's clock starts at the first frame its widget is shown with it; another
    /// animation, or the widget shown again after a frame without it, starts from the beginning.
    #[test]
    fn an_animation_starts_when_its_widget_is_shown() {
        let mut t = Transitions::default();
        let pulse = "pulse 1s linear infinite";
        assert_eq!(opaque(&mut t, 10.0, ID, pulse), (0, true));
        assert_eq!(opaque(&mut t, 10.25, ID, pulse), (25, true));
        assert_eq!(opaque(&mut t, 12.5, ID, pulse), (50, true), "again and again");
        assert_eq!(opaque(&mut t, 12.9, ID, "pulse 2s linear infinite"), (45, true), "same name: it goes on");
        assert_eq!(opaque(&mut t, 13.0, ID, "fade 1s linear infinite"), (100, true), "another: from its start");
        assert_eq!(opaque(&mut t, 13.25, ID, "fade 1s linear infinite"), (75, true));
        frame(&mut t, 13.3, |_| ());
        assert!(t.clocks.is_empty(), "nothing is kept of it");
        assert_eq!(opaque(&mut t, 14.0, ID, pulse), (0, true));
        let s = style(&format!("animation: {pulse}"));
        let (pair, _) = frame(&mut t, 14.25, |t| {
            ["new", ID].map(|id| (t.style(Id::new(id), Arc::clone(&s)).opacity * 100.0).round() as i32)
        });
        assert_eq!(pair, [0, 25], "each widget its clock");
        t.forget();
        assert_eq!(opaque(&mut t, 14.5, ID, pulse), (50, true), "a new theme: it goes on");
    }

    #[test]
    fn an_animation_that_ended_lets_the_window_rest() {
        let mut t = Transitions::default();
        let once = "pulse 1s linear forwards";
        assert_eq!(opaque(&mut t, 0.0, ID, once), (0, true));
        assert_eq!(opaque(&mut t, 0.5, ID, once), (50, true));
        assert_eq!(opaque(&mut t, 1.0, ID, once), (100, false));
        assert_eq!(opaque(&mut t, 9.0, ID, once), (100, false));
        assert_eq!(opaque(&mut t, 9.5, ID, "missing 1s infinite"), (100, false), "no keyframes: nothing moves");
    }

    /// Two widgets of one id, each with its animation: the first one runs, the other shows
    /// without it, and neither starts again.
    #[test]
    fn two_widgets_of_one_id_keep_one_clock() {
        let mut t = Transitions::default();
        for (time, want) in [(0.0, [0, 100]), (0.25, [25, 100]), (0.5, [50, 100])] {
            let (shown, _) = frame(&mut t, time, |t| {
                let pair = ["pulse", "fade"].map(|name| style(&format!("animation: {name} 1s linear infinite")));
                pair.map(|s| (t.style(Id::new(ID), s).opacity * 100.0).round() as i32)
            });
            assert_eq!(shown, want);
        }
    }

    #[test]
    fn a_view_drives_a_number() {
        let mut t = Transitions::default();
        let panel = style("transition: width 1s linear, opacity 2s linear");
        let mut width =
            |time: f64, target: f32| frame(&mut t, time, |t| t.value(Id::new(ID), Animated::Width, target, &panel)).0;
        let at = |value: f32, moving: bool| Moved { value, moving };
        assert_eq!(width(0.0, 200.0), at(200.0, false), "it appears where it goes");
        assert_eq!(width(1.0, 0.0), at(200.0, true));
        let quarter = width(1.25, 0.0);
        assert!((quarter.value - 150.0).abs() < 0.01 && quarter.moving, "{quarter:?}");
        assert_eq!(width(2.0, 0.0), at(0.0, false));
        let knob = t.value(Id::new("knob"), Animated::Translate, 1.0, &panel);
        assert_eq!(knob, at(1.0, false));
        assert!(!t.value(Id::new("knob"), Animated::Translate, 0.0, &panel).moving, "its property isn't listed");
    }
}
