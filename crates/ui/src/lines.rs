//! Many straight lines drawn as one mesh ([`LineBatch`]): the graph's 170,000 links, the
//! small arrows of a board seen from afar. One shape instead of one per line: egui's own
//! lines and curves cost their tessellation each, at every frame.

use egui::{Pos2, vec2};

/// Lines and triangles in one mesh: each line a quad of its width, or, under a pixel wide, a
/// pixel-wide quad made fainter in proportion (as egui draws thin lines). No anti-aliased
/// edges: at the widths drawn this way, they don't show.
#[derive(Default)]
pub(crate) struct LineBatch(egui::Mesh);

impl LineBatch {
    /// A batch with room for `lines` lines, made at once (the graph's 680,000 vertices
    /// otherwise grow by doubling, copied each time).
    pub(crate) fn with_room(lines: usize) -> LineBatch {
        let mut mesh = egui::Mesh::default();
        mesh.vertices.reserve(lines.saturating_mul(4));
        mesh.indices.reserve(lines.saturating_mul(6));
        LineBatch(mesh)
    }

    // (Called 170,000 times a frame by the graph: inlined there, as it was when it lived in
    // the graph's module.)
    #[inline]
    pub(crate) fn add(&mut self, a: Pos2, b: Pos2, width: f32, c: egui::Color32) {
        let d = b - a;
        let len = d.length();
        if !(len.is_finite() && len > 0.0) {
            return;
        }
        let (w, c) = if width < 1.0 { (1.0, c.gamma_multiply(width.max(0.0))) } else { (width, c) };
        let n = vec2(-d.y, d.x) * (w * 0.5 / len);
        let Ok(i) = u32::try_from(self.0.vertices.len()) else { return };
        for p in [a + n, a - n, b - n, b + n] {
            self.0.colored_vertex(p, c);
        }
        self.0.add_triangle(i, i + 1, i + 2);
        self.0.add_triangle(i, i + 2, i + 3);
    }

    /// A filled triangle (an arrow's head).
    #[inline]
    pub(crate) fn triangle(&mut self, points: [Pos2; 3], c: egui::Color32) {
        let Ok(i) = u32::try_from(self.0.vertices.len()) else { return };
        for p in points {
            self.0.colored_vertex(p, c);
        }
        self.0.add_triangle(i, i + 1, i + 2);
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.vertices.is_empty()
    }

    pub(crate) fn into_shape(self) -> egui::Shape {
        egui::Shape::mesh(self.0)
    }
}
