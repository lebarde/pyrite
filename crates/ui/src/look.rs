//! The CSS theme, applied to egui: fonts, text formats, widget visuals. The only place the UI
//! turns styles into egui types; widgets ask for a style path, never for a colour.
//!
//! A colour chosen in a widget would be out of every theme's reach, and nobody would know until
//! someone wrote a theme: a test paints the whole window and refuses a node the vocabulary lacks
//! (`the_ui_only_paints_nodes_of_the_vocabulary`).

use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter, Rect, Stroke, StrokeKind,
    TextFormat, pos2,
};
use pyrite_engine::style::transition::{Animated, Timing};
use pyrite_engine::style::{ComputedStyle, Node, Rgba, State, StyleCache, Theme};
use pyrite_engine::system_fonts::{self, Family, STYLES, style_slot};

use crate::transition::{Moved, Transitions};

/// The bundled fonts ([`pyrite_engine::render::fonts`]), one egui family per face. Read when
/// the fonts are installed, not copied into a table of this crate: a table built at compile time
/// would hold its own copy of every font (megabytes) in the binary.
fn bundled_fonts() -> [(&'static str, &'static [u8]); 11] {
    use pyrite_engine::render::fonts as f;
    [
        ("math", pyrite_engine::render::math::FONT),
        ("sans", f::SANS),
        ("sans-bold", f::SANS_BOLD),
        ("sans-italic", f::SANS_ITALIC),
        ("sans-bold-italic", f::SANS_BOLD_ITALIC),
        ("serif", f::SERIF),
        ("serif-bold", f::SERIF_BOLD),
        ("serif-italic", f::SERIF_ITALIC),
        ("serif-bold-italic", f::SERIF_BOLD_ITALIC),
        ("mono", f::MONO),
        ("mono-bold", f::MONO_BOLD),
    ]
}

/// Register the bundled fonts: one egui family per face, egui's own fonts as fallbacks
/// (symbols, emoji). The default proportional and monospace families use them too. Right-to-left
/// text is put in its order from then on (the `bidi` module).
pub fn install_fonts(ctx: &egui::Context) {
    install_fonts_with(ctx, &[]);
    crate::bidi::install(ctx);
}

/// A system family egui holds (see [`Look::sync_fonts`]).
#[derive(Clone)]
struct SystemFamily {
    name: String,
    /// Its egui families, by [`style_slot`].
    styles: [FontFamily; STYLES],
    /// The egui font each style shows in: the closest face the family has.
    faces: [Option<String>; STYLES],
    /// Its faces' data, by egui font name.
    data: Vec<(String, Arc<FontData>)>,
}

impl SystemFamily {
    /// Read the family's faces. `None` when it has none that can be read.
    fn load(family: &Family) -> Option<SystemFamily> {
        let key = |slot: usize| format!("system-{}-{slot}", family.name);
        let mut data = Vec::new();
        for slot in 0..STYLES {
            if let Some(f) = family.load(slot) {
                let mut font = FontData::from_owned(f.bytes);
                font.index = f.index;
                data.push((key(slot), Arc::new(font)));
            }
        }
        if data.is_empty() {
            return None;
        }
        Some(SystemFamily {
            name: family.name.clone(),
            styles: [0, 1, 2, 3].map(|slot| FontFamily::Name(format!("{}-style", key(slot)).into())),
            faces: [0, 1, 2, 3].map(|slot| family.closest(slot).map(key)),
            data,
        })
    }
}

/// The egui names of the Arabic fonts.
const ARABIC: &str = "arabic";
const ARABIC_BOLD: &str = "arabic-bold";

/// [`install_fonts`], and the system families `system` beside them (with the same fallbacks).
fn install_fonts_with(ctx: &egui::Context, system: &[SystemFamily]) {
    let mut defs = FontDefinitions::default();
    // The user's language may need a script the bundled fonts don't draw (Chinese, Japanese,
    // Korean, Armenian, Georgian): the system's font for it comes after them in every family.
    // Looked for once per process (a CJK collection is tens of megabytes).
    static SCRIPT: std::sync::OnceLock<Option<pyrite_engine::io::SystemFont>> = std::sync::OnceLock::new();
    let script = SCRIPT.get_or_init(|| pyrite_engine::io::script_font(pyrite_i18n::language()));
    // Arabic, which Liberation doesn't draw (it draws Hebrew), comes after the text's font: in
    // any language, a note may hold some.
    let mut extra: Vec<String> = vec![ARABIC.into()];
    defs.font_data.insert(ARABIC.into(), Arc::new(FontData::from_static(pyrite_engine::render::fonts::ARABIC)));
    defs.font_data
        .insert(ARABIC_BOLD.into(), Arc::new(FontData::from_static(pyrite_engine::render::fonts::ARABIC_BOLD)));
    if let Some(f) = script {
        let mut data = FontData::from_owned(f.bytes.clone());
        data.index = f.index;
        defs.font_data.insert("script".into(), Arc::new(data));
        extra.push("script".into());
        pyrite_engine::log::debug(&format!("fonts: {} (face {}) for the language's script", f.name, f.index));
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        if let Some(chain) = defs.families.get_mut(&family) {
            chain.extend(extra.iter().cloned());
        }
    }
    let fallbacks: Vec<String> = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, bytes) in bundled_fonts() {
        defs.font_data.insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
        let mut chain = vec![name.to_string()];
        if name.contains("bold") {
            chain.push(ARABIC_BOLD.into());
        }
        chain.extend(fallbacks.iter().cloned());
        defs.families.insert(FontFamily::Name(name.into()), chain);
    }
    for family in system {
        for (name, data) in &family.data {
            defs.font_data.insert(name.clone(), Arc::clone(data));
        }
        for (style, face) in family.styles.iter().zip(&family.faces) {
            let mut chain: Vec<String> = face.iter().cloned().collect();
            chain.extend(fallbacks.iter().cloned());
            defs.families.insert(style.clone(), chain);
        }
    }
    if let Some(p) = defs.families.get_mut(&FontFamily::Proportional) {
        p.insert(0, "sans".into());
    }
    if let Some(m) = defs.families.get_mut(&FontFamily::Monospace) {
        m.insert(0, "mono".into());
    }
    ctx.set_fonts(defs);
}

/// How far from a resizable edge (a side panel's, the line between two panes) the pointer
/// catches it, each side, in points.
pub const GRAB: f32 = 6.0;

/// The cursor a frame asks the system for, in place of `icon`: one that every system can
/// draw. Under X11 without a cursor theme (XFCE on NixOS names a `default` theme that isn't
/// installed) only X's core cursors exist, and the names winit tries for egui's two-way
/// arrows (`ew-resize`, `h_double_arrow`, `size_hor`…) aren't among them: the pointer would
/// keep its arrow (owner's bug, 2026-11-10). A column's or a row's resize cursor and the
/// corners' fall back on core cursors (`sb_h_double_arrow`, `bottom_right_corner`…); themes
/// draw them as the same two-way arrows.
pub fn portable_cursor(icon: egui::CursorIcon) -> egui::CursorIcon {
    use egui::CursorIcon as C;
    match icon {
        C::ResizeHorizontal => C::ResizeColumn,
        C::ResizeVertical => C::ResizeRow,
        C::ResizeNwSe => C::ResizeSouthEast,
        C::ResizeNeSw => C::ResizeNorthEast,
        other => other,
    }
}

/// A stylesheet's colour, as egui takes it.
pub fn color(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// A colour of the node styled `s`, faded by the node's opacity.
pub fn tint(c: Rgba, s: &ComputedStyle) -> Color32 {
    color(c.fade(s.opacity))
}

/// The state a button is in: greyed, pressed, or under the pointer.
pub fn button_state(resp: &egui::Response, enabled: bool) -> u8 {
    if !enabled {
        State::DISABLED
    } else if resp.is_pointer_button_down_on() {
        State::HOVER | State::ACTIVE
    } else if resp.hovered() {
        State::HOVER
    } else {
        0
    }
}

fn radius(s: &ComputedStyle) -> CornerRadius {
    CornerRadius::same(s.border_radius.round().clamp(0.0, 64.0) as u8)
}

/// Paint a node's box: its background (rounded by `border-radius`), then its borders. Every
/// painter goes through here, so a box property means the same on every node.
pub fn paint_box(painter: &Painter, r: Rect, s: &ComputedStyle) {
    if s.hidden {
        return;
    }
    if s.background.a > 0 {
        painter.rect_filled(r, radius(s), tint(s.background, s));
    }
    paint_borders(painter, r, s);
}

/// A box's borders, each side in its width and colour, inside the box. Four equal sides are
/// one rounded stroke; otherwise each side is a straight line.
pub fn paint_borders(painter: &Painter, r: Rect, s: &ComputedStyle) {
    if s.hidden || !s.has_border() {
        return;
    }
    let (w, c) = (s.border_width, s.border_color);
    if w.top == w.right
        && w.top == w.bottom
        && w.top == w.left
        && c.top == c.right
        && c.top == c.bottom
        && c.top == c.left
    {
        painter.rect_stroke(r, radius(s), Stroke::new(w.top, tint(c.top, s)), StrokeKind::Inside);
        return;
    }
    // Each side a filled band on whole pixels: lines meet at the corners without the
    // anti-aliased ends of strokes reaching past them.
    let ppp = painter.pixels_per_point().max(0.1);
    // A band starts on a pixel and is at least one pixel thick.
    let snap = |v: f32| (v * ppp).round() / ppp;
    let thick = |v: f32| (v * ppp).round().max(1.0) / ppp;
    let side = |width: f32, col: Rgba, band: Rect| {
        if width > 0.0 {
            let min = pos2(snap(band.left()), snap(band.top()));
            let size = egui::vec2(thick(band.width()), thick(band.height()));
            painter.rect_filled(Rect::from_min_size(min, size), 0.0, tint(col, s));
        }
    };
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    side(w.left, c.left, Rect::from_min_max(pos2(l, t), pos2(l + w.left, b)));
    side(w.right, c.right, Rect::from_min_max(pos2(rt - w.right, t), pos2(rt, b)));
    side(w.top, c.top, Rect::from_min_max(pos2(l, t), pos2(rt, t + w.top)));
    side(w.bottom, c.bottom, Rect::from_min_max(pos2(l, b - w.bottom), pos2(rt, b)));
}

/// What is inside a node's borders: its padding plus its border widths.
pub fn inset(s: &ComputedStyle) -> egui::Margin {
    let m = |v: f32| v.round().clamp(0.0, 127.0) as i8;
    egui::Margin {
        left: m(s.padding.left + s.border_width.left),
        right: m(s.padding.right + s.border_width.right),
        top: m(s.padding.top + s.border_width.top),
        bottom: m(s.padding.bottom + s.border_width.bottom),
    }
}

/// An egui frame for a panel styled `s`: its background, radius and inset. The borders are
/// painted after the panel (egui frames have one stroke for all sides): see [`paint_borders`].
pub fn frame(s: &ComputedStyle) -> egui::Frame {
    egui::Frame::NONE.fill(tint(s.background, s)).corner_radius(radius(s)).inner_margin(inset(s))
}

/// The kind of face a CSS family name asks for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Face {
    Sans,
    Serif,
    Mono,
}

/// What a family name of `font-family` is, if Pyrite can tell: `sans-serif` and the names with
/// "sans" are sans (before "serif": `sans-serif` has both), the mono ones mono, the other serif
/// ones (`serif`, Libertinus Serif) serif; a bundled family by its own name (Liberation Sans).
fn face_of(name: &str) -> Option<Face> {
    // (Asked for each text run of each frame: no lowercase copy.)
    let has = |word: &str| name.as_bytes().windows(word.len()).any(|w| w.eq_ignore_ascii_case(word.as_bytes()));
    if has("mono") || has("courier") {
        Some(Face::Mono)
    } else if has("sans") || has("liberation") {
        Some(Face::Sans)
    } else if has("serif") || has("libertinus") {
        Some(Face::Serif)
    } else {
        None
    }
}

/// The egui family of a computed style: the first family of `font-family` Pyrite knows (sans,
/// serif or monospace), with its weight and slant. Without the bundled fonts (`named: false`,
/// before they are loaded) egui's default families.
pub fn family(s: &ComputedStyle, named: bool) -> FontFamily {
    family_among(s, named, &[])
}

/// [`family`], a family of `system` taken by its name: the first name of `font-family` that
/// is a system family or a kind of face decides.
fn family_among(s: &ComputedStyle, named: bool, system: &[SystemFamily]) -> FontFamily {
    let bold = s.font_weight >= 600;
    let of_system = |f: &String| system.iter().find(|y| y.name.eq_ignore_ascii_case(f));
    let first = s.font_family.iter().find(|f| of_system(f).is_some() || face_of(f).is_some());
    if named && let Some(style) = first.and_then(of_system).and_then(|y| y.styles.get(style_slot(bold, s.italic))) {
        return style.clone();
    }
    let face = first.and_then(|f| face_of(f)).unwrap_or(Face::Sans);
    if !named {
        return if face == Face::Mono { FontFamily::Monospace } else { FontFamily::Proportional };
    }
    let slot = match (face, bold, s.italic) {
        // Liberation Mono has no italic.
        (Face::Mono, true, _) => 1,
        (Face::Mono, false, _) => 0,
        (Face::Sans, true, true) => 5,
        (Face::Sans, true, false) => 4,
        (Face::Sans, false, true) => 3,
        (Face::Sans, false, false) => 2,
        (Face::Serif, true, true) => 9,
        (Face::Serif, true, false) => 8,
        (Face::Serif, false, true) => 7,
        (Face::Serif, false, false) => 6,
    };
    // Made once: a family's name is shared, not allocated for each text run.
    static FAMILIES: std::sync::OnceLock<Vec<FontFamily>> = std::sync::OnceLock::new();
    let families = FAMILIES.get_or_init(|| BUNDLED_FAMILIES.iter().map(|n| FontFamily::Name((*n).into())).collect());
    families.get(slot).cloned().unwrap_or(FontFamily::Proportional)
}

/// The bundled families' names, in the order [`family_among`] numbers them.
const BUNDLED_FAMILIES: [&str; 10] = [
    "mono",
    "mono-bold",
    "sans",
    "sans-italic",
    "sans-bold",
    "sans-bold-italic",
    "serif",
    "serif-italic",
    "serif-bold",
    "serif-bold-italic",
];

/// The family rendered math is painted in (STIX Two Math, once loaded).
pub fn math_family(named: bool) -> FontFamily {
    if named { FontFamily::Name("math".into()) } else { FontFamily::Proportional }
}

/// A text format for a run in the style `s`, in `font`.
fn text_format(s: &ComputedStyle, font: FontId) -> TextFormat {
    let c = tint(s.color, s);
    let deco = Stroke::new((s.font_size / 14.0).max(1.0), s.decoration_color.map_or(c, |d| tint(d, s)));
    TextFormat {
        font_id: font,
        extra_letter_spacing: s.letter_spacing,
        line_height: Some((s.font_size * s.line_height).round()),
        color: c,
        background: tint(s.background, s),
        underline: if s.underline { deco } else { Stroke::NONE },
        strikethrough: if s.line_through { deco } else { Stroke::NONE },
        valign: match s.vertical_align {
            pyrite_engine::style::VerticalAlign::Super => egui::Align::TOP,
            pyrite_engine::style::VerticalAlign::Sub | pyrite_engine::style::VerticalAlign::Baseline => {
                egui::Align::BOTTOM
            }
        },
        ..TextFormat::default()
    }
}

/// The theme and a style cache for one window.
pub struct Look {
    /// The theme painted with.
    pub theme: Arc<Theme>,
    cache: StyleCache,
    /// The theme version egui's visuals were last set from.
    visuals_for: u64,
    /// The bundled font families can be used (they are loaded one frame after installing).
    pub fonts_ready: bool,
    /// The system families the settings ask for ([`Look::sync_fonts`]).
    wanted_fonts: Vec<String>,
    /// Every system family given to egui so far: it keeps them all, so that a text laid out
    /// meanwhile never names a family egui no longer has (egui panics on that).
    held_fonts: Vec<SystemFamily>,
    /// Those in use.
    system: Vec<SystemFamily>,
    /// Those to use from the next frame on (egui takes new fonts at the start of a frame).
    next_system: Option<Vec<SystemFamily>>,
    /// How many times egui rebuilt its glyph atlas (see [`Look::watch_atlas`]).
    atlas_epoch: u64,
    /// The atlas' fill ratio at the end of the last frame, and the scale it was drawn at.
    atlas_seen: (f32, f32),
    /// A text laid out at every frame: egui answers the very same one until it makes its fonts, and
    /// their atlas, again.
    atlas_probe: Option<Arc<egui::Galley>>,
    /// The window's styles turned for a right-to-left language ([`Look::style`]), by the
    /// address of the style turned (kept alive with it).
    mirrored: std::collections::HashMap<usize, (Arc<ComputedStyle>, Arc<ComputedStyle>)>,
    /// Drawn for a finger (a touch screen's): see [`Look::target`].
    pub finger: bool,
    /// What is on its way from one style to another.
    transitions: Transitions,
    /// Nodes asked for that are not in the style tree's vocabulary (tests check it stays
    /// empty: a theme must be able to reach every node the UI paints).
    #[cfg(test)]
    pub unknown: std::collections::BTreeSet<String>,
}

/// How many turned styles [`Look::style`] keeps before it starts again (a theme's change
/// leaves old ones behind).
const MIRRORED_KEPT: usize = 4096;
/// The least side of what a finger touches, in points: phones ask 44 to 48 (Apple's 44 pt,
/// Android's 48 dp, egui's points being Android's dp).
pub const FINGER: f32 = 44.0;
/// The least side of a row of a side panel on a touch screen. A panel is a long list of full-width
/// rows: at Apple's 44 pt the drawer of a phone shows barely ten of them and the margins around
/// each word look empty; 40 keeps a row well under a fingertip (the owner's request, 2026-12-18).
pub const FINGER_ROW: f32 = 40.0;

impl Look {
    /// Paint with `theme`; the fonts come with the first frames.
    pub fn new(theme: Arc<Theme>) -> Self {
        Look {
            theme,
            cache: StyleCache::new(),
            visuals_for: 0,
            fonts_ready: false,
            wanted_fonts: Vec::new(),
            held_fonts: Vec::new(),
            system: Vec::new(),
            next_system: None,
            atlas_epoch: 0,
            atlas_seen: (0.0, 0.0),
            atlas_probe: None,
            mirrored: std::collections::HashMap::new(),
            finger: false,
            transitions: Transitions::default(),
            #[cfg(test)]
            unknown: Default::default(),
        }
    }

    /// The side of something touched (a button, a tab) meant to be `side`: on a touch screen,
    /// at least [`FINGER`]; as meant with a mouse. Panel rows use [`Look::row_target`].
    pub fn target(&self, side: f32) -> f32 {
        if self.finger { side.max(FINGER) } else { side }
    }

    /// The side of a row of a side panel meant to be `side`: on a touch screen, at least
    /// [`FINGER_ROW`]; as meant with a mouse.
    pub fn row_target(&self, side: f32) -> f32 {
        if self.finger { side.max(FINGER_ROW) } else { side }
    }

    /// Follow the session's theme (a new version empties the cache; what it changes jumps).
    pub fn sync(&mut self, theme: &Arc<Theme>) {
        if theme.version() != self.theme.version() {
            self.theme = Arc::clone(theme);
            self.transitions.forget();
        }
    }

    /// A frame starts: the transitions go on to its time.
    pub fn start_frame(&mut self, ctx: &egui::Context) {
        self.transitions.start_frame(ctx);
    }

    /// A frame ends: another comes while something moves (a transition, an animation).
    pub fn end_frame(&mut self, ctx: &egui::Context) {
        if self.transitions.end_frame() {
            ctx.request_repaint();
        }
    }

    /// Follow the fonts the settings name: a system family (`wanted`, bundled ones left out)
    /// is read the first time it is asked for, and used from the next frame on. A name the
    /// system doesn't have shows in the theme's generic family. Call once a frame, after the
    /// bundled fonts are installed.
    pub fn sync_fonts(&mut self, ctx: &egui::Context, wanted: &[&str]) {
        if let Some(next) = self.next_system.take() {
            self.system = next;
            // Laid-out text names the old fonts.
            self.atlas_epoch = self.atlas_epoch.wrapping_add(1);
            ctx.request_repaint();
        }
        if self.wanted_fonts.iter().map(String::as_str).eq(wanted.iter().copied()) {
            return;
        }
        self.wanted_fonts = wanted.iter().map(|w| (*w).to_string()).collect();
        let mut added = false;
        for name in wanted {
            let known = self.held_fonts.iter().any(|f| f.name == *name);
            if let Some(family) = system_fonts::family(name).filter(|_| !known).and_then(SystemFamily::load) {
                self.held_fonts.push(family);
                added = true;
            }
        }
        if added {
            install_fonts_with(ctx, &self.held_fonts);
        }
        let in_use = self.held_fonts.iter().filter(|f| wanted.contains(&f.name.as_str())).cloned().collect();
        self.next_system = Some(in_use);
        ctx.request_repaint();
    }

    /// Notice when egui rebuilt its glyph atlas (it does when the atlas is 80 % full, or the
    /// scale changes): every galley laid out before points into the old atlas and paints
    /// wrong glyphs (owner's bug, 2026-11-03: a vault's notes in "Sumerian" after switching
    /// vaults, its new text having filled the atlas). Call at the start of each frame; the
    /// caches keyed by [`Look::fonts_key`] then lay their text out again.
    pub fn watch_atlas(&mut self, ctx: &egui::Context) {
        let seen = (ctx.fonts(|f| f.font_atlas_fill_ratio()), ctx.pixels_per_point());
        self.note_atlas(seen);
        // The fill says nothing of an atlas made again while it held little: the first frames of a
        // window with few words, a board's (`an_atlas_made_again_while_nearly_empty_is_noticed`).
        let probe = ctx.fonts_mut(|f| f.layout_no_wrap("P".into(), FontId::default(), egui::Color32::PLACEHOLDER));
        if self.atlas_probe.as_ref().is_some_and(|last| !Arc::ptr_eq(last, &probe)) {
            self.atlas_epoch = self.atlas_epoch.wrapping_add(1);
        }
        self.atlas_probe = Some(probe);
    }

    /// Note how full the atlas is at the end of a frame. Measured only as a frame starts, an
    /// atlas rebuilt just after the first frames goes unseen: both starts see it nearly empty,
    /// the text of the frame between them lost (the first thing the web version showed).
    pub fn atlas_used(&mut self, ctx: &egui::Context) {
        self.note_fill(ctx.fonts(|f| f.font_atlas_fill_ratio()));
    }

    /// [`Look::atlas_used`] with the atlas' fill ratio.
    pub fn note_fill(&mut self, fill: f32) {
        self.atlas_seen.0 = fill;
    }

    /// [`Look::watch_atlas`] with the atlas' fill ratio and the scale: a fill that went down
    /// (the atlas only grows, until rebuilt) or a new scale is a new atlas.
    pub fn note_atlas(&mut self, (fill, scale): (f32, f32)) {
        let (was_fill, was_scale) = self.atlas_seen;
        if fill < was_fill || (was_scale != 0.0 && scale != was_scale) {
            self.atlas_epoch = self.atlas_epoch.wrapping_add(1);
        }
        self.atlas_seen = (fill, scale);
    }

    /// What laid-out text depends on besides the theme: the fonts being ready, and the glyph
    /// atlas it points into. A cache of galleys keys on it.
    pub fn fonts_key(&self) -> u64 {
        self.atlas_epoch.wrapping_mul(2).wrapping_add(u64::from(self.fonts_ready))
    }

    /// The font of a style, at its size: its family if it is there, the bundled one meanwhile.
    pub fn font(&self, s: &ComputedStyle) -> FontId {
        FontId::new(s.font_size, family_among(s, self.fonts_ready, &self.system))
    }

    /// What egui needs to lay a text out in this style.
    pub fn text_format(&self, s: &ComputedStyle) -> TextFormat {
        text_format(s, self.font(s))
    }

    /// The style of a path under the root (`app` with the scheme class, plus `.is-mobile` on a
    /// touch screen, is prepended).
    pub fn style(&mut self, path: &[Node<'_>]) -> Arc<ComputedStyle> {
        #[cfg(test)]
        for n in path {
            use pyrite_engine::style::vocab::{knows_class, knows_tag};
            if !knows_tag(n.tag) || n.classes.iter().any(|c| !knows_class(Some(n.tag), c)) {
                self.unknown.insert(format!("{}.{}", n.tag, n.classes.join(".")));
            }
        }
        // A touch screen packs the lists (the theme's `.is-mobile` rules) and sizes them for a finger.
        let both = [self.theme.scheme_class(), "is-mobile"];
        let root_classes = if self.finger { &both[..] } else { &both[..1] };
        let style = self.cache.get_under(&self.theme, Node::with("app", root_classes), path);
        // A right-to-left window's boxes are turned (a panel's border on its other side), not
        // what a note, a canvas or a graph holds: they go their own way.
        let own_way = path.first().is_some_and(|n| matches!(n.tag, "editor" | "canvas" | "graph"));
        if own_way || !crate::mirror::window() {
            return style;
        }
        let key = Arc::as_ptr(&style) as usize;
        match self.mirrored.get(&key) {
            Some((from, turned)) if Arc::ptr_eq(from, &style) => Arc::clone(turned),
            _ => {
                if self.mirrored.len() > MIRRORED_KEPT {
                    self.mirrored.clear();
                }
                let turned = Arc::new(style.mirrored());
                self.mirrored.insert(key, (style, Arc::clone(&turned)));
                turned
            }
        }
    }

    /// The style of the widget `id` at this frame: `path`'s, or on its way there from the one it
    /// showed (the theme's `transition`), then as its animation shows it at this frame (the
    /// theme's `animation`, from the first frame `id` was shown with it). For what changes as it
    /// is used, or by itself: a button, a row, something that waits. Frames come while it moves.
    pub fn style_of(&mut self, id: egui::Id, path: &[Node<'_>]) -> Arc<ComputedStyle> {
        let style = self.style(path);
        self.transitions.style(id, style)
    }

    /// Where the number `id` a view drives is at this frame, on its way to `target` as `style`
    /// says `property` changes (a panel's width, a knob's place). Asked at each frame: the
    /// first time, it is at its target.
    pub fn moved(&mut self, id: egui::Id, property: Animated, target: f32, style: &ComputedStyle) -> Moved {
        self.transitions.value(id, property, target, style)
    }

    /// egui's own widgets (windows, buttons, text fields, scroll bars) from the theme, once
    /// per theme version.
    pub fn apply_visuals(&mut self, ctx: &egui::Context) {
        if self.visuals_for == self.theme.version() {
            return;
        }
        self.visuals_for = self.theme.version();
        // The side panels' edges are easy to catch (owner's bug, 2026-11-03: egui's 3 points
        // each side needed aiming).
        let app = self.style(&[]);
        // What egui moves by itself (a menu or a window fading in, a panel sliding, a scroll bar)
        // takes the time the root gives its opacity.
        let fade = app.transition.of(Animated::Opacity).map_or(0.0, Timing::end);
        ctx.all_styles_mut(|s| {
            s.interaction.resize_grab_radius_side = GRAB;
            s.animation_time = fade;
        });
        let button = self.style(&[Node::new("toolbar"), Node::new("button")]);
        let hover = self.style(&[Node::new("toolbar"), Node::new("button").state(State::HOVER)]);
        let pressed = self.style(&[Node::new("toolbar"), Node::new("button").state(State::ACTIVE)]);
        let status = self.style(&[Node::new("statusbar")]);
        let palette = self.style(&[Node::new("palette")]);
        let input = self.style(&[Node::new("palette"), Node::new("input")]);
        let selection = self.style(&[Node::new("editor"), Node::new("p"), Node::new("::selection")]);
        let link = self.style(&[Node::new("editor"), Node::new("a")]);
        let dark = self.theme.scheme_class() == "theme-dark";
        let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.override_text_color = Some(color(app.color));
        v.panel_fill = color(app.background);
        v.window_fill = color(palette.background);
        v.window_stroke = Stroke::new(palette.border_width.top, color(palette.border_color.top));
        v.window_corner_radius = radius(&palette);
        v.extreme_bg_color = color(input.background);
        v.text_edit_bg_color = Some(color(input.background));
        v.selection.bg_fill = color(selection.background);
        v.selection.stroke = Stroke::new(1.0, color(app.color));
        v.hyperlink_color = color(link.color);
        let radius = CornerRadius::same(button.border_radius.round().clamp(0.0, 64.0) as u8);
        for w in [&mut v.widgets.inactive, &mut v.widgets.noninteractive] {
            w.bg_fill = color(button.background);
            w.weak_bg_fill = color(button.background);
            w.fg_stroke = Stroke::new(1.0, color(button.color));
            w.corner_radius = radius;
        }
        for (w, st) in [(&mut v.widgets.hovered, &hover), (&mut v.widgets.active, &pressed)] {
            w.bg_fill = color(st.background);
            w.weak_bg_fill = color(st.background);
            w.fg_stroke = Stroke::new(1.0, color(st.color));
            w.corner_radius = radius;
        }
        // Separators (in the bars) are drawn like the status bar's top border.
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, color(status.border_color.top));
        // What egui fills with `bg_fill` (a slider's rail, a checkbox's box) shows on the
        // panels: buttons keep their own background (`weak_bg_fill`), often none.
        v.widgets.inactive.bg_fill = color(status.border_color.top);
        // egui follows the theme's scheme, not the system's on its own (it would swap these
        // visuals for its default ones when the system changes): the session follows the system
        // (`appearance.setSystemScheme`), and the theme with it.
        ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
        ctx.set_visuals(v);
    }
}
