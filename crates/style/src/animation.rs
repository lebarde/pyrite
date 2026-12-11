//! `animation` and `@keyframes`: a look that changes by itself, once or in a loop, with no one
//! touching anything (a waiting indicator that pulses, a spinner). A subset of the W3C's CSS
//! Animations: a theme names the looks to go through (`@keyframes`, read by `parse`), a node
//! says which, for how long, how often and which way ([`Animation`]), and the cascade reads
//! each name's keyframes for the node (`Theme::compute`), its variables and colours resolved.
//!
//! This module only computes: what shows so many seconds after the animation started
//! ([`Animation::at`]). When it started is the painter's to keep (`pyrite_ui`'s `transition`).
//! The properties, the curves and the mixing are the transitions' ([`crate::transition`]).
//!
//! As in CSS:
//! - the timing function paces the way from each keyframe to the next, not the whole
//!   iteration; a keyframe may give its own (`animation-timing-function` in it);
//! - a property goes from the keyframe that last set it to the next one that does; where none
//!   does at `from` or `to`, the node's own value stands in;
//! - of a node's animations, a later one in the list wins on a property both animate.

use serde::{Serialize, Serializer};

use crate::parse::Keyframes;
use crate::transition::{Animate, Animated, Easing, Paint, as_delay, as_duration, cycled, items};
use crate::value::{number, split_top, time};

/// The most times a finite animation may play: more is `infinite`.
const MAX_ITERATIONS: f32 = 1000.0;

/// How many times an animation plays (`animation-iteration-count`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Iterations {
    /// So many times, maybe a fraction (`0.5`: half of it).
    Times(f32),
    /// For as long as the node is shown.
    Infinite,
}

impl Iterations {
    fn parse(v: &str) -> Option<Iterations> {
        if v.trim().eq_ignore_ascii_case("infinite") {
            return Some(Iterations::Infinite);
        }
        number(v).filter(|n| (0.0..=MAX_ITERATIONS).contains(n)).map(Iterations::Times)
    }
}

impl Serialize for Iterations {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Iterations::Times(n) => s.serialize_f32(*n),
            Iterations::Infinite => s.serialize_str("infinite"),
        }
    }
}

/// Which way each iteration goes through the keyframes (`animation-direction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    /// From `from` to `to`.
    Normal,
    /// From `to` to `from`.
    Reverse,
    /// There, then back.
    Alternate,
    /// Back, then there.
    AlternateReverse,
}

impl Direction {
    const NAMES: [(&'static str, Direction); 4] = [
        ("normal", Direction::Normal),
        ("reverse", Direction::Reverse),
        ("alternate", Direction::Alternate),
        ("alternate-reverse", Direction::AlternateReverse),
    ];

    fn parse(v: &str) -> Option<Direction> {
        Self::NAMES.iter().find(|(name, _)| v.trim().eq_ignore_ascii_case(name)).map(|(_, d)| *d)
    }

    /// Whether the iteration numbered `iteration` (from 0) goes from `from` to `to`.
    fn forwards(self, iteration: f64) -> bool {
        let even = iteration.rem_euclid(2.0) < 1.0;
        match self {
            Direction::Normal => true,
            Direction::Reverse => false,
            Direction::Alternate => even,
            Direction::AlternateReverse => !even,
        }
    }
}

/// What shows outside the animation's time (`animation-fill-mode`): before it starts (during a
/// delay) and after it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fill {
    /// The node's own look, before and after.
    None,
    /// After it ends, its last look stays.
    Forwards,
    /// During its delay, its first look shows.
    Backwards,
    /// Both.
    Both,
}

impl Fill {
    const NAMES: [(&'static str, Fill); 4] =
        [("none", Fill::None), ("forwards", Fill::Forwards), ("backwards", Fill::Backwards), ("both", Fill::Both)];

    fn parse(v: &str) -> Option<Fill> {
        Self::NAMES.iter().find(|(name, _)| v.trim().eq_ignore_ascii_case(name)).map(|(_, f)| *f)
    }

    fn before(self) -> bool {
        matches!(self, Fill::Backwards | Fill::Both)
    }

    fn after(self) -> bool {
        matches!(self, Fill::Forwards | Fill::Both)
    }
}

/// Whether a keyframe may set the property called `name`: one a style paints ([`Paint`]).
pub(crate) fn can_animate(name: &str) -> bool {
    Animated::parse(name).is_some_and(|p| Animated::PAINTED.contains(&p))
}

/// Is `v` an identifier, as CSS writes one (`spin`, `pulse-2`, `_x`)?
fn is_ident(v: &str) -> bool {
    let mut chars = v.chars();
    let starts = match (chars.next(), chars.clone().next()) {
        (Some('-'), Some(c)) => !c.is_ascii_digit(),
        (Some(c), _) => !c.is_ascii_digit(),
        (None, _) => false,
    };
    starts && v.chars().all(crate::parse::is_ident_char)
}

/// The name of `@keyframes name`, an identifier or a string; `None` for anything else, and for
/// the words CSS keeps (`none`, `inherit`, `initial`, `unset`, `default`).
pub(crate) fn keyframes_name(v: &str) -> Option<String> {
    let v = v.trim();
    let quoted = ['"', '\''].iter().find_map(|q| v.strip_prefix(*q)?.strip_suffix(*q));
    let name = match quoted {
        Some(name) => name,
        None if is_ident(v) => v,
        None => return None,
    };
    let kept = ["none", "inherit", "initial", "unset", "default"].iter().any(|k| name.eq_ignore_ascii_case(k));
    (!name.is_empty() && !kept).then(|| name.to_string())
}

/// One name of `animation-name`: a keyframes' name, or `none` (an animation that animates
/// nothing; no `@keyframes` may be called so).
fn name_item(v: &str) -> Option<String> {
    if v.trim().eq_ignore_ascii_case("none") { Some("none".into()) } else { keyframes_name(v) }
}

/// A keyframe read for a node: where it is, what it shows, which of that it sets, and the pace
/// from it to the next keyframe (`None`: the animation's own).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stop {
    /// From 0 (`from`) to 1 (`to`).
    pub(crate) offset: f32,
    /// The node's look with the keyframe's declarations.
    pub(crate) paint: Paint,
    /// The properties the keyframe sets.
    pub(crate) sets: Painted,
    pub(crate) easing: Option<Easing>,
}

/// Some of the properties a [`Paint`] holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Painted(u16);

impl Painted {
    /// These and `property`.
    #[must_use]
    pub(crate) fn with(self, property: Animated) -> Painted {
        Painted(self.0 | Self::bit(property))
    }

    /// Whether `property` is one of them.
    pub(crate) fn has(self, property: Animated) -> bool {
        self.0 & Self::bit(property) != 0
    }

    fn bit(property: Animated) -> u16 {
        1 << (property as u16)
    }
}

/// When and how one animation of a node goes through its keyframes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Schedule {
    duration: f32,
    delay: f32,
    easing: Easing,
    iterations: Iterations,
    direction: Direction,
    fill: Fill,
}

impl Schedule {
    /// Seconds from the start of the first iteration to the end of the last; `None`: it never
    /// ends. (No time times any number of iterations is no time, as in CSS.)
    fn active(self) -> Option<f64> {
        let duration = f64::from(self.duration);
        match self.iterations {
            Iterations::Infinite if duration > 0.0 => None,
            Iterations::Infinite => Some(0.0),
            Iterations::Times(n) => Some(duration * f64::from(n)),
        }
    }

    /// Whether it still changes `elapsed` seconds after it started.
    fn running(self, elapsed: f64) -> bool {
        self.active().is_none_or(|active| elapsed < f64::from(self.delay) + active)
    }

    /// Where it is in its keyframes, from 0 (`from`) to 1 (`to`), `elapsed` seconds after it
    /// started; `None` while it shows nothing: in its delay without `backwards`, ended without
    /// `forwards`. As CSS (Web Animations) counts it.
    fn place(self, elapsed: f64) -> Option<f32> {
        let active = elapsed - f64::from(self.delay);
        let (iteration, within) = match self.active() {
            _ if active < 0.0 => {
                if !self.fill.before() {
                    return None;
                }
                (0.0, 0.0)
            }
            Some(end) if active >= end => {
                if !self.fill.after() {
                    return None;
                }
                let count = match self.iterations {
                    Iterations::Times(n) => f64::from(n),
                    Iterations::Infinite => 1.0,
                };
                // Ended at the end of an iteration: that iteration's end shows, not the next
                // one's start.
                let whole = count.floor();
                if count > 0.0 && whole == count { (whole - 1.0, 1.0) } else { (whole, count - whole) }
            }
            // Under way: it has a duration, else its end would be now.
            _ => {
                let overall = active / f64::from(self.duration);
                let whole = overall.floor();
                (whole, overall - whole)
            }
        };
        let within = within as f32;
        Some(if self.direction.forwards(iteration) { within } else { 1.0 - within })
    }
}

/// One animation of a node, read for it: its schedule and its keyframes' looks.
#[derive(Clone, Debug, PartialEq)]
struct Run {
    schedule: Schedule,
    /// By offset.
    stops: Vec<Stop>,
    /// Every property one of its stops sets.
    animates: Painted,
}

impl Run {
    /// What it shows of `property` at `place` (0 to 1 through its keyframes), the node showing
    /// `under` without it: a [`Paint`] right for that property.
    fn value(&self, property: Animated, place: f32, under: Paint) -> Paint {
        let sets = |s: &&Stop| s.sets.has(property);
        let own = |offset| Stop { offset, paint: under, sets: Painted::default(), easing: None };
        let from = self.stops.iter().rev().filter(sets).find(|s| s.offset <= place).copied().unwrap_or(own(0.0));
        let to = self.stops.iter().filter(sets).find(|s| s.offset > place).copied().unwrap_or(own(1.0));
        let span = to.offset - from.offset;
        if span <= 0.0 {
            return from.paint;
        }
        let done = from.easing.unwrap_or(self.schedule.easing).at((place - from.offset) / span);
        from.paint.toward(to.paint, |_| done)
    }
}

/// What an animation shows at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    /// The node's look.
    pub paint: Paint,
    /// It will change again: another frame is wanted.
    pub running: bool,
}

/// A node's `animation`: CSS's seven lists, the shorter ones repeated along the names; and,
/// once the theme has found the keyframes of each name, what each animates on the node.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Animation {
    /// `animation-name`; empty: `none`.
    pub names: Vec<String>,
    /// `animation-duration`, in seconds.
    pub durations: Vec<f32>,
    /// `animation-timing-function`.
    pub easings: Vec<Easing>,
    /// `animation-delay`, in seconds.
    pub delays: Vec<f32>,
    /// `animation-iteration-count`.
    pub iterations: Vec<Iterations>,
    /// `animation-direction`.
    pub directions: Vec<Direction>,
    /// `animation-fill-mode`.
    pub fills: Vec<Fill>,
    /// The animations of the names found, read for the node.
    #[serde(skip)]
    runs: Vec<Run>,
}

impl Default for Animation {
    /// CSS's initial value, `none 0s ease 0s 1 normal none`: nothing moves.
    fn default() -> Self {
        Animation {
            names: Vec::new(),
            durations: vec![0.0],
            easings: vec![Easing::EASE],
            delays: vec![0.0],
            iterations: vec![Iterations::Times(1.0)],
            directions: vec![Direction::Normal],
            fills: vec![Fill::None],
            runs: Vec::new(),
        }
    }
}

impl Animation {
    /// Reads the shorthand's value: `none`, or between commas a name, a duration, an easing, a
    /// delay, a count, a direction and a fill mode, in any order but for the duration before the
    /// delay. A word that could be two of them is the first it can be in this list: easing,
    /// count, direction, fill mode, name (`none` alone is a fill mode).
    pub fn parse(v: &str) -> Option<Animation> {
        if v.trim().eq_ignore_ascii_case("none") {
            return Some(Animation::default());
        }
        let mut read = Animation {
            names: vec![],
            durations: vec![],
            easings: vec![],
            delays: vec![],
            iterations: vec![],
            directions: vec![],
            fills: vec![],
            runs: vec![],
        };
        for item in items(v)? {
            let (mut name, mut duration, mut delay, mut easing) = (None, None, None, None);
            let (mut iterations, mut direction, mut fill) = (None, None, None);
            for part in split_top(item, ' ') {
                if let Some(seconds) = time(part) {
                    if duration.is_none() {
                        duration = Some(as_duration(seconds)?);
                    } else if delay.is_none() {
                        delay = Some(as_delay(seconds)?);
                    } else {
                        return None;
                    }
                } else if let Some(e) = Easing::parse(part).filter(|_| easing.is_none()) {
                    easing = Some(e);
                } else if let Some(n) = Iterations::parse(part).filter(|_| iterations.is_none()) {
                    iterations = Some(n);
                } else if let Some(d) = Direction::parse(part).filter(|_| direction.is_none()) {
                    direction = Some(d);
                } else if let Some(f) = Fill::parse(part).filter(|_| fill.is_none()) {
                    fill = Some(f);
                } else if name.is_none() && !is_play_state(part) {
                    name = Some(name_item(part)?);
                } else {
                    return None;
                }
            }
            read.names.push(name.unwrap_or_else(|| "none".into()));
            read.durations.push(duration.unwrap_or(0.0));
            read.easings.push(easing.unwrap_or(Easing::EASE));
            read.delays.push(delay.unwrap_or(0.0));
            read.iterations.push(iterations.unwrap_or(Iterations::Times(1.0)));
            read.directions.push(direction.unwrap_or(Direction::Normal));
            read.fills.push(fill.unwrap_or(Fill::None));
        }
        Some(read)
    }

    /// Whether it animates anything on the node: a name whose keyframes the theme has, and
    /// that set a property.
    pub fn animates(&self) -> bool {
        !self.runs.is_empty()
    }

    /// What shows `elapsed` seconds after the animation started, the node showing `own` without
    /// it, and whether that will change again (an `infinite` animation always will, unless it
    /// lasts no time). A time that isn't a number of seconds is its start.
    pub fn at(&self, elapsed: f64, own: Paint) -> Shown {
        let elapsed = if elapsed.is_finite() { elapsed } else { 0.0 };
        let mut shown = Shown { paint: own, running: false };
        for run in &self.runs {
            shown.running |= run.schedule.running(elapsed);
            let Some(place) = run.schedule.place(elapsed) else { continue };
            // What the animations before it show is what it starts from and goes back to.
            let under = shown.paint;
            for property in Animated::PAINTED.into_iter().filter(|p| run.animates.has(*p)) {
                shown.paint = shown.paint.with(property, run.value(property, place, under));
            }
        }
        shown
    }

    /// The same lists, with the keyframes of each name found by `keyframes` and read for the
    /// node by `stop`. A name without keyframes animates nothing, as in CSS, nor does one whose
    /// keyframes set nothing.
    pub(crate) fn resolve<'k>(
        &self,
        keyframes: impl Fn(&str) -> Option<&'k Keyframes>,
        mut stop: impl FnMut(&crate::parse::Keyframe) -> Stop,
    ) -> Animation {
        let mut runs = Vec::new();
        for (i, name) in self.names.iter().enumerate() {
            let Some(found) = keyframes(name) else { continue };
            let stops: Vec<Stop> = found.frames.iter().map(&mut stop).collect();
            let animates = Animated::PAINTED
                .into_iter()
                .filter(|p| stops.iter().any(|s| s.sets.has(*p)))
                .fold(Painted::default(), Painted::with);
            if let Some(schedule) = self.schedule(i).filter(|_| animates != Painted::default()) {
                runs.push(Run { schedule, stops, animates });
            }
        }
        Animation { runs, ..self.clone() }
    }

    /// The schedule of the animation numbered `i`, the lists repeated as long as it takes.
    fn schedule(&self, i: usize) -> Option<Schedule> {
        Some(Schedule {
            duration: cycled(&self.durations, i)?,
            delay: cycled(&self.delays, i)?,
            easing: cycled(&self.easings, i)?,
            iterations: cycled(&self.iterations, i)?,
            direction: cycled(&self.directions, i)?,
            fill: cycled(&self.fills, i)?,
        })
    }

    /// Turned for right-to-left, as [`crate::ComputedStyle::mirrored`] turns a style.
    #[must_use]
    pub fn mirrored(&self) -> Animation {
        let mut turned = self.clone();
        for stop in turned.runs.iter_mut().flat_map(|r| r.stops.iter_mut()) {
            stop.paint = stop.paint.mirrored();
        }
        turned
    }
}

/// `running` and `paused` (`animation-play-state`, outside the subset): refused in the
/// shorthand rather than taken for names.
fn is_play_state(v: &str) -> bool {
    v.eq_ignore_ascii_case("running") || v.eq_ignore_ascii_case("paused")
}

/// `animation-name`'s value (`none`: an empty list).
pub fn parse_names(v: &str) -> Option<Vec<String>> {
    if v.trim().eq_ignore_ascii_case("none") {
        return Some(Vec::new());
    }
    items(v)?.into_iter().map(name_item).collect()
}

/// `animation-iteration-count`'s value.
pub fn parse_iterations(v: &str) -> Option<Vec<Iterations>> {
    items(v)?.into_iter().map(Iterations::parse).collect()
}

/// `animation-direction`'s value.
pub fn parse_directions(v: &str) -> Option<Vec<Direction>> {
    items(v)?.into_iter().map(Direction::parse).collect()
}

/// `animation-fill-mode`'s value.
pub fn parse_fills(v: &str) -> Option<Vec<Fill>> {
    items(v)?.into_iter().map(Fill::parse).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{ComputedStyle, Node, Rgba, Scheme, Theme, parse};

    /// The style of a `p` under these rules, its animation read for it.
    fn styled(css: &str) -> ComputedStyle {
        let sheet = parse(css);
        assert_eq!(sheet.diagnostics, vec![]);
        Theme::new(vec![("t".into(), Arc::new(sheet))], Scheme::Light).compute(&[Node::new("p")])
    }

    /// What the node styled `s` shows `t` seconds after its animation started.
    fn at(s: &ComputedStyle, t: f64) -> ComputedStyle {
        s.animation.at(t, Paint::of(s)).paint.over(s)
    }

    /// Its opacity then, in hundredths.
    fn opacity(s: &ComputedStyle, t: f64) -> i32 {
        (at(s, t).opacity * 100.0).round() as i32
    }

    fn running(s: &ComputedStyle, t: f64) -> bool {
        s.animation.at(t, Paint::of(s)).running
    }

    const FADE: &str = "@keyframes fade { from { opacity: 0 } to { opacity: 1 } }";

    #[test]
    fn a_loop_goes_through_its_keyframes_again_and_again() {
        let s = styled(&format!("{FADE} p {{ animation: fade 1s linear infinite }}"));
        assert!(s.animation.animates());
        let seen = [0.0, 0.25, 0.5, 0.999, 1.25, 1000.5].map(|t| opacity(&s, t));
        assert_eq!(seen, [0, 25, 50, 100, 25, 50]);
        assert!(running(&s, 0.0) && running(&s, 1e6), "a loop never ends");
    }

    /// The easing paces each keyframe to the next, not the whole iteration; a keyframe may give
    /// its own.
    #[test]
    fn the_easing_paces_each_keyframe_to_the_next() {
        let ease_in = Easing::parse("ease-in").unwrap().at(0.25);
        let css = "@keyframes blink { 0%, 100% { opacity: 0 } 50% { opacity: 1 } } p { animation: blink 1s ease-in }";
        let s = styled(css);
        assert_eq!(opacity(&s, 0.125), (ease_in * 100.0).round() as i32);
        assert_eq!(opacity(&s, 0.625), ((1.0 - ease_in) * 100.0).round() as i32);
        let s = styled(&css.replace("opacity: 1 }", "opacity: 1; animation-timing-function: linear }"));
        assert_eq!(opacity(&s, 0.125), (ease_in * 100.0).round() as i32, "the first keyframe's pace");
        assert_eq!(opacity(&s, 0.625), 75, "from the middle on, the middle's own");
    }

    /// Where no keyframe sets a property at `from` or `to`, the node's own value stands in; a
    /// keyframe that doesn't set a property is passed over by it.
    #[test]
    fn what_no_keyframe_says_is_the_node_own() {
        let s = styled("@keyframes up { 50% { opacity: 1 } } p { opacity: 0.5; animation: up 1s linear }");
        assert_eq!([0.0, 0.25, 0.5, 0.75, 1.5].map(|t| opacity(&s, t)), [50, 75, 100, 75, 50]);
        assert!(!running(&s, 1.5), "it ended");
        let s = styled(
            "@keyframes two { from { opacity: 0; color: #000000 } 50% { color: #ffffff } to { opacity: 1 } } \
             p { color: #ff0000; animation: two 1s linear }",
        );
        assert_eq!(opacity(&s, 0.5), 50, "opacity goes from `from` to `to`, past the middle");
        assert_eq!(at(&s, 0.5).color, Rgba::rgb(255, 255, 255));
        assert_eq!(at(&s, 0.75).color, Rgba::rgb(255, 128, 128), "on its way back to the node's red");
    }

    #[test]
    fn directions_turn_the_iterations() {
        let opacities = |direction: &str| {
            let s = styled(&format!("{FADE} p {{ animation: fade 1s linear 2 {direction} }}"));
            [0.25, 1.25].map(|t| opacity(&s, t))
        };
        assert_eq!(opacities("normal"), [25, 25]);
        assert_eq!(opacities("reverse"), [75, 75]);
        assert_eq!(opacities("alternate"), [25, 75]);
        assert_eq!(opacities("alternate-reverse"), [75, 25]);
    }

    /// After its iterations, the node's own look; with `forwards`, where the last one ended.
    #[test]
    fn it_plays_so_many_times_then_rests() {
        let ended = |animation: &str| {
            let s = styled(&format!("{FADE} p {{ opacity: 0.5; animation: {animation} }}"));
            assert!(running(&s, 1.0) && !running(&s, 3.0), "{animation}");
            opacity(&s, 3.0)
        };
        assert_eq!(ended("fade 1s linear 2"), 50);
        assert_eq!(ended("fade 1s linear 2 forwards"), 100);
        assert_eq!(ended("fade 1s linear 2 alternate both"), 0, "the second time back");
        assert_eq!(ended("fade 1s linear 1.25 forwards"), 25, "a quarter of the second time");
        let never = styled(&format!("{FADE} p {{ animation: fade 1s linear 0 forwards }}"));
        assert!(!running(&never, 0.0));
        assert_eq!(opacity(&never, 0.0), 0, "not played at all: its start shows");
        let instant = styled(&format!("{FADE} p {{ animation: fade 0s infinite forwards }}"));
        assert!(!running(&instant, 0.0), "no time, however many times");
        assert_eq!(opacity(&instant, 0.0), 100);
    }

    /// A delay waits, showing the node's own look, or with `backwards` the first keyframe; a
    /// negative one starts part of the way.
    #[test]
    fn a_delay_waits_or_starts_part_of_the_way() {
        let s = styled(&format!("{FADE} p {{ opacity: 0.5; animation: fade 1s linear 500ms }}"));
        assert_eq!((opacity(&s, 0.25), running(&s, 0.25)), (50, true));
        assert_eq!(opacity(&s, 0.75), 25);
        let s = styled(&format!("{FADE} p {{ opacity: 0.5; animation: fade 1s linear 500ms backwards reverse }}"));
        assert_eq!(opacity(&s, 0.25), 100, "the first keyframe of the way it goes");
        let s = styled(&format!("{FADE} p {{ animation: fade 1s linear -250ms }}"));
        assert_eq!(opacity(&s, 0.0), 25);
        assert!(!running(&s, 0.75));
    }

    /// `steps()`: a spinner that turns by eighths.
    #[test]
    fn steps_turn_a_spinner_by_eighths() {
        let spin = "@keyframes spin { to { rotate: 1turn } }";
        let s = styled(&format!("{spin} p {{ animation: spin 800ms steps(8) infinite }}"));
        assert_eq!([0.0, 0.09, 0.11, 0.79, 0.81].map(|t| at(&s, t).rotate), [0.0, 0.0, 45.0, 315.0, 0.0]);
        let s = styled(&format!("{spin} p {{ animation: spin 1s steps(4, jump-start) infinite }}"));
        assert_eq!(at(&s, 0.0).rotate, 90.0, "the first jump at once");
        let s = styled("@keyframes grow { from { scale: 50% } to { scale: 1.5 } } p { animation: grow 1s linear }");
        assert_eq!(at(&s, 0.5).scale, 1.0);
    }

    /// Of two animations, the later wins on what both animate; each keeps what it alone does.
    #[test]
    fn the_later_animation_wins() {
        let css = format!(
            "{FADE} @keyframes out {{ from {{ opacity: 1 }} to {{ opacity: 0 }} }} \
             @keyframes red {{ to {{ color: #ff0000 }} }} \
             p {{ color: #000000; animation: fade 1s linear, out 1s linear, red 1s linear, nothing 1s }}"
        );
        let s = styled(&css);
        assert_eq!(opacity(&s, 0.25), 75);
        assert_eq!(at(&s, 0.5).color, Rgba::rgb(128, 0, 0));
    }

    #[test]
    fn without_keyframes_nothing_moves() {
        for css in [
            "p { animation: missing 1s infinite }",
            "p { animation: none }",
            "@keyframes empty { } p { animation: empty 1s }",
        ] {
            let s = styled(css);
            assert!(!s.animation.animates(), "{css}");
            assert!(!running(&s, 0.0), "{css}");
            assert_eq!(at(&s, 0.5), s, "{css}");
        }
    }
}
