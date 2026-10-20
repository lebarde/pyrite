//! CSS values: colours, lengths, `var()` substitution. Every parser returns `None` for what it
//! doesn't understand; the cascade then ignores the declaration.

use std::collections::BTreeMap;

use serde::Serialize;

/// The properties of the subset (custom `--*` properties are always accepted).
pub const PROPERTIES: &[&str] = &[
    "color",
    "background",
    "background-color",
    "font-family",
    "font-size",
    "font-weight",
    "font-style",
    "text-decoration",
    "text-decoration-line",
    "line-height",
    "padding",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "margin",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
    "border",
    "border-top",
    "border-right",
    "border-bottom",
    "border-left",
    "border-width",
    "border-color",
    "border-radius",
    "max-width",
    "display",
    "opacity",
];

pub fn is_known_property(name: &str) -> bool {
    PROPERTIES.contains(&name)
}

/// A colour, 8 bits per channel, alpha not premultiplied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Rgba = Rgba { r: 0, g: 0, b: 0, a: 0 };
    pub const BLACK: Rgba = Rgba { r: 0, g: 0, b: 0, a: 255 };

    pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba { r, g, b, a: 255 }
    }

    /// `#rrggbb` or `#rrggbbaa`.
    pub fn hex(&self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }
}

const NAMED: &[(&str, Rgba)] = &[
    ("black", Rgba::rgb(0, 0, 0)),
    ("white", Rgba::rgb(255, 255, 255)),
    ("red", Rgba::rgb(255, 0, 0)),
    ("green", Rgba::rgb(0, 128, 0)),
    ("blue", Rgba::rgb(0, 0, 255)),
    ("yellow", Rgba::rgb(255, 255, 0)),
    ("orange", Rgba::rgb(255, 165, 0)),
    ("purple", Rgba::rgb(128, 0, 128)),
    ("gray", Rgba::rgb(128, 128, 128)),
    ("grey", Rgba::rgb(128, 128, 128)),
    ("silver", Rgba::rgb(192, 192, 192)),
    ("maroon", Rgba::rgb(128, 0, 0)),
    ("olive", Rgba::rgb(128, 128, 0)),
    ("lime", Rgba::rgb(0, 255, 0)),
    ("aqua", Rgba::rgb(0, 255, 255)),
    ("cyan", Rgba::rgb(0, 255, 255)),
    ("teal", Rgba::rgb(0, 128, 128)),
    ("navy", Rgba::rgb(0, 0, 128)),
    ("fuchsia", Rgba::rgb(255, 0, 255)),
    ("magenta", Rgba::rgb(255, 0, 255)),
    ("pink", Rgba::rgb(255, 192, 203)),
    ("brown", Rgba::rgb(165, 42, 42)),
    ("gold", Rgba::rgb(255, 215, 0)),
    ("indigo", Rgba::rgb(75, 0, 130)),
    ("violet", Rgba::rgb(238, 130, 238)),
    ("crimson", Rgba::rgb(220, 20, 60)),
    ("coral", Rgba::rgb(255, 127, 80)),
    ("salmon", Rgba::rgb(250, 128, 114)),
    ("tomato", Rgba::rgb(255, 99, 71)),
    ("khaki", Rgba::rgb(240, 230, 140)),
    ("beige", Rgba::rgb(245, 245, 220)),
    ("ivory", Rgba::rgb(255, 255, 240)),
    ("lavender", Rgba::rgb(230, 230, 250)),
    ("tan", Rgba::rgb(210, 180, 140)),
    ("chocolate", Rgba::rgb(210, 105, 30)),
    ("darkgray", Rgba::rgb(169, 169, 169)),
    ("darkgrey", Rgba::rgb(169, 169, 169)),
    ("lightgray", Rgba::rgb(211, 211, 211)),
    ("lightgrey", Rgba::rgb(211, 211, 211)),
    ("dimgray", Rgba::rgb(105, 105, 105)),
    ("whitesmoke", Rgba::rgb(245, 245, 245)),
    ("transparent", Rgba::TRANSPARENT),
];

fn hex_digit(c: char) -> Option<u8> {
    c.to_digit(16).and_then(|d| u8::try_from(d).ok())
}

fn parse_hex(h: &str) -> Option<Rgba> {
    let d: Vec<u8> = h.chars().map(hex_digit).collect::<Option<Vec<u8>>>()?;
    let pair = |i: usize| -> Option<u8> { Some(d.get(i)?.saturating_mul(16).saturating_add(*d.get(i + 1)?)) };
    let single = |i: usize| -> Option<u8> { Some(d.get(i)?.saturating_mul(17)) };
    match d.len() {
        3 => Some(Rgba { r: single(0)?, g: single(1)?, b: single(2)?, a: 255 }),
        4 => Some(Rgba { r: single(0)?, g: single(1)?, b: single(2)?, a: single(3)? }),
        6 => Some(Rgba { r: pair(0)?, g: pair(2)?, b: pair(4)?, a: 255 }),
        8 => Some(Rgba { r: pair(0)?, g: pair(2)?, b: pair(4)?, a: pair(6)? }),
        _ => None,
    }
}

fn clamp_u8(v: f32) -> u8 {
    if v.is_nan() { 0 } else { v.round().clamp(0.0, 255.0) as u8 }
}

/// A channel: `128` or `50%` (of 255).
fn channel(s: &str) -> Option<u8> {
    match s.strip_suffix('%') {
        Some(p) => Some(clamp_u8(p.trim().parse::<f32>().ok()? * 2.55)),
        None => Some(clamp_u8(s.parse::<f32>().ok()?)),
    }
}

/// Alpha: `0.5` or `50%`.
fn alpha(s: &str) -> Option<u8> {
    match s.strip_suffix('%') {
        Some(p) => Some(clamp_u8(p.trim().parse::<f32>().ok()? * 2.55)),
        None => Some(clamp_u8(s.parse::<f32>().ok()? * 255.0)),
    }
}

/// The arguments of `name(a, b, c / d)` or `name(a b c / d)`.
fn args(inner: &str) -> Vec<&str> {
    inner.split([',', ' ', '/']).map(str::trim).filter(|x| !x.is_empty()).collect()
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let h = h.rem_euclid(360.0) / 360.0;
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    if s == 0.0 {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue = |mut t: f32| {
        t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0))
}

/// `#abc`, `#aabbcc(dd)`, `rgb()`/`rgba()`, `hsl()`/`hsla()`, a named colour, `transparent`.
/// `currentColor` is handled by the cascade (it needs the element's colour).
pub fn parse_color(v: &str) -> Option<Rgba> {
    let v = v.trim();
    if let Some(h) = v.strip_prefix('#') {
        return parse_hex(h);
    }
    let lower = v.to_ascii_lowercase();
    if let Some((name, rest)) = lower.split_once('(') {
        let inner = rest.strip_suffix(')')?;
        let a = args(inner);
        let get_alpha = || a.get(3).map_or(Some(255), |x| alpha(x));
        return match name.trim() {
            "rgb" | "rgba" => {
                Some(Rgba { r: channel(a.first()?)?, g: channel(a.get(1)?)?, b: channel(a.get(2)?)?, a: get_alpha()? })
            }
            "hsl" | "hsla" => {
                let h: f32 = a.first()?.trim_end_matches("deg").parse().ok()?;
                let s: f32 = a.get(1)?.strip_suffix('%')?.parse().ok()?;
                let l: f32 = a.get(2)?.strip_suffix('%')?.parse().ok()?;
                let (r, g, b) = hsl_to_rgb(h, s / 100.0, l / 100.0);
                Some(Rgba { r: clamp_u8(r * 255.0), g: clamp_u8(g * 255.0), b: clamp_u8(b * 255.0), a: get_alpha()? })
            }
            _ => None,
        };
    }
    NAMED.iter().find(|(n, _)| *n == lower).map(|(_, c)| *c)
}

/// A length before it is resolved against font sizes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Px(f32),
    Em(f32),
    Rem(f32),
    Percent(f32),
}

impl Length {
    /// In pixels: `em` and `%` against `base`, `rem` against `root`.
    pub fn px(self, base: f32, root: f32) -> f32 {
        let v = match self {
            Length::Px(v) => v,
            Length::Em(v) => v * base,
            Length::Rem(v) => v * root,
            Length::Percent(v) => v / 100.0 * base,
        };
        if v.is_finite() { v.clamp(-10_000.0, 10_000.0) } else { 0.0 }
    }
}

pub fn parse_length(v: &str) -> Option<Length> {
    let v = v.trim().to_ascii_lowercase();
    let num = |s: &str| s.trim().parse::<f32>().ok().filter(|x| x.is_finite());
    if v == "0" {
        return Some(Length::Px(0.0));
    }
    if let Some(n) = v.strip_suffix("rem") {
        return num(n).map(Length::Rem);
    }
    if let Some(n) = v.strip_suffix("em") {
        return num(n).map(Length::Em);
    }
    if let Some(n) = v.strip_suffix("px") {
        return num(n).map(Length::Px);
    }
    if let Some(n) = v.strip_suffix("pt") {
        return num(n).map(|x| Length::Px(x * 4.0 / 3.0));
    }
    if let Some(n) = v.strip_suffix('%') {
        return num(n).map(Length::Percent);
    }
    None
}

/// 1 to 4 lengths, as CSS: top, right, bottom, left.
pub fn parse_sides(v: &str) -> Option<[Length; 4]> {
    let parts: Vec<Length> = v.split_whitespace().map(parse_length).collect::<Option<Vec<_>>>()?;
    match parts.as_slice() {
        [a] => Some([*a, *a, *a, *a]),
        [a, b] => Some([*a, *b, *a, *b]),
        [a, b, c] => Some([*a, *b, *c, *b]),
        [a, b, c, d] => Some([*a, *b, *c, *d]),
        _ => None,
    }
}

const MAX_VAR_DEPTH: usize = 16;
const MAX_VALUE_BYTES: usize = 4096;

/// Replace every `var(--name, fallback)` in `value` with the custom property's value.
/// `None` when a variable is missing without fallback, or the expansion is too deep or long.
pub fn substitute(value: &str, vars: &BTreeMap<String, String>) -> Option<String> {
    substitute_depth(value, vars, 0)
}

fn substitute_depth(value: &str, vars: &BTreeMap<String, String>, depth: usize) -> Option<String> {
    if !value.contains("var(") {
        return Some(value.to_string());
    }
    if depth >= MAX_VAR_DEPTH {
        return None;
    }
    let mut out = String::new();
    let mut rest = value;
    while let Some(at) = rest.find("var(") {
        out.push_str(rest.get(..at)?);
        let after = rest.get(at.saturating_add(4)..)?;
        // The matching `)`.
        let mut depth_p = 1usize;
        let mut end = None;
        for (i, c) in after.char_indices() {
            match c {
                '(' => depth_p = depth_p.saturating_add(1),
                ')' => {
                    depth_p = depth_p.saturating_sub(1);
                    if depth_p == 0 {
                        end = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let end = end?;
        let inner = after.get(..end)?;
        let (name, fallback) = match inner.split_once(',') {
            Some((n, f)) => (n.trim(), Some(f.trim())),
            None => (inner.trim(), None),
        };
        let raw = match vars.get(name).filter(|v| !v.trim().is_empty()) {
            Some(v) => v.as_str(),
            None => fallback?,
        };
        out.push_str(&substitute_depth(raw, vars, depth.saturating_add(1))?);
        if out.len() > MAX_VALUE_BYTES {
            return None;
        }
        rest = after.get(end.saturating_add(1)..)?;
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors() {
        assert_eq!(parse_color("#fff"), Some(Rgba::rgb(255, 255, 255)));
        assert_eq!(parse_color("#11223380"), Some(Rgba { r: 0x11, g: 0x22, b: 0x33, a: 0x80 }));
        assert_eq!(parse_color("rgb(10, 20, 30)"), Some(Rgba::rgb(10, 20, 30)));
        assert_eq!(parse_color("rgba(10 20 30 / 50%)"), Some(Rgba { r: 10, g: 20, b: 30, a: 128 }));
        assert_eq!(parse_color("hsl(120, 100%, 25%)"), Some(Rgba::rgb(0, 128, 0)));
        assert_eq!(parse_color("Teal"), Some(Rgba::rgb(0, 128, 128)));
        for junk in ["#ggg", "#12345", "rgb(", "rgb(1,2)", "hsl(a,b,c)", "nope", "", "rgb(1e40,2,3)"] {
            let _ = parse_color(junk);
        }
        assert_eq!(parse_color("#ggg"), None);
    }

    #[test]
    fn lengths_and_sides() {
        assert_eq!(parse_length("1.5em"), Some(Length::Em(1.5)));
        assert_eq!(parse_length("2rem").map(|l| l.px(10.0, 16.0)), Some(32.0));
        assert_eq!(parse_length("12pt").map(|l| l.px(0.0, 0.0)), Some(16.0));
        assert_eq!(parse_length("abc"), None);
        assert_eq!(parse_sides("1px 2px").map(|s| s[3]), Some(Length::Px(2.0)));
        assert_eq!(parse_sides("1px 2px 3px 4px 5px"), None);
    }

    #[test]
    fn variables() {
        let mut v = BTreeMap::new();
        v.insert("--a".to_string(), "var(--b)".to_string());
        v.insert("--b".to_string(), "#123".to_string());
        v.insert("--loop".to_string(), "var(--loop)".to_string());
        assert_eq!(substitute("1px solid var(--a)", &v).as_deref(), Some("1px solid #123"));
        assert_eq!(substitute("var(--missing, var(--b))", &v).as_deref(), Some("#123"));
        assert_eq!(substitute("var(--missing)", &v), None);
        assert_eq!(substitute("var(--loop)", &v), None);
        assert_eq!(substitute("var(--a", &v), None);
    }
}
