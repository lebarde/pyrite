//! The CSS theme, applied to egui: fonts, text formats, widget visuals. The only place the UI
//! turns styles into egui types; widgets ask for a style path, never for a colour.

use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter, Rect, Stroke, StrokeKind,
    TextFormat, pos2,
};
use pyrite_engine::style::{ComputedStyle, Node, Rgba, StyleCache, Theme};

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
/// (symbols, emoji). The default proportional and monospace families use them too.
pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    // The user's language may need a script the bundled fonts don't draw (Chinese, Japanese,
    // Korean, Armenian, Georgian): the system's font for it comes after them in every family.
    // Looked for once per process (a CJK collection is tens of megabytes).
    static SCRIPT: std::sync::OnceLock<Option<pyrite_engine::io::SystemFont>> = std::sync::OnceLock::new();
    let script = SCRIPT.get_or_init(|| pyrite_engine::io::script_font(pyrite_i18n::language()));
    let mut extra: Vec<String> = Vec::new();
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
        chain.extend(fallbacks.iter().cloned());
        defs.families.insert(FontFamily::Name(name.into()), chain);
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

pub fn color(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// A colour of the node styled `s`, faded by the node's opacity.
pub fn tint(c: Rgba, s: &ComputedStyle) -> Color32 {
    color(c.fade(s.opacity))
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
    let f = name.to_ascii_lowercase();
    if f.contains("mono") || f.contains("courier") {
        Some(Face::Mono)
    } else if f.contains("sans") || f.contains("liberation") {
        Some(Face::Sans)
    } else if f.contains("serif") || f.contains("libertinus") {
        Some(Face::Serif)
    } else {
        None
    }
}

/// The egui family of a computed style: the first family of `font-family` Pyrite knows (sans,
/// serif or monospace), with its weight and slant. Without the bundled fonts (`named: false`,
/// before they are loaded) egui's default families.
pub fn family(s: &ComputedStyle, named: bool) -> FontFamily {
    let face = s.font_family.iter().find_map(|f| face_of(f)).unwrap_or(Face::Sans);
    if !named {
        return if face == Face::Mono { FontFamily::Monospace } else { FontFamily::Proportional };
    }
    let bold = s.font_weight >= 600;
    let name = match (face, bold, s.italic) {
        // Liberation Mono has no italic.
        (Face::Mono, true, _) => "mono-bold",
        (Face::Mono, false, _) => "mono",
        (Face::Sans, true, true) => "sans-bold-italic",
        (Face::Sans, true, false) => "sans-bold",
        (Face::Sans, false, true) => "sans-italic",
        (Face::Sans, false, false) => "sans",
        (Face::Serif, true, true) => "serif-bold-italic",
        (Face::Serif, true, false) => "serif-bold",
        (Face::Serif, false, true) => "serif-italic",
        (Face::Serif, false, false) => "serif",
    };
    FontFamily::Name(name.into())
}

/// The family rendered math is painted in (STIX Two Math, once loaded).
pub fn math_family(named: bool) -> FontFamily {
    if named { FontFamily::Name("math".into()) } else { FontFamily::Proportional }
}

pub fn font(s: &ComputedStyle, named: bool) -> FontId {
    FontId::new(s.font_size, family(s, named))
}

/// A text format for a run in the style `s`.
pub fn text_format(s: &ComputedStyle, named: bool) -> TextFormat {
    let c = tint(s.color, s);
    let deco = Stroke::new((s.font_size / 14.0).max(1.0), s.decoration_color.map_or(c, |d| tint(d, s)));
    TextFormat {
        font_id: font(s, named),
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
    pub theme: Arc<Theme>,
    cache: StyleCache,
    /// The theme version egui's visuals were last set from.
    visuals_for: u64,
    /// The bundled font families can be used (they are loaded one frame after installing).
    pub fonts_ready: bool,
    /// How many times egui rebuilt its glyph atlas (see [`Look::watch_atlas`]).
    atlas_epoch: u64,
    /// The atlas' fill ratio at the last frame, and the scale it was drawn at.
    atlas_seen: (f32, f32),
    /// Nodes asked for that are not in the style tree's vocabulary (tests check it stays
    /// empty: a theme must be able to reach every node the UI paints).
    #[cfg(test)]
    pub unknown: std::collections::BTreeSet<String>,
}

impl Look {
    pub fn new(theme: Arc<Theme>) -> Self {
        Look {
            theme,
            cache: StyleCache::new(),
            visuals_for: 0,
            fonts_ready: false,
            atlas_epoch: 0,
            atlas_seen: (0.0, 0.0),
            #[cfg(test)]
            unknown: Default::default(),
        }
    }

    /// Follow the session's theme (a new version empties the cache).
    pub fn sync(&mut self, theme: &Arc<Theme>) {
        if theme.version() != self.theme.version() {
            self.theme = Arc::clone(theme);
        }
    }

    /// Notice when egui rebuilt its glyph atlas (it does when the atlas is 80 % full, or the
    /// scale changes): every galley laid out before points into the old atlas and paints
    /// wrong glyphs (owner's bug, 2026-11-03: a vault's notes in "Sumerian" after switching
    /// vaults, its new text having filled the atlas). Call at the start of each frame; the
    /// caches keyed by [`Look::fonts_key`] then lay their text out again.
    pub fn watch_atlas(&mut self, ctx: &egui::Context) {
        let seen = (ctx.fonts(|f| f.font_atlas_fill_ratio()), ctx.pixels_per_point());
        self.note_atlas(seen);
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

    pub fn font(&self, s: &ComputedStyle) -> FontId {
        font(s, self.fonts_ready)
    }

    pub fn text_format(&self, s: &ComputedStyle) -> TextFormat {
        text_format(s, self.fonts_ready)
    }

    /// The style of a path under the root (`app` with the scheme class is prepended).
    pub fn style(&mut self, path: &[Node<'_>]) -> Arc<ComputedStyle> {
        #[cfg(test)]
        for n in path {
            use pyrite_engine::style::vocab::{knows_class, knows_tag};
            if !knows_tag(n.tag) || n.classes.iter().any(|c| !knows_class(Some(n.tag), c)) {
                self.unknown.insert(format!("{}.{}", n.tag, n.classes.join(".")));
            }
        }
        let root_class = [self.theme.scheme_class()];
        let mut full: Vec<Node<'_>> = Vec::with_capacity(path.len().saturating_add(1));
        full.push(Node::with("app", &root_class));
        full.extend_from_slice(path);
        self.cache.get(&self.theme, &full)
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
        ctx.all_styles_mut(|s| s.interaction.resize_grab_radius_side = GRAB);
        let app = self.style(&[]);
        let button = self.style(&[Node::new("toolbar"), Node::new("button")]);
        let hover = self.style(&[Node::new("toolbar"), Node::new("button").state(pyrite_engine::style::State::HOVER)]);
        let pressed =
            self.style(&[Node::new("toolbar"), Node::new("button").state(pyrite_engine::style::State::ACTIVE)]);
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
