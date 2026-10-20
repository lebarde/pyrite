//! L2: themes in a subset of CSS, applied to a *style tree* instead of a DOM.
//!
//! Pyrite has no DOM. Whoever paints (the desktop UI, an HTML export, an agent asking how a
//! heading looks) describes where it is as a path of [`Node`]s — `app.theme-dark > editor >
//! h2 > strong` — and asks a [`Theme`] for the [`ComputedStyle`] of the last node. The cascade
//! is CSS's: selectors match the path (tags, classes, `:hover`-style states, `:root`,
//! descendant and child combinators), declarations are sorted by `!important`, specificity and
//! order, inherited properties flow down, custom properties (`--x`) and `var()` work.
//! [`StyleCache`] memoizes paths, so a frame costs a few hash lookups.
//!
//! The node vocabulary (what themes can select) is documented in `docs/theming.md` and in
//! the built-in theme, [`DEFAULT_CSS`]. Nothing here touches a UI toolkit: the same theme
//! answers the desktop, the CLI and agents.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

pub mod parse;
pub mod value;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

use parse::{Combinator, Compound, Declaration, Selector};
pub use parse::{Diagnostic, Scheme, Stylesheet, parse};
pub use value::Rgba;
use value::{Length, parse_color, parse_length, parse_sides, substitute};

/// The built-in theme: original colours and metrics written for Pyrite. It is also the
/// reference of the node vocabulary.
pub const DEFAULT_CSS: &str = include_str!("default.css");

/// Deepest style path accepted (deeper nodes inherit from the 64th).
pub const MAX_DEPTH: usize = 64;
const MAX_CACHE: usize = 8192;

/// Node states, as the pseudo-classes that select them.
pub struct State;

impl State {
    pub const HOVER: u8 = 1;
    pub const FOCUS: u8 = 2;
    pub const ACTIVE: u8 = 4;
    pub const DISABLED: u8 = 8;
    pub const CHECKED: u8 = 16;

    pub fn from_pseudo(name: &str) -> Option<u8> {
        Some(match name {
            "hover" => Self::HOVER,
            "focus" => Self::FOCUS,
            "active" => Self::ACTIVE,
            "disabled" => Self::DISABLED,
            "checked" => Self::CHECKED,
            _ => return None,
        })
    }
}

/// One element of a style path: a tag, classes, states. Borrowed, so building a path costs
/// nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node<'a> {
    pub tag: &'a str,
    pub classes: &'a [&'a str],
    pub state: u8,
}

impl<'a> Node<'a> {
    pub const fn new(tag: &'a str) -> Self {
        Node { tag, classes: &[], state: 0 }
    }

    pub const fn with(tag: &'a str, classes: &'a [&'a str]) -> Self {
        Node { tag, classes, state: 0 }
    }

    pub const fn state(mut self, state: u8) -> Self {
        self.state = state;
        self
    }

    fn key(&self, out: &mut String) {
        out.push_str(self.tag);
        for c in self.classes {
            out.push('.');
            out.push_str(c);
        }
        if self.state != 0 {
            out.push(':');
            out.push(char::from(b'a'.saturating_add(self.state & 31)));
        }
    }
}

/// Four lengths in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Sides {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Sides {
    fn from(l: [Length; 4], base: f32, root: f32) -> Sides {
        let [t, r, b, lft] = l;
        Sides { top: t.px(base, root), right: r.px(base, root), bottom: b.px(base, root), left: lft.px(base, root) }
    }
}

/// Everything a painter needs about one node, resolved to pixels and colours.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ComputedStyle {
    pub color: Rgba,
    pub background: Rgba,
    /// Font families in order of preference; generic names: `sans-serif`, `serif`, `monospace`.
    pub font_family: Vec<String>,
    pub font_size: f32,
    pub font_weight: u16,
    pub italic: bool,
    pub underline: bool,
    pub line_through: bool,
    /// A multiple of the font size.
    pub line_height: f32,
    pub padding: Sides,
    pub margin: Sides,
    pub border_width: Sides,
    pub border_color: Rgba,
    pub border_radius: f32,
    pub max_width: Option<f32>,
    /// `display: none`.
    pub hidden: bool,
    pub opacity: f32,
    /// Custom properties in scope (inherited), for painters that read theme variables.
    #[serde(skip)]
    pub vars: Arc<BTreeMap<String, String>>,
}

impl Default for ComputedStyle {
    fn default() -> Self {
        ComputedStyle {
            color: Rgba::BLACK,
            background: Rgba::TRANSPARENT,
            font_family: vec!["sans-serif".into()],
            font_size: 16.0,
            font_weight: 400,
            italic: false,
            underline: false,
            line_through: false,
            line_height: 1.4,
            padding: Sides::default(),
            margin: Sides::default(),
            border_width: Sides::default(),
            border_color: Rgba::BLACK,
            border_radius: 0.0,
            max_width: None,
            hidden: false,
            opacity: 1.0,
            vars: Arc::new(BTreeMap::new()),
        }
    }
}

impl ComputedStyle {
    /// The inherited properties of `parent`, the others at their initial values.
    fn inherit(parent: &ComputedStyle) -> ComputedStyle {
        ComputedStyle {
            color: parent.color,
            font_family: parent.font_family.clone(),
            font_size: parent.font_size,
            font_weight: parent.font_weight,
            italic: parent.italic,
            // Not inherited in CSS, but painted through descendants; inline text has no box.
            underline: parent.underline,
            line_through: parent.line_through,
            line_height: parent.line_height,
            border_color: parent.color,
            vars: Arc::clone(&parent.vars),
            ..ComputedStyle::default()
        }
    }

    /// A custom property's value in scope (`--accent`), with `var()` resolved.
    pub fn var(&self, name: &str) -> Option<String> {
        substitute(self.vars.get(name)?, &self.vars)
    }

    /// Whether the first font family that names a generic family is `monospace`.
    pub fn is_monospace(&self) -> bool {
        self.font_family.iter().any(|f| f.eq_ignore_ascii_case("monospace"))
    }
}

static VERSION: AtomicU64 = AtomicU64::new(1);

/// The stylesheets in cascade order (built-in theme, then the user's theme, then snippets)
/// and the colour scheme. Immutable; changing it makes a new `Theme` (with a new version, so
/// caches know).
#[derive(Clone, Debug)]
pub struct Theme {
    sheets: Vec<(String, Arc<Stylesheet>)>,
    scheme: Scheme,
    version: u64,
}

impl Default for Theme {
    fn default() -> Self {
        Theme::new(vec![("default".into(), Arc::new(parse(DEFAULT_CSS)))], Scheme::Light)
    }
}

impl Theme {
    pub fn new(sheets: Vec<(String, Arc<Stylesheet>)>, scheme: Scheme) -> Theme {
        Theme { sheets, scheme, version: VERSION.fetch_add(1, Ordering::Relaxed) }
    }

    pub fn scheme(&self) -> Scheme {
        self.scheme
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn sheets(&self) -> &[(String, Arc<Stylesheet>)] {
        &self.sheets
    }

    /// The class the root node carries for the scheme (`theme-light`, `theme-dark`).
    pub fn scheme_class(&self) -> &'static str {
        match self.scheme {
            Scheme::Light => "theme-light",
            Scheme::Dark => "theme-dark",
        }
    }

    /// The style of the last node of `path`, computed from scratch (see [`StyleCache`]).
    pub fn compute(&self, path: &[Node<'_>]) -> ComputedStyle {
        let mut style = ComputedStyle::default();
        let mut root_size = style.font_size;
        for i in 0..path.len().min(MAX_DEPTH) {
            let Some(prefix) = path.get(..=i) else { break };
            style = self.cascade(prefix, &style, root_size);
            if i == 0 {
                root_size = style.font_size;
            }
        }
        style
    }

    /// The style of `path`'s last node, given its parent's style.
    fn cascade(&self, path: &[Node<'_>], parent: &ComputedStyle, root_size: f32) -> ComputedStyle {
        let mut decls: Vec<(bool, (u16, u16), usize, &Declaration)> = Vec::new();
        let mut order = 0usize;
        for (_, sheet) in &self.sheets {
            for rule in &sheet.rules {
                if rule.scheme.is_some_and(|s| s != self.scheme) {
                    order = order.saturating_add(rule.declarations.len());
                    continue;
                }
                let spec = rule.selectors.iter().filter(|s| matches(s, path)).map(|s| s.specificity).max();
                for d in &rule.declarations {
                    order = order.saturating_add(1);
                    if let Some(spec) = spec {
                        decls.push((d.important, spec, order, d));
                    }
                }
            }
        }
        decls.sort_by_key(|(imp, spec, ord, _)| (*imp, *spec, *ord));

        let mut s = ComputedStyle::inherit(parent);
        let customs: Vec<&Declaration> = decls.iter().map(|d| d.3).filter(|d| d.name.starts_with("--")).collect();
        if !customs.is_empty() {
            let vars = Arc::make_mut(&mut s.vars);
            for d in customs {
                vars.insert(d.name.clone(), d.value.clone());
            }
        }
        let is_root = path.len() == 1;
        let root = if is_root { parent.font_size } else { root_size };
        // font-size first (em lengths depend on it), then color (currentColor), then the rest.
        for pass in 0..3 {
            for (_, _, _, d) in &decls {
                let group = match d.name.as_str() {
                    "font-size" => 0,
                    "color" => 1,
                    n if n.starts_with("--") => continue,
                    _ => 2,
                };
                if group != pass {
                    continue;
                }
                if let Some(v) = substitute(&d.value, &s.vars) {
                    apply(&mut s, parent, &d.name, v.trim(), root);
                }
            }
        }
        s
    }
}

fn matches_compound(c: &Compound, node: &Node<'_>, index: usize) -> bool {
    (!c.root || index == 0)
        && c.tag.as_deref().is_none_or(|t| t.eq_ignore_ascii_case(node.tag))
        && c.classes.iter().all(|k| node.classes.contains(&k.as_str()))
        && node.state & c.states == c.states
}

fn matches(sel: &Selector, path: &[Node<'_>]) -> bool {
    path.len().checked_sub(1).is_some_and(|last| match_from(&sel.parts, 0, path, last))
}

fn match_from(parts: &[(Compound, Combinator)], pi: usize, path: &[Node<'_>], ni: usize) -> bool {
    let (Some((comp, comb)), Some(node)) = (parts.get(pi), path.get(ni)) else { return false };
    if !matches_compound(comp, node, ni) {
        return false;
    }
    let next = pi.saturating_add(1);
    if next >= parts.len() {
        return true;
    }
    match comb {
        Combinator::Child => ni.checked_sub(1).is_some_and(|p| match_from(parts, next, path, p)),
        Combinator::Descendant => (0..ni).rev().any(|j| match_from(parts, next, path, j)),
    }
}

fn font_size(v: &str, parent: f32, root: f32) -> Option<f32> {
    let px = match v.to_ascii_lowercase().as_str() {
        "xx-small" => 9.0,
        "x-small" => 10.0,
        "small" => 13.0,
        "medium" => 16.0,
        "large" => 18.0,
        "x-large" => 24.0,
        "xx-large" => 32.0,
        "smaller" => parent / 1.2,
        "larger" => parent * 1.2,
        other => parse_length(other)?.px(parent, root),
    };
    Some(px.clamp(1.0, 400.0))
}

fn font_weight(v: &str, parent: u16) -> Option<u16> {
    Some(match v.to_ascii_lowercase().as_str() {
        "normal" => 400,
        "bold" => 700,
        "bolder" => parent.saturating_add(300).min(900),
        "lighter" => parent.saturating_sub(300).max(100),
        n => n.parse::<u16>().ok().filter(|w| (1..=1000).contains(w))?,
    })
}

fn color_or_current(v: &str, current: Rgba) -> Option<Rgba> {
    if v.eq_ignore_ascii_case("currentcolor") { Some(current) } else { parse_color(v) }
}

/// `1px solid red`: the width and colour (the line style is ignored, `none` means no border).
fn border_parts(v: &str, current: Rgba, base: f32, root: f32) -> Option<(f32, Option<Rgba>)> {
    let mut width = None;
    let mut color = None;
    for part in v.split_whitespace() {
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "none" | "hidden" => width = Some(0.0),
            "solid" | "dashed" | "dotted" | "double" => {}
            "thin" => width = Some(1.0),
            "medium" => width = Some(3.0),
            "thick" => width = Some(5.0),
            _ => {
                if let Some(l) = parse_length(part) {
                    width = Some(l.px(base, root).max(0.0));
                } else {
                    color = Some(color_or_current(part, current)?);
                }
            }
        }
    }
    Some((width.unwrap_or(3.0), color))
}

/// Apply one declaration (`v` has `var()` already resolved). Values that don't parse are
/// ignored, like a browser does.
fn apply(s: &mut ComputedStyle, parent: &ComputedStyle, name: &str, v: &str, root: f32) {
    let keyword = v.to_ascii_lowercase();
    if keyword == "inherit" || keyword == "initial" || keyword == "unset" {
        let initial = ComputedStyle::default();
        let from = if keyword == "inherit" { parent } else { &initial };
        match name {
            "color" => s.color = from.color,
            "background" | "background-color" => s.background = from.background,
            "font-family" => s.font_family = from.font_family.clone(),
            "font-size" => s.font_size = from.font_size,
            "font-weight" => s.font_weight = from.font_weight,
            "font-style" => s.italic = from.italic,
            "line-height" => s.line_height = from.line_height,
            _ => {}
        }
        return;
    }
    let base = s.font_size;
    match name {
        "color" => {
            if let Some(c) = color_or_current(v, parent.color) {
                s.color = c;
                s.border_color = c;
            }
        }
        "background" | "background-color" => {
            if let Some(c) = parse_color(v).or_else(|| v.split_whitespace().find_map(parse_color)) {
                s.background = c;
            }
        }
        "font-family" => {
            let fams: Vec<String> = v
                .split(',')
                .map(|f| f.trim().trim_matches('"').trim_matches('\'').to_string())
                .filter(|f| !f.is_empty())
                .take(16)
                .collect();
            if !fams.is_empty() {
                s.font_family = fams;
            }
        }
        "font-size" => {
            if let Some(px) = font_size(v, parent.font_size, root) {
                s.font_size = px;
            }
        }
        "font-weight" => {
            if let Some(w) = font_weight(v, parent.font_weight) {
                s.font_weight = w;
            }
        }
        "font-style" => match keyword.as_str() {
            "italic" | "oblique" => s.italic = true,
            "normal" => s.italic = false,
            _ => {}
        },
        "text-decoration" | "text-decoration-line" => {
            if keyword.contains("none") {
                s.underline = false;
                s.line_through = false;
            }
            if keyword.contains("underline") {
                s.underline = true;
            }
            if keyword.contains("line-through") {
                s.line_through = true;
            }
        }
        "line-height" => {
            if keyword == "normal" {
                s.line_height = 1.2;
            } else if let Ok(n) = v.parse::<f32>() {
                if n.is_finite() && n > 0.0 {
                    s.line_height = n.min(10.0);
                }
            } else if let Some(l) = parse_length(v) {
                let px = l.px(base, root);
                if px > 0.0 && base > 0.0 {
                    s.line_height = (px / base).min(10.0);
                }
            }
        }
        "padding" => {
            if let Some(l) = parse_sides(v) {
                s.padding = Sides::from(l, base, root);
            }
        }
        "margin" => {
            if let Some(l) = parse_sides(v) {
                s.margin = Sides::from(l, base, root);
            }
        }
        "border" | "border-top" | "border-right" | "border-bottom" | "border-left" => {
            let Some((w, c)) = border_parts(v, s.color, base, root) else { return };
            match name {
                "border-top" => s.border_width.top = w,
                "border-right" => s.border_width.right = w,
                "border-bottom" => s.border_width.bottom = w,
                "border-left" => s.border_width.left = w,
                _ => s.border_width = Sides { top: w, right: w, bottom: w, left: w },
            }
            if let Some(c) = c {
                s.border_color = c;
            }
        }
        "border-width" => {
            if let Some(l) = parse_sides(v) {
                s.border_width = Sides::from(l, base, root);
            }
        }
        "border-color" => {
            if let Some(c) = color_or_current(v, s.color) {
                s.border_color = c;
            }
        }
        "border-radius" => {
            if let Some(l) = v.split_whitespace().next().and_then(parse_length) {
                s.border_radius = l.px(base, root).max(0.0);
            }
        }
        "max-width" => {
            if keyword == "none" {
                s.max_width = None;
            } else if let Some(l) = parse_length(v) {
                s.max_width = Some(l.px(base, root).max(0.0));
            }
        }
        "display" => s.hidden = keyword == "none",
        "opacity" => {
            let n = match v.strip_suffix('%') {
                Some(p) => p.trim().parse::<f32>().ok().map(|x| x / 100.0),
                None => v.parse::<f32>().ok(),
            };
            if let Some(n) = n.filter(|x| x.is_finite()) {
                s.opacity = n.clamp(0.0, 1.0);
            }
        }
        name if name.starts_with("padding-") || name.starts_with("margin-") => {
            let Some(px) = parse_length(v).map(|l| l.px(base, root)) else { return };
            let (is_pad, side) = match name.split_once('-') {
                Some(("padding", side)) => (true, side),
                Some((_, side)) => (false, side),
                None => return,
            };
            let sides = if is_pad { &mut s.padding } else { &mut s.margin };
            match side {
                "top" => sides.top = px,
                "right" => sides.right = px,
                "bottom" => sides.bottom = px,
                "left" => sides.left = px,
                _ => {}
            }
        }
        _ => {}
    }
}

/// Memoized styles by path, invalidated when the theme changes. One per painter.
#[derive(Debug, Default)]
pub struct StyleCache {
    version: u64,
    map: HashMap<String, Arc<ComputedStyle>>,
    key: String,
}

impl StyleCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// The style of `path`'s last node. Each prefix of the path is cached too, so siblings
    /// share their ancestors' work.
    pub fn get(&mut self, theme: &Theme, path: &[Node<'_>]) -> Arc<ComputedStyle> {
        if self.version != theme.version || self.map.len() > MAX_CACHE {
            self.map.clear();
            self.version = theme.version;
        }
        let mut key = std::mem::take(&mut self.key);
        key.clear();
        let mut style: Arc<ComputedStyle> = Arc::new(ComputedStyle::default());
        let mut root_size = style.font_size;
        for i in 0..path.len().min(MAX_DEPTH) {
            let (Some(node), Some(prefix)) = (path.get(i), path.get(..=i)) else { break };
            if i > 0 {
                key.push('>');
            }
            node.key(&mut key);
            style = match self.map.get(&key) {
                Some(hit) => Arc::clone(hit),
                None => {
                    let computed = Arc::new(theme.cascade(prefix, &style, root_size));
                    self.map.insert(key.clone(), Arc::clone(&computed));
                    computed
                }
            };
            if i == 0 {
                root_size = style.font_size;
            }
        }
        self.key = key;
        style
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Any stylesheet: parsing and cascading never panic.
        #[test]
        fn hostile_stylesheets_never_panic(css in "[a-z0-9 .:#>,{};()!%/*@'\"\\-]{0,120}") {
            let t = theme(&css);
            let _ = t.compute(&[Node::with("app", &["x"]), Node::new("p").state(State::HOVER), Node::new("em")]);
        }
    }

    fn theme(css: &str) -> Theme {
        Theme::new(vec![("t".into(), Arc::new(parse(css)))], Scheme::Light)
    }

    #[test]
    fn cascade_specificity_order_and_importance() {
        let t = theme(
            "p { color: red } .x { color: blue } p { color: green } em { color: #111 !important } p em { color: #222 }",
        );
        assert_eq!(t.compute(&[Node::new("p")]).color, Rgba::rgb(0, 128, 0));
        assert_eq!(t.compute(&[Node::with("p", &["x"])]).color, Rgba::rgb(0, 0, 255));
        assert_eq!(t.compute(&[Node::new("p"), Node::new("em")]).color, Rgba::rgb(0x11, 0x11, 0x11));
    }

    #[test]
    fn inheritance_em_and_rem() {
        let t = theme(
            ":root { font-size: 10px; color: red } h1 { font-size: 2em; padding: 1em } h1 > em { font-size: 1.5rem }",
        );
        let h1 = t.compute(&[Node::new("app"), Node::new("h1")]);
        assert_eq!((h1.font_size, h1.padding.left, h1.color), (20.0, 20.0, Rgba::rgb(255, 0, 0)));
        let em = t.compute(&[Node::new("app"), Node::new("h1"), Node::new("em")]);
        assert_eq!(em.font_size, 15.0);
        // Padding is not inherited.
        assert_eq!(em.padding.left, 0.0);
    }

    #[test]
    fn variables_states_combinators_and_schemes() {
        let css = ":root { --accent: #00f; --link: var(--accent) }\n\
                   .theme-dark { --accent: #0f0 }\n\
                   editor a { color: var(--link) }\n\
                   button:hover { background: var(--missing, #eee) }\n\
                   app > a { color: red }\n\
                   @media (prefers-color-scheme: dark) { a { text-decoration: underline } }";
        let t = theme(css);
        let path = [Node::new("app"), Node::new("editor"), Node::new("a")];
        assert_eq!(t.compute(&path).color, Rgba::rgb(0, 0, 255));
        assert!(!t.compute(&path).underline);
        let dark = Theme::new(t.sheets().to_vec(), Scheme::Dark);
        let dpath = [Node::with("app", &["theme-dark"]), Node::new("editor"), Node::new("a")];
        assert_eq!(dark.compute(&dpath).color, Rgba::rgb(0, 255, 0));
        assert!(dark.compute(&dpath).underline);
        let b = [Node::new("app"), Node::new("button").state(State::HOVER)];
        assert_eq!(t.compute(&b).background, Rgba::rgb(0xee, 0xee, 0xee));
        assert_eq!(t.compute(&[Node::new("app"), Node::new("button")]).background, Rgba::TRANSPARENT);
        assert_eq!(t.compute(&[Node::new("app"), Node::new("a")]).color, Rgba::rgb(255, 0, 0));
    }

    #[test]
    fn the_cache_agrees_with_the_cascade() {
        let t = Theme::default();
        let mut cache = StyleCache::new();
        let path = [Node::with("app", &["theme-light"]), Node::new("editor"), Node::new("h1"), Node::new("strong")];
        let a = cache.get(&t, &path);
        let b = cache.get(&t, &path);
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!(*a, t.compute(&path));
    }

    #[test]
    fn the_default_theme_parses_cleanly() {
        let sheet = parse(DEFAULT_CSS);
        assert!(sheet.diagnostics.is_empty(), "{:?}", sheet.diagnostics);
        let t = Theme::default();
        let h1 = t.compute(&[Node::with("app", &["theme-light"]), Node::new("editor"), Node::new("h1")]);
        let p = t.compute(&[Node::with("app", &["theme-light"]), Node::new("editor"), Node::new("p")]);
        assert!(h1.font_size > p.font_size);
        assert!(h1.font_weight >= 600);
    }
}
