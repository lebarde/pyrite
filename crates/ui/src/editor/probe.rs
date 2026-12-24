//! Where the last frame placed things, for the tests.

use egui::{Pos2, Rect, Vec2};
use pyrite_engine::model::Document;

use super::Editor;

impl Editor {
    /// The lines, as last placed, that show a formula's preview under them.
    pub fn previewed(&self) -> Vec<usize> {
        self.lines.iter().filter(|l| l.layout.preview.is_some()).map(|l| l.block).collect()
    }

    /// Where line `block`'s first embed is on screen.
    pub fn embed_rect(&self, block: usize) -> Option<Rect> {
        self.lines.iter().find(|l| l.block == block)?.embeds.first().map(|(r, _)| *r)
    }

    /// Line `block`'s inline boxes on screen, and the baselines of its glyphs.
    pub fn inline_boxes_of(&self, block: usize) -> (Vec<Rect>, Vec<f32>) {
        let Some(line) = self.lines.iter().find(|l| l.block == block) else { return (Vec::new(), Vec::new()) };
        let boxes = line.layout.backs.iter().map(|(r, _)| r.translate(line.origin.to_vec2())).collect();
        let galley = line.galley();
        let rows = galley.rows.iter();
        let baselines = rows.flat_map(|r| r.row.glyphs.iter().map(|g| line.origin.y + r.pos.y + g.pos.y)).collect();
        (boxes, baselines)
    }

    /// Where source offset `off` of line `block` is on screen: its caret's x.
    pub fn x_of(&self, doc: &Document, block: usize, off: usize) -> Option<f32> {
        let line = self.lines.iter().find(|l| l.block == block)?;
        Some(line.caret_rect(&doc.block(block)?.text, off).left())
    }

    /// The language shown on line `block` (a code block's first line), as last placed.
    pub fn code_label_of(&self, block: usize) -> Option<String> {
        let line = self.lines.iter().find(|l| l.block == block)?;
        line.code_label.as_ref().map(|g| g.text().to_string())
    }

    /// The centres of line `block`'s bullets on screen.
    pub fn bullets_of(&self, block: usize) -> Vec<Pos2> {
        let Some(line) = self.lines.iter().find(|l| l.block == block) else { return Vec::new() };
        line.layout.bullets.iter().map(|b| super::paint::bullet_center(line, b)).collect()
    }

    /// Line `block`'s task boxes and icons on screen, and its first glyph's baseline.
    pub fn marks_of(&self, block: usize) -> (Vec<Rect>, Option<f32>) {
        let Some(line) = self.lines.iter().find(|l| l.block == block) else { return (Vec::new(), None) };
        let boxes = line.layout.boxes.iter().map(|b| super::paint::checkbox_rect(line, b));
        let icons = line.layout.icons.iter().map(|ic| super::hit::icon_rect(line, ic));
        let baseline = super::paint::baseline_of(line.galley(), 0).map(|b| line.origin.y + b.y);
        (boxes.chain(icons).collect(), baseline)
    }

    /// Line `block`'s text room on screen (its box less its padding and borders), and the top
    /// and bottom of its first row's glyphs (the fonts' ascent and descent).
    pub fn text_band_of(&self, block: usize) -> Option<(Rect, f32, f32)> {
        let line = self.lines.iter().find(|l| l.block == block)?;
        let row = line.galley().rows.first()?;
        let y = line.origin.y + row.pos.y;
        let top = row.row.glyphs.iter().map(|g| g.pos.y - g.font_face_ascent).fold(f32::INFINITY, f32::min);
        let bottom =
            row.row.glyphs.iter().map(|g| g.pos.y - g.font_face_ascent + g.font_face_height).fold(f32::MIN, f32::max);
        let room = line.frame - crate::look::inset(&line.layout.style);
        Some((room, y + top, y + bottom))
    }

    /// What line `block` shows besides its text, and where (tests).
    pub(crate) fn embeds_at(&self, block: usize) -> Vec<(egui::Rect, crate::embeds::Shown)> {
        self.lines.iter().find(|l| l.block == block).map_or(Vec::new(), |l| l.embeds.clone())
    }

    /// What line `block` embeds, as last placed: `image`, `note` or `missing`, with its size;
    /// and whether its text is hidden.
    pub fn embeds_of(&self, block: usize) -> (Vec<(&'static str, Vec2)>, bool) {
        let Some(line) = self.lines.iter().find(|l| l.block == block) else { return (Vec::new(), false) };
        let kinds = line
            .embeds
            .iter()
            .map(|(r, e)| {
                let k = match e {
                    crate::embeds::Shown::Image(..) => "image",
                    crate::embeds::Shown::Note(..) => "note",
                    crate::embeds::Shown::Missing(..) => "missing",
                    crate::embeds::Shown::Diagram(d, _) if d.is_error() => "diagram-error",
                    crate::embeds::Shown::Diagram(..) => "diagram",
                    crate::embeds::Shown::Query(q, _) if q.is_error() => "query-error",
                    crate::embeds::Shown::Query(..) => "query",
                    crate::embeds::Shown::Widget(_) => "widget",
                    crate::embeds::Shown::Sound(..) => "audio",
                    crate::embeds::Shown::Video(..) => "video",
                    crate::embeds::Shown::Remote(..) => "remote",
                };
                (k, r.size())
            })
            .collect();
        (kinds, line.hide_text)
    }
}
