//! The CSS theme, applied to egui: fonts, text formats, widget visuals. The only place the UI
//! turns styles into egui types; widgets ask for a style path, never for a colour.

use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextFormat};
use pyrite_engine::style::{ComputedStyle, Node, Rgba, StyleCache, Theme};

/// The bundled fonts (Liberation 2.1.5, SIL OFL 1.1, see ATTRIBUTION.md).
const FONTS: &[(&str, &[u8])] = &[
    ("sans", include_bytes!("../../../assets/fonts/LiberationSans-Regular.ttf")),
    ("sans-bold", include_bytes!("../../../assets/fonts/LiberationSans-Bold.ttf")),
    ("sans-italic", include_bytes!("../../../assets/fonts/LiberationSans-Italic.ttf")),
    ("sans-bold-italic", include_bytes!("../../../assets/fonts/LiberationSans-BoldItalic.ttf")),
    ("mono", include_bytes!("../../../assets/fonts/LiberationMono-Regular.ttf")),
    ("mono-bold", include_bytes!("../../../assets/fonts/LiberationMono-Bold.ttf")),
];

/// Register the bundled fonts: one egui family per face, egui's own fonts as fallbacks
/// (symbols, emoji). The default proportional and monospace families use them too.
pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let fallbacks: Vec<String> = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, bytes) in FONTS {
        defs.font_data.insert((*name).to_string(), Arc::new(FontData::from_static(bytes)));
        let mut chain = vec![(*name).to_string()];
        chain.extend(fallbacks.iter().cloned());
        defs.families.insert(FontFamily::Name((*name).into()), chain);
    }
    if let Some(p) = defs.families.get_mut(&FontFamily::Proportional) {
        p.insert(0, "sans".into());
    }
    if let Some(m) = defs.families.get_mut(&FontFamily::Monospace) {
        m.insert(0, "mono".into());
    }
    ctx.set_fonts(defs);
}

pub fn color(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// The egui family of a computed style: monospace or sans, with its weight and slant. Without
/// the bundled fonts (`named: false`, before they are loaded) egui's default families.
pub fn family(s: &ComputedStyle, named: bool) -> FontFamily {
    let mono = s
        .font_family
        .iter()
        .find_map(|f| {
            let f = f.to_ascii_lowercase();
            if f.contains("mono") || f == "monospace" || f.contains("courier") {
                Some(true)
            } else if f.contains("sans") || f.contains("serif") || f.contains("liberation") {
                Some(false)
            } else {
                None
            }
        })
        .unwrap_or(false);
    if !named {
        return if mono { FontFamily::Monospace } else { FontFamily::Proportional };
    }
    let bold = s.font_weight >= 600;
    let name = match (mono, bold, s.italic) {
        (true, true, _) => "mono-bold",
        (true, false, _) => "mono",
        (false, true, true) => "sans-bold-italic",
        (false, true, false) => "sans-bold",
        (false, false, true) => "sans-italic",
        (false, false, false) => "sans",
    };
    FontFamily::Name(name.into())
}

pub fn font(s: &ComputedStyle, named: bool) -> FontId {
    FontId::new(s.font_size, family(s, named))
}

/// A text format for a run in the style `s`.
pub fn text_format(s: &ComputedStyle, named: bool) -> TextFormat {
    let c = color(s.color);
    let c = if s.opacity < 1.0 { c.gamma_multiply(s.opacity) } else { c };
    let deco = Stroke::new((s.font_size / 14.0).max(1.0), c);
    TextFormat {
        font_id: font(s, named),
        line_height: Some((s.font_size * s.line_height).round()),
        color: c,
        background: color(s.background),
        underline: if s.underline { deco } else { Stroke::NONE },
        strikethrough: if s.line_through { deco } else { Stroke::NONE },
        valign: egui::Align::BOTTOM,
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
}

impl Look {
    pub fn new(theme: Arc<Theme>) -> Self {
        Look { theme, cache: StyleCache::new(), visuals_for: 0, fonts_ready: false }
    }

    /// Follow the session's theme (a new version empties the cache).
    pub fn sync(&mut self, theme: &Arc<Theme>) {
        if theme.version() != self.theme.version() {
            self.theme = Arc::clone(theme);
        }
    }

    pub fn font(&self, s: &ComputedStyle) -> FontId {
        font(s, self.fonts_ready)
    }

    pub fn text_format(&self, s: &ComputedStyle) -> TextFormat {
        text_format(s, self.fonts_ready)
    }

    /// The style of a path under the root (`app` with the scheme class is prepended).
    pub fn style(&mut self, path: &[Node<'_>]) -> Arc<ComputedStyle> {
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
        let app = self.style(&[]);
        let button = self.style(&[Node::new("toolbar"), Node::new("button")]);
        let hover = self.style(&[Node::new("toolbar"), Node::new("button").state(pyrite_engine::style::State::HOVER)]);
        let palette = self.style(&[Node::new("palette")]);
        let input = self.style(&[Node::new("palette"), Node::new("input")]);
        let selection = self.style(&[Node::new("editor"), Node::new("selection")]);
        let link = self.style(&[Node::new("editor"), Node::new("a")]);
        let dark = self.theme.scheme_class() == "theme-dark";
        let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.override_text_color = Some(color(app.color));
        v.panel_fill = color(app.background);
        v.window_fill = color(palette.background);
        v.window_stroke = Stroke::new(palette.border_width.top, color(palette.border_color));
        v.window_corner_radius = CornerRadius::same(palette.border_radius.round().clamp(0.0, 64.0) as u8);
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
        for w in [&mut v.widgets.hovered, &mut v.widgets.active] {
            w.bg_fill = color(hover.background);
            w.weak_bg_fill = color(hover.background);
            w.fg_stroke = Stroke::new(1.0, color(hover.color));
            w.corner_radius = radius;
        }
        ctx.set_visuals(v);
    }
}
