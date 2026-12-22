//! CSS values: colours, lengths, numbers, times and angles (with `calc()`, `min()`, `max()`,
//! `clamp()`), `var()` substitution. Every parser returns `None` for what it doesn't understand; the
//! cascade then treats the declaration as invalid (see `props`).

use std::collections::BTreeMap;

use serde::{Serialize, Serializer};

/// A colour, 8 bits per channel, alpha not premultiplied. Serialized as `#rrggbb(aa)`, what a
/// theme author writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgba {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Opacity: 255 is opaque.
    pub a: u8,
}

impl Serialize for Rgba {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.hex())
    }
}

impl Rgba {
    /// Nothing shows.
    pub const TRANSPARENT: Rgba = Rgba { r: 0, g: 0, b: 0, a: 0 };
    /// Opaque black.
    pub const BLACK: Rgba = Rgba { r: 0, g: 0, b: 0, a: 255 };

    /// An opaque colour.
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

    /// This colour with its alpha multiplied by `f` (0 to 1).
    pub fn fade(self, f: f32) -> Rgba {
        Rgba { a: clamp_u8(f32::from(self.a) * f.clamp(0.0, 1.0)), ..self }
    }

    /// The colour on the way from this one to `to`, at `progress` (0 to 1; past either, it goes
    /// on as far as colours go).
    pub fn toward(self, to: Rgba, progress: f32) -> Rgba {
        blend(self, 1.0 - progress, to, progress)
    }
}

/// The named colours of CSS Color 4 (a public specification), plus `transparent`.
const NAMED: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff),
    ("antiquewhite", 0xfaebd7),
    ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc),
    ("bisque", 0xffe4c4),
    ("black", 0x000000),
    ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2),
    ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e),
    ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed),
    ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c),
    ("cyan", 0x00ffff),
    ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b),
    ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xa9a9a9),
    ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00),
    ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a),
    ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b),
    ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1),
    ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222),
    ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff),
    ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700),
    ("goldenrod", 0xdaa520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xadff2f),
    ("grey", 0x808080),
    ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4),
    ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082),
    ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa),
    ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd),
    ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3),
    ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3),
    ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0),
    ("lime", 0x00ff00),
    ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6),
    ("magenta", 0xff00ff),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd),
    ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db),
    ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead),
    ("navy", 0x000080),
    ("oldlace", 0xfdf5e6),
    ("olive", 0x808000),
    ("olivedrab", 0x6b8e23),
    ("orange", 0xffa500),
    ("orangered", 0xff4500),
    ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa),
    ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee),
    ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9),
    ("peru", 0xcd853f),
    ("pink", 0xffc0cb),
    ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f),
    ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460),
    ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d),
    ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb),
    ("slateblue", 0x6a5acd),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c),
    ("teal", 0x008080),
    ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347),
    ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee),
    ("wheat", 0xf5deb3),
    ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5),
    ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];

fn named(name: &str) -> Option<Rgba> {
    if name == "transparent" {
        return Some(Rgba::TRANSPARENT);
    }
    let i = NAMED.binary_search_by(|(n, _)| (*n).cmp(name)).ok()?;
    let (_, v) = NAMED.get(i)?;
    let [_, r, g, b] = v.to_be_bytes();
    Some(Rgba::rgb(r, g, b))
}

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

fn finite(s: &str) -> Option<f32> {
    s.trim().parse::<f32>().ok().filter(|x| x.is_finite())
}

/// A channel: `128` or `50%` (of 255).
fn channel(s: &str) -> Option<u8> {
    match s.strip_suffix('%') {
        Some(p) => Some(clamp_u8(finite(p)? * 2.55)),
        None => Some(clamp_u8(finite(s)?)),
    }
}

/// Alpha: `0.5` or `50%`.
fn alpha(s: &str) -> Option<u8> {
    match s.strip_suffix('%') {
        Some(p) => Some(clamp_u8(finite(p)? * 2.55)),
        None => Some(clamp_u8(finite(s)? * 255.0)),
    }
}

/// A hue: `120`, `120deg`, `0.5turn`, `3rad`.
fn hue(s: &str) -> Option<f32> {
    if let Some(n) = s.strip_suffix("deg") {
        return finite(n);
    }
    if let Some(n) = s.strip_suffix("turn") {
        return finite(n).map(|t| t * 360.0);
    }
    if let Some(n) = s.strip_suffix("grad") {
        return finite(n).map(|g| g * 0.9);
    }
    if let Some(n) = s.strip_suffix("rad") {
        return finite(n).map(f32::to_degrees);
    }
    finite(s)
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

/// Split `v` at top-level occurrences of `sep` (outside parentheses and quotes). Whitespace
/// as a separator also splits runs of whitespace; empty pieces are dropped.
pub fn split_top(v: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut start = 0usize;
    for (i, c) in v.char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        let at_sep = if sep == ' ' { c.is_whitespace() } else { c == sep };
        match c {
            '"' | '\'' => quote = Some(c),
            '(' => depth = depth.saturating_add(1),
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 && at_sep => {
                if let Some(piece) = v.get(start..i) {
                    out.push(piece.trim());
                }
                start = i.saturating_add(c.len_utf8());
            }
            _ => {}
        }
    }
    if let Some(piece) = v.get(start..) {
        out.push(piece.trim());
    }
    out.retain(|p| !p.is_empty());
    out
}

/// `color-mix(in srgb, A [p%], B [q%])`.
fn color_mix(inner: &str) -> Option<Rgba> {
    let parts = split_top(inner, ',');
    let [space, a, b] = parts.as_slice() else { return None };
    if !space.split_whitespace().eq(["in", "srgb"]) {
        return None;
    }
    let side = |s: &str| -> Option<(Rgba, Option<f32>)> {
        let words = split_top(s, ' ');
        match words.as_slice() {
            [c] => Some((parse_color(c)?, None)),
            [c, p] | [p, c] if p.ends_with('%') => {
                let pct = finite(p.strip_suffix('%')?)?;
                (0.0..=100.0).contains(&pct).then_some(())?;
                Some((parse_color(c)?, Some(pct / 100.0)))
            }
            _ => None,
        }
    };
    let (ca, pa) = side(a)?;
    let (cb, pb) = side(b)?;
    let (pa, pb) = match (pa, pb) {
        (None, None) => (0.5, 0.5),
        (Some(p), None) => (p, 1.0 - p),
        (None, Some(q)) => (1.0 - q, q),
        (Some(p), Some(q)) => (p, q),
    };
    let sum = pa + pb;
    if sum <= 0.0 {
        return None;
    }
    // Percentages summing under 100% make the result transparent by as much.
    Some(blend(ca, pa / sum, cb, pb / sum).fade(sum))
}

/// `wa` of `a` and `wb` of `b` (which add up to 1), interpolated with premultiplied alpha as
/// CSS does.
fn blend(a: Rgba, wa: f32, b: Rgba, wb: f32) -> Rgba {
    let (wa, wb) = (wa * f32::from(a.a) / 255.0, wb * f32::from(b.a) / 255.0);
    let alpha = wa + wb;
    let ch = |x: u8, y: u8| if alpha <= 0.0 { 0 } else { clamp_u8((f32::from(x) * wa + f32::from(y) * wb) / alpha) };
    Rgba { r: ch(a.r, b.r), g: ch(a.g, b.g), b: ch(a.b, b.b), a: clamp_u8(alpha * 255.0) }
}

/// `#abc`, `#aabbcc(dd)`, `rgb()`/`rgba()`, `hsl()`/`hsla()`, `color-mix(in srgb, …)`, a
/// named colour, `transparent`. `currentColor` is handled by the cascade (it needs the
/// element's colour).
pub fn parse_color(v: &str) -> Option<Rgba> {
    let v = v.trim();
    if let Some(h) = v.strip_prefix('#') {
        return parse_hex(h);
    }
    let lower = v.to_ascii_lowercase();
    if let Some((name, rest)) = lower.split_once('(') {
        let inner = rest.strip_suffix(')')?;
        let name = name.trim();
        if name == "color-mix" {
            return color_mix(inner);
        }
        let a = args(inner);
        if a.len() > 4 {
            return None;
        }
        let get_alpha = || a.get(3).map_or(Some(255), |x| alpha(x));
        return match name {
            "rgb" | "rgba" => {
                Some(Rgba { r: channel(a.first()?)?, g: channel(a.get(1)?)?, b: channel(a.get(2)?)?, a: get_alpha()? })
            }
            "hsl" | "hsla" => {
                let h = hue(a.first()?)?;
                let s = finite(a.get(1)?.strip_suffix('%')?)?;
                let l = finite(a.get(2)?.strip_suffix('%')?)?;
                let (r, g, b) = hsl_to_rgb(h, s / 100.0, l / 100.0);
                Some(Rgba { r: clamp_u8(r * 255.0), g: clamp_u8(g * 255.0), b: clamp_u8(b * 255.0), a: get_alpha()? })
            }
            _ => None,
        };
    }
    named(&lower)
}

/// What relative lengths resolve against, for one property.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ctx {
    /// `1em` in pixels.
    pub em: f32,
    /// `1rem` in pixels.
    pub rem: f32,
    /// What `100%` is, in pixels; `None` where percentages are not accepted.
    pub pct: Option<f32>,
}

/// A value of `calc()`: a plain number, a length in pixels, a time in seconds, an angle in
/// degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Num {
    Number(f32),
    Px(f32),
    Seconds(f32),
    Degrees(f32),
}

/// Most nested parentheses or functions in one value.
const MAX_CALC_DEPTH: usize = 16;
/// Most terms in one value.
const MAX_CALC_TERMS: usize = 64;

struct Calc<'a> {
    s: &'a [u8],
    i: usize,
    ctx: Ctx,
    terms: usize,
}

impl Calc<'_> {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i = self.i.saturating_add(1);
        }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.peek() == Some(c) {
            self.i = self.i.saturating_add(1);
            true
        } else {
            false
        }
    }

    fn sum(&mut self, depth: usize) -> Option<Num> {
        let mut acc = self.product(depth)?;
        loop {
            self.ws();
            let op = match self.peek() {
                Some(b'+') => 1.0,
                Some(b'-') => -1.0,
                _ => return Some(acc),
            };
            self.i = self.i.saturating_add(1);
            let rhs = self.product(depth)?;
            acc = match (acc, rhs) {
                (Num::Number(a), Num::Number(b)) => Num::Number(a + op * b),
                (Num::Px(a), Num::Px(b)) => Num::Px(a + op * b),
                (Num::Seconds(a), Num::Seconds(b)) => Num::Seconds(a + op * b),
                (Num::Degrees(a), Num::Degrees(b)) => Num::Degrees(a + op * b),
                // `0` is also a length.
                (Num::Px(a), Num::Number(b)) | (Num::Number(b), Num::Px(a)) if b == 0.0 => Num::Px(a),
                _ => return None,
            };
        }
    }

    fn product(&mut self, depth: usize) -> Option<Num> {
        let mut acc = self.atom(depth)?;
        loop {
            self.ws();
            let mul = match self.peek() {
                Some(b'*') => true,
                Some(b'/') => false,
                _ => return Some(acc),
            };
            self.i = self.i.saturating_add(1);
            let rhs = self.atom(depth)?;
            acc = match (acc, rhs, mul) {
                (Num::Number(a), Num::Number(b), true) => Num::Number(a * b),
                (Num::Px(a), Num::Number(b), true) | (Num::Number(b), Num::Px(a), true) => Num::Px(a * b),
                (Num::Seconds(a), Num::Number(b), true) | (Num::Number(b), Num::Seconds(a), true) => {
                    Num::Seconds(a * b)
                }
                (Num::Degrees(a), Num::Number(b), true) | (Num::Number(b), Num::Degrees(a), true) => {
                    Num::Degrees(a * b)
                }
                (Num::Number(a), Num::Number(b), false) if b != 0.0 => Num::Number(a / b),
                (Num::Px(a), Num::Number(b), false) if b != 0.0 => Num::Px(a / b),
                (Num::Seconds(a), Num::Number(b), false) if b != 0.0 => Num::Seconds(a / b),
                (Num::Degrees(a), Num::Number(b), false) if b != 0.0 => Num::Degrees(a / b),
                _ => return None,
            };
        }
    }

    fn atom(&mut self, depth: usize) -> Option<Num> {
        self.terms = self.terms.saturating_add(1);
        if depth >= MAX_CALC_DEPTH || self.terms > MAX_CALC_TERMS {
            return None;
        }
        self.ws();
        if self.eat(b'(') {
            let v = self.sum(depth.saturating_add(1))?;
            return self.eat(b')').then_some(v);
        }
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic() || c == b'-') {
            self.i = self.i.saturating_add(1);
        }
        let word = std::str::from_utf8(self.s.get(start..self.i)?).ok()?.to_ascii_lowercase();
        if !word.is_empty() && word != "-" && self.eat(b'(') {
            return self.function(&word, depth.saturating_add(1));
        }
        self.i = start;
        self.number()
    }

    fn function(&mut self, name: &str, depth: usize) -> Option<Num> {
        let mut list = vec![self.sum(depth)?];
        while self.eat(b',') {
            list.push(self.sum(depth)?);
        }
        if !self.eat(b')') {
            return None;
        }
        let val = |n: &Num| match n {
            Num::Number(x) | Num::Px(x) | Num::Seconds(x) | Num::Degrees(x) => *x,
        };
        let wrap = |kind: &Num, x: f32| match kind {
            Num::Number(_) => Num::Number(x),
            Num::Px(_) => Num::Px(x),
            Num::Seconds(_) => Num::Seconds(x),
            Num::Degrees(_) => Num::Degrees(x),
        };
        let first = *list.first()?;
        let same_kind = |n: &Num| std::mem::discriminant(n) == std::mem::discriminant(&first);
        if !list.iter().all(same_kind) {
            return None;
        }
        match (name, list.as_slice()) {
            ("calc", [one]) => Some(*one),
            ("min", l) => Some(wrap(&first, l.iter().map(val).fold(f32::INFINITY, f32::min))),
            ("max", l) => Some(wrap(&first, l.iter().map(val).fold(f32::NEG_INFINITY, f32::max))),
            ("clamp", [lo, mid, hi]) => Some(wrap(&first, val(mid).min(val(hi)).max(val(lo)))),
            _ => None,
        }
    }

    /// A number with an optional unit.
    fn number(&mut self) -> Option<Num> {
        self.ws();
        let start = self.i;
        if matches!(self.peek(), Some(b'+' | b'-')) {
            self.i = self.i.saturating_add(1);
        }
        while self.peek().is_some_and(|c| c.is_ascii_digit() || c == b'.') {
            self.i = self.i.saturating_add(1);
        }
        // An exponent (`1e3`), but not the start of `em`.
        if matches!(self.peek(), Some(b'e' | b'E'))
            && self.s.get(self.i.saturating_add(1)).is_some_and(|c| c.is_ascii_digit() || *c == b'-' || *c == b'+')
            && !self.s.get(self.i.saturating_add(1)..).is_some_and(|r| r.starts_with(b"m"))
        {
            self.i = self.i.saturating_add(2);
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.i = self.i.saturating_add(1);
            }
        }
        let n = finite(std::str::from_utf8(self.s.get(start..self.i)?).ok()?)?;
        let ustart = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic() || c == b'%') {
            self.i = self.i.saturating_add(1);
        }
        let unit = std::str::from_utf8(self.s.get(ustart..self.i)?).ok()?.to_ascii_lowercase();
        let px = |f: f32| Some(Num::Px(n * f));
        match unit.as_str() {
            "" => Some(Num::Number(n)),
            "px" => px(1.0),
            "em" => px(self.ctx.em),
            "rem" => px(self.ctx.rem),
            "%" => px(self.ctx.pct? / 100.0),
            "pt" => px(4.0 / 3.0),
            "pc" => px(16.0),
            "in" => px(96.0),
            "cm" => px(96.0 / 2.54),
            "mm" => px(96.0 / 25.4),
            "q" => px(96.0 / 101.6),
            "s" => Some(Num::Seconds(n)),
            "ms" => Some(Num::Seconds(n / 1000.0)),
            "deg" => Some(Num::Degrees(n)),
            "turn" => Some(Num::Degrees(n * 360.0)),
            "rad" => Some(Num::Degrees(n.to_degrees())),
            "grad" => Some(Num::Degrees(n * 0.9)),
            _ => None,
        }
    }
}

fn eval(v: &str, ctx: Ctx) -> Option<Num> {
    let mut c = Calc { s: v.trim().as_bytes(), i: 0, ctx, terms: 0 };
    // One term at the top level: operators only inside `calc()` and friends.
    let n = c.atom(0)?;
    c.ws();
    (c.i == c.s.len()).then_some(n)
}

/// Keep results in a range painters can use.
fn sane(v: f32) -> f32 {
    if v.is_finite() { v.clamp(-10_000.0, 10_000.0) } else { 0.0 }
}

/// A length in pixels: `12px`, `1.5em`, `2rem`, `50%` (where `ctx` accepts it), `0`,
/// `calc(1em + 2px)`, `min()`, `max()`, `clamp()`.
pub fn length(v: &str, ctx: Ctx) -> Option<f32> {
    match eval(v, ctx)? {
        Num::Px(px) => Some(sane(px)),
        Num::Number(0.0) => Some(0.0),
        Num::Number(_) | Num::Seconds(_) | Num::Degrees(_) => None,
    }
}

/// A plain number: `1.5`, `calc(3 / 2)`.
pub fn number(v: &str) -> Option<f32> {
    match eval(v, Ctx { em: 0.0, rem: 0.0, pct: None })? {
        Num::Number(n) => Some(sane(n)),
        Num::Px(_) | Num::Seconds(_) | Num::Degrees(_) => None,
    }
}

/// A time in seconds: `120ms`, `0.12s`, `calc(100ms * 2)`. A number alone, even 0, is not one.
pub fn time(v: &str) -> Option<f32> {
    match eval(v, Ctx { em: 0.0, rem: 0.0, pct: None })? {
        Num::Seconds(s) => Some(sane(s)),
        Num::Number(_) | Num::Px(_) | Num::Degrees(_) => None,
    }
}

/// An angle in degrees: `90deg`, `0.25turn`, `1.5rad`, `100grad`, `calc(1turn / 8)`. A number
/// alone, even 0, is not one.
pub fn angle(v: &str) -> Option<f32> {
    match eval(v, Ctx { em: 0.0, rem: 0.0, pct: None })? {
        Num::Degrees(d) => Some(sane(d)),
        Num::Number(_) | Num::Px(_) | Num::Seconds(_) => None,
    }
}

/// A number or a length (`line-height`).
pub fn number_or_length(v: &str, ctx: Ctx) -> Option<Result<f32, f32>> {
    match eval(v, ctx)? {
        Num::Number(n) => Some(Ok(sane(n))),
        Num::Px(px) => Some(Err(sane(px))),
        Num::Seconds(_) | Num::Degrees(_) => None,
    }
}

/// 1 to 4 lengths, as CSS: top, right, bottom, left.
pub fn sides(v: &str, ctx: Ctx) -> Option<[f32; 4]> {
    four(v, |p| length(p, ctx))
}

/// 1 to 4 values, as CSS: top, right, bottom, left.
pub(crate) fn four<T: Copy>(v: &str, one: impl Fn(&str) -> Option<T>) -> Option<[T; 4]> {
    let parts: Vec<T> = split_top(v, ' ').into_iter().map(one).collect::<Option<Vec<_>>>()?;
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

    const CTX: Ctx = Ctx { em: 10.0, rem: 16.0, pct: None };

    #[test]
    fn colors() {
        assert_eq!(parse_color("#fff"), Some(Rgba::rgb(255, 255, 255)));
        assert_eq!(parse_color("#11223380"), Some(Rgba { r: 0x11, g: 0x22, b: 0x33, a: 0x80 }));
        assert_eq!(parse_color("rgb(10, 20, 30)"), Some(Rgba::rgb(10, 20, 30)));
        assert_eq!(parse_color("rgba(10 20 30 / 50%)"), Some(Rgba { r: 10, g: 20, b: 30, a: 128 }));
        assert_eq!(parse_color("hsl(120, 100%, 25%)"), Some(Rgba::rgb(0, 128, 0)));
        assert_eq!(parse_color("hsl(0.5turn 100% 50%)"), Some(Rgba::rgb(0, 255, 255)));
        assert_eq!(parse_color("Teal"), Some(Rgba::rgb(0, 128, 128)));
        assert_eq!(parse_color("rebeccapurple"), Some(Rgba::rgb(0x66, 0x33, 0x99)));
        for junk in ["#ggg", "#12345", "rgb(", "rgb(1,2)", "hsl(a,b,c)", "nope", "", "rgb(1,2,3,4,5)", "rgb(1e40,2,3)"]
        {
            assert_eq!(parse_color(junk), None, "{junk}");
        }
    }

    #[test]
    fn the_named_colours_are_sorted_for_the_binary_search() {
        assert!(NAMED.windows(2).all(|w| matches!(w, [a, b] if a.0 < b.0)));
        assert_eq!(NAMED.len(), 148);
    }

    #[test]
    fn color_mix_follows_css() {
        let mix = |s: &str| parse_color(s).map(|c| c.hex());
        assert_eq!(mix("color-mix(in srgb, #000, #fff)").as_deref(), Some("#808080"));
        assert_eq!(mix("color-mix(in srgb, red 25%, blue)").as_deref(), Some("#4000bf"));
        // Mixing with transparent keeps the hue and lowers the alpha.
        assert_eq!(mix("color-mix(in srgb, #2f6f5e 25%, transparent)").as_deref(), Some("#2f6f5e40"));
        // Percentages under 100% in all: the rest is transparent.
        assert_eq!(mix("color-mix(in srgb, red 20%, red 30%)").as_deref(), Some("#ff000080"));
        assert_eq!(mix("color-mix(in oklab, red, blue)"), None);
        assert_eq!(mix("color-mix(in srgb, red 120%, blue)"), None);
        assert_eq!(mix("color-mix(in srgb, rgb(255 0 0), hsl(240 100% 50%) 50%)").as_deref(), Some("#800080"));
    }

    #[test]
    fn lengths_and_calc() {
        assert_eq!(length("1.5em", CTX), Some(15.0));
        assert_eq!(length("2rem", CTX), Some(32.0));
        assert_eq!(length("12pt", CTX), Some(16.0));
        assert_eq!(length("0", CTX), Some(0.0));
        assert_eq!(length("abc", CTX), None);
        assert_eq!(length("12", CTX), None);
        assert_eq!(length("50%", CTX), None);
        assert_eq!(length("50%", Ctx { pct: Some(20.0), ..CTX }), Some(10.0));
        assert_eq!(length("calc(1em + 2px)", CTX), Some(12.0));
        assert_eq!(length("calc((1em + 2px) * 2 - 4px / 2)", CTX), Some(22.0));
        assert_eq!(length("calc(2 * -1rem)", CTX), Some(-32.0));
        assert_eq!(length("min(1em, 4px, calc(1rem))", CTX), Some(4.0));
        assert_eq!(length("clamp(10px, 3em, 20px)", CTX), Some(20.0));
        assert_eq!(length("1px + 2px", CTX), None);
        assert_eq!(length("calc(1px * 2px)", CTX), None);
        assert_eq!(length("calc(1px + 2)", CTX), None);
        assert_eq!(length("calc(1px / 0)", CTX), None);
        assert_eq!(length("calc(1px", CTX), None);
        assert_eq!(number("calc(3 / 2)"), Some(1.5));
        assert_eq!(angle("90deg"), Some(90.0));
        assert_eq!(angle("-0.25turn"), Some(-90.0));
        assert_eq!(angle("100grad"), Some(90.0));
        assert!(angle("3.14159rad").is_some_and(|d| (d - 180.0).abs() < 0.01));
        assert_eq!(angle("calc(1turn / 8 + 5deg)"), Some(50.0));
        assert_eq!(angle("0"), None);
        assert_eq!(angle("90"), None);
        assert_eq!(length("90deg", CTX), None);
        assert_eq!(angle("calc(90deg + 1s)"), None);
        assert_eq!(number("1e1"), Some(10.0));
        assert_eq!(sides("1px calc(1em + 1px)", CTX), Some([1.0, 11.0, 1.0, 11.0]));
        assert_eq!(sides("1px 2px 3px 4px 5px", CTX), None);
        let deep = format!("{}1px{}", "calc(".repeat(40), ")".repeat(40));
        assert_eq!(length(&deep, CTX), None);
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
