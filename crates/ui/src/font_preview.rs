//! Font names drawn in their own font (#35, M29), as Obsidian's font lists show them.
//!
//! A system has hundreds of families (hundreds of megabytes, CJK collections of tens each):
//! given to egui, each would stay in memory and rebuild its glyph atlas. So a name is drawn
//! here, apart: a worker thread reads the family's regular face, draws the name's outlines
//! (skrifa, vello_cpu: what egui draws its own text with) into a small picture, and drops the
//! file. Only the names shown are drawn, once each; until then, and where the font lacks one of
//! the name's characters (a font for one script only), the name shows in the interface's font.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{ColorImage, TextureHandle, TextureOptions};
use pyrite_engine::system_fonts;
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use vello_cpu::kurbo::{Affine, BezPath};

/// The widest picture of a name, in pixels (a longer one is cut).
const MAX_WIDTH: f32 = 640.0;

/// A name to draw: the family, its size in pixels.
struct Asked {
    family: String,
    px: f32,
}

/// What was drawn: the family, its picture (none: the font can't draw its name).
type Drawn = (String, Option<ColorImage>);

/// A name's picture, as far as it got.
enum Shown {
    Asked,
    Drawn(TextureHandle),
    /// The font can't draw its name, or its file can't be read.
    Plain,
}

/// The names drawn, kept for the window's life (some kilobytes each).
#[derive(Default)]
pub struct Previews {
    shown: HashMap<String, Shown>,
    /// The size they were drawn at: another (the window zoomed) draws them again.
    px: f32,
    worker: Option<(Sender<Asked>, Receiver<Drawn>)>,
}

impl Previews {
    /// Show `family`'s name in its own font, at the interface's text size; the plain name until
    /// it is drawn, or if it can't be.
    pub fn name(&mut self, ui: &mut egui::Ui, family: &str) -> egui::Response {
        if let Some(bundled) = bundled_family(family) {
            let size = egui::TextStyle::Body.resolve(ui.style()).size;
            return ui.label(egui::RichText::new(family).font(egui::FontId::new(size, bundled)));
        }
        let size = egui::TextStyle::Body.resolve(ui.style()).size;
        let px = (size * ui.ctx().pixels_per_point() * 1.15).round();
        if (px - self.px).abs() > 0.5 {
            self.shown.clear();
            self.px = px;
        }
        self.receive(ui.ctx());
        match self.shown.get(family) {
            Some(Shown::Drawn(texture)) => {
                let sz = texture.size_vec2() / ui.ctx().pixels_per_point();
                let tint = ui.visuals().text_color();
                ui.add(egui::Image::new((texture.id(), sz)).tint(tint)).on_hover_text(family)
            }
            Some(_) => ui.label(family),
            None => {
                self.ask(ui.ctx(), family, px);
                ui.label(family)
            }
        }
    }

    fn ask(&mut self, ctx: &egui::Context, family: &str, px: f32) {
        let (to, _) = self.worker.get_or_insert_with(|| start(ctx.clone()));
        if to.send(Asked { family: family.to_string(), px }).is_ok() {
            self.shown.insert(family.to_string(), Shown::Asked);
        } else {
            self.worker = None;
            self.shown.insert(family.to_string(), Shown::Plain);
        }
    }

    /// The names drawn since the last frame, made textures.
    fn receive(&mut self, ctx: &egui::Context) {
        let Some((_, from)) = &self.worker else { return };
        while let Ok((family, image)) = from.try_recv() {
            let shown = match image {
                Some(image) => {
                    let texture = ctx.load_texture(format!("font-preview-{family}"), image, TextureOptions::LINEAR);
                    Shown::Drawn(texture)
                }
                None => Shown::Plain,
            };
            // Asked at another size since: drawn again when shown.
            if matches!(self.shown.get(&family), Some(Shown::Asked)) {
                self.shown.insert(family, shown);
            }
        }
    }
}

/// The egui family of a bundled font (always loaded: drawn as text).
fn bundled_family(name: &str) -> Option<egui::FontFamily> {
    let key = match name {
        "Liberation Sans" => "sans",
        "Libertinus Serif" => "serif",
        "Liberation Mono" => "mono",
        _ => return None,
    };
    Some(egui::FontFamily::Name(key.into()))
}

/// The worker: names asked, pictures back, a repaint each.
fn start(ctx: egui::Context) -> (Sender<Asked>, Receiver<Drawn>) {
    let (ask, asked) = channel::<Asked>();
    let (give, given) = channel::<Drawn>();
    let spawned = std::thread::Builder::new().name("font-previews".into()).spawn(move || {
        while let Ok(a) = asked.recv() {
            let image = draw(&a.family, a.px);
            if give.send((a.family, image)).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    });
    if let Err(e) = spawned {
        pyrite_engine::log::debug(&format!("fonts: no thread to draw their names: {e}"));
    }
    (ask, given)
}

/// Outlines into a path, as egui's own pen does (y up in the font, down on screen).
struct Pen<'a> {
    path: &'a mut BezPath,
    x: f64,
    baseline: f64,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> (f64, f64) {
        (f64::from(x) + self.x, self.baseline - f64::from(y))
    }
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.move_to(p);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.path.line_to(p);
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (c, p) = (self.at(cx0, cy0), self.at(x, y));
        self.path.quad_to(c, p);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (c0, c1, p) = (self.at(cx0, cy0), self.at(cx1, cy1), self.at(x, y));
        self.path.curve_to(c0, c1, p);
    }

    fn close(&mut self) {
        self.path.close_path();
    }
}

/// `family`'s name in its regular face (or the closest), `px` pixels high, white on clear;
/// `None` when it can't be read or lacks one of the name's characters.
pub fn draw(family: &str, px: f32) -> Option<ColorImage> {
    let found = system_fonts::family(family)?;
    let face = found.load(found.closest(0)?)?;
    draw_in(&face.bytes, face.index, family, px)
}

/// `text` in the face `index` of the font file `bytes` (see [`draw`]).
fn draw_in(bytes: &[u8], index: u32, text: &str, px: f32) -> Option<ColorImage> {
    let font = skrifa::FontRef::from_index(bytes, index).ok()?;
    let size = Size::new(px);
    let location = LocationRef::default();
    let metrics = font.metrics(size, location);
    let advances = font.glyph_metrics(size, location);
    let outlines = font.outline_glyphs();
    let charmap = font.charmap();
    let mut path = BezPath::new();
    let mut pen = Pen { path: &mut path, x: 0.0, baseline: f64::from(metrics.ascent.ceil()) };
    for c in text.chars() {
        let glyph = charmap.map(c)?;
        if !c.is_whitespace() {
            outlines.get(glyph)?.draw(DrawSettings::unhinted(size, location), &mut pen).ok()?;
        }
        pen.x += f64::from(advances.advance_width(glyph).unwrap_or(0.0));
        if pen.x > f64::from(MAX_WIDTH) {
            break;
        }
    }
    let width = (pen.x.ceil() as f32).clamp(1.0, MAX_WIDTH);
    let height = (metrics.ascent.ceil() - metrics.descent.floor()).max(1.0);
    let (w, h) = (u16::try_from(width as u32).ok()?, u16::try_from(height as u32).ok()?);
    let mut ctx = vello_cpu::RenderContext::new(w, h);
    ctx.set_transform(Affine::IDENTITY);
    ctx.set_paint(vello_cpu::color::OpaqueColor::<vello_cpu::color::Srgb>::WHITE);
    ctx.fill_path(&path);
    let mut pixmap = vello_cpu::Pixmap::new(w, h);
    let mut resources = vello_cpu::Resources::new();
    ctx.render(&mut pixmap, &mut resources);
    let image = ColorImage::from_rgba_premultiplied([usize::from(w), usize::from(h)], pixmap.data_as_u8_slice());
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name is drawn as its glyphs, inked; a font lacking one of its characters (a font for
    /// one script only) draws none of it.
    #[test]
    fn a_name_is_drawn_in_its_font_or_not_at_all() {
        let sans = pyrite_engine::render::fonts::SANS;
        let image = draw_in(sans, 0, "Liberation Sans", 20.0).expect("drawn");
        let [w, h] = image.size;
        assert!(w > 100 && w < 200 && (20..=30).contains(&h), "{w} × {h}");
        assert!(image.pixels.iter().any(|p| p.a() > 200), "inked");
        let short = draw_in(sans, 0, "Li", 20.0).expect("drawn");
        assert!(short.size[0] < w / 4);
        assert!(draw_in(sans, 0, "漢字", 20.0).is_none(), "Liberation has no Chinese");
        assert!(draw_in(b"not a font", 0, "x", 20.0).is_none());
    }
}
