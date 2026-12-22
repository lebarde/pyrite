//! `transition`: how a painter goes from one style to the next instead of jumping. A subset of
//! the W3C's CSS Transitions: which properties move ([`Animated`]), for how long, along which
//! curve ([`Easing`]).
//!
//! This module only computes: how far a change has gone after so many seconds ([`Timing`]), and
//! what shows there ([`Animate::toward`]). What was shown before, and the time, are the
//! painter's to keep (`pyrite_ui`'s `transition`). Animations ([`crate::animation`]) go through
//! their keyframes with the same pieces: the properties, the curves, the mixing.

use std::fmt;

use serde::{Serialize, Serializer};

use crate::value::{Rgba, number, split_top, time};
use crate::{ComputedStyle, Sides};

/// The longest a transition may last, or wait, in seconds: more is a mistake, or a theme that
/// wants to be a nuisance.
pub const MAX_SECONDS: f32 = 10.0;
/// The most transitions (or animations) one node may list.
pub(crate) const MAX_ITEMS: usize = 16;
/// How far a curve may go past its ends (`cubic-bezier`'s second and fourth numbers).
const MAX_OVERSHOOT: f32 = 10.0;

/// A property that may change little by little.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Animated {
    /// Every one of them.
    All,
    /// The text's colour.
    Color,
    /// The box's background.
    BackgroundColor,
    /// The four sides' colours.
    BorderColor,
    /// The corners.
    BorderRadius,
    /// The node's opacity.
    Opacity,
    /// A size the view sets itself (a side panel's).
    Width,
    /// A place the view sets itself (a switch's knob).
    Translate,
    /// The turn of what the node draws (`rotate`).
    Rotate,
    /// The size of what the node draws (`scale`).
    Scale,
}

impl Animated {
    /// The properties a style paints ([`Paint`]): those a keyframe may set.
    pub const PAINTED: [Animated; 7] = [
        Animated::Color,
        Animated::BackgroundColor,
        Animated::BorderColor,
        Animated::BorderRadius,
        Animated::Opacity,
        Animated::Rotate,
        Animated::Scale,
    ];

    /// What `transition-property` calls each; `background` is its colour, its only part here.
    const NAMES: [(&'static str, Animated); 11] = [
        ("all", Animated::All),
        ("color", Animated::Color),
        ("background", Animated::BackgroundColor),
        ("background-color", Animated::BackgroundColor),
        ("border-color", Animated::BorderColor),
        ("border-radius", Animated::BorderRadius),
        ("opacity", Animated::Opacity),
        ("width", Animated::Width),
        ("translate", Animated::Translate),
        ("rotate", Animated::Rotate),
        ("scale", Animated::Scale),
    ];

    /// The property called `v`.
    pub(crate) fn parse(v: &str) -> Option<Animated> {
        Self::NAMES.iter().find(|(name, _)| v.eq_ignore_ascii_case(name)).map(|(_, p)| *p)
    }
}

/// The pace of a change: how much of it is done once some of its time has passed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Easing(Curve);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Curve {
    /// A cubic Bézier curve from (0, 0) to (1, 1), the time across and the change up: its two
    /// control points.
    Bezier { x1: f32, y1: f32, x2: f32, y2: f32 },
    /// `steps()`: the change in `count` equal steps, each as long as the others.
    Steps { count: u16, jump: Jump },
}

/// Where the jumps of `steps()` fall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Jump {
    /// At the start of each step: the first one at once, the end reached by the last step.
    Start,
    /// At the end of each step: the first step shows the start, the end shows at the end.
    End,
    /// Between the steps only: the first step shows the start, the last one the end.
    None,
    /// At both ends: one jump at once, the last one at the end.
    Both,
}

impl Jump {
    /// What `steps()` calls each, the specification's own name first.
    const NAMES: [(&'static str, Jump); 6] = [
        ("jump-start", Jump::Start),
        ("jump-end", Jump::End),
        ("jump-none", Jump::None),
        ("jump-both", Jump::Both),
        ("start", Jump::Start),
        ("end", Jump::End),
    ];

    fn parse(v: &str) -> Option<Jump> {
        Self::NAMES.iter().find(|(name, _)| v == *name).map(|(_, j)| *j)
    }

    fn name(self) -> &'static str {
        Self::NAMES.iter().find(|(_, j)| *j == self).map_or("jump-end", |(name, _)| name)
    }
}

impl Easing {
    /// CSS's initial value: a quick start, a slow end.
    pub(crate) const EASE: Easing = Easing::curve(0.25, 0.1, 0.25, 1.0);
    /// CSS's keywords, with the curves its specification gives them.
    const NAMED: [(&'static str, Easing); 7] = [
        ("linear", Easing::curve(0.0, 0.0, 1.0, 1.0)),
        ("ease", Easing::EASE),
        ("ease-in", Easing::curve(0.42, 0.0, 1.0, 1.0)),
        ("ease-out", Easing::curve(0.0, 0.0, 0.58, 1.0)),
        ("ease-in-out", Easing::curve(0.42, 0.0, 0.58, 1.0)),
        ("step-start", Easing(Curve::Steps { count: 1, jump: Jump::Start })),
        ("step-end", Easing(Curve::Steps { count: 1, jump: Jump::End })),
    ];

    const fn curve(x1: f32, y1: f32, x2: f32, y2: f32) -> Easing {
        Easing(Curve::Bezier { x1, y1, x2, y2 })
    }

    /// A keyword, `cubic-bezier(x1, y1, x2, y2)` or `steps(count[, jump])`.
    pub(crate) fn parse(v: &str) -> Option<Easing> {
        let v = v.trim().to_ascii_lowercase();
        if let Some((_, easing)) = Self::NAMED.iter().find(|(name, _)| v == *name) {
            return Some(*easing);
        }
        if let Some(inner) = v.strip_prefix("steps(") {
            return Self::steps(inner.strip_suffix(')')?);
        }
        let inner = v.strip_prefix("cubic-bezier(")?.strip_suffix(')')?;
        let points: Vec<f32> = split_top(inner, ',').into_iter().map(number).collect::<Option<_>>()?;
        let [x1, y1, x2, y2] = *points.as_slice() else { return None };
        let in_time = |x: f32| (0.0..=1.0).contains(&x);
        let bounded = |y: f32| y.abs() <= MAX_OVERSHOOT;
        (in_time(x1) && in_time(x2) && bounded(y1) && bounded(y2)).then_some(Easing::curve(x1, y1, x2, y2))
    }

    /// What is between the parentheses of `steps()`: a whole number of steps, and where their
    /// jumps fall (by default at the end of each). `jump-none` needs two steps: one would never
    /// move.
    fn steps(inner: &str) -> Option<Easing> {
        let (count, jump) = match split_top(inner, ',').as_slice() {
            [count] => (count.parse::<u16>().ok()?, Jump::End),
            [count, jump] => (count.parse::<u16>().ok()?, Jump::parse(jump)?),
            _ => return None,
        };
        let least = if jump == Jump::None { 2 } else { 1 };
        (count >= least).then_some(Easing(Curve::Steps { count, jump }))
    }

    /// How much of the change is done once `t` (0 to 1) of the time has passed.
    pub(crate) fn at(self, t: f32) -> f32 {
        if t < 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        match self.0 {
            Curve::Bezier { x1, y1, x2, y2 } => bezier(x1, y1, x2, y2, t),
            Curve::Steps { count, jump } => steps(count, jump, t),
        }
    }
}

/// The curve from (0, 0) to (1, 1) drawn towards (`x1`, `y1`) and (`x2`, `y2`), at the time `t`.
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    // Control points on the diagonal draw the diagonal (`linear`): exactly the time.
    if t <= 0.0 || (x1 == y1 && x2 == y2) {
        return t.max(0.0);
    }
    // The curve is drawn by a parameter from 0 to 1, which time grows with: the parameter of
    // this time is found by halving (20 times: to a millionth).
    let along = |p1: f32, p2: f32, u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * p1 + 3.0 * v * u * u * p2 + u * u * u
    };
    let (mut low, mut high) = (0.0f32, 1.0f32);
    for _ in 0..20 {
        let middle = (low + high) / 2.0;
        if along(x1, x2, middle) < t {
            low = middle;
        } else {
            high = middle;
        }
    }
    along(y1, y2, (low + high) / 2.0)
}

/// Where `count` steps jumping as `jump` says are at the time `t` (0 to 1), counted as CSS
/// Easing's specification does. Its "before flag" is left out: a jump due at the very start
/// shows at once.
fn steps(count: u16, jump: Jump, t: f32) -> f32 {
    let count = f32::from(count);
    let mut step = (t * count).floor();
    if matches!(jump, Jump::Start | Jump::Both) {
        step += 1.0;
    }
    let jumps = match jump {
        Jump::Start | Jump::End => count,
        Jump::None => count - 1.0,
        Jump::Both => count + 1.0,
    };
    step.min(jumps) / jumps
}

impl fmt::Display for Easing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some((name, _)) = Self::NAMED.iter().find(|(_, e)| e == self) {
            return f.write_str(name);
        }
        match self.0 {
            Curve::Bezier { x1, y1, x2, y2 } => write!(f, "cubic-bezier({x1}, {y1}, {x2}, {y2})"),
            Curve::Steps { count, jump } => write!(f, "steps({count}, {})", jump.name()),
        }
    }
}

impl Serialize for Easing {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// When a change starts, how long it lasts, its pace.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    duration: f32,
    delay: f32,
    easing: Easing,
}

impl Timing {
    /// Seconds from the change to its end.
    pub fn end(self) -> f32 {
        self.duration + self.delay
    }

    /// How much of the change shows `elapsed` seconds after it was asked for: 0 at its start, 1
    /// at its end (a curve may go a little past either in between).
    pub fn progress(self, elapsed: f32) -> f32 {
        let run = elapsed - self.delay;
        if run >= self.duration { 1.0 } else { self.easing.at(run / self.duration) }
    }
}

/// A node's `transition`: CSS's four lists, the shorter ones repeated along the first.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Transition {
    /// `transition-property`; empty: `none`.
    pub properties: Vec<Animated>,
    /// `transition-duration`, in seconds.
    pub durations: Vec<f32>,
    /// `transition-timing-function`.
    pub easings: Vec<Easing>,
    /// `transition-delay`, in seconds.
    pub delays: Vec<f32>,
}

impl Default for Transition {
    /// CSS's initial value, `all 0s ease 0s`: every change is a jump.
    fn default() -> Self {
        Transition {
            properties: vec![Animated::All],
            durations: vec![0.0],
            easings: vec![Easing::EASE],
            delays: vec![0.0],
        }
    }
}

impl Transition {
    /// How `property` changes; `None`: at once.
    pub fn of(&self, property: Animated) -> Option<Timing> {
        let i = self.properties.iter().rposition(|p| *p == property || *p == Animated::All)?;
        let timing = Timing {
            duration: cycled(&self.durations, i)?,
            delay: cycled(&self.delays, i)?,
            easing: cycled(&self.easings, i)?,
        };
        (timing.end() > 0.0).then_some(timing)
    }

    /// Reads the shorthand's value: `none`, or between commas a property, its duration, its
    /// easing and its delay, in any order but for the duration before the delay.
    pub fn parse(v: &str) -> Option<Transition> {
        if v.trim().eq_ignore_ascii_case("none") {
            return Some(Transition { properties: Vec::new(), ..Transition::default() });
        }
        let mut read = Transition { properties: vec![], durations: vec![], easings: vec![], delays: vec![] };
        for item in items(v)? {
            let (mut property, mut duration, mut easing, mut delay) = (None, None, None, None);
            for part in split_top(item, ' ') {
                if let Some(seconds) = time(part) {
                    next_time(seconds, &mut duration, &mut delay)?;
                } else if easing.is_none()
                    && let Some(e) = Easing::parse(part)
                {
                    easing = Some(e);
                } else if property.is_none() {
                    property = Some(Animated::parse(part)?);
                } else {
                    return None;
                }
            }
            read.properties.push(property.unwrap_or(Animated::All));
            read.durations.push(duration.unwrap_or(0.0));
            read.easings.push(easing.unwrap_or(Easing::EASE));
            read.delays.push(delay.unwrap_or(0.0));
        }
        Some(read)
    }
}

/// `transition-property`'s value (`none`: an empty list).
pub fn parse_properties(v: &str) -> Option<Vec<Animated>> {
    if v.trim().eq_ignore_ascii_case("none") {
        return Some(Vec::new());
    }
    items(v)?.into_iter().map(Animated::parse).collect()
}

/// `transition-duration`'s value.
pub fn parse_durations(v: &str) -> Option<Vec<f32>> {
    items(v)?.into_iter().map(|t| time(t).and_then(as_duration)).collect()
}

/// `transition-delay`'s value.
pub fn parse_delays(v: &str) -> Option<Vec<f32>> {
    items(v)?.into_iter().map(|t| time(t).and_then(as_delay)).collect()
}

/// `transition-timing-function`'s value.
pub fn parse_easings(v: &str) -> Option<Vec<Easing>> {
    items(v)?.into_iter().map(Easing::parse).collect()
}

/// `seconds` as a duration: not negative, [`MAX_SECONDS`] at most.
pub(crate) fn as_duration(seconds: f32) -> Option<f32> {
    (0.0..=MAX_SECONDS).contains(&seconds).then_some(seconds)
}

/// `seconds` as a delay: [`MAX_SECONDS`] at most, either way.
pub(crate) fn as_delay(seconds: f32) -> Option<f32> {
    (seconds.abs() <= MAX_SECONDS).then_some(seconds)
}

/// A time of a transition or an animation: the first is its duration, the second its delay, a
/// third a mistake.
pub(crate) fn next_time(seconds: f32, duration: &mut Option<f32>, delay: &mut Option<f32>) -> Option<()> {
    if duration.is_none() {
        *duration = Some(as_duration(seconds)?);
    } else if delay.is_none() {
        *delay = Some(as_delay(seconds)?);
    } else {
        return None;
    }
    Some(())
}

/// What is between the commas of `v`: one item at least, [`MAX_ITEMS`] at most.
pub(crate) fn items(v: &str) -> Option<Vec<&str>> {
    let items = split_top(v, ',');
    (1..=MAX_ITEMS).contains(&items.len()).then_some(items)
}

/// Item `i` of a list repeated as long as it takes.
pub(crate) fn cycled<T: Clone>(list: &[T], i: usize) -> Option<T> {
    list.get(i.checked_rem(list.len())?).cloned()
}

/// What changes little by little.
pub trait Animate: Copy + PartialEq {
    /// What shows on the way from this to `to`, `progress` telling how far each property has
    /// gone.
    fn toward(self, to: Self, progress: impl Fn(Animated) -> f32) -> Self;

    /// How long the way to `to` takes, in seconds; 0: it jumps.
    fn length(self, to: Self, transition: &Transition) -> f32;
}

fn mix(from: f32, to: f32, progress: f32) -> f32 {
    from + (to - from) * progress
}

/// What a style paints, of what may change little by little. (The rest, the fonts, the room
/// inside a box, is the new style's from the start: a text isn't laid out again at each step.)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    color: Rgba,
    background: Rgba,
    border_color: Sides<Rgba>,
    border_radius: f32,
    opacity: f32,
    rotate: f32,
    scale: f32,
}

impl Paint {
    /// What `s` paints.
    pub fn of(s: &ComputedStyle) -> Paint {
        Paint {
            color: s.color,
            background: s.background,
            border_color: s.border_color,
            border_radius: s.border_radius,
            opacity: s.opacity,
            rotate: s.rotate,
            scale: s.scale,
        }
    }

    /// The style `s`, painted so.
    pub fn over(self, s: &ComputedStyle) -> ComputedStyle {
        ComputedStyle {
            color: self.color,
            background: self.background,
            border_color: self.border_color,
            border_radius: self.border_radius,
            opacity: self.opacity,
            rotate: self.rotate,
            scale: self.scale,
            ..s.clone()
        }
    }

    /// This paint, but for `property`, which shows as in `from`.
    #[must_use]
    pub fn with(self, property: Animated, from: Paint) -> Paint {
        let mut p = self;
        match property {
            Animated::Color => p.color = from.color,
            Animated::BackgroundColor => p.background = from.background,
            Animated::BorderColor => p.border_color = from.border_color,
            Animated::BorderRadius => p.border_radius = from.border_radius,
            Animated::Opacity => p.opacity = from.opacity,
            Animated::Rotate => p.rotate = from.rotate,
            Animated::Scale => p.scale = from.scale,
            Animated::All | Animated::Width | Animated::Translate => {}
        }
        p
    }

    /// Turned for right-to-left as [`ComputedStyle::mirrored`] turns a style: its sides
    /// swapped, its turn the other way.
    #[must_use]
    pub fn mirrored(self) -> Paint {
        Paint { border_color: self.border_color.mirrored(), rotate: -self.rotate, ..self }
    }
}

impl Animate for Paint {
    fn toward(self, to: Paint, progress: impl Fn(Animated) -> f32) -> Paint {
        let border = progress(Animated::BorderColor);
        let side = |i: usize| self.border_color.at(i).toward(to.border_color.at(i), border);
        Paint {
            color: self.color.toward(to.color, progress(Animated::Color)),
            background: self.background.toward(to.background, progress(Animated::BackgroundColor)),
            border_color: Sides::from([side(0), side(1), side(2), side(3)]),
            border_radius: mix(self.border_radius, to.border_radius, progress(Animated::BorderRadius)).max(0.0),
            opacity: mix(self.opacity, to.opacity, progress(Animated::Opacity)).clamp(0.0, 1.0),
            rotate: mix(self.rotate, to.rotate, progress(Animated::Rotate)),
            scale: mix(self.scale, to.scale, progress(Animated::Scale)),
        }
    }

    fn length(self, to: Paint, transition: &Transition) -> f32 {
        let changes = [
            (Animated::Color, self.color != to.color),
            (Animated::BackgroundColor, self.background != to.background),
            (Animated::BorderColor, self.border_color != to.border_color),
            (Animated::BorderRadius, self.border_radius != to.border_radius),
            (Animated::Opacity, self.opacity != to.opacity),
            (Animated::Rotate, self.rotate != to.rotate),
            (Animated::Scale, self.scale != to.scale),
        ];
        let timings = changes.into_iter().filter(|(_, changes)| *changes).filter_map(|(p, _)| transition.of(p));
        timings.map(Timing::end).fold(0.0, f32::max)
    }
}

/// A number a view drives, moving as the transition of one property says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Driven {
    /// Whose transition it follows.
    pub property: Animated,
    /// Where it is, or goes.
    pub value: f32,
}

impl Animate for Driven {
    fn toward(self, to: Driven, progress: impl Fn(Animated) -> f32) -> Driven {
        Driven { value: mix(self.value, to.value, progress(to.property)), ..to }
    }

    fn length(self, to: Driven, transition: &Transition) -> f32 {
        transition.of(to.property).map_or(0.0, Timing::end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far a change that takes `easing` has gone once `t` of its time has passed.
    fn at(easing: &str, t: f32) -> f32 {
        Easing::parse(easing).unwrap().at(t)
    }

    #[test]
    fn the_easings_are_those_of_the_specification() {
        for (easing, half) in [
            ("linear", 0.5),
            ("ease", 0.8024),
            ("ease-in", 0.3154),
            ("ease-out", 0.6846),
            ("ease-in-out", 0.5),
            ("cubic-bezier(0, 1, 1, 0)", 0.5),
        ] {
            assert!((at(easing, 0.5) - half).abs() < 0.001, "{easing}: {}", at(easing, 0.5));
            assert_eq!((at(easing, 0.0), at(easing, 1.0)), (0.0, 1.0), "{easing}: its ends");
        }
        assert!(at("ease-in-out", 0.1) < 0.03, "a slow start");
        assert!(at("ease-in-out", 0.9) > 0.97, "a slow end");
        assert!(at("cubic-bezier(0.3, 1.8, 0.6, 1)", 0.5) > 1.0, "past its end, then back");
    }

    /// `steps()` as CSS Easing counts them: where the jumps fall, and how many there are.
    #[test]
    fn steps_jump_where_the_specification_says() {
        let times = [0.0, 0.24, 0.25, 0.5, 0.99, 1.0];
        let seen = |easing: &str| times.map(|t| at(easing, t));
        assert_eq!(seen("steps(4)"), [0.0, 0.0, 0.25, 0.5, 0.75, 1.0]);
        assert_eq!(seen("steps(4, end)"), seen("steps(4)"));
        assert_eq!(seen("steps(4, jump-start)"), [0.25, 0.25, 0.5, 0.75, 1.0, 1.0]);
        assert_eq!(seen("steps(4, start)"), seen("steps(4, jump-start)"));
        assert_eq!(seen("steps(5, jump-none)"), [0.0, 0.25, 0.25, 0.5, 1.0, 1.0]);
        assert_eq!(seen("steps(3, jump-both)"), [0.25, 0.25, 0.25, 0.5, 0.75, 1.0]);
        assert_eq!(seen("step-start"), [1.0; 6]);
        assert_eq!(seen("step-end"), [0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        assert_eq!(at("steps(4, jump-start)", -0.1), 0.0, "not before it starts");
        let names =
            ["steps(4)", "STEPS( 2 , JUMP-BOTH )", "steps(1, start)"].map(|e| Easing::parse(e).unwrap().to_string());
        assert_eq!(names, ["steps(4, jump-end)", "steps(2, jump-both)", "step-start"]);
    }

    /// `rotate` and `scale` change little by little too.
    #[test]
    fn a_turn_and_a_size_move_too() {
        let to = ComputedStyle { rotate: 90.0, scale: 2.0, ..Default::default() };
        let from = Paint::of(&ComputedStyle::default());
        let half = from.toward(Paint::of(&to), |_| 0.5).over(&to);
        assert_eq!((half.rotate, half.scale), (45.0, 1.5));
        let t = Transition::parse("rotate 1s, scale 2s").unwrap();
        assert_eq!(from.length(Paint::of(&to), &t), 2.0);
        assert_eq!(Paint::of(&to).mirrored().over(&to).rotate, -90.0);
    }

    #[test]
    fn the_shorthand_reads_its_parts_in_any_order() {
        let t = Transition::parse("ease-in 0.1s color 50ms, background 120ms").unwrap();
        let color = t.of(Animated::Color).unwrap();
        assert_eq!((color.duration, color.delay), (0.1, 0.05));
        assert_eq!(color.easing.to_string(), "ease-in");
        let background = t.of(Animated::BackgroundColor).unwrap();
        assert!((background.end() - 0.12).abs() < 1e-6);
        assert_eq!(background.easing.to_string(), "ease");
        assert_eq!(t.of(Animated::Opacity), None, "not listed: it jumps");
        assert_eq!(Transition::parse("none").unwrap().of(Animated::Color), None);
        assert_eq!(Transition::default().of(Animated::Color), None, "no time: it jumps");
        // The last one that names the property, or all of them, counts.
        let t = Transition::parse("color 1s, all 2s").unwrap();
        assert_eq!(t.of(Animated::Color).map(Timing::end), Some(2.0));
        let t = Transition::parse("all 2s, color 1s").unwrap();
        assert_eq!(t.of(Animated::Color).map(Timing::end), Some(1.0));
        assert_eq!(t.of(Animated::Width).map(Timing::end), Some(2.0));
    }

    #[test]
    fn the_longhands_lists_repeat_along_the_properties() {
        let t = Transition {
            properties: parse_properties("color, opacity, width").unwrap(),
            durations: parse_durations("1s, 2s").unwrap(),
            easings: parse_easings("linear").unwrap(),
            delays: parse_delays("-0.5s").unwrap(),
        };
        let ends = [Animated::Color, Animated::Opacity, Animated::Width].map(|p| t.of(p).map(Timing::end));
        assert_eq!(ends, [Some(0.5), Some(1.5), Some(0.5)]);
        let start = t.of(Animated::Color).unwrap().progress(0.0);
        assert!((start - 0.5).abs() < 0.001, "a negative delay starts part of the way: {start}");
    }

    #[test]
    fn colours_mix_as_css_does() {
        let (clear, black) = (Rgba::TRANSPARENT, Rgba::BLACK);
        let red = Rgba::rgb(255, 0, 0);
        // A colour that fades in keeps its hue: it doesn't come through black.
        assert_eq!(clear.toward(red, 0.5), Rgba { a: 128, ..red });
        assert_eq!(black.toward(red, 0.0), black);
        assert_eq!(black.toward(red, 1.0), red);
        // Past its end, it stays a colour.
        assert_eq!(black.toward(red, 1.5), red);
    }

    #[test]
    fn what_paints_moves_and_the_rest_is_there_at_once() {
        let to = ComputedStyle { background: Rgba::BLACK, font_size: 20.0, opacity: 0.0, ..Default::default() };
        let from = Paint::of(&ComputedStyle::default());
        let half = from.toward(Paint::of(&to), |p| if p == Animated::BackgroundColor { 0.5 } else { 1.0 }).over(&to);
        assert_eq!((half.background.a, half.font_size, half.opacity), (128, 20.0, 0.0));
        // As long as what changes takes, whatever the others would.
        let t = Transition::parse("background 1s, opacity 2s, color 9s").unwrap();
        assert_eq!(from.length(Paint::of(&to), &t), 2.0);
        assert_eq!(from.length(from, &t), 0.0);
    }
}
