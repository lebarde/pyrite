//! The properties of the subset: which exist, which inherit, which longhands each shorthand
//! sets, and how a value lands in a [`ComputedStyle`].
//!
//! The rules are CSS's, the same for every property:
//! - `inherit`, `initial` and `unset` work on every property and every shorthand;
//! - a shorthand sets all its longhands (the ones it doesn't mention to their initial value);
//! - a value that doesn't parse makes the declaration invalid: it is reported when the
//!   stylesheet is read and skipped, so an earlier declaration still applies;
//! - a value that only fails once `var()` is substituted makes the property `unset`
//!   ("invalid at computed-value time").
//!
//! Deliberate differences from a browser are listed in `docs/theming.md`.

use std::sync::Arc;

use serde::Serialize;

use crate::animation::{self, Animation};
use crate::transition::{self, Transition};
use crate::value::{Ctx, Rgba, angle, length, number, number_or_length, parse_color, sides, split_top};
use crate::{ComputedStyle, LineStyle, Sides, VerticalAlign};

/// A property of the subset.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Prop {
    /// Its name in CSS.
    pub name: &'static str,
    /// Inherited by default (as in CSS).
    pub inherited: bool,
    /// For a shorthand, the longhands it sets; empty for a longhand.
    pub longhands: &'static [&'static str],
    /// The accepted values, as documentation.
    pub syntax: &'static str,
}

const fn long(name: &'static str, inherited: bool, syntax: &'static str) -> Prop {
    Prop { name, inherited, longhands: &[], syntax }
}

const fn short(name: &'static str, inherited: bool, longhands: &'static [&'static str], syntax: &'static str) -> Prop {
    Prop { name, inherited, longhands, syntax }
}

const SIDES_PAD: &[&str] = &["padding-top", "padding-right", "padding-bottom", "padding-left"];
const SIDES_MARGIN: &[&str] = &["margin-top", "margin-right", "margin-bottom", "margin-left"];
const BORDER_WIDTHS: &[&str] = &["border-top-width", "border-right-width", "border-bottom-width", "border-left-width"];
const BORDER_STYLES: &[&str] = &["border-top-style", "border-right-style", "border-bottom-style", "border-left-style"];
const BORDER_COLORS: &[&str] = &["border-top-color", "border-right-color", "border-bottom-color", "border-left-color"];
const BORDER_ALL: &[&str] = &[
    "border-top-width",
    "border-right-width",
    "border-bottom-width",
    "border-left-width",
    "border-top-style",
    "border-right-style",
    "border-bottom-style",
    "border-left-style",
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
];

const LENGTH: &str = "<length>: px em rem pt pc in cm mm q, 0, calc() min() max() clamp()";
const LINE: &str = "<width> || <style> || <color>; style: none hidden solid dashed dotted double (drawn solid)";
const EASINGS: &str = "linear | ease | ease-in | ease-out | ease-in-out | cubic-bezier(x1, y1, x2, y2), x1 and x2 \
                       from 0 to 1 | steps(n[, jump-start | jump-end | jump-none | jump-both | start | end]) | \
                       step-start | step-end";
const ANIMATION_LONGHANDS: &[&str] = &[
    "animation-name",
    "animation-duration",
    "animation-timing-function",
    "animation-delay",
    "animation-iteration-count",
    "animation-direction",
    "animation-fill-mode",
];
/// The largest `scale`, either way: more is a theme that wants to be a nuisance.
const MAX_SCALE: f32 = 10.0;

/// Every property of the subset (custom properties `--*` are always accepted).
pub const PROPERTIES: &[Prop] = &[
    long("color", true, "<color>"),
    short("background", false, &["background-color"], "<color> | none (colour only)"),
    long("background-color", false, "<color>"),
    long("font-family", true, "<family>#: names, quoted or not; generic: sans-serif serif monospace"),
    long("font-size", true, "<length> | <percentage> of the parent | xx-small … xx-large | smaller | larger"),
    long("font-weight", true, "normal | bold | bolder | lighter | 1-1000"),
    long("font-style", true, "normal | italic | oblique"),
    short(
        "font",
        true,
        &["font-style", "font-weight", "font-size", "line-height", "font-family"],
        "[<style> || <weight>]? <size>[/<line-height>]? <family>#",
    ),
    long("line-height", true, "normal | <number> | <length> | <percentage> of the font size"),
    long("letter-spacing", true, "normal | <length>"),
    long("vertical-align", false, "baseline | super | sub (a run of text; drawn through its descendants)"),
    long("caret-color", true, "auto | <color>"),
    short(
        "text-decoration",
        false,
        &["text-decoration-line", "text-decoration-color"],
        "<line> || <style> || <color>; line: none | [underline || line-through]",
    ),
    long("text-decoration-line", false, "none | [underline || line-through]"),
    long("text-decoration-color", false, "<color>"),
    short("padding", false, SIDES_PAD, "<length>{1,4}"),
    long("padding-top", false, LENGTH),
    long("padding-right", false, LENGTH),
    long("padding-bottom", false, LENGTH),
    long("padding-left", false, LENGTH),
    short("margin", false, SIDES_MARGIN, "<length>{1,4}"),
    long("margin-top", false, LENGTH),
    long("margin-right", false, LENGTH),
    long("margin-bottom", false, LENGTH),
    long("margin-left", false, LENGTH),
    short("border", false, BORDER_ALL, LINE),
    short("border-top", false, &["border-top-width", "border-top-style", "border-top-color"], LINE),
    short("border-right", false, &["border-right-width", "border-right-style", "border-right-color"], LINE),
    short("border-bottom", false, &["border-bottom-width", "border-bottom-style", "border-bottom-color"], LINE),
    short("border-left", false, &["border-left-width", "border-left-style", "border-left-color"], LINE),
    short("border-width", false, BORDER_WIDTHS, "<width>{1,4}; width: <length> | thin | medium | thick"),
    short("border-style", false, BORDER_STYLES, "<style>{1,4}"),
    short("border-color", false, BORDER_COLORS, "<color>{1,4}"),
    long("border-top-width", false, "<width>"),
    long("border-right-width", false, "<width>"),
    long("border-bottom-width", false, "<width>"),
    long("border-left-width", false, "<width>"),
    long("border-top-style", false, "<style>"),
    long("border-right-style", false, "<style>"),
    long("border-bottom-style", false, "<style>"),
    long("border-left-style", false, "<style>"),
    long("border-top-color", false, "<color>"),
    long("border-right-color", false, "<color>"),
    long("border-bottom-color", false, "<color>"),
    long("border-left-color", false, "<color>"),
    long("border-radius", false, "<length>{1,4} [/ <length>{1,4}]? (one radius: the first)"),
    long("max-width", false, "none | <length>"),
    long("display", false, "none | block | inline | inline-block | flex | grid | … (only `none` changes anything)"),
    long("opacity", false, "<number> | <percentage>"),
    long("rotate", false, "none | <angle>: deg turn rad grad, clockwise (turns an icon a painter draws)"),
    long("scale", false, "none | <number> | <percentage>, -10 to 10 (sizes an icon a painter draws)"),
    short(
        "transition",
        false,
        &["transition-property", "transition-duration", "transition-timing-function", "transition-delay"],
        "none | [<property> || <duration> || <easing> || <delay>]#; property: all color background border-color \
         border-radius opacity rotate scale width translate; duration: 120ms, 0.12s, up to 10s; easing: linear \
         ease ease-in ease-out ease-in-out cubic-bezier(x1, y1, x2, y2) steps(n, jump) step-start step-end",
    ),
    long(
        "transition-property",
        false,
        "none | [all | color | background | border-color | border-radius | opacity | rotate | scale | width | \
         translate]#",
    ),
    long("transition-duration", false, "<time>#: 120ms, 0.12s, up to 10s"),
    long("transition-timing-function", false, EASINGS),
    long("transition-delay", false, "<time>#, up to 10s; negative: it starts part of the way"),
    short(
        "animation",
        false,
        ANIMATION_LONGHANDS,
        "none | [<name> || <duration> || <easing> || <delay> || <count> || <direction> || <fill>]#; name: a \
         `@keyframes`; duration and delay: up to 10s; count: a number up to 1000 | infinite",
    ),
    long("animation-name", false, "none | [none | <name>]#: a `@keyframes`, a word or a string"),
    long("animation-duration", false, "<time>#: 1s, 800ms, up to 10s"),
    long("animation-timing-function", false, EASINGS),
    long("animation-delay", false, "<time>#, up to 10s; negative: it starts part of the way"),
    long("animation-iteration-count", false, "[<number> up to 1000 | infinite]#"),
    long("animation-direction", false, "[normal | reverse | alternate | alternate-reverse]#"),
    long("animation-fill-mode", false, "[none | forwards | backwards | both]#"),
];

/// The property called `name`.
pub fn get(name: &str) -> Option<&'static Prop> {
    PROPERTIES.iter().find(|p| p.name == name)
}

/// Whether the subset has a property called `name`.
pub fn is_known(name: &str) -> bool {
    get(name).is_some()
}

/// The longhands a declaration of `name` sets (itself for a longhand).
fn longhands(name: &str) -> &[&str] {
    match get(name) {
        Some(p) if !p.longhands.is_empty() => p.longhands,
        Some(p) => std::slice::from_ref(&p.name),
        None => &[],
    }
}

/// The cascade computes a node in three passes, so that lengths in `em` see the final font
/// size and `currentColor` the final colour: 0 = `font-size`, 1 = `color`, 2 = the rest.
pub fn pass_of(longhand: &str) -> u8 {
    match longhand {
        "font-size" => 0,
        "color" => 1,
        _ => 2,
    }
}

/// Whether a declaration of `name` sets anything in `pass`.
pub fn in_pass(name: &str, pass: u8) -> bool {
    longhands(name).iter().any(|l| pass_of(l) == pass)
}

/// `inherit`, `initial`, `unset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyword {
    /// The parent's value.
    Inherit,
    /// The property's initial value.
    Initial,
    /// `inherit` for an inherited property, else `initial`.
    Unset,
}

impl Keyword {
    /// The keyword `v` is, if any.
    pub fn parse(v: &str) -> Option<Keyword> {
        match v.trim().to_ascii_lowercase().as_str() {
            "inherit" => Some(Keyword::Inherit),
            "initial" => Some(Keyword::Initial),
            "unset" => Some(Keyword::Unset),
            _ => None,
        }
    }
}

/// Apply a CSS-wide keyword to the longhands of `name` that belong to `pass`.
pub fn reset(s: &mut ComputedStyle, parent: &ComputedStyle, name: &str, kw: Keyword, pass: u8) {
    let initial = ComputedStyle::initial();
    let inherited = get(name).is_some_and(|p| p.inherited);
    for l in longhands(name).iter().filter(|l| pass_of(l) == pass) {
        let from_parent = match kw {
            Keyword::Inherit => true,
            Keyword::Initial => false,
            // A shorthand's longhands all share its inheritance in the subset.
            Keyword::Unset => get(l).map_or(inherited, |p| p.inherited),
        };
        copy(s, if from_parent { parent } else { &initial }, l);
    }
}

fn side_of(name: &str) -> Option<usize> {
    if name.contains("top") {
        Some(0)
    } else if name.contains("right") {
        Some(1)
    } else if name.contains("bottom") {
        Some(2)
    } else if name.contains("left") {
        Some(3)
    } else {
        None
    }
}

/// Copy one longhand from `from`.
fn copy(s: &mut ComputedStyle, from: &ComputedStyle, longhand: &str) {
    match longhand {
        "color" => s.color = from.color,
        "background-color" => s.background = from.background,
        "font-family" => s.font_family = from.font_family.clone(),
        "font-size" => s.font_size = from.font_size,
        "font-weight" => s.font_weight = from.font_weight,
        "font-style" => s.italic = from.italic,
        "line-height" => s.line_height = from.line_height,
        "letter-spacing" => s.letter_spacing = from.letter_spacing,
        "vertical-align" => s.vertical_align = from.vertical_align,
        "caret-color" => s.caret_color = from.caret_color,
        "text-decoration-line" => {
            s.underline = from.underline;
            s.line_through = from.line_through;
        }
        "text-decoration-color" => s.decoration_color = from.decoration_color,
        "border-radius" => s.border_radius = from.border_radius,
        "max-width" => s.max_width = from.max_width,
        "display" => s.hidden = from.hidden,
        "opacity" => s.opacity = from.opacity,
        "rotate" => s.rotate = from.rotate,
        "scale" => s.scale = from.scale,
        "transition-property" => s.transition_mut().properties = from.transition.properties.clone(),
        "transition-duration" => s.transition_mut().durations = from.transition.durations.clone(),
        "transition-timing-function" => s.transition_mut().easings = from.transition.easings.clone(),
        "transition-delay" => s.transition_mut().delays = from.transition.delays.clone(),
        "animation-name" => s.animation_mut().names = from.animation.names.clone(),
        "animation-duration" => s.animation_mut().durations = from.animation.durations.clone(),
        "animation-timing-function" => s.animation_mut().easings = from.animation.easings.clone(),
        "animation-delay" => s.animation_mut().delays = from.animation.delays.clone(),
        "animation-iteration-count" => s.animation_mut().iterations = from.animation.iterations.clone(),
        "animation-direction" => s.animation_mut().directions = from.animation.directions.clone(),
        "animation-fill-mode" => s.animation_mut().fills = from.animation.fills.clone(),
        l => {
            let Some(i) = side_of(l) else { return };
            if l.starts_with("padding") {
                s.padding.set(i, from.padding.at(i));
            } else if l.starts_with("margin") {
                s.margin.set(i, from.margin.at(i));
            } else if l.ends_with("-width") {
                s.border_width.set(i, from.border_width.at(i));
            } else if l.ends_with("-style") {
                s.border_style.set(i, from.border_style.at(i));
            } else if l.ends_with("-color") {
                s.border_color.set(i, from.border_color.at(i));
            }
        }
    }
}

fn color_or_current(v: &str, current: Rgba) -> Option<Rgba> {
    if v.trim().eq_ignore_ascii_case("currentcolor") { Some(current) } else { parse_color(v) }
}

fn font_size(v: &str, parent: f32, root: f32) -> Option<f32> {
    let px = match v.trim().to_ascii_lowercase().as_str() {
        "xx-small" => 9.0,
        "x-small" => 10.0,
        "small" => 13.0,
        "medium" => 16.0,
        "large" => 18.0,
        "x-large" => 24.0,
        "xx-large" => 32.0,
        "smaller" => parent / 1.2,
        "larger" => parent * 1.2,
        other => length(other, Ctx { em: parent, rem: root, pct: Some(parent) })?,
    };
    (px >= 0.0).then(|| px.clamp(1.0, 400.0))
}

fn font_weight(v: &str, parent: u16) -> Option<u16> {
    Some(match v.trim().to_ascii_lowercase().as_str() {
        "normal" => 400,
        "bold" => 700,
        "bolder" => parent.saturating_add(300).min(900),
        "lighter" => parent.saturating_sub(300).max(100),
        n => n.parse::<u16>().ok().filter(|w| (1..=1000).contains(w))?,
    })
}

fn font_style(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "italic" | "oblique" => Some(true),
        "normal" => Some(false),
        _ => None,
    }
}

/// `line-height` as a multiple of the font size `size`.
fn line_height(v: &str, size: f32, root: f32) -> Option<f32> {
    if v.trim().eq_ignore_ascii_case("normal") {
        return Some(1.2);
    }
    let lh = match number_or_length(v, Ctx { em: size, rem: root, pct: Some(size) })? {
        Ok(n) => n,
        Err(px) if size > 0.0 => px / size,
        Err(_) => return None,
    };
    (lh >= 0.0).then(|| lh.min(10.0))
}

fn font_family(v: &str) -> Option<Vec<String>> {
    let fams: Vec<String> = split_top(v, ',')
        .into_iter()
        .map(|f| f.trim().trim_matches('"').trim_matches('\'').trim().to_string())
        .take(16)
        .collect();
    (!fams.is_empty() && fams.iter().all(|f| !f.is_empty())).then_some(fams)
}

fn line_style(v: &str) -> Option<LineStyle> {
    Some(match v.trim().to_ascii_lowercase().as_str() {
        "none" => LineStyle::None,
        "hidden" => LineStyle::Hidden,
        "solid" => LineStyle::Solid,
        "dashed" => LineStyle::Dashed,
        "dotted" => LineStyle::Dotted,
        "double" => LineStyle::Double,
        _ => return None,
    })
}

fn border_width(v: &str, ctx: Ctx) -> Option<f32> {
    match v.trim().to_ascii_lowercase().as_str() {
        "thin" => Some(1.0),
        "medium" => Some(3.0),
        "thick" => Some(5.0),
        other => length(other, ctx).filter(|w| *w >= 0.0),
    }
}

/// `1px solid red`: each part at most once, in any order; missing parts are initial.
fn border_line(v: &str, current: Rgba, ctx: Ctx) -> Option<(f32, LineStyle, Rgba)> {
    let (mut w, mut st, mut c) = (None, None, None);
    for part in split_top(v, ' ') {
        if st.is_none()
            && let Some(x) = line_style(part)
        {
            st = Some(x);
        } else if w.is_none()
            && let Some(x) = border_width(part, ctx)
        {
            w = Some(x);
        } else if c.is_none()
            && let Some(x) = color_or_current(part, current)
        {
            c = Some(x);
        } else {
            return None;
        }
    }
    Some((w.unwrap_or(MEDIUM), st.unwrap_or_default(), c.unwrap_or(current)))
}

/// `border-width`'s initial value (`medium`); a side without a style draws nothing anyway.
pub const MEDIUM: f32 = 3.0;

/// 1 to 4 values, as CSS: top, right, bottom, left.
fn four<T: Copy>(v: &str, one: impl Fn(&str) -> Option<T>) -> Option<[T; 4]> {
    let parts: Vec<T> = split_top(v, ' ').into_iter().map(one).collect::<Option<Vec<_>>>()?;
    match parts.as_slice() {
        [a] => Some([*a, *a, *a, *a]),
        [a, b] => Some([*a, *b, *a, *b]),
        [a, b, c] => Some([*a, *b, *c, *b]),
        [a, b, c, d] => Some([*a, *b, *c, *d]),
        _ => None,
    }
}

/// `text-decoration`'s parts: the lines (`None`: not given), the colour.
fn decoration(v: &str, lines_only: bool) -> Option<(Option<(bool, bool)>, Option<Rgba>)> {
    let (mut under, mut through, mut none, mut color, mut style) = (false, false, false, None, false);
    for part in split_top(v, ' ') {
        match part.to_ascii_lowercase().as_str() {
            "underline" if !under => under = true,
            "line-through" if !through => through = true,
            "none" if !none => none = true,
            "solid" | "double" | "dotted" | "dashed" | "wavy" if !lines_only && !style => style = true,
            _ if !lines_only && color.is_none() => color = Some(parse_color(part)?),
            _ => return None,
        }
    }
    if none && (under || through) {
        return None;
    }
    let lines = (none || under || through).then_some((under, through));
    Some((lines, color))
}

const DISPLAY: &[&str] = &[
    "none",
    "block",
    "inline",
    "inline-block",
    "flex",
    "inline-flex",
    "grid",
    "inline-grid",
    "flow-root",
    "contents",
    "list-item",
    "table",
    "table-row",
    "table-cell",
];

/// `font`: `[style || weight]? size[/line-height]? family#`.
struct Font {
    italic: bool,
    weight: u16,
    size: String,
    line_height: Option<String>,
    family: Vec<String>,
}

fn font_shorthand(v: &str, parent_weight: u16) -> Option<Font> {
    let tokens = split_top(v, ' ');
    let mut italic = None;
    let mut weight = None;
    let mut i = 0usize;
    while let Some(t) = tokens.get(i) {
        let lower = t.to_ascii_lowercase();
        if lower == "normal" {
        } else if italic.is_none()
            && let Some(x) = font_style(t)
        {
            italic = Some(x);
        } else if weight.is_none()
            && (lower.parse::<u16>().is_ok() || ["bold", "bolder", "lighter"].contains(&lower.as_str()))
        {
            weight = Some(font_weight(t, parent_weight)?);
        } else {
            break;
        }
        i = i.saturating_add(1);
    }
    let size_tok = *tokens.get(i)?;
    i = i.saturating_add(1);
    let (size, mut lh) = match split_top(size_tok, '/').as_slice() {
        [s] => (s.to_string(), None),
        [s, l] => (s.to_string(), Some(l.to_string())),
        _ => return None,
    };
    if lh.is_none()
        && let Some(t) = tokens.get(i)
        && let Some(rest) = t.strip_prefix('/')
    {
        i = i.saturating_add(1);
        lh = Some(if rest.is_empty() {
            let next = tokens.get(i)?;
            i = i.saturating_add(1);
            next.to_string()
        } else {
            rest.to_string()
        });
    }
    let family = font_family(&tokens.get(i..)?.join(" "))?;
    Some(Font { italic: italic.unwrap_or(false), weight: weight.unwrap_or(400), size, line_height: lh, family })
}

/// Apply one declaration's longhands of `pass` (`v` has `var()` already resolved). Returns
/// whether the value is valid; an invalid value changes nothing.
#[allow(clippy::too_many_lines, reason = "a table: one row per case")]
pub fn apply(s: &mut ComputedStyle, parent: &ComputedStyle, name: &str, v: &str, root: f32, pass: u8) -> bool {
    let v = v.trim();
    if !in_pass(name, pass) {
        return true;
    }
    if let Some(kw) = Keyword::parse(v) {
        reset(s, parent, name, kw, pass);
        return true;
    }
    let ctx = Ctx { em: s.font_size, rem: root, pct: None };
    match (name, pass) {
        ("font-size", 0) => set(font_size(v, parent.font_size, root), |x| s.font_size = x),
        ("font", 0) => match font_shorthand(v, parent.font_weight) {
            Some(f) => set(font_size(&f.size, parent.font_size, root), |x| s.font_size = x),
            None => false,
        },
        ("color", 1) => set(color_or_current(v, parent.color), |c| s.color = c),
        ("font", _) => match font_shorthand(v, parent.font_weight) {
            Some(f) => {
                let lh = match &f.line_height {
                    Some(l) => line_height(l, s.font_size, root),
                    None => Some(1.2),
                };
                let Some(lh) = lh else { return false };
                // The size was applied in pass 0; check it again for validation.
                if font_size(&f.size, parent.font_size, root).is_none() {
                    return false;
                }
                s.italic = f.italic;
                s.font_weight = f.weight;
                s.line_height = lh;
                s.font_family = f.family;
                true
            }
            None => false,
        },
        ("background" | "background-color", _) => {
            let c = if name == "background" && v.eq_ignore_ascii_case("none") {
                Some(Rgba::TRANSPARENT)
            } else {
                color_or_current(v, s.color)
            };
            set(c, |c| s.background = c)
        }
        ("font-family", _) => set(font_family(v), |f| s.font_family = f),
        ("font-weight", _) => set(font_weight(v, parent.font_weight), |w| s.font_weight = w),
        ("font-style", _) => set(font_style(v), |i| s.italic = i),
        ("line-height", _) => set(line_height(v, s.font_size, root), |l| s.line_height = l),
        ("letter-spacing", _) => {
            let ls = if v.eq_ignore_ascii_case("normal") { Some(0.0) } else { length(v, ctx) };
            set(ls, |l| s.letter_spacing = l.clamp(-100.0, 100.0))
        }
        ("vertical-align", _) => {
            let a = match v.to_ascii_lowercase().as_str() {
                "baseline" => Some(VerticalAlign::Baseline),
                "super" => Some(VerticalAlign::Super),
                "sub" => Some(VerticalAlign::Sub),
                _ => None,
            };
            set(a, |a| s.vertical_align = a)
        }
        ("caret-color", _) => {
            let c = if v.eq_ignore_ascii_case("auto") { Some(None) } else { color_or_current(v, s.color).map(Some) };
            set(c, |c| s.caret_color = c)
        }
        ("text-decoration" | "text-decoration-line", _) => match decoration(v, name == "text-decoration-line") {
            Some((lines, color)) => {
                let (u, t) = lines.unwrap_or((false, false));
                if name == "text-decoration" || lines.is_some() {
                    s.underline = u;
                    s.line_through = t;
                }
                if name == "text-decoration" {
                    s.decoration_color = color;
                }
                true
            }
            None => false,
        },
        ("text-decoration-color", _) => set(color_or_current(v, s.color), |c| s.decoration_color = Some(c)),
        ("padding", _) => set(sides(v, ctx).filter(|x| x.iter().all(|p| *p >= 0.0)), |x| s.padding = Sides::from(x)),
        ("margin", _) => set(sides(v, ctx), |x| s.margin = Sides::from(x)),
        ("border", _) => set(border_line(v, s.color, ctx), |(w, st, c)| {
            s.border_width = Sides::all(w);
            s.border_style = Sides::all(st);
            s.border_color = Sides::all(c);
        }),
        ("border-top" | "border-right" | "border-bottom" | "border-left", _) => {
            let Some(i) = side_of(name) else { return false };
            set(border_line(v, s.color, ctx), |(w, st, c)| {
                s.border_width.set(i, w);
                s.border_style.set(i, st);
                s.border_color.set(i, c);
            })
        }
        ("border-width", _) => set(four(v, |p| border_width(p, ctx)), |x| s.border_width = Sides::from(x)),
        ("border-style", _) => set(four(v, line_style), |x| s.border_style = Sides::from(x)),
        ("border-color", _) => {
            let current = s.color;
            set(four(v, |p| color_or_current(p, current)), |x| s.border_color = Sides::from(x))
        }
        ("border-radius", _) => {
            let halves = split_top(v, '/');
            let radii: Option<Vec<Vec<f32>>> = halves
                .iter()
                .map(|h| {
                    let r: Option<Vec<f32>> =
                        split_top(h, ' ').into_iter().map(|p| length(p, ctx).filter(|r| *r >= 0.0)).collect();
                    r.filter(|r| (1..=4).contains(&r.len()))
                })
                .collect();
            let first = radii.filter(|_| halves.len() <= 2).and_then(|r| r.first().and_then(|h| h.first().copied()));
            set(first, |r| s.border_radius = r)
        }
        ("max-width", _) => {
            let m = if v.eq_ignore_ascii_case("none") { Some(None) } else { length(v, ctx).map(|l| Some(l.max(0.0))) };
            set(m, |m| s.max_width = m)
        }
        ("display", _) => {
            let k = v.to_ascii_lowercase();
            set(DISPLAY.contains(&k.as_str()).then_some(k == "none"), |h| s.hidden = h)
        }
        ("opacity", _) => {
            let n = match v.strip_suffix('%') {
                Some(p) => number(p).map(|x| x / 100.0),
                None => number(v),
            };
            set(n, |n| s.opacity = n.clamp(0.0, 1.0))
        }
        ("rotate", _) => {
            let degrees = if v.eq_ignore_ascii_case("none") { Some(0.0) } else { angle(v) };
            set(degrees, |d| s.rotate = d)
        }
        ("scale", _) => {
            let factor = match v.strip_suffix('%') {
                _ if v.eq_ignore_ascii_case("none") => Some(1.0),
                Some(p) => number(p).map(|x| x / 100.0),
                None => number(v),
            };
            set(factor, |f| s.scale = f.clamp(-MAX_SCALE, MAX_SCALE))
        }
        ("transition", _) => set(Transition::parse(v), |t| s.transition = Arc::new(t)),
        ("transition-property", _) => set(transition::parse_properties(v), |x| s.transition_mut().properties = x),
        ("transition-duration", _) => set(transition::parse_durations(v), |x| s.transition_mut().durations = x),
        ("transition-timing-function", _) => set(transition::parse_easings(v), |x| s.transition_mut().easings = x),
        ("transition-delay", _) => set(transition::parse_delays(v), |x| s.transition_mut().delays = x),
        ("animation", _) => set(Animation::parse(v), |a| s.animation = Arc::new(a)),
        ("animation-name", _) => set(animation::parse_names(v), |x| s.animation_mut().names = x),
        ("animation-duration", _) => set(transition::parse_durations(v), |x| s.animation_mut().durations = x),
        ("animation-timing-function", _) => set(transition::parse_easings(v), |x| s.animation_mut().easings = x),
        ("animation-delay", _) => set(transition::parse_delays(v), |x| s.animation_mut().delays = x),
        ("animation-iteration-count", _) => set(animation::parse_iterations(v), |x| s.animation_mut().iterations = x),
        ("animation-direction", _) => set(animation::parse_directions(v), |x| s.animation_mut().directions = x),
        ("animation-fill-mode", _) => set(animation::parse_fills(v), |x| s.animation_mut().fills = x),
        (l, _) => match side_of(l) {
            Some(i) if l.starts_with("padding-") => set(length(v, ctx).filter(|p| *p >= 0.0), |x| s.padding.set(i, x)),
            Some(i) if l.starts_with("margin-") => set(length(v, ctx), |x| s.margin.set(i, x)),
            Some(i) if l.ends_with("-width") => set(border_width(v, ctx), |x| s.border_width.set(i, x)),
            Some(i) if l.ends_with("-style") => set(line_style(v), |x| s.border_style.set(i, x)),
            Some(i) if l.ends_with("-color") => set(color_or_current(v, s.color), |x| s.border_color.set(i, x)),
            _ => false,
        },
    }
}

fn set<T>(v: Option<T>, f: impl FnOnce(T)) -> bool {
    match v {
        Some(x) => {
            f(x);
            true
        }
        None => false,
    }
}

/// Whether `value` (without `var()`) is valid for `name`, checked as the cascade would apply
/// it. `Err` says why not.
pub fn validate(name: &str, value: &str) -> Result<(), String> {
    let parent = ComputedStyle::initial();
    let mut s = ComputedStyle::initial();
    let ok = (0..3).filter(|p| in_pass(name, *p)).all(|p| apply(&mut s, &parent, name, value, 16.0, p));
    if ok {
        Ok(())
    } else {
        let syntax = get(name).map_or("", |p| p.syntax);
        Err(format!("`{value}` is not a valid `{name}` (accepted: {syntax})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_longhand_is_a_property_and_copyable() {
        for p in PROPERTIES {
            for l in p.longhands {
                assert!(get(l).is_some_and(|x| x.longhands.is_empty()), "{} → {l}", p.name);
            }
        }
        // Copying every longhand from a changed style changes the target (no longhand is
        // silently forgotten by `inherit`).
        let mut from = ComputedStyle::initial();
        for p in PROPERTIES.iter().filter(|p| p.longhands.is_empty()) {
            let v = match p.name {
                "font-style" => "italic",
                n if n.ends_with("color") => "#123456",
                n if n.ends_with("style") => "dashed",
                "font-family" => "x",
                "font-weight" => "900",
                "line-height" => "3",
                "text-decoration-line" => "underline",
                "display" => "none",
                "opacity" => "0.5",
                "vertical-align" => "super",
                "transition-property" => "none",
                "transition-duration" | "transition-delay" | "animation-duration" | "animation-delay" => "7s",
                "transition-timing-function" | "animation-timing-function" => "linear",
                "rotate" => "7deg",
                "scale" => "7",
                "animation-name" => "seven",
                "animation-iteration-count" => "infinite",
                "animation-direction" => "reverse",
                "animation-fill-mode" => "both",
                _ => "7px",
            };
            for pass in 0..3 {
                assert!(apply(&mut from, &ComputedStyle::initial(), p.name, v, 16.0, pass), "{} = {v}", p.name);
            }
        }
        for p in PROPERTIES.iter().filter(|p| p.longhands.is_empty()) {
            let mut to = ComputedStyle::initial();
            for pass in 0..3 {
                reset(&mut to, &from, p.name, Keyword::Inherit, pass);
            }
            assert_ne!(to, ComputedStyle::initial(), "inherit of {} copied nothing", p.name);
        }
    }

    #[test]
    #[allow(clippy::too_many_lines, reason = "a table: one row per case")]
    fn values_are_validated() {
        for (name, ok) in [
            ("padding", "1px 2em calc(1rem + 1px)"),
            ("border", "1px solid red"),
            ("border-left", "dashed currentColor 0.2em"),
            ("font", "italic bold 16px/1.5 \"Liberation Sans\", sans-serif"),
            ("font", "12px / 2 monospace"),
            ("text-decoration", "underline line-through wavy red"),
            ("border-radius", "4px 8px / 2px"),
            ("display", "block"),
            ("color", "inherit"),
            ("opacity", "40%"),
            ("letter-spacing", "0.05em"),
            ("caret-color", "auto"),
            ("background", "none"),
            ("transition", "none"),
            ("transition", "color 0.1s ease-in-out, background 120ms cubic-bezier(0.2, 0, 0, 1.4) 20ms"),
            ("transition", "calc(100ms * 2)"),
            ("transition-property", "border-color, WIDTH"),
            ("transition-duration", "0s, 10s"),
            ("transition-delay", "-100ms"),
            ("transition", "color 1s steps(3)"),
            ("transition", "rotate 200ms, scale 1s step-end"),
            ("rotate", "45deg"),
            ("rotate", "-0.25turn"),
            ("rotate", "calc(1turn / 8)"),
            ("rotate", "none"),
            ("scale", "1.5"),
            ("scale", "50%"),
            ("scale", "none"),
            ("animation", "none"),
            ("animation", "spin 1s linear infinite"),
            ("animation", "pulse 800ms ease-in-out -200ms 3 alternate both, \"glow\" 2s steps(4, jump-none)"),
            ("animation", "infinite 1s reverse forwards spin"),
            ("animation", "ease ease"),
            ("animation", "none, 1s spin"),
            ("animation-name", "spin, none, 'two words'"),
            ("animation-duration", "1s, 0s"),
            ("animation-timing-function", "steps(8), step-start, cubic-bezier(0, 1, 1, 0)"),
            ("animation-delay", "-1s"),
            ("animation-iteration-count", "infinite, 2.5, 0"),
            ("animation-direction", "alternate-reverse, normal"),
            ("animation-fill-mode", "backwards"),
        ] {
            assert_eq!(validate(name, ok), Ok(()), "{name}: {ok}");
        }
        for (name, bad) in [
            ("padding", "-1px"),
            ("padding", "10%"),
            ("border", "1px solid red blue"),
            ("font", "bold"),
            ("font", "16px"),
            ("text-decoration", "none underline"),
            ("text-decoration-line", "underline red"),
            ("display", "sideways"),
            ("color", "nope"),
            ("max-width", "50%"),
            ("background", "url(x.png) red"),
            ("border-radius", "1px 2px 3px 4px 5px"),
            ("font-size", "-2px"),
            ("transition", "padding 1s"),
            ("transition", "color none"),
            ("transition", "none, color 1s"),
            ("transition", "color 1s 1s 1s"),
            ("transition", "color 0"),
            ("transition", "color 1s steps(0)"),
            ("transition", "color 1s steps(1, jump-none)"),
            ("transition", "color 1s steps(2.5)"),
            ("transition", "color 1s steps(2, sideways)"),
            ("transition-property", "color, none"),
            ("transition-duration", "-1s"),
            ("transition-duration", "10.1s"),
            ("transition-duration", "1e30s"),
            ("transition-duration", "NaNs"),
            ("transition-duration", "calc(1s / 0)"),
            ("transition-duration", "5px"),
            ("transition-delay", "-11s"),
            ("transition-timing-function", "cubic-bezier(2, 0, 0, 1)"),
            ("transition-timing-function", "cubic-bezier(0, 0, 1)"),
            ("transition-timing-function", "cubic-bezier(0, 1e9, 1, 1)"),
            ("color", "1s"),
            ("padding", "1ms"),
            ("padding", "1deg"),
            ("rotate", "45"),
            ("rotate", "0"),
            ("rotate", "x 45deg"),
            ("rotate", "45px"),
            ("scale", "1 2"),
            ("scale", "1px"),
            ("animation", "spin 1s 1s 1s"),
            ("animation", "spin pulse"),
            ("animation", "spin 1s paused"),
            ("animation", "spin -1s"),
            ("animation", "spin 11s"),
            ("animation", "spin 1s -2"),
            ("animation", "spin 1s 1001"),
            ("animation", "1spin"),
            ("animation-name", "inherit, spin"),
            ("animation-name", "2x"),
            ("animation-name", "\"\""),
            ("animation-iteration-count", "-1"),
            ("animation-iteration-count", "forever"),
            ("animation-direction", "backwards"),
            ("animation-fill-mode", "alternate"),
            ("animation-duration", "-1s"),
        ] {
            assert!(validate(name, bad).is_err(), "{name}: {bad}");
        }
    }
}
