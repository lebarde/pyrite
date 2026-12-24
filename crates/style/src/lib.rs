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
//!
//! # Where to start reading
//!
//! [`parse::parse`] turns text into a [`parse::Stylesheet`] (read `Reading` for a selector);
//! [`Theme`] holds the sheets; `Theme::cascade` is the one function that decides a node's
//! style, one path step at a time; [`props::apply`] writes one declaration into a
//! [`ComputedStyle`]; [`value`] reads colours and lengths, with `calc()` and `var()`.
//! [`vocab`] is the list of what can be selected, and the warnings about what never will be.
//! What moves is in [`transition`] (from one look to the next) and [`animation`] (through the
//! looks of `@keyframes`, which the cascade reads for each node).
//!
//! # Why a path and not a tree
//!
//! The window is redrawn from nothing at each frame (see `pyrite_ui`), so there is no tree of
//! elements to attach styles to: a node exists while it is being painted. Its path is all a
//! selector can look at, which is also why the subset has no `+` or `~`, no `:nth-child()` and
//! no attributes: they would ask about nodes that aren't on the path.
//!
//! # What holds
//!
//! - A stylesheet comes from a stranger: nothing in it can stop Pyrite. Parsing never fails, it
//!   skips and says why (`hostile_stylesheets_never_panic`, `hostile_css_never_panics`).
//! - A rule that can't apply is reported rather than silently kept
//!   (`selectors_that_never_match_are_warned_about`).

pub mod animation;
pub mod parse;
pub mod props;
pub mod transition;
pub mod value;
pub mod vocab;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

use animation::{Animation, Painted, Stop};
use parse::{Combinator, Compound, Declaration, FilterKind, Keyframe, Keyframes, Selector};
pub use parse::{Diagnostic, Level, Scheme, Stylesheet, Variants, parse};
use transition::{Animated, Easing, Paint, Transition};
pub use value::Rgba;
use value::substitute;

/// The built-in theme: original colours and metrics written for Pyrite. It is also the
/// reference of the node vocabulary.
pub const DEFAULT_CSS: &str = include_str!("default.css");

/// A theme compiled into Pyrite, chosen by name (`appearance.setTheme {"builtin": …}`).
#[derive(Clone, Copy, Debug, Serialize)]
pub struct BuiltinTheme {
    /// What themes are chosen by.
    pub name: &'static str,
    /// Its name in the settings.
    pub label: &'static str,
    /// The scheme it is made for: it is a light theme or a dark one.
    #[serde(serialize_with = "scheme_name")]
    pub scheme: Scheme,
    /// What it is, in a sentence.
    pub doc: &'static str,
    #[serde(skip)]
    /// Its stylesheet.
    pub css: &'static str,
}

fn scheme_name<S: serde::Serializer>(s: &Scheme, ser: S) -> Result<S::Ok, S::Error> {
    ser.serialize_str(s.name())
}

/// The themes shipped inside the binary (original work, like [`DEFAULT_CSS`]). Each layers over
/// the built-in theme, as a user's theme does.
pub const BUILTIN_THEMES: &[BuiltinTheme] = &[
    BuiltinTheme {
        name: "nocturne",
        label: "Nocturne",
        scheme: Scheme::Dark,
        doc: "a clear night: deep indigo, moonlit headings, amber accent, periwinkle links",
        css: include_str!("themes/nocturne.css"),
    },
    BuiltinTheme {
        name: "ember",
        label: "Ember",
        scheme: Scheme::Dark,
        doc: "embers in a hearth: warm charcoal, peach headings, coral accent, honey code",
        css: include_str!("themes/ember.css"),
    },
];

/// The built-in theme called `name`.
pub fn builtin_theme(name: &str) -> Option<&'static BuiltinTheme> {
    BUILTIN_THEMES.iter().find(|t| t.name.eq_ignore_ascii_case(name))
}

/// Parse a stylesheet and add the vocabulary's warnings (selectors that never match).
pub fn parse_linted(css: &str) -> Stylesheet {
    let mut sheet = parse(css);
    let room = parse::MAX_DIAGNOSTICS.saturating_sub(sheet.diagnostics.len());
    let warnings = vocab::lint(&sheet);
    sheet.diagnostics.extend(warnings.into_iter().take(room));
    sheet.diagnostics.sort_by_key(|d| d.line);
    sheet
}

/// Deepest style path accepted (deeper nodes inherit from the 64th).
pub const MAX_DEPTH: usize = 64;
const MAX_CACHE: usize = 8192;

/// Node states, as the pseudo-classes that select them.
pub struct State;

impl State {
    /// `:hover`.
    pub const HOVER: u8 = 1;
    /// `:focus`.
    pub const FOCUS: u8 = 2;
    /// `:active`.
    pub const ACTIVE: u8 = 4;
    /// `:disabled`.
    pub const DISABLED: u8 = 8;
    /// `:checked`.
    pub const CHECKED: u8 = 16;

    /// The pseudo-classes of the states, in bit order.
    pub const NAMES: [&'static str; 5] = ["hover", "focus", "active", "disabled", "checked"];

    /// The bit of the pseudo-class `name`, if it is a state.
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
/// nothing. A pseudo-element is a node of its own whose tag starts with `::`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node<'a> {
    /// What the node is: `editor`, `h2`, `strong`…
    pub tag: &'a str,
    /// Its classes.
    pub classes: &'a [&'a str],
    /// The states it is in, as bits of [`State`].
    pub state: u8,
}

impl<'a> Node<'a> {
    /// A node without classes.
    pub const fn new(tag: &'a str) -> Self {
        Node { tag, classes: &[], state: 0 }
    }

    /// A node with classes.
    pub const fn with(tag: &'a str, classes: &'a [&'a str]) -> Self {
        Node { tag, classes, state: 0 }
    }

    /// The same node in these states.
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

/// Four values, one per side of a box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Sides<T = f32> {
    /// The top side.
    pub top: T,
    /// The right side.
    pub right: T,
    /// The bottom side.
    pub bottom: T,
    /// The left side.
    pub left: T,
}

impl<T: Copy> Sides<T> {
    /// The same value on the four sides.
    pub const fn all(v: T) -> Self {
        Sides { top: v, right: v, bottom: v, left: v }
    }

    /// From `[top, right, bottom, left]`.
    pub const fn from(v: [T; 4]) -> Self {
        let [top, right, bottom, left] = v;
        Sides { top, right, bottom, left }
    }

    /// Its left and right sides swapped: a box turned for right-to-left text.
    #[must_use]
    pub const fn mirrored(self) -> Self {
        Sides { left: self.right, right: self.left, ..self }
    }

    /// Side `i`: 0 top, 1 right, 2 bottom, 3 left (anything else: left).
    pub fn at(&self, i: usize) -> T {
        match i {
            0 => self.top,
            1 => self.right,
            2 => self.bottom,
            _ => self.left,
        }
    }

    /// Set side `i`, as in CSS: 0 top, 1 right, 2 bottom, 3 left.
    pub fn set(&mut self, i: usize, v: T) {
        match i {
            0 => self.top = v,
            1 => self.right = v,
            2 => self.bottom = v,
            _ => self.left = v,
        }
    }
}

/// A border's line style. Every visible style is drawn as a solid line for now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LineStyle {
    #[default]
    /// No line.
    None,
    /// No line, like `none`.
    Hidden,
    /// A plain line.
    Solid,
    /// A dashed line.
    Dashed,
    /// A dotted line.
    Dotted,
    /// Two lines.
    Double,
}

impl LineStyle {
    /// Whether a line is drawn at all.
    pub fn visible(self) -> bool {
        !matches!(self, LineStyle::None | LineStyle::Hidden)
    }
}

/// Where a run of text sits on its line (`vertical-align`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VerticalAlign {
    #[default]
    /// On the line's baseline.
    Baseline,
    /// Raised: the top of the line (a footnote's number).
    Super,
    /// Lowered.
    Sub,
}

/// Everything a painter needs about one node, resolved to pixels and colours.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ComputedStyle {
    /// The text's colour.
    pub color: Rgba,
    /// The box's background.
    pub background: Rgba,
    /// Font families in order of preference; generic names: `sans-serif`, `serif`, `monospace`.
    pub font_family: Vec<String>,
    /// In pixels.
    pub font_size: f32,
    /// 1 to 1000; 400 is the normal weight.
    pub font_weight: u16,
    /// `font-style: italic`.
    pub italic: bool,
    /// `text-decoration: underline`.
    pub underline: bool,
    /// `text-decoration: line-through`.
    pub line_through: bool,
    /// The colour of underlines and strike-throughs (`None`: the text's).
    pub decoration_color: Option<Rgba>,
    /// A multiple of the font size.
    pub line_height: f32,
    /// Extra space between letters, in pixels.
    pub letter_spacing: f32,
    /// Where the run sits on its line.
    pub vertical_align: VerticalAlign,
    /// The caret's colour (`None`: `auto`, the text's).
    pub caret_color: Option<Rgba>,
    /// Room inside the box, in pixels.
    pub padding: Sides,
    /// Room outside the box, in pixels.
    pub margin: Sides,
    /// Border widths; 0 where the side has no visible style.
    pub border_width: Sides,
    /// How each side's line is drawn.
    pub border_style: Sides<LineStyle>,
    /// Each side's colour.
    pub border_color: Sides<Rgba>,
    /// The radius of the box's corners, in pixels.
    pub border_radius: f32,
    /// The widest the box may be, in pixels.
    pub max_width: Option<f32>,
    /// `display: none` on this node or an ancestor.
    pub hidden: bool,
    /// The node's opacity times its ancestors' (what a painter multiplies alpha by).
    pub opacity: f32,
    /// How far what the node draws is turned, in degrees, clockwise (`rotate`). Only icons a
    /// painter draws turn; a box or a text doesn't.
    pub rotate: f32,
    /// How large what the node draws is, its own size being 1 (`scale`). Only icons a painter
    /// draws grow or shrink.
    pub scale: f32,
    /// How what the node shows goes from one style to the next.
    pub transition: Arc<Transition>,
    /// What the node's look does by itself, with the keyframes the theme has for it.
    pub animation: Arc<Animation>,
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
            decoration_color: None,
            line_height: 1.2,
            letter_spacing: 0.0,
            vertical_align: VerticalAlign::Baseline,
            caret_color: None,
            padding: Sides::default(),
            margin: Sides::default(),
            border_width: Sides::default(),
            border_style: Sides::default(),
            border_color: Sides::all(Rgba::BLACK),
            border_radius: 0.0,
            max_width: None,
            hidden: false,
            opacity: 1.0,
            rotate: 0.0,
            scale: 1.0,
            transition: Arc::default(),
            animation: Arc::default(),
            vars: Arc::new(BTreeMap::new()),
        }
    }
}

impl ComputedStyle {
    /// The same style with its left and right sides swapped (padding, margins, borders) and
    /// turned the other way: the box of a right-to-left line, its quote bar and its indent on
    /// the right. Its animation's looks are turned too.
    #[must_use]
    pub fn mirrored(&self) -> ComputedStyle {
        let animation =
            if self.animation.animates() { Arc::new(self.animation.mirrored()) } else { Arc::clone(&self.animation) };
        ComputedStyle {
            padding: self.padding.mirrored(),
            margin: self.margin.mirrored(),
            border_width: self.border_width.mirrored(),
            border_style: self.border_style.mirrored(),
            border_color: self.border_color.mirrored(),
            rotate: -self.rotate,
            animation,
            ..self.clone()
        }
    }

    /// Every property at its CSS initial value (what `initial` sets). It differs from
    /// [`Default`] only where a value is resolved at the end of the cascade: border widths
    /// start at `medium` and become 0 on sides without a style.
    pub fn initial() -> ComputedStyle {
        ComputedStyle { border_width: Sides::all(props::MEDIUM), ..ComputedStyle::default() }
    }

    /// The inherited properties of `parent`, the others at their initial values.
    fn inherit(parent: &ComputedStyle) -> ComputedStyle {
        ComputedStyle {
            color: parent.color,
            font_family: parent.font_family.clone(),
            font_size: parent.font_size,
            font_weight: parent.font_weight,
            italic: parent.italic,
            // Not inherited in CSS but drawn through the descendants' text: inline text has
            // no box of its own here.
            underline: parent.underline,
            line_through: parent.line_through,
            decoration_color: parent.decoration_color,
            vertical_align: parent.vertical_align,
            line_height: parent.line_height,
            letter_spacing: parent.letter_spacing,
            caret_color: parent.caret_color,
            vars: Arc::clone(&parent.vars),
            ..ComputedStyle::initial()
        }
    }

    /// Its transition, to be changed.
    fn transition_mut(&mut self) -> &mut Transition {
        Arc::make_mut(&mut self.transition)
    }

    /// Its animation, to be changed.
    fn animation_mut(&mut self) -> &mut Animation {
        Arc::make_mut(&mut self.animation)
    }

    /// What CSS resolves at computed-value time: borders without a style have no width;
    /// `display: none` and `opacity` apply to the whole subtree.
    fn finish(&mut self, parent: &ComputedStyle) {
        for i in 0..4 {
            if !self.border_style.at(i).visible() {
                self.border_width.set(i, 0.0);
            }
        }
        self.hidden |= parent.hidden;
        self.opacity *= parent.opacity;
    }

    /// A custom property's value in scope (`--accent`), with `var()` resolved.
    pub fn var(&self, name: &str) -> Option<String> {
        substitute(self.vars.get(name)?, &self.vars)
    }

    /// A custom property read as a length in pixels (`--caret-width: 2px`).
    pub fn var_length(&self, name: &str) -> Option<f32> {
        let ctx = value::Ctx { em: self.font_size, rem: self.font_size, pct: None };
        value::length(&self.var(name)?, ctx)
    }

    /// Whether the first font family that names a generic family is `monospace`.
    pub fn is_monospace(&self) -> bool {
        self.font_family.iter().any(|f| f.eq_ignore_ascii_case("monospace"))
    }

    /// The caret's colour.
    pub fn caret(&self) -> Rgba {
        self.caret_color.unwrap_or(self.color)
    }

    /// Whether any side has a border to draw.
    pub fn has_border(&self) -> bool {
        (0..4).any(|i| self.border_width.at(i) > 0.0)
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
    /// Classes the root carries besides those its painter gives it ([`Theme::with_root_classes`]).
    root_classes: Vec<String>,
    version: u64,
    /// The `@keyframes` of the scheme by name: of two with one name, the later (in a later
    /// sheet, or later in one), as in CSS.
    keyframes: HashMap<String, Keyframes>,
}

impl Default for Theme {
    fn default() -> Self {
        Theme::new(vec![("default".into(), Arc::new(parse(DEFAULT_CSS)))], Scheme::Light)
    }
}

impl Theme {
    /// A theme of these stylesheets, later ones over earlier ones, in this scheme.
    pub fn new(sheets: Vec<(String, Arc<Stylesheet>)>, scheme: Scheme) -> Theme {
        let mut keyframes = HashMap::new();
        for (_, sheet) in &sheets {
            for k in sheet.keyframes.iter().filter(|k| k.scheme.is_none_or(|s| s == scheme)) {
                keyframes.insert(k.name.clone(), k.clone());
            }
        }
        let version = VERSION.fetch_add(1, Ordering::Relaxed);
        Theme { sheets, scheme, root_classes: Vec::new(), version, keyframes }
    }

    /// The same theme, whose root carries these classes too: what a rule such as `.wide-lines
    /// editor` waits for, a style the user switches on.
    pub fn with_root_classes(mut self, classes: &[String]) -> Theme {
        self.root_classes = classes.to_vec();
        self
    }

    /// The scheme it answers for.
    pub fn scheme(&self) -> Scheme {
        self.scheme
    }

    /// Different for each theme made: what a [`StyleCache`] notices a change by.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Its stylesheets, each with its name.
    pub fn sheets(&self) -> &[(String, Arc<Stylesheet>)] {
        &self.sheets
    }

    /// The class the root node carries for the scheme (`theme-light`, `theme-dark`).
    pub fn scheme_class(&self) -> &'static str {
        self.scheme.class()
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
        let (mut classes, mut classed) = (Vec::new(), Vec::new());
        let path = match path.split_first().filter(|_| !self.root_classes.is_empty()) {
            None => path,
            Some((root, rest)) => {
                classes.extend(root.classes.iter().copied().chain(self.root_classes.iter().map(String::as_str)));
                classed.push(Node { classes: &classes, ..*root });
                classed.extend_from_slice(rest);
                &classed
            }
        };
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
        for pass in 0..3u8 {
            if pass == 2 {
                // `currentColor`, the initial border colour, is the final colour.
                s.border_color = Sides::all(s.color);
            }
            for (_, _, _, d) in &decls {
                if d.name.starts_with("--") || !props::in_pass(&d.name, pass) {
                    continue;
                }
                let ok = match substitute(&d.value, &s.vars) {
                    Some(v) => props::apply(&mut s, parent, &d.name, &v, root, pass),
                    None => false,
                };
                if !ok {
                    // Valid when read, so `var()` made it invalid: the property is `unset`.
                    props::reset(&mut s, parent, &d.name, props::Keyword::Unset, pass);
                }
            }
        }
        if !s.animation.names.is_empty() {
            let found = |name: &str| self.keyframes.get(name);
            let resolved = s.animation.resolve(found, |keyframe| stop(&s, parent, keyframe, root));
            s.animation = Arc::new(resolved);
        }
        s.finish(parent);
        s
    }
}

/// What `keyframe` shows on the node styled `s` (not yet finished; its parent styled
/// `parent`): the node's style with the keyframe's declarations, read as the cascade reads
/// them (`var()`, `em`, `currentColor`). A declaration that `var()` makes invalid sets nothing.
fn stop(s: &ComputedStyle, parent: &ComputedStyle, keyframe: &Keyframe, root: f32) -> Stop {
    let mut shown = s.clone();
    let (mut sets, mut easing) = (Painted::default(), None);
    for pass in 0..3u8 {
        for d in keyframe.declarations.iter().filter(|d| props::in_pass(&d.name, pass)) {
            let Some(v) = substitute(&d.value, &s.vars) else { continue };
            if d.name == "animation-timing-function" {
                easing = Easing::parse(&v).or(easing);
            } else if props::apply(&mut shown, parent, &d.name, &v, root, pass)
                && let Some(property) = Animated::parse(&d.name)
            {
                sets = sets.with(property);
            }
        }
    }
    shown.finish(parent);
    Stop { offset: keyframe.offset, paint: Paint::of(&shown), sets, easing }
}

fn matches_compound(c: &Compound, node: &Node<'_>, index: usize) -> bool {
    (!c.root || index == 0)
        && c.tag.as_deref().is_none_or(|t| t.eq_ignore_ascii_case(node.tag))
        // `*` and class-only compounds don't match pseudo-elements: `::selection` must be named.
        && (c.tag.is_some() || !node.tag.starts_with("::"))
        && c.classes.iter().all(|k| node.classes.contains(&k.as_str()))
        && node.state & c.states == c.states
        && c.filters.iter().all(|f| {
            let any = f.list.iter().any(|x| matches_compound(x, node, index));
            if f.kind == FilterKind::Not { !any } else { any }
        })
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

/// Memoized styles by path, invalidated when the theme changes. One per painter.
///
/// A path asked for before costs one lookup of its key (its nodes written out, hashed with
/// [`KeyHasher`]) and no allocation: a frame asks for thousands.
#[derive(Debug, Default)]
pub struct StyleCache {
    version: u64,
    map: HashMap<String, Arc<ComputedStyle>, std::hash::BuildHasherDefault<KeyHasher>>,
    key: String,
}

impl StyleCache {
    /// An empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// The style of `path`'s last node. Each prefix of the path is cached too, so siblings
    /// share their ancestors' work.
    pub fn get(&mut self, theme: &Theme, path: &[Node<'_>]) -> Arc<ComputedStyle> {
        match path.split_first() {
            Some((root, rest)) => self.get_under(theme, *root, rest),
            None => Arc::new(ComputedStyle::default()),
        }
    }

    /// [`StyleCache::get`] of `root` followed by `path`, without making that path.
    pub fn get_under(&mut self, theme: &Theme, root: Node<'_>, path: &[Node<'_>]) -> Arc<ComputedStyle> {
        if self.version != theme.version || self.map.len() > MAX_CACHE {
            self.map.clear();
            self.version = theme.version;
        }
        let mut key = std::mem::take(&mut self.key);
        key.clear();
        root.key(&mut key);
        for node in path.iter().take(MAX_DEPTH.saturating_sub(1)) {
            key.push('>');
            node.key(&mut key);
        }
        let hit = self.map.get(key.as_str()).map(Arc::clone);
        self.key = key;
        if let Some(hit) = hit {
            return hit;
        }
        let mut full = Vec::with_capacity(path.len().saturating_add(1));
        full.push(root);
        full.extend_from_slice(path);
        self.compute_prefixes(theme, &full)
    }

    /// A path not cached: each prefix from the cache or cascaded, and cached.
    fn compute_prefixes(&mut self, theme: &Theme, path: &[Node<'_>]) -> Arc<ComputedStyle> {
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
            style = match self.map.get(key.as_str()) {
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

/// The hash of a [`StyleCache`] key: short strings the program writes (tags and classes, not
/// what a document says), so a fast multiply-rotate hash rather than the default SipHash,
/// which resists keys chosen to collide and costs several times more.
#[derive(Debug, Default, Clone, Copy)]
pub struct KeyHasher(u64);

impl std::hash::Hasher for KeyHasher {
    fn write(&mut self, bytes: &[u8]) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        let (words, rest) = bytes.as_chunks::<8>();
        for w in words {
            self.0 = (self.0.rotate_left(5) ^ u64::from_le_bytes(*w)).wrapping_mul(K);
        }
        for &b in rest {
            self.0 = (self.0.rotate_left(5) ^ u64::from(b)).wrapping_mul(K);
        }
    }

    fn finish(&self) -> u64 {
        self.0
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

        /// Whatever a theme asks of a transition, how far it has gone is a number, and it ends.
        #[test]
        fn hostile_transitions_end(
            value in "(all|color|none|, |[0-9]{1,9}(\\.|e)?[0-9]?m?s |-?[0-9]{1,3}ms |cubic-bezier\\([0-9.e,-]{0,20}\\) |var\\(--x\\) ){0,8}",
            elapsed in proptest::num::f32::ANY,
        ) {
            let s = theme(&format!(":root {{ --x: {value} }} p {{ transition: {value} }}")).compute(&[Node::new("app"), Node::new("p")]);
            if let Some(t) = s.transition.of(transition::Animated::Color) {
                prop_assert!(t.end() > 0.0 && t.end() <= 2.0 * transition::MAX_SECONDS);
                prop_assert!(t.progress(elapsed).is_finite() || elapsed.is_nan());
                prop_assert_eq!(t.progress(t.end() + 1.0), 1.0);
            }
        }

        /// Whatever a theme asks of an animation and its keyframes, what shows is a look, at
        /// any time.
        #[test]
        fn hostile_animations_show_a_look(
            value in "(a|b|none|infinite|alternate|reverse|both|forwards|, |[0-9]{1,4}(\\.[0-9])? |-?[0-9]{1,3}m?s |steps\\([0-9,a-z -]{0,12}\\) |ease-in |var\\(--x\\) ){0,8}",
            frames in "((from|to|[0-9]{1,3}%|-1%)(, ?[0-9]{1,3}%)?\\{ ?((opacity|rotate|scale|color|border-radius|padding|animation-timing-function): ?(-?[0-9]{1,4}(\\.[0-9])?(deg|turn|px|%)?|red|steps\\([0-9]\\)|var\\(--x\\)|inherit) ?;? ?){0,3}\\} ?){0,6}",
            elapsed in proptest::num::f64::ANY,
        ) {
            let css = format!(":root {{ --x: 2 }} @keyframes a {{ {frames} }} @keyframes b {{ to {{ rotate: 1turn }} }} p {{ animation: {value} }}");
            let s = theme(&css).compute(&[Node::new("app"), Node::new("p")]);
            let shown = s.animation.at(elapsed, Paint::of(&s)).paint.over(&s);
            prop_assert!(shown.opacity.is_finite() && (0.0..=1.0).contains(&shown.opacity));
            prop_assert!(shown.rotate.is_finite() && shown.scale.is_finite() && shown.border_radius.is_finite());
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
    fn borders_need_a_style_and_default_to_the_current_colour() {
        let t = theme(
            "p { color: #010203; border: 2px } li { border-left: 3px solid; border-bottom: 1px dashed red } \
             pre { border-style: solid; border-width: 1px 2px }",
        );
        let p = t.compute(&[Node::new("p")]);
        assert!(!p.has_border());
        let li = t.compute(&[Node::new("li")]);
        assert_eq!((li.border_width.left, li.border_width.bottom, li.border_width.top), (3.0, 1.0, 0.0));
        assert_eq!(li.border_color.bottom, Rgba::rgb(255, 0, 0));
        assert_eq!(li.border_color.left, Rgba::BLACK);
        let pre = t.compute(&[Node::new("pre")]);
        assert_eq!(pre.border_width, Sides::from([1.0, 2.0, 1.0, 2.0]));
    }

    #[test]
    fn shorthands_and_longhands_follow_source_order() {
        let t = theme(
            "p { font-weight: bold; font: italic 20px/2 serif } \
             h1 { font: 20px serif; font-weight: 900; padding: 1em; padding-left: 0 } \
             h2 { font-size: 10px; padding: 1em; font-size: 20px }",
        );
        let p = t.compute(&[Node::new("p")]);
        assert_eq!((p.font_weight, p.italic, p.font_size, p.line_height), (400, true, 20.0, 2.0));
        assert_eq!(p.font_family, vec!["serif".to_string()]);
        let h1 = t.compute(&[Node::new("h1")]);
        assert_eq!((h1.font_weight, h1.padding.top, h1.padding.left), (900, 20.0, 0.0));
        // `em` lengths use the element's final font size, wherever it is declared.
        assert_eq!(t.compute(&[Node::new("h2")]).padding.top, 20.0);
    }

    #[test]
    fn css_wide_keywords_work_on_every_property() {
        let t = theme(
            "app { padding: 5px; border: 1px solid red; color: blue; opacity: 0.5 } \
             p { padding: inherit; border: inherit; color: initial } em { color: unset; padding: unset }",
        );
        let p = t.compute(&[Node::new("app"), Node::new("p")]);
        assert_eq!((p.padding.left, p.border_width.top, p.color), (5.0, 1.0, Rgba::BLACK));
        let em = t.compute(&[Node::new("app"), Node::new("p"), Node::new("em")]);
        assert_eq!((em.color, em.padding.left), (Rgba::BLACK, 0.0));
    }

    #[test]
    fn a_var_that_fails_makes_the_property_unset() {
        let t = theme(":root { --w: red; color: green } p { color: blue; color: var(--w2); padding: var(--w) }");
        let p = t.compute(&[Node::new("app"), Node::new("p")]);
        // Not blue: the winning declaration is invalid at computed-value time, so `color` is
        // unset (inherited from the root).
        assert_eq!(p.color, Rgba::rgb(0, 128, 0));
        assert_eq!(p.padding.left, 0.0);
    }

    #[test]
    fn display_none_and_opacity_apply_to_the_subtree() {
        let t = theme("a { display: none; opacity: 0.5 } strong { opacity: 50% }");
        let s = t.compute(&[Node::new("p"), Node::new("a"), Node::new("strong")]);
        assert!(s.hidden);
        assert_eq!(s.opacity, 0.25);
    }

    #[test]
    fn selection_pseudo_element_and_functional_pseudo_classes() {
        let t = theme(
            "::selection { background: red } h1::selection { background: blue } \
             li:not(.done) { color: red } :is(h1, h2) > em { color: blue } :where(.task) { color: green }",
        );
        let sel = |line: &'static str| t.compute(&[Node::new("editor"), Node::new(line), Node::new("::selection")]);
        assert_eq!(sel("p").background, Rgba::rgb(255, 0, 0));
        assert_eq!(sel("h1").background, Rgba::rgb(0, 0, 255));
        // `*` and classes alone never select a pseudo-element.
        let t2 = theme("* { background: red } .x { color: red }");
        assert_eq!(t2.compute(&[Node::new("p"), Node::new("::selection")]).background, Rgba::TRANSPARENT);
        assert_eq!(t.compute(&[Node::with("li", &["task"])]).color, Rgba::rgb(255, 0, 0));
        assert_eq!(t.compute(&[Node::with("li", &["task", "done"])]).color, Rgba::rgb(0, 128, 0));
        assert_eq!(t.compute(&[Node::new("h2"), Node::new("em")]).color, Rgba::rgb(0, 0, 255));
    }

    /// `transition` goes through the cascade as any property: `var()` in it, a longhand over the
    /// shorthand; what `var()` makes invalid leaves no transition.
    #[test]
    fn transitions_cascade_with_variables() {
        use transition::{Animated, Timing};
        let css = ":root { --fast: 120ms; --bad: -5s } * { transition: all var(--fast) ease-in-out } \
                   button { transition-property: color } h1 { transition: color var(--bad) }";
        let t = theme(css);
        let of = |t: &Theme, tag: &'static str, p| {
            t.compute(&[Node::new("app"), Node::new(tag)]).transition.of(p).map(Timing::end)
        };
        assert_eq!(of(&t, "item", Animated::Color), Some(0.12));
        assert_eq!(of(&t, "button", Animated::Color), Some(0.12));
        assert_eq!(of(&t, "button", Animated::Opacity), None);
        assert_eq!(of(&t, "h1", Animated::Color), None);
        // Not inherited.
        let t = theme("item { transition: all 1s }");
        let span = t.compute(&[Node::new("item"), Node::new("span")]);
        assert_eq!(span.transition.of(Animated::Color), None);
    }

    /// `* { transition: none }` in a snippet stops them all, and one variable paces them all:
    /// the built-in theme never asks for one with a selector that would win.
    #[test]
    fn one_line_changes_every_transition_of_the_builtin_theme() {
        use transition::{Animated, Timing};
        let with = |css: &str| {
            let sheets =
                vec![("default".into(), Arc::new(parse(DEFAULT_CSS))), ("snippet".into(), Arc::new(parse(css)))];
            Theme::new(sheets, Scheme::Light)
        };
        let ends = |t: &Theme| -> Vec<Option<f32>> {
            let root = Node::with("app", &["theme-light"]);
            vocab::NODES
                .iter()
                .filter(|n| !n.tag.starts_with("::"))
                .flat_map(|n| n.classes.iter().map(|c| (n.tag, std::slice::from_ref(c))).chain([(n.tag, &[][..])]))
                .map(|(tag, classes)| t.compute(&[root, Node::with(tag, classes)]))
                .flat_map(|s| [Animated::Color, Animated::Width].map(|p| s.transition.of(p).map(Timing::end)))
                .collect()
        };
        assert!(ends(&with("")).iter().all(|e| e.is_some_and(|s| s <= 0.2)), "quick, everywhere");
        assert!(ends(&with("* { transition: none }")).iter().all(Option::is_none));
        assert!(ends(&with(":root { --transition-fast: 0ms }")).iter().all(Option::is_none));
    }

    /// The cascade finds each name's keyframes in the theme: of two with one name the later,
    /// in the scheme shown; and reads them for the node, its variables and its colour.
    #[test]
    fn animations_find_their_keyframes_in_the_theme() {
        let sheets = |css: &[&str]| -> Vec<(String, Arc<Stylesheet>)> {
            css.iter().map(|c| ("t".to_string(), Arc::new(parse(c)))).collect()
        };
        let base = "@keyframes glow { to { color: var(--glow); border-color: currentColor } } \
                    @keyframes fade { to { opacity: 0 } } @keyframes fade { to { opacity: 0.5 } } \
                    :root { --glow: #0000ff } p { color: #ff0000; animation: glow 1s linear forwards, fade 1s linear forwards } \
                    em { --glow: #00ff00 } \
                    @media (prefers-color-scheme: dark) { @keyframes glow { to { color: #ffffff } } }";
        let end = |t: &Theme, path: &[Node<'_>]| {
            let s = t.compute(path);
            s.animation.at(1.0, Paint::of(&s)).paint.over(&s)
        };
        let light = Theme::new(sheets(&[base]), Scheme::Light);
        let p = end(&light, &[Node::new("app"), Node::new("p")]);
        assert_eq!((p.color, p.opacity), (Rgba::rgb(0, 0, 255), 0.5), "the later `fade`");
        assert_eq!(p.border_color.top, Rgba::rgb(0, 0, 255), "`currentColor` is the keyframe's colour");
        let em = end(&light, &[Node::new("app"), Node::new("p"), Node::new("em")]);
        assert_eq!(em.color, Rgba::rgb(255, 0, 0), "not inherited");
        let em = end(&light, &[Node::new("app"), Node::with("em", &[])]);
        assert!(!em.animation.animates());
        let t = theme(&format!("{base} em {{ animation: glow 1s linear forwards }}"));
        let em = end(&t, &[Node::new("app"), Node::new("em")]);
        assert_eq!(em.color, Rgba::rgb(0, 255, 0), "the node's own `--glow`");
        let dark = Theme::new(sheets(&[base]), Scheme::Dark);
        assert_eq!(end(&dark, &[Node::new("app"), Node::new("p")]).color, Rgba::rgb(255, 255, 255));
        let later = Theme::new(sheets(&[base, "@keyframes fade { to { opacity: 0.25 } }"]), Scheme::Light);
        assert_eq!(end(&later, &[Node::new("app"), Node::new("p")]).opacity, 0.25, "a later sheet's");
        let none = Theme::new(sheets(&[base, "p { animation: none }"]), Scheme::Light);
        assert!(!none.compute(&[Node::new("app"), Node::new("p")]).animation.animates());
    }

    /// A right-to-left box turns the other way, and so does its animation.
    #[test]
    fn a_turned_style_turns_its_animation() {
        let t =
            theme("@keyframes tilt { to { rotate: 90deg } } p { rotate: 30deg; animation: tilt 1s linear forwards }");
        let s = t.compute(&[Node::new("p")]).mirrored();
        assert_eq!(s.rotate, -30.0);
        assert_eq!(s.animation.at(1.0, Paint::of(&s)).paint.over(&s).rotate, -90.0);
        let mut cache = StyleCache::new();
        assert_eq!(*cache.get(&t, &[Node::new("p")]), t.compute(&[Node::new("p")]), "the cache keeps it");
    }

    /// `* { animation: none !important }` stops every animation a theme asks for, whatever its
    /// selector.
    #[test]
    fn one_line_stops_every_animation() {
        let css = "@keyframes spin { to { rotate: 1turn } } sidebar item.is-active { animation: spin 1s infinite }";
        let path = [Node::new("app"), Node::new("sidebar"), Node::with("item", &["is-active"])];
        assert!(theme(css).compute(&path).animation.animates());
        let off = Theme::new(
            vec![
                ("t".into(), Arc::new(parse(css))),
                ("snippet".into(), Arc::new(parse("* { animation: none !important }"))),
            ],
            Scheme::Light,
        );
        assert!(!off.compute(&path).animation.animates());
    }

    #[test]
    fn color_mix_and_calc_resolve_with_variables() {
        let t = theme(
            ":root { --accent: #2f6f5e; --sel: color-mix(in srgb, var(--accent) 25%, transparent); --gap: 4px } \
             p { background: var(--sel); padding: calc(var(--gap) * 2 + 1em) }",
        );
        let p = t.compute(&[Node::new("app"), Node::new("p")]);
        assert_eq!(p.background.hex(), "#2f6f5e40");
        assert_eq!(p.padding.top, 24.0);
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

    /// A theme is for light, dark or both, as its rules say: `.theme-dark` (or
    /// `.theme-light`) on every selector, or `@media (prefers-color-scheme: …)`; anything else
    /// is for both.
    #[test]
    fn a_theme_knows_the_schemes_it_is_made_for() {
        let v = |css: &str| parse(css).variants();
        let (light, dark) = (Variants { light: true, dark: false }, Variants { light: false, dark: true });
        assert_eq!(v(".theme-dark { --accent: red } .theme-dark editor h1 { color: blue }"), dark);
        assert_eq!(v("@media (prefers-color-scheme: light) { :root { --accent: red } }"), light);
        assert_eq!(v(".theme-light p { color: red } .theme-dark p { color: blue }"), Variants::BOTH);
        assert_eq!(v(":root { --accent: red }"), Variants::BOTH);
        // A rule for both (a selector without the class) makes the theme for both.
        assert_eq!(v(".theme-dark p, editor p { color: red }"), Variants::BOTH);
        assert_eq!(v(""), Variants::BOTH);
        assert_eq!(dark.only(), Some(Scheme::Dark));
        assert_eq!(Variants::BOTH.only(), None);
        assert_eq!(Scheme::parse("dark").map(Scheme::other), Some(Scheme::Light));
    }

    /// The shipped themes read without a single diagnostic, only set documented variables,
    /// and keep to their scheme (Light Mode stays the built-in light theme).
    #[test]
    fn the_builtin_themes_are_clean_and_scoped_to_their_scheme() {
        let known: Vec<&str> = vocab::VARIABLES.iter().map(|v| v.name).collect();
        for t in BUILTIN_THEMES {
            let sheet = parse_linted(t.css);
            assert_eq!(sheet.diagnostics, vec![], "{}", t.name);
            assert_eq!(sheet.variants().only(), Some(t.scheme), "{}: made for the scheme it says", t.name);
            for r in &sheet.rules {
                for d in r.declarations.iter().filter(|d| d.name.starts_with("--")) {
                    assert!(known.contains(&d.name.as_str()), "{}: {} is not a documented variable", t.name, d.name);
                }
                for sel in &r.selectors {
                    let root = sel.parts.last().map(|(c, _)| c);
                    assert!(
                        root.is_some_and(|c| c.classes == ["theme-dark"]),
                        "{}: line {} is not under .theme-dark",
                        t.name,
                        r.line
                    );
                }
            }
            let sheets =
                vec![("default".to_string(), Arc::new(parse(DEFAULT_CSS))), (t.name.to_string(), Arc::new(sheet))];
            let dark = Theme::new(sheets.clone(), Scheme::Dark);
            let light = Theme::new(sheets, Scheme::Light);
            let p = |th: &Theme, cls: &'static [&'static str]| {
                th.compute(&[Node::with("app", cls), Node::new("editor"), Node::new("p")])
            };
            assert_ne!(
                p(&dark, &["theme-dark"]),
                Theme::default().compute(&[Node::with("app", &["theme-dark"]), Node::new("editor"), Node::new("p")])
            );
            assert_eq!(
                p(&light, &["theme-light"]).color,
                Theme::default()
                    .compute(&[Node::with("app", &["theme-light"]), Node::new("editor"), Node::new("p")])
                    .color
            );
        }
        assert!(builtin_theme("Nocturne").is_some());
        assert!(builtin_theme("default").is_none());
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
