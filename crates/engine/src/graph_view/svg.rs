//! The graph drawn as SVG (`graph.exportSvg`) with the theme's colours, still or animated (the
//! time-lapse as an SVG any browser plays).

use std::fmt::Write;

use pyrite_atlas::Atlas;
use pyrite_render::mermaid::escape;

use super::forces::Layout;
use super::timelapse::Timeline;
use super::{GraphData, GraphNode, NodeKind};

/// The colours and sizes of the graph, read from the theme (`graph`, `node`, `link`).
pub struct GraphLook {
    /// Behind everything.
    pub background: pyrite_style::Rgba,
    /// The names.
    pub label: pyrite_style::Rgba,
    /// Their size.
    pub font_size: f32,
    /// Their font.
    pub font_family: String,
    /// Fill, ring colour, ring width and radius for each kind of dot: `[note, unresolved, tag,
    /// current, group-1 … group-6]`.
    pub nodes: Vec<(pyrite_style::Rgba, pyrite_style::Rgba, f32, f32)>,
    /// The regions of the map, by hue: land, coast and its width, name.
    pub regions: Vec<(pyrite_style::Rgba, pyrite_style::Rgba, f32, pyrite_style::Rgba)>,
    /// The size of a region's name.
    pub region_size: f32,
    /// The links' colour and width.
    pub link: (pyrite_style::Rgba, f32),
    /// Multiples of the theme's sizes (the graph's settings).
    pub node_size: f32,
    /// See `node_size`.
    pub link_width: f32,
}

/// The classes of a dot in the style tree, by [`node_look`].
pub const NODE_CLASSES: [&[&str]; 10] = [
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

/// Which of [`NODE_CLASSES`] a dot has (`current`: the open note's).
pub fn node_look(n: &GraphNode, current: bool) -> usize {
    match n.kind {
        _ if current => 3,
        NodeKind::Unresolved => 1,
        NodeKind::Tag => 2,
        NodeKind::Note if n.group > 0 => 3usize.saturating_add(usize::from(n.group)),
        NodeKind::Note => 0,
    }
}

/// The classes of a region of the map in the style tree, by its hue.
pub const REGION_CLASSES: [&[&str]; pyrite_atlas::HUES as usize] =
    [&["hue-1"], &["hue-2"], &["hue-3"], &["hue-4"], &["hue-5"], &["hue-6"], &["hue-7"], &["hue-8"]];

/// The classes of the graph itself, laid out by its links or `on_map`.
pub fn graph_classes(on_map: bool) -> &'static [&'static str] {
    if on_map { &["is-map"] } else { &[] }
}

/// The theme's look for the graph; `on_map`: laid out by subject.
pub fn graph_look(theme: &pyrite_style::Theme, on_map: bool) -> GraphLook {
    use pyrite_style::Node;
    let scheme = [theme.scheme_class()];
    let root = Node::with("app", &scheme);
    let own = Node::with("graph", graph_classes(on_map));
    let graph = theme.compute(&[root, own]);
    let link = theme.compute(&[root, own, Node::new("link")]);
    let region = |classes: &&[&str]| theme.compute(&[root, own, Node::with("region", classes)]);
    let land = |s: pyrite_style::ComputedStyle| (s.background, s.border_color.top, s.border_width.top, s.color);
    let nodes = NODE_CLASSES
        .iter()
        .map(|c| {
            let s = theme.compute(&[root, own, Node::with("node", c)]);
            (s.background, s.border_color.top, s.border_width.top, s.padding.top.max(1.0))
        })
        .collect();
    GraphLook {
        background: graph.background,
        label: graph.color,
        font_size: graph.font_size,
        font_family: graph.font_family.join(", "),
        nodes,
        regions: REGION_CLASSES.iter().map(region).map(land).collect(),
        region_size: region(&[].as_slice()).font_size,
        link: (link.border_color.top, link.border_width.top),
        node_size: 1.0,
        link_width: 1.0,
    }
}

impl GraphLook {
    /// Fill, ring, ring width and radius of a dot.
    pub fn node(&self, n: &GraphNode, current: bool) -> (pyrite_style::Rgba, pyrite_style::Rgba, f32, f32) {
        let (fill, ring, width, base) =
            self.nodes.get(node_look(n, current)).or(self.nodes.first()).copied().unwrap_or_default();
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

/// The hue of the region note `id` is in.
fn region_of(map: &Atlas, id: &str) -> Option<usize> {
    let region = map.notes.get(map.find(id)?)?.region?;
    map.regions.get(usize::from(region)).map(|r| usize::from(r.hue))
}

fn svg_color(c: pyrite_style::Rgba) -> String {
    format!("rgb({},{},{})", c.r, c.g, c.b)
}

/// An SVG picture of a laid-out graph, `width` pixels wide (labels on every dot with links,
/// or on all when there are few).
pub fn svg(data: &GraphData, layout: &Layout, look: &GraphLook, current: Option<&str>, width: f32) -> String {
    svg_animated(data, layout, look, current, width, None, None)
}

/// [`svg`], and with a time-lapse: every dot and line fades in when the vault grew it, over
/// `seconds` (SMIL animation: any browser plays it, then the picture stays); over the lands of `map` when
/// the dots are laid out on it.
pub fn svg_animated(
    data: &GraphData,
    layout: &Layout,
    look: &GraphLook,
    current: Option<&str>,
    width: f32,
    film: Option<(&Timeline, f32)>,
    map: Option<&Atlas>,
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
    if let Some(map) = map {
        out.lands(map);
    }
    out.links();
    out.nodes(current, map);
    if let Some(map) = map {
        out.names(map);
    }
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

    /// Where a place of the map is, in pixels.
    fn on_page(&self, (x, y): (f32, f32)) -> (f32, f32) {
        ((x - self.origin.0 + MARGIN) * self.scale, (y - self.origin.1 + MARGIN) * self.scale)
    }

    /// The regions' lands, each one shape, its lakes left out; their coasts drawn as curves through the
    /// middles of their points' joins.
    fn lands(&mut self, map: &Atlas) {
        for (region, land) in map.regions.iter().zip(&map.lands) {
            let Some(&(fill, coast, width, _)) = self.look.regions.get(usize::from(region.hue)) else { continue };
            let mut path = String::new();
            for line in &land.coasts {
                let points: Vec<(f32, f32)> = line.iter().map(|p| self.on_page(*p)).collect();
                let next = points.iter().cycle().skip(1);
                for (k, (a, b)) in points.iter().zip(next).enumerate() {
                    let middle = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                    let _ = match k {
                        0 => write!(path, "M{:.1} {:.1}", middle.0, middle.1),
                        _ => write!(path, "Q{:.1} {:.1} {:.1} {:.1}", a.0, a.1, middle.0, middle.1),
                    };
                }
                path.push('Z');
            }
            let title = escape(&region.named.words.join(", "));
            let (fill, seen) = (svg_color(fill), opacity(fill));
            let (coast, drawn) = (svg_color(coast), opacity(coast));
            let _ = writeln!(
                self.out,
                r#"<path d="{path}" fill="{fill}" fill-opacity="{seen:.3}" fill-rule="evenodd" stroke="{coast}" stroke-opacity="{drawn:.3}" stroke-width="{width:.1}"><title>{title}</title></path>"#
            );
        }
    }

    /// The regions' names, over everything.
    fn names(&mut self, map: &Atlas) {
        let halo = svg_color(self.look.background);
        for region in &map.regions {
            let Some(word) = region.named.words.first() else { continue };
            let Some(&(.., color)) = self.look.regions.get(usize::from(region.hue)) else { continue };
            let (x, y) = self.on_page(region.named.middle);
            let share = region.named.notes as f32 / map.notes.len().max(1) as f32;
            let size = self.look.region_size * (0.75 + share.sqrt());
            let others = escape(&region.named.words.iter().skip(1).cloned().collect::<Vec<_>>().join(" · "));
            let _ = writeln!(
                self.out,
                r#"<g font-family="{}" text-anchor="middle" fill="{}" stroke="{halo}" stroke-width="3" paint-order="stroke"><text x="{x:.1}" y="{y:.1}" font-size="{size:.1}" font-weight="600">{}</text><text x="{x:.1}" y="{:.1}" font-size="{:.1}">{others}</text></g>"#,
                escape(&self.look.font_family),
                svg_color(color),
                escape(word),
                y + size * 0.8,
                size * 0.55,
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
    fn nodes(&mut self, current: Option<&str>, map: Option<&Atlas>) {
        let look = self.look;
        let font = (look.font_size * 0.85 * self.scale.clamp(0.6, 2.0)).max(6.0);
        let all_labels = self.data.nodes.len() <= 60;
        let _ = writeln!(
            self.out,
            r#"<g font-family="{}" font-size="{font:.1}" text-anchor="middle" fill="{}" fill-opacity="{:.3}">"#,
            escape(&look.font_family),
            svg_color(look.label),
            opacity(look.label)
        );
        for (i, n) in self.data.nodes.iter().enumerate() {
            let Some((x, y)) = self.place(i) else { continue };
            let is_current = current == Some(n.id.as_str());
            let (mut fill, ring, ring_w, base) = look.node(n, is_current);
            if n.color.is_none()
                && !is_current
                && let Some(hue) = map.and_then(|m| region_of(m, &n.id))
            {
                fill = look.regions.get(hue).map_or(fill, |r| r.1);
            }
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
            let _ = writeln!(self.out, "><title>{}</title></circle>", escape(&n.id));
            if all_labels || (n.degree > 0 && map.is_none()) || is_current {
                let label = escape(&n.label);
                let _ = writeln!(self.out, r#"<text x="{x:.1}" y="{:.1}">{label}</text>"#, y + r + font);
            }
            let _ = writeln!(self.out, "</g>");
        }
        let _ = writeln!(self.out, "</g>");
    }
}
