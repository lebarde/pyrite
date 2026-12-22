//! Laying the tree out in boxes, the way TeX does, simplified. If you know Knuth's *TeXbook*,
//! appendix G is this file's ancestor; if you don't, here is all you need.
//!
//! **A box** ([`Bx`]) is the unit of everything: a width, a height above the baseline, a depth
//! below it, and what it holds. A glyph is a box; a fraction is a box holding two boxes and a
//! rule. Boxes sit on a shared baseline, which is why `x²` and `x` line up without anyone asking:
//! a formula is built bottom-up, each node asking its children for boxes and placing them.
//! Everything is in **em**, the font size: the result scales to any size, and the window and the
//! PDF place the same numbers.
//!
//! **Styles** ([`Style`]) are why a fraction's digits get smaller inside a line: D (display, a
//! formula on its own line), T (text, inside a line), S and SS (scripts, and scripts of scripts).
//! A numerator drops a style, a superscript drops one further.
//!
//! **Spacing comes from what things are, not from the source.** Spaces typed in TeX mean nothing:
//! `a+b` and `a + b` are the same. Each atom has a [`Class`] (ordinary, operator, binary,
//! relation, opening, closing, punctuation, inner), and [`gap`] reads the space between two
//! neighbours off a table: nothing around `(`, a medium space around `+`, a thick one around `=`.
//! A negative code means "not in scripts", where room is short. These are Knuth's numbers: 1 is
//! a thin space, 2 a medium one, 3 a thick one, of 3, 4 and 5 eighteenths of an em.
//!
//! **What is simplified:** real TeX reads a math font's own parameters and stretches delimiters
//! from glyph parts. Here [`RULE`], [`XH`] and friends are fixed values that look right with STIX
//! Two Math, and tall delimiters and radical signs are drawn as paths ([`delimiter`], [`radical`]).
//!
//! The source is hostile: [`Ctx`] counts what is placed, and a formula past [`MAX_ITEMS`] is
//! flagged as an error rather than laid out.

use super::node::Class::{Bin, Close, Inner, Open, Ord, Punct, Rel};
use super::node::{Accent, Align, Class, Env, Limits, Node, Style};
use super::parse::parse;
use super::{FONT, Item, MAX_ITEMS, MAX_SOURCE, MathLayout};

/// The math font's face, parsed once.
fn face() -> Option<&'static ttf_parser::Face<'static>> {
    static FACE: std::sync::OnceLock<Option<ttf_parser::Face<'static>>> = std::sync::OnceLock::new();
    FACE.get_or_init(|| ttf_parser::Face::parse(FONT, 0).ok()).as_ref()
}

/// A character's advance, top and bottom (above the baseline, in em; bottom is negative below).
pub(super) fn metrics(c: char) -> (f32, f32, f32) {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CACHE: std::sync::OnceLock<Mutex<HashMap<char, (f32, f32, f32)>>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(m) = cache.lock()
        && let Some(v) = m.get(&c)
    {
        return *v;
    }
    let v = match face() {
        Some(f) => {
            let em = f32::from(f.units_per_em().max(1));
            match f.glyph_index(c) {
                Some(g) => {
                    let adv = f32::from(f.glyph_hor_advance(g).unwrap_or(0)) / em;
                    let (top, bottom) = f
                        .glyph_bounding_box(g)
                        .map_or((0.0, 0.0), |b| (f32::from(b.y_max) / em, f32::from(b.y_min) / em));
                    (adv, top, bottom)
                }
                None if c.is_whitespace() => (0.25, 0.0, 0.0),
                None => (0.5, 0.7, 0.0),
            }
        }
        None => (0.5, 0.7, 0.0),
    };
    if let Ok(mut m) = cache.lock()
        && m.len() < 4096
    {
        m.insert(c, v);
    }
    v
}

// ---------------------------------------------------------------------------------------------
// Layout

const AXIS: f32 = 0.25;
const RULE: f32 = 0.055;
const XH: f32 = 0.45;

/// What a layout keeps count of as it goes.
#[derive(Default)]
struct Ctx {
    /// Things placed so far ([`MAX_ITEMS`]).
    items: usize,
    /// There were too many: the formula is flagged.
    overflow: bool,
    /// Something in it couldn't be understood.
    error: bool,
}

impl Ctx {
    fn take(&mut self, n: usize) -> bool {
        self.items = self.items.saturating_add(n);
        if self.items > MAX_ITEMS {
            self.overflow = true;
        }
        !self.overflow
    }
}

/// A box, TeX's unit: see the module's first page.
#[derive(Clone, Debug, Default)]
struct Bx {
    /// Its width.
    w: f32,
    /// How far it rises above the baseline.
    h: f32,
    /// How far it goes below it.
    d: f32,
    /// What it holds, placed relative to its origin on the baseline.
    items: Vec<Item>,
}

impl Bx {
    fn empty(w: f32) -> Bx {
        Bx { w, ..Bx::default() }
    }

    /// Put `b` with its origin at `(dx, dy)` (y down).
    fn place(&mut self, b: Bx, dx: f32, dy: f32) {
        self.h = self.h.max(b.h - dy);
        self.d = self.d.max(b.d + dy);
        for mut it in b.items {
            it.shift(dx, dy);
            self.items.push(it);
        }
    }

    /// Append `b` on the right, its baseline `dy` lower.
    fn push(&mut self, b: Bx, dy: f32) {
        let (x, w) = (self.w, b.w);
        self.place(b, x, dy);
        self.w += w;
    }

    fn rule(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.h = self.h.max(-y);
        self.d = self.d.max(y + h);
        self.items.push(Item::Rule { x, y, w, h });
    }

    fn path(&mut self, points: Vec<(f32, f32)>, width: f32) {
        for p in &points {
            self.h = self.h.max(-p.1 + width / 2.0);
            self.d = self.d.max(p.1 + width / 2.0);
        }
        self.items.push(Item::Path { points, width });
    }
}

fn glyph(text: &str, size: f32, error: bool, ctx: &mut Ctx) -> Bx {
    if text.is_empty() || !ctx.take(1) {
        return Bx::default();
    }
    let (mut w, mut top, mut bottom) = (0.0f32, 0.0f32, 0.0f32);
    for c in text.chars() {
        let (a, t, b) = metrics(c);
        w += a;
        top = top.max(t);
        bottom = bottom.min(b);
    }
    Bx {
        w: w * size,
        h: top * size,
        d: -bottom * size,
        items: vec![Item::Glyph { x: 0.0, y: 0.0, size, text: text.to_string(), error }],
    }
}

/// TeX's spacing between atoms, in mu (negative: only in display and text styles).
const SPACING: [[i8; 8]; 8] = [
    [0, 1, -2, -3, 0, 0, 0, -1],
    [1, 1, 0, -3, 0, 0, 0, -1],
    [-2, -2, 0, 0, -2, 0, 0, -2],
    [-3, -3, 0, 0, -3, 0, 0, -3],
    [0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, -2, -3, 0, 0, 0, -1],
    [-1, -1, 0, -1, -1, -1, -1, -1],
    [-1, 1, -2, -3, -1, 0, -1, -1],
];

/// The space between two neighbours, in em, from their classes.
fn gap(l: Class, r: Class, style: Style) -> f32 {
    let code = SPACING.get(l.index()).and_then(|row| row.get(r.index())).copied().unwrap_or(0);
    if code < 0 && style.tight() {
        return 0.0;
    }
    let mu = match code.unsigned_abs() {
        1 => 3.0,
        2 => 4.0,
        3 => 5.0,
        _ => 0.0,
    };
    mu / 18.0 * style.size()
}

pub(super) fn class_of(n: &Node) -> Option<Class> {
    Some(match n {
        Node::Sym(_, c) => *c,
        Node::Op { .. } => Class::Op,
        Node::Scripts { base, .. } => class_of(base).unwrap_or(Ord),
        Node::Frac { .. } | Node::Fenced { .. } => Inner,
        Node::Big { class, .. } | Node::Stack { class, .. } => *class,
        Node::Space(_) | Node::SetStyle(_) => return None,
        _ => Ord,
    })
}

enum Entry {
    Atom(Class, Bx),
    Space(f32),
    Middle(Option<char>, Style),
}

/// Lay out a list of nodes side by side, with TeX's spacing. `lead`: the class before the
/// first node (an `aligned` cell after `&` behaves as if something preceded it).
fn layout_list(nodes: &[Node], style: Style, ctx: &mut Ctx, lead: Option<Class>) -> Bx {
    let mut style = style;
    let mut entries: Vec<(Entry, Style)> = Vec::with_capacity(nodes.len());
    for n in nodes {
        if ctx.overflow {
            break;
        }
        match n {
            Node::SetStyle(s) => style = *s,
            Node::Middle(d) => entries.push((Entry::Middle(*d, style), style)),
            Node::Space(w) => entries.push((Entry::Space(w * style.size()), style)),
            _ => {
                let class = class_of(n).unwrap_or(Ord);
                entries.push((Entry::Atom(class, layout_node(n, style, ctx)), style));
            }
        }
    }
    // A binary operator with nothing to operate on is ordinary (`-x`, `(+`, `a+=`).
    let mut prev: Option<Class> = lead;
    let mut last_atom: Option<usize> = None;
    for k in 0..entries.len() {
        let Some((Entry::Atom(class, _), _)) = entries.get(k) else { continue };
        let mut c = *class;
        if c == Bin && matches!(prev, None | Some(Bin | Class::Op | Rel | Open | Punct)) {
            c = Ord;
        }
        if matches!(c, Rel | Close | Punct)
            && let Some(j) = last_atom
            && let Some((Entry::Atom(pc, _), _)) = entries.get_mut(j)
            && *pc == Bin
        {
            *pc = Ord;
        }
        if let Some((Entry::Atom(class, _), _)) = entries.get_mut(k) {
            *class = c;
        }
        prev = Some(c);
        last_atom = Some(k);
    }
    if let Some(j) = last_atom
        && let Some((Entry::Atom(pc, _), _)) = entries.get_mut(j)
        && *pc == Bin
    {
        *pc = Ord;
    }
    // `\middle` is as tall as the rest.
    let (mut h, mut d) = (0.0f32, 0.0f32);
    for (e, _) in &entries {
        if let Entry::Atom(_, b) = e {
            h = h.max(b.h);
            d = d.max(b.d);
        }
    }
    let mut out = Bx::default();
    let mut prev: Option<Class> = lead;
    for (e, st) in entries {
        match e {
            Entry::Space(w) => out.w += w,
            Entry::Atom(class, b) => {
                if let Some(p) = prev {
                    out.w += gap(p, class, st);
                }
                out.push(b, 0.0);
                prev = Some(class);
            }
            Entry::Middle(delim, st) => {
                let b = delimiter(delim, fence_height(h, d, st), st, ctx);
                if prev.is_some() {
                    out.w += gap(Rel, Ord, st) / 2.0;
                }
                out.push(b, 0.0);
                out.w += gap(Rel, Ord, st) / 2.0;
                prev = None;
            }
        }
    }
    out
}

/// The height of delimiters around content `h` above and `d` below the baseline (TeX's rule:
/// 90% of the content, at most 0.5em short).
fn fence_height(h: f32, d: f32, style: Style) -> f32 {
    let a = AXIS * style.size();
    let delta = (h - a).max(d + a).max(0.0);
    (2.0 * delta * 0.901).max(2.0 * delta - 0.5 * style.size())
}

fn has_limits(base: &Node, style: Style) -> bool {
    match base {
        Node::Op { limits, .. } => *limits == Limits::Always || (*limits == Limits::Auto && style == Style::D),
        Node::Accent { kind: Accent::OverBrace | Accent::UnderBrace, .. } => true,
        _ => false,
    }
}

fn is_char(n: &Node) -> bool {
    match n {
        Node::Sym(s, _) => s.chars().count() == 1,
        _ => false,
    }
}

fn layout_node(n: &Node, style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    match n {
        Node::Sym(t, _) => glyph(t, s, false, ctx),
        Node::Text(t) => glyph(t, s, false, ctx),
        Node::Error(t) => {
            ctx.error = true;
            glyph(t, s, true, ctx)
        }
        Node::Op { text, big, integral, .. } => {
            let scale = match (*big, style, *integral) {
                (true, Style::D, true) => 1.6,
                (true, Style::D, false) => 1.4,
                _ => 1.0,
            };
            let g = glyph(text, s * scale, false, ctx);
            if !*big {
                return g;
            }
            // Centred on the math axis.
            let shift = (g.h - g.d) / 2.0 - AXIS * s;
            let mut b = Bx::empty(g.w);
            b.place(g, 0.0, shift);
            b
        }
        Node::Group(list) => layout_list(list, style, ctx, None),
        Node::Space(w) => Bx::empty(w * s),
        Node::SetStyle(_) | Node::Middle(_) => Bx::default(),
        Node::Scripts { base, sup, sub } => scripts(base, sup.as_deref(), sub.as_deref(), style, ctx),
        Node::Frac { num, den, bar, style: fs, delims } => {
            let b = fraction(num, den, *bar, fs.unwrap_or(style), ctx);
            match delims {
                Some((l, r)) => fenced(Some(*l), Some(*r), b, style, ctx),
                None => b,
            }
        }
        Node::Sqrt { index, body } => radical(index.as_deref(), body, style, ctx),
        Node::Fenced { left, right, body } => {
            let inner = layout_list(body, style, ctx, None);
            fenced(*left, *right, inner, style, ctx)
        }
        Node::Big { delim, size, .. } => delimiter(*delim, size * s, style, ctx),
        Node::Accent { kind, body } => accent(*kind, body, style, ctx),
        Node::Stack { base, over, under, .. } => {
            let b = layout_node(base, style, ctx);
            let o = over.as_ref().map(|o| layout_node(o, style.script(), ctx));
            let u = under.as_ref().map(|u| layout_node(u, style.script(), ctx));
            limits(b, o, u, style)
        }
        Node::Array { env, aligns, rows } => array(*env, aligns, rows, style, ctx),
    }
}

/// Scripts above and below (`\sum` in display style, `\lim`, `\overbrace`).
fn limits(b: Bx, over: Option<Bx>, under: Option<Bx>, style: Style) -> Bx {
    let s = style.size();
    let w = b.w.max(over.as_ref().map_or(0.0, |o| o.w)).max(under.as_ref().map_or(0.0, |u| u.w));
    let mut out = Bx::empty(w);
    let (bh, bd, bw) = (b.h, b.d, b.w);
    out.place(b, (w - bw) / 2.0, 0.0);
    if let Some(o) = over {
        let up = bh + (0.111 * s).max(0.2 * s - o.d) + o.d;
        let ow = o.w;
        out.place(o, (w - ow) / 2.0, -up);
        out.h += 0.1 * s;
    }
    if let Some(u) = under {
        let down = bd + (0.167 * s).max(0.6 * s - u.h) + u.h;
        let uw = u.w;
        out.place(u, (w - uw) / 2.0, down);
        out.d += 0.1 * s;
    }
    out
}

fn scripts(base: &Node, sup: Option<&Node>, sub: Option<&Node>, style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    let b = layout_node(base, style, ctx);
    let ss = style.script();
    let x = sup.map(|n| layout_node(n, ss, ctx));
    let y = sub.map(|n| layout_node(n, ss, ctx));
    if has_limits(base, style) {
        let (over, under) = match base {
            Node::Accent { kind: Accent::UnderBrace, .. } => (None, y.or(x)),
            Node::Accent { kind: Accent::OverBrace, .. } => (x.or(y), None),
            _ => (x, y),
        };
        return limits(b, over, under, style);
    }
    let single = is_char(base);
    let mut u = if single { 0.0 } else { b.h - 0.386 * ss.size() };
    let mut v = if single { 0.0 } else { b.d + 0.05 * ss.size() };
    let integral = matches!(base, Node::Op { integral: true, .. });
    let bw = b.w;
    let mut out = b;
    let sup_x = bw;
    let sub_x = if integral && style == Style::D { (bw - 0.4 * s).max(bw * 0.5) } else { bw };
    match (x, y) {
        (Some(x), None) => {
            u = u.max(if style == Style::D { 0.413 } else { 0.363 } * s).max(x.d + XH * s / 4.0);
            let xw = x.w;
            out.place(x, sup_x, -u);
            out.w = (sup_x + xw).max(bw);
        }
        (None, Some(y)) => {
            v = v.max(0.15 * s).max(y.h - 0.8 * XH * s);
            let yw = y.w;
            out.place(y, sub_x, v);
            out.w = (sub_x + yw).max(bw);
        }
        (Some(x), Some(y)) => {
            u = u.max(if style == Style::D { 0.413 } else { 0.363 } * s).max(x.d + XH * s / 4.0);
            v = v.max(0.247 * s);
            let gap = (u - x.d) - (y.h - v);
            let min = 4.0 * RULE * s;
            if gap < min {
                v += min - gap;
                let psi = 0.8 * XH * s - (u - x.d);
                if psi > 0.0 {
                    u += psi;
                    v -= psi;
                }
            }
            let (xw, yw) = (x.w, y.w);
            out.place(x, sup_x, -u);
            out.place(y, sub_x, v);
            out.w = (sup_x + xw).max(sub_x + yw).max(bw);
        }
        (None, None) => {}
    }
    out.w += 0.05 * s;
    out
}

fn fraction(num: &Node, den: &Node, bar: bool, style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    let n = layout_node(num, style.frac(), ctx);
    let d = layout_node(den, style.frac(), ctx);
    let display = style == Style::D;
    let t = RULE * s;
    let a = AXIS * s;
    let (mut u, mut v);
    if bar {
        u = if display { 0.677 } else { 0.394 } * s;
        v = if display { 0.686 } else { 0.345 } * s;
        let clr = if display { 3.0 * t } else { t };
        let above = (u - n.d) - (a + t / 2.0);
        if above < clr {
            u += clr - above;
        }
        let below = (a - t / 2.0) - (d.h - v);
        if below < clr {
            v += clr - below;
        }
    } else {
        u = if display { 0.677 } else { 0.444 } * s;
        v = if display { 0.686 } else { 0.345 } * s;
        let clr = if display { 7.0 * t } else { 3.0 * t };
        let phi = (u - n.d) - (d.h - v);
        if phi < clr {
            u += (clr - phi) / 2.0;
            v += (clr - phi) / 2.0;
        }
    }
    let pad = 0.12 * s;
    let inner = n.w.max(d.w);
    let mut out = Bx::empty(inner + 2.0 * pad);
    let (nw, dw) = (n.w, d.w);
    out.place(n, pad + (inner - nw) / 2.0, -u);
    out.place(d, pad + (inner - dw) / 2.0, v);
    if bar && ctx.take(1) {
        out.rule(pad * 0.5, -(a + t / 2.0), inner + pad, t);
    }
    out
}

fn radical(index: Option<&Node>, body: &Node, style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    let b = layout_node(body, style, ctx);
    let t = RULE * s;
    let clr = if style == Style::D { t + XH * s / 4.0 } else { t * 1.25 };
    let top = -(b.h + clr + t / 2.0);
    let bot = b.d + 0.08 * s;
    let tall = bot - top;
    let sw = (0.5 + 0.06 * (tall / s - 1.0).clamp(0.0, 4.0)) * s;
    // Room on the left for an index.
    let ix = index.map(|n| layout_node(n, Style::SS, ctx));
    let lead = ix.as_ref().map_or(0.0, |i| (i.w - 0.5 * sw + 0.05 * s).max(0.0));
    let mut out = Bx::default();
    if let Some(i) = ix {
        let raise = bot - 0.62 * tall;
        let iw = i.w;
        out.place(i, (lead + 0.5 * sw - iw).max(0.0), raise);
    }
    let x0 = lead;
    let y_hook = bot - 0.42 * tall;
    let p0 = (x0 + 0.02 * sw, y_hook + 0.04 * s);
    let p1 = (x0 + 0.2 * sw, y_hook - 0.04 * s);
    let p2 = (x0 + 0.5 * sw, bot);
    let p3 = (x0 + sw, top);
    let p4 = (x0 + sw + b.w + 0.1 * s, top);
    if ctx.take(3) {
        out.path(vec![p0, p1], t);
        out.path(vec![p1, p2], t * 1.9);
        out.path(vec![p2, p3, p4], t);
    }
    let bw = b.w;
    out.place(b, x0 + sw + 0.05 * s, 0.0);
    out.w = x0 + sw + bw + 0.1 * s + 0.05 * s;
    out.h = out.h.max(-top + t);
    out
}

fn fenced(left: Option<char>, right: Option<char>, inner: Bx, style: Style, ctx: &mut Ctx) -> Bx {
    let h = fence_height(inner.h, inner.d, style);
    let mut out = Bx::default();
    out.push(delimiter(left, h, style, ctx), 0.0);
    out.push(inner, 0.0);
    out.push(delimiter(right, h, style, ctx), 0.0);
    out
}

/// A delimiter `h` tall, centred on the axis: its glyph when that is tall enough, else drawn.
fn delimiter(c: Option<char>, h: f32, style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    let a = AXIS * s;
    let Some(c) = c else { return Bx::empty(0.12 * s) };
    let mut buf = [0u8; 4];
    let text: &str = c.encode_utf8(&mut buf);
    let g = glyph(text, s, false, ctx);
    let natural = g.h + g.d;
    let centre = |g: Bx| {
        let shift = (g.h - g.d) / 2.0 - a;
        let mut b = Bx::empty(g.w);
        b.place(g, 0.0, shift);
        b
    };
    if h <= natural * 1.05 || natural <= 0.0 {
        return centre(g);
    }
    let rel = h / s;
    let (w, strokes): (f32, Vec<Vec<(f32, f32)>>) = match c {
        '(' | ')' => {
            let pts = (0..=16)
                .map(|k| {
                    let t = k as f32 / 16.0;
                    let x = (1.0 - t) * (1.0 - t) * 0.85 + 2.0 * t * (1.0 - t) * -0.65 + t * t * 0.85;
                    (x, t)
                })
                .collect();
            ((0.3 + 0.05 * rel).min(0.6), vec![pts])
        }
        '[' | ']' => (0.35, vec![vec![(0.9, 0.0), (0.25, 0.0), (0.25, 1.0), (0.9, 1.0)]]),
        '{' | '}' => {
            let upper = [(0.9, 0.0), (0.68, 0.02), (0.55, 0.08), (0.5, 0.16), (0.5, 0.38), (0.44, 0.46), (0.12, 0.5)];
            let mut pts: Vec<(f32, f32)> = upper.to_vec();
            pts.extend(upper.iter().rev().skip(1).map(|(u, v)| (*u, 1.0 - v)));
            ((0.4 + 0.04 * rel).min(0.7), vec![pts])
        }
        '|' => (0.25, vec![vec![(0.5, 0.0), (0.5, 1.0)]]),
        '‖' => (0.4, vec![vec![(0.3, 0.0), (0.3, 1.0)], vec![(0.7, 0.0), (0.7, 1.0)]]),
        '⟨' | '⟩' => ((0.3 + 0.06 * rel).min(0.7), vec![vec![(0.85, 0.0), (0.15, 0.5), (0.85, 1.0)]]),
        '⌊' | '⌋' => (0.4, vec![vec![(0.25, 0.0), (0.25, 1.0), (0.9, 1.0)]]),
        '⌈' | '⌉' => (0.4, vec![vec![(0.9, 0.0), (0.25, 0.0), (0.25, 1.0)]]),
        '/' => ((0.25 * rel).clamp(0.4, 1.2), vec![vec![(0.85, 0.0), (0.15, 1.0)]]),
        '\\' => ((0.25 * rel).clamp(0.4, 1.2), vec![vec![(0.15, 0.0), (0.85, 1.0)]]),
        _ => {
            // Another glyph: scaled whole.
            let scale = (h / natural).min(8.0);
            return centre(glyph(text, s * scale, false, ctx));
        }
    };
    let mirror = matches!(c, ')' | ']' | '}' | '⟩' | '⌋' | '⌉');
    let w = w * s;
    let width = (0.055 + 0.006 * rel).min(0.09) * s;
    let top = -a - h / 2.0;
    let margin = 0.05 * s;
    let mut out = Bx::empty(w);
    out.h = out.h.max(-top);
    out.d = out.d.max(top + h);
    if !ctx.take(strokes.len()) {
        return out;
    }
    for st in strokes {
        let pts = st
            .into_iter()
            .map(|(u, v)| {
                let u = if mirror { 1.0 - u } else { u };
                (margin + u * (w - 2.0 * margin), top + v * h)
            })
            .collect();
        out.path(pts, width);
    }
    out
}

fn accent(kind: Accent, body: &Node, style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    let b = layout_node(body, style, ctx);
    let t = RULE * s;
    let skew = if is_char(body) { 0.05 * s } else { 0.0 };
    let (bw, bh, bd) = (b.w, b.h, b.d);
    let mut out = Bx::empty(bw);
    out.place(b, 0.0, 0.0);
    match kind {
        Accent::Glyph(c) => {
            let mut buf = [0u8; 4];
            let a = glyph(c.encode_utf8(&mut buf), s, false, ctx);
            let up = (bh - XH * s).max(0.0);
            let aw = a.w;
            out.place(a, (bw - aw) / 2.0 + skew, -up);
        }
        Accent::Wide(c) if bw > 0.7 * s && ctx.take(1) => {
            let y0 = -(bh + 0.08 * s);
            let hgt = 0.18 * s;
            let pts = if c == '^' {
                vec![(0.0, y0), (bw / 2.0, y0 - hgt), (bw, y0)]
            } else {
                (0..=16)
                    .map(|k| {
                        let f = k as f32 / 16.0;
                        (f * bw, y0 - hgt / 2.0 - (f * std::f32::consts::TAU).sin() * hgt / 2.5)
                    })
                    .collect()
            };
            out.path(pts, t);
        }
        Accent::Wide(c) => {
            let mut buf = [0u8; 4];
            let ch = if c == '^' { 'ˆ' } else { '˜' };
            let a = glyph(ch.encode_utf8(&mut buf), s, false, ctx);
            let up = (bh - XH * s).max(0.0);
            let aw = a.w;
            out.place(a, (bw - aw) / 2.0 + skew, -up);
        }
        Accent::Bar => {
            let w = (bw * 0.8).max(0.3 * s);
            if ctx.take(1) {
                out.rule((bw - w) / 2.0 + skew, -(bh.max(XH * s) + 0.1 * s + t), w, t);
            }
        }
        Accent::Over => {
            if ctx.take(1) {
                out.rule(0.0, -(bh + 3.0 * t + t), bw, t);
                out.h += t;
            }
        }
        Accent::Under => {
            if ctx.take(1) {
                out.rule(0.0, bd + 2.0 * t, bw, t);
                out.d += t;
            }
        }
        Accent::Arrow => {
            let w = if is_char(body) { (0.5 * s).max(bw) } else { bw };
            let x0 = (bw - w) / 2.0 + skew;
            let y = -(bh.max(XH * s) + 0.15 * s);
            let head = 0.12 * s;
            if ctx.take(2) {
                out.path(vec![(x0, y), (x0 + w, y)], t * 0.9);
                out.path(vec![(x0 + w - head, y - head * 0.7), (x0 + w, y), (x0 + w - head, y + head * 0.7)], t * 0.9);
            }
        }
        Accent::OverBrace | Accent::UnderBrace => {
            let over = kind == Accent::OverBrace;
            let hgt = 0.2 * s;
            let half = [(0.0, 0.0), (0.02, 0.55), (0.08, 0.7), (0.42, 0.7), (0.48, 0.85), (0.5, 1.0)];
            let mut pts: Vec<(f32, f32)> = half.to_vec();
            pts.extend(half.iter().rev().skip(1).map(|(u, v)| (1.0 - u, *v)));
            let (base, dir) = if over { (-(bh + 0.1 * s), -1.0) } else { (bd + 0.1 * s, 1.0) };
            if ctx.take(1) {
                out.path(pts.into_iter().map(|(u, v)| (u * bw, base + dir * v * hgt)).collect(), t);
            }
        }
    }
    out
}

/// A matrix, an aligned set of equations, a `cases`: its cells laid out, in columns as wide as
/// their widest, between its delimiters.
fn array(env: Env, aligns: &[Align], rows: &[Vec<Vec<Node>>], style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    let cell_style = match env {
        Env::Aligned | Env::Gathered => Style::D,
        Env::Small => style.script(),
        _ if style.tight() => style,
        _ => Style::T,
    };
    let mut grid: Vec<Vec<Bx>> = Vec::with_capacity(rows.len());
    for row in rows {
        let mut out = Vec::with_capacity(row.len());
        for (j, cell) in row.iter().enumerate() {
            let lead = (env == Env::Aligned && j % 2 == 1).then_some(Ord);
            out.push(layout_list(cell, cell_style, ctx, lead));
        }
        grid.push(out);
    }
    let (body, total) = set_grid(env, aligns, grid, s, cell_style.size());
    let pad = 0.1 * s;
    let width = body.w;
    let mut padded = Bx::empty(width + 2.0 * pad);
    padded.place(body, pad, 0.0);
    padded.w = width + 2.0 * pad;
    let (l, r) = match env {
        Env::Matrix(l, r) => (l, r),
        Env::Cases => (Some('{'), None),
        _ => return padded,
    };
    if l.is_none() && r.is_none() {
        return padded;
    }
    let h = (total + 0.1 * s).max(fence_height(padded.h, padded.d, style));
    let mut fenced = Bx::default();
    fenced.push(delimiter(l, h, style, ctx), 0.0);
    fenced.push(padded, 0.0);
    fenced.push(delimiter(r, h, style, ctx), 0.0);
    fenced
}

/// The cells of an array in their columns and rows, the whole centred on the axis; and how tall
/// it is. `s`: the size around it, `cs`: its cells'.
fn set_grid(env: Env, aligns: &[Align], grid: Vec<Vec<Bx>>, s: f32, cs: f32) -> (Bx, f32) {
    let ncols = grid.iter().map(Vec::len).max().unwrap_or(0);
    let align = |j: usize| match env {
        Env::Cases => Align::Left,
        Env::Aligned if j.is_multiple_of(2) => Align::Right,
        Env::Aligned => Align::Left,
        Env::Array => aligns.get(j).copied().unwrap_or(Align::Center),
        _ => Align::Center,
    };
    let colgap = |j: usize| match env {
        Env::Aligned if j.is_multiple_of(2) => 0.0,
        Env::Small => 0.5 * s,
        _ => 1.0 * s,
    };
    let rowgap = match env {
        Env::Aligned | Env::Gathered => 0.3 * cs,
        _ => 0.15 * cs,
    };
    // Each column's place and width.
    let mut columns: Vec<(f32, f32)> = Vec::with_capacity(ncols);
    let mut x = 0.0f32;
    for j in 0..ncols {
        let w = grid.iter().filter_map(|row| row.get(j)).fold(0.0f32, |w, b| w.max(b.w));
        columns.push((x, w));
        x += w + if j.saturating_add(1) < ncols { colgap(j) } else { 0.0 };
    }
    // Each row's height and depth (with a strut), then the rows from the top.
    let extent: Vec<(f32, f32)> =
        grid.iter().map(|row| row.iter().fold((0.75 * cs, 0.3 * cs), |(h, d), b| (h.max(b.h), d.max(b.d)))).collect();
    let total: f32 = extent.iter().map(|(h, d)| h + d).sum::<f32>() + rowgap * (extent.len().saturating_sub(1)) as f32;
    let top = -(AXIS * s + total / 2.0);
    let mut out = Bx { w: x, ..Bx::default() };
    let mut y = top;
    for (row, (h, d)) in grid.into_iter().zip(&extent) {
        let baseline = y + h;
        for (j, b) in row.into_iter().enumerate() {
            let (x, w) = columns.get(j).copied().unwrap_or_default();
            let dx = match align(j) {
                Align::Left => 0.0,
                Align::Center => (w - b.w) / 2.0,
                Align::Right => w - b.w,
            };
            out.place(b, x + dx, baseline);
        }
        y = baseline + d + rowgap;
    }
    out.h = out.h.max(-top);
    out.d = out.d.max(top + total);
    (out, total)
}

/// The source shown in place of a formula Pyrite can't lay out.
fn error_layout(tex: &str) -> MathLayout {
    let shown: String = tex.chars().take(200).map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut ctx = Ctx::default();
    let b = glyph(shown.trim(), 1.0, true, &mut ctx);
    MathLayout { width: b.w, ascent: b.h, descent: b.d, items: b.items, error: true }
}

/// Lay out TeX, in display style (`$$`) or text style (`$`).
pub fn layout(tex: &str, display: bool) -> MathLayout {
    if tex.len() > MAX_SOURCE {
        return error_layout(tex);
    }
    let (nodes, failed) = parse(tex);
    if failed {
        return error_layout(tex);
    }
    let mut ctx = Ctx::default();
    let b = layout_list(&nodes, if display { Style::D } else { Style::T }, &mut ctx, None);
    if ctx.overflow {
        return error_layout(tex);
    }
    let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
    MathLayout { width: finite(b.w), ascent: finite(b.h), descent: finite(b.d), items: b.items, error: ctx.error }
}
