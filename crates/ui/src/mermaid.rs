//! Mermaid diagrams in the editor: a ```` ```mermaid ```` fence shows its diagram (laid out by
//! [`pyrite_engine::render::mermaid`], text measured with egui's fonts) in place of its code,
//! or a box with the reason it can't be drawn; under its code while it is edited. Thin: this measures, caches by source and
//! theme, and paints the geometry's shapes, lines, heads and texts in the colours of their
//! style nodes (`div.mermaid > shape.node`, `edge.dotted`…).

use pyrite_i18n::tr;
use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::{Mesh, PathShape, PathStroke};
use egui::{Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use pyrite_engine::render::mermaid::{self, Anchor, Geometry, Item, Metrics, Point, Role};
use pyrite_engine::style::{ComputedStyle, Node};

use crate::look::{Look, tint};

/// Diagrams kept laid out (the least recently drawn go first).
const MAX_CACHED: usize = 64;

/// How a role paints on screen.
#[derive(Clone, Copy, Debug)]
struct Paint {
    fill: Color32,
    stroke: Stroke,
    text: Color32,
}

/// A diagram ready to paint: its geometry and colours, or why it can't be drawn.
pub struct Drawn {
    geometry: Option<Geometry>,
    paints: Vec<(Role, Paint)>,
    font: FontId,
    bold: FontId,
    /// The reason, laid out in `div.mermaid.error`'s style.
    error: Option<Arc<Galley>>,
    /// Shown at most this wide (pixels).
    width: f32,
}

impl Drawn {
    /// The size it takes within `width` (diagrams wider than that are scaled down).
    pub fn size(&self, width: f32) -> Vec2 {
        if let Some(g) = &self.error {
            return g.size();
        }
        let Some(geo) = &self.geometry else { return Vec2::ZERO };
        let s = self.scale(width);
        vec2(width.max(1.0), geo.height * s)
    }

    fn scale(&self, width: f32) -> f32 {
        let Some(geo) = &self.geometry else { return 1.0 };
        (width.min(self.width) / geo.width.max(1.0)).clamp(0.05, 1.0)
    }

    /// Whether this is an error box.
    pub fn is_error(&self) -> bool {
        self.error.is_some()
    }

    fn paint_of(&self, role: Role) -> Paint {
        self.paints.iter().find(|(r, _)| *r == role).map(|(_, p)| *p).unwrap_or(Paint {
            fill: Color32::TRANSPARENT,
            stroke: Stroke::new(1.0, Color32::GRAY),
            text: Color32::GRAY,
        })
    }

    /// Paint it in `r` (as sized by [`Drawn::size`]), centred.
    pub fn paint(&self, painter: &Painter, r: Rect, error_color: Color32) {
        if let Some(g) = &self.error {
            painter.galley(r.min, Arc::clone(g), error_color);
            return;
        }
        let Some(geo) = &self.geometry else { return };
        let s = self.scale(r.width());
        let x0 = r.left() + ((r.width() - geo.width * s) / 2.0).max(0.0);
        let at = |p: Point| pos2(x0 + p.x * s, r.top() + p.y * s);
        let lh = geo.font_size * geo.line_height * s;
        for it in &geo.items {
            match it {
                Item::Shape(shape) => {
                    let p = self.paint_of(shape.role);
                    let pts: Vec<Pos2> = shape.polygon().into_iter().map(at).collect();
                    if p.fill.a() > 0 {
                        fill_fan(painter, &pts, at(shape.fill_center()), p.fill);
                    }
                    if p.stroke.width > 0.0 && p.stroke.color.a() > 0 {
                        let stroke = Stroke::new(p.stroke.width * s.max(0.5), p.stroke.color);
                        painter.add(PathShape::closed_line(pts, stroke));
                        for d in shape.details() {
                            let line: Vec<Pos2> = d.into_iter().map(at).collect();
                            painter.add(PathShape::line(line, PathStroke::new(stroke.width, stroke.color)));
                        }
                    }
                }
                Item::Line(l) => {
                    let p = self.paint_of(l.role);
                    let stroke = Stroke::new(p.stroke.width * s.max(0.5), p.stroke.color);
                    let pts: Vec<Pos2> = l.points.iter().map(|q| at(*q)).collect();
                    if l.dashed {
                        let dash = (stroke.width * 3.0 + 1.0).max(2.0);
                        painter.extend(egui::Shape::dashed_line(&pts, stroke, dash, dash));
                    } else {
                        painter.add(PathShape::line(pts, PathStroke::new(stroke.width, stroke.color)));
                    }
                }
                Item::Head(h) => {
                    let p = self.paint_of(h.role);
                    let pts: Vec<Pos2> = h.points.iter().map(|q| at(*q)).collect();
                    let n = pts.len().max(1) as f32;
                    let c = pts.iter().fold(Vec2::ZERO, |a, q| a + q.to_vec2()) / n;
                    fill_fan(painter, &pts, c.to_pos2(), p.stroke.color);
                }
                Item::Text(t) => {
                    let p = self.paint_of(t.role);
                    let base = if t.bold { &self.bold } else { &self.font };
                    let font = FontId::new((base.size * t.size * s).max(1.0), base.family.clone());
                    let step = lh * t.size;
                    let c = at(t.at);
                    let first = c.y - step * (t.lines.len().saturating_sub(1) as f32) / 2.0;
                    let align = if t.anchor == Anchor::Middle { Align2::CENTER_CENTER } else { Align2::LEFT_CENTER };
                    for (i, line) in t.lines.iter().enumerate() {
                        if !line.is_empty() {
                            painter.text(pos2(c.x, first + step * i as f32), align, line, font.clone(), p.text);
                        }
                    }
                }
            }
        }
    }
}

/// Fill a polygon star-shaped around `c` as a fan of triangles.
fn fill_fan(painter: &Painter, pts: &[Pos2], c: Pos2, color: Color32) {
    if pts.len() < 3 {
        return;
    }
    let mut mesh = Mesh::default();
    mesh.colored_vertex(c, color);
    for p in pts {
        mesh.colored_vertex(*p, color);
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn paint_of(st: &ComputedStyle) -> Paint {
    Paint {
        fill: tint(st.background, st),
        stroke: Stroke::new(st.border_width.top.clamp(0.0, 20.0), tint(st.border_color.top, st)),
        text: tint(st.color, st),
    }
}

/// The style of a diagram's frame (`div.mermaid`, `.error`).
pub fn frame_style(look: &mut Look, error: bool) -> Arc<ComputedStyle> {
    let classes: &[&str] = if error { &["mermaid", "error"] } else { &["mermaid"] };
    look.style(&[crate::editor::EDITOR, Node::with("div", classes)])
}

/// Laid-out diagrams by source, font and theme.
#[derive(Default)]
pub struct Diagrams {
    cache: HashMap<u64, (Arc<Drawn>, u64)>,
    clock: u64,
}

impl Diagrams {
    /// The diagram of `src`, laid out for the current theme and fonts.
    pub fn get(&mut self, ui: &egui::Ui, look: &mut Look, src: &str, width: f32) -> Arc<Drawn> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        src.hash(&mut h);
        look.theme.version().hash(&mut h);
        look.fonts_key().hash(&mut h);
        // The error box wraps at the width.
        (width.round() as i64).hash(&mut h);
        let key = h.finish();
        self.clock = self.clock.wrapping_add(1);
        if let Some((d, used)) = self.cache.get_mut(&key) {
            *used = self.clock;
            return Arc::clone(d);
        }
        let drawn = Arc::new(self.lay_out(ui, look, src, width));
        if self.cache.len() >= MAX_CACHED
            && let Some(old) = self.cache.iter().min_by_key(|(_, (_, u))| *u).map(|(k, _)| *k)
        {
            self.cache.remove(&old);
        }
        self.cache.insert(key, (Arc::clone(&drawn), self.clock));
        drawn
    }

    fn lay_out(&self, ui: &egui::Ui, look: &mut Look, src: &str, width: f32) -> Drawn {
        let frame = frame_style(look, false);
        let font = look.font(&frame);
        let bold_style = ComputedStyle { font_weight: 700, ..(*frame).clone() };
        let bold = look.font(&bold_style);
        let fs = frame.font_size.clamp(6.0, 64.0);
        let ctx = ui.ctx().clone();
        let measure_font = FontId::new(fs, font.family.clone());
        let measure = move |t: &str| {
            ctx.fonts_mut(|f| f.layout_no_wrap(t.to_string(), measure_font.clone(), Color32::WHITE).size().x)
        };
        let line_height = frame.line_height.clamp(1.0, 2.0);
        let result = mermaid::render(src, &Metrics { font_size: fs, line_height, measure: &measure });
        let paints = Role::ALL
            .iter()
            .map(|r| {
                let (tag, classes) = r.node();
                let st = if tag == "div" {
                    Arc::clone(&frame)
                } else {
                    look.style(&[crate::editor::EDITOR, Node::with("div", &["mermaid"]), Node::with(tag, classes)])
                };
                (*r, paint_of(&st))
            })
            .collect();
        match result {
            Ok(g) => Drawn { geometry: Some(g), paints, font, bold, error: None, width: f32::INFINITY },
            Err(e) => {
                let st = frame_style(look, true);
                let text = pyrite_i18n::fill(
                    tr("Mermaid: line {line}: {message}"),
                    &[("line", &e.line), ("message", &e.message)],
                );
                let mut job = egui::text::LayoutJob::single_section(
                    text,
                    egui::TextFormat { font_id: look.font(&st), color: tint(st.color, &st), ..Default::default() },
                );
                job.wrap.max_width = (width - st.padding.left - st.padding.right).max(40.0);
                let g = ui.fonts_mut(|f| f.layout_job(job));
                Drawn { geometry: None, paints, font, bold, error: Some(g), width }
            }
        }
    }
}
