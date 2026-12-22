//! The graph drawn as SVG (`graph.exportSvg`) with the theme's colours, still or animated (the
//! time-lapse as an SVG any browser plays).

use std::fmt::Write;

use super::forces::Layout;
use super::timelapse::Timeline;
use super::{GraphData, GraphNode, NodeKind};

/// The colours and sizes of the graph, read from the theme (`graph`, `node`, `link`).
pub struct GraphLook {
    pub background: pyrite_style::Rgba,
    pub label: pyrite_style::Rgba,
    pub font_size: f32,
    pub font_family: String,
    /// Fill, ring colour, ring width and radius for each kind of dot: `[note, unresolved, tag,
    /// current, group-1 … group-6]`.
    pub nodes: Vec<(pyrite_style::Rgba, pyrite_style::Rgba, f32, f32)>,
    pub link: (pyrite_style::Rgba, f32),
    /// Multiples of the theme's sizes (the graph's settings).
    pub node_size: f32,
    pub link_width: f32,
}

/// The classes of a dot in the style tree.
pub fn node_classes(n: &GraphNode, current: bool) -> &'static [&'static str] {
    const GROUP: [&str; 6] = ["group-1", "group-2", "group-3", "group-4", "group-5", "group-6"];
    if current {
        return &["is-active"];
    }
    match n.kind {
        NodeKind::Unresolved => &["unresolved"],
        NodeKind::Tag => &["tag"],
        NodeKind::Note => match GROUP.get(usize::from(n.group).wrapping_sub(1)) {
            Some(g) => std::slice::from_ref(g),
            None => &[],
        },
    }
}

/// The theme's look for the graph.
pub fn graph_look(theme: &pyrite_style::Theme) -> GraphLook {
    use pyrite_style::Node;
    let scheme = [theme.scheme_class()];
    let root = Node::with("app", &scheme);
    let graph = theme.compute(&[root, Node::new("graph")]);
    let link = theme.compute(&[root, Node::new("graph"), Node::new("link")]);
    let classes: [&[&str]; 10] = [
        &[],
        &["unresolved"],
        &["tag"],
        &["is-active"],
        &["group-1"],
        &["group-2"],
        &["group-3"],
        &["group-4"],
        &["group-5"],
        &["group-6"],
    ];
    let nodes = classes
        .iter()
        .map(|c| {
            let s = theme.compute(&[root, Node::new("graph"), Node::with("node", c)]);
            (s.background, s.border_color.top, s.border_width.top, s.padding.top.max(1.0))
        })
        .collect();
    GraphLook {
        background: graph.background,
        label: graph.color,
        font_size: graph.font_size,
        font_family: graph.font_family.join(", "),
        nodes,
        link: (link.border_color.top, link.border_width.top),
        node_size: 1.0,
        link_width: 1.0,
    }
}

impl GraphLook {
    /// Fill, ring, ring width and radius of a dot.
    pub fn node(&self, n: &GraphNode, current: bool) -> (pyrite_style::Rgba, pyrite_style::Rgba, f32, f32) {
        let i = if current {
            3
        } else {
            match n.kind {
                NodeKind::Unresolved => 1,
                NodeKind::Tag => 2,
                NodeKind::Note if n.group > 0 => 3usize.saturating_add(usize::from(n.group)),
                NodeKind::Note => 0,
            }
        };
        let (fill, ring, width, base) = self.nodes.get(i).or(self.nodes.first()).copied().unwrap_or_default();
        let fill = match n.color.filter(|_| !current) {
            Some([r, g, b]) => pyrite_style::Rgba { r, g, b, a: 255 },
            None => fill,
        };
        (fill, ring, width, base * self.node_size)
    }

    /// A dot's radius: the theme's, growing with its links.
    pub fn radius(base: f32, degree: u32) -> f32 {
        base * (1.0 + (degree as f32).sqrt() * 0.35).min(4.0)
    }
}

fn xml_escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

fn svg_color(c: pyrite_style::Rgba) -> String {
    format!("rgb({},{},{})", c.r, c.g, c.b)
}

/// An SVG picture of a laid-out graph, `width` pixels wide (labels on every dot with links,
/// or on all when there are few).
pub fn svg(data: &GraphData, layout: &Layout, look: &GraphLook, current: Option<&str>, width: f32) -> String {
    svg_animated(data, layout, look, current, width, None)
}

/// [`svg`], and with a time-lapse: every dot and line fades in when the vault grew it, over
/// `seconds` (SMIL animation: any browser plays it, then the picture stays).
pub fn svg_animated(
    data: &GraphData,
    layout: &Layout,
    look: &GraphLook,
    current: Option<&str>,
    width: f32,
    film: Option<(&Timeline, f32)>,
) -> String {
    let width = width.clamp(64.0, 16_384.0);
    let (x0, y0, x1, y1) = layout.bounds().unwrap_or((-100.0, -100.0, 100.0, 100.0));
    let gw = (x1 - x0).max(1.0) + 2.0 * MARGIN;
    let gh = (y1 - y0).max(1.0) + 2.0 * MARGIN;
    let scale = width / gw;
    let height = (gh * scale).clamp(64.0, 16_384.0);
    let mut out = Drawing { data, layout, look, film, origin: (x0, y0), scale, out: String::new() };
    let _ = writeln!(
        out.out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width:.0}" height="{height:.0}" viewBox="0 0 {width:.0} {height:.0}">"#
    );
    let _ = writeln!(
        out.out,
        r#"<rect width="100%" height="100%" fill="{}" fill-opacity="{:.3}"/>"#,
        svg_color(look.background),
        opacity(look.background)
    );
    out.links();
    out.nodes(current);
    let _ = writeln!(out.out, "</svg>");
    out.out
}

/// Room around the graph, in its own units.
const MARGIN: f32 = 40.0;

fn opacity(c: pyrite_style::Rgba) -> f32 {
    f32::from(c.a) / 255.0
}

/// A graph being drawn as SVG.
struct Drawing<'a> {
    data: &'a GraphData,
    layout: &'a Layout,
    look: &'a GraphLook,
    film: Option<(&'a Timeline, f32)>,
    /// The graph's top left corner, and a unit of it in pixels.
    origin: (f32, f32),
    scale: f32,
    out: String,
}

impl Drawing<'_> {
    /// Where dot `i` is, in pixels.
    fn place(&self, i: usize) -> Option<(f32, f32)> {
        let (x, y) = (self.layout.x.get(i)?, self.layout.y.get(i)?);
        Some(((x - self.origin.0 + MARGIN) * self.scale, (y - self.origin.1 + MARGIN) * self.scale))
    }

    /// When dot `i` appears in the time-lapse, in seconds.
    fn appears(&self, i: usize) -> Option<f32> {
        self.film.map(|(t, seconds)| t.appear.get(i).copied().unwrap_or(0.0) * seconds)
    }

    /// What waits for its time in the time-lapse starts hidden.
    fn hidden(&self) -> &'static str {
        if self.film.is_some() { r#" opacity="0""# } else { "" }
    }

    /// Then fades in from `begin`, over `seconds`.
    fn fade(&mut self, begin: Option<f32>, seconds: f32) {
        if let Some(b) = begin {
            let _ = write!(
                self.out,
                r#"<animate attributeName="opacity" from="0" to="1" begin="{b:.2}s" dur="{seconds:.2}s" fill="freeze"/>"#
            );
        }
    }

    fn links(&mut self) {
        let (color, width) = (self.look.link.0, self.look.link.1 * self.look.link_width);
        let _ = writeln!(
            self.out,
            r#"<g stroke="{}" stroke-opacity="{:.3}" stroke-width="{:.2}">"#,
            svg_color(color),
            opacity(color),
            width.max(0.1)
        );
        let hidden = self.hidden();
        for &(a, b) in &self.data.links {
            let (a, b) = (a as usize, b as usize);
            let Some(((xa, ya), (xb, yb))) = self.place(a).zip(self.place(b)) else { continue };
            let _ = write!(self.out, r#"<line x1="{xa:.1}" y1="{ya:.1}" x2="{xb:.1}" y2="{yb:.1}"{hidden}>"#);
            self.fade(self.appears(a).zip(self.appears(b)).map(|(p, q)| p.max(q)), 0.6);
            let _ = writeln!(self.out, "</line>");
        }
        let _ = writeln!(self.out, "</g>");
    }

    /// The dots, each with its label under it (every one in a small graph, else those with a
    /// link, and the current note's).
    fn nodes(&mut self, current: Option<&str>) {
        let look = self.look;
        let font = (look.font_size * 0.85 * self.scale.clamp(0.6, 2.0)).max(6.0);
        let all_labels = self.data.nodes.len() <= 60;
        let _ = writeln!(
            self.out,
            r#"<g font-family="{}" font-size="{font:.1}" text-anchor="middle" fill="{}" fill-opacity="{:.3}">"#,
            xml_escape(&look.font_family),
            svg_color(look.label),
            opacity(look.label)
        );
        for (i, n) in self.data.nodes.iter().enumerate() {
            let Some((x, y)) = self.place(i) else { continue };
            let is_current = current == Some(n.id.as_str());
            let (fill, ring, ring_w, base) = look.node(n, is_current);
            let r = GraphLook::radius(base, n.degree) * self.scale.clamp(0.5, 2.0);
            let _ = write!(self.out, "<g{}>", self.hidden());
            self.fade(self.appears(i), 0.4);
            let (color, alpha) = (svg_color(fill), opacity(fill));
            let _ = write!(
                self.out,
                r#"<circle cx="{x:.1}" cy="{y:.1}" r="{r:.1}" fill="{color}" fill-opacity="{alpha:.3}""#
            );
            if ring_w > 0.0 {
                let (color, alpha) = (svg_color(ring), opacity(ring));
                let _ = write!(self.out, r#" stroke="{color}" stroke-opacity="{alpha:.3}" stroke-width="{ring_w:.1}""#);
            }
            let _ = writeln!(self.out, "><title>{}</title></circle>", xml_escape(&n.id));
            if all_labels || n.degree > 0 || is_current {
                let label = xml_escape(&n.label);
                let _ = writeln!(self.out, r#"<text x="{x:.1}" y="{:.1}">{label}</text>"#, y + r + font);
            }
            let _ = writeln!(self.out, "</g>");
        }
        let _ = writeln!(self.out, "</g>");
    }
}
