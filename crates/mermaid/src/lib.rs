//! Mermaid diagrams in ```` ```mermaid ```` fences, drawn without a browser: the source is
//! parsed (the syntax of Mermaid's public documentation: `flowchart`/`graph`,
//! `sequenceDiagram`, `stateDiagram`, `classDiagram`, `erDiagram`, `gantt`, `pie`, `journey`,
//! `timeline`, `mindmap`, `gitGraph`, `quadrantChart`, `requirementDiagram`, `C4…`, `sankey-beta`,
//! `xychart-beta`), laid out,
//! and turned into a [`Geometry`]: shapes, lines, arrow heads and texts in pixels at a given
//! font size, in paint order. The editor paints it with
//! egui, the PDF export with vector paths, and `svg` writes it as an SVG picture.
//!
//! Every item has a [`Role`], a node of the style tree under `div.mermaid` (`shape.node`,
//! `edge.dotted`…): painters take colours and strokes from the theme, never from here.
//! Text is measured by a callback, so the UI can measure with its fonts; [`approx_width`]
//! stands in where there are none.
//!
//! The input is hostile: sizes are capped ([`MAX_SOURCE_BYTES`], [`MAX_NODES`]…), every loop
//! is bounded, and a mistake is an [`Error`] with its line, never a panic.
//!
//! # Where to start reading
//!
//! [`render`] is the whole story in three lines: [`parse`] finds the kind of diagram on its
//! first line and hands the rest to that kind's module, [`layout`] gives the module's answer
//! a place in pixels, and the [`Geometry`] comes out. Each small kind (`pie`, `journey`,
//! `quadrant`…) reads alone, top to bottom, with both steps in one file. `flowchart`, `state`,
//! `class`, `er`, `requirement` and `c4` only build a [`Graph`]: boxes and lines, laid out by
//! one algorithm, `layered`, whose steps are named in its `layout`. `sequence` and `gantt` are
//! the other two long ones, for they place things along time.
//!
//! # Why not Mermaid itself
//!
//! Mermaid is a program for a browser, and Pyrite has none: its layout measures text in a page.
//! So this is a second implementation, from the public documentation of the syntax. Its
//! pictures have Mermaid's meaning, not Mermaid's pixels.
//!
//! # What holds
//!
//! - No source can stop Pyrite (`hostile_sources_never_panic`, `hostile_charts_never_panic`).
//! - A mistake says where it is (`errors_name_their_line`).
//! - The same source gives the same picture (`layout_is_deterministic`): no map's order, no
//!   random start, or a diagram would shift when the note is opened again.

mod c4;
mod class;
mod draw;
mod er;
mod flowchart;
mod gantt;
mod gitgraph;
mod graph;
mod journey;
mod layered;
mod mindmap;
mod pie;
mod quadrant;
mod requirement;
mod sankey;
mod sequence;
mod state;
mod svg;
mod timeline;
mod tips;
mod written;
mod xychart;

use std::ops::Range;

use pyrite_model::Document;
use serde::Serialize;

pub use gantt::Gantt;
pub use gitgraph::GitGraph;
pub use graph::Graph;
pub use journey::Journey;
pub use mindmap::Mindmap;
pub use pie::Pie;
pub use quadrant::Quadrant;
pub use sankey::Sankey;
pub use sequence::Sequence;
pub use svg::{Look, Paint, escape, svg};
pub use timeline::Timeline;
pub use xychart::XyChart;

/// The largest diagram source read, in bytes.
pub const MAX_SOURCE_BYTES: usize = 64 * 1024;
/// The most lines of a diagram's source.
pub const MAX_LINES: usize = 2000;
/// The longest line read, in characters.
pub const MAX_LINE_CHARS: usize = 2000;
/// The most nodes of a flowchart.
pub const MAX_NODES: usize = 300;
/// The most edges of a flowchart (or messages of a sequence diagram).
pub const MAX_EDGES: usize = 600;
/// The most subgraphs of a flowchart, and how deep they nest.
pub const MAX_GROUPS: usize = 100;
/// How deep subgraphs nest.
pub const MAX_DEPTH: usize = 12;
/// The most participants of a sequence diagram.
pub const MAX_PARTICIPANTS: usize = 60;
/// The most slices of a pie.
pub const MAX_SLICES: usize = 60;
/// The longest label kept, in characters (the rest becomes `…`).
pub const MAX_LABEL_CHARS: usize = 300;

/// Why a diagram can't be drawn: a message and the line of the diagram's source (1 is the line
/// after the opening fence).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Error {
    /// The line.
    pub line: usize,
    /// What is wrong with it.
    pub message: String,
}

impl Error {
    /// The mistake `message` on line `line`.
    pub fn new(line: usize, message: impl Into<String>) -> Error {
        Error { line, message: message.into() }
    }
}

/// `Err` of the mistake `m` on line `line`, for the parsers.
pub(crate) fn err<T>(line: usize, m: impl Into<String>) -> Result<T, Error> {
    Err(Error::new(line, m))
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

/// A parsed diagram.
#[derive(Clone, Debug, PartialEq)]
pub enum Diagram {
    /// `flowchart` or `graph`.
    Flowchart(Graph),
    /// `sequenceDiagram`.
    Sequence(Sequence),
    /// `pie`.
    Pie(Pie),
    /// `stateDiagram`.
    State(Graph),
    /// `classDiagram`.
    Class(Graph),
    /// `erDiagram`.
    Er(Graph),
    /// `gantt`.
    Gantt(Gantt),
    /// `journey`.
    Journey(Journey),
    /// `timeline`.
    Timeline(Timeline),
    /// `mindmap`.
    Mindmap(Mindmap),
    /// `gitGraph`.
    GitGraph(GitGraph),
    /// `quadrantChart`.
    Quadrant(Quadrant),
    /// `requirementDiagram`.
    Requirement(Graph),
    /// Its graph and title.
    C4(Graph, Option<String>),
    /// `sankey-beta`.
    Sankey(Sankey),
    /// `xychart-beta`.
    XyChart(XyChart),
}

impl Diagram {
    /// The diagram's type, as Mermaid names it.
    pub fn kind(&self) -> &'static str {
        match self {
            Diagram::Flowchart(_) => "flowchart",
            Diagram::Sequence(_) => "sequenceDiagram",
            Diagram::Pie(_) => "pie",
            Diagram::State(_) => "stateDiagram",
            Diagram::Class(_) => "classDiagram",
            Diagram::Er(_) => "erDiagram",
            Diagram::Gantt(_) => "gantt",
            Diagram::Journey(_) => "journey",
            Diagram::Timeline(_) => "timeline",
            Diagram::Mindmap(_) => "mindmap",
            Diagram::GitGraph(_) => "gitGraph",
            Diagram::Quadrant(_) => "quadrantChart",
            Diagram::Requirement(_) => "requirementDiagram",
            Diagram::C4(..) => "C4Context",
            Diagram::Sankey(_) => "sankey-beta",
            Diagram::XyChart(_) => "xychart-beta",
        }
    }
}

/// A point, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Point {
    /// Across, in pixels.
    pub x: f32,
    /// Down, in pixels.
    pub y: f32,
}

pub(crate) const fn pt(x: f32, y: f32) -> Point {
    Point { x, y }
}

/// What an item is, which is the style node it takes its colours from (see [`Role::node`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    /// A flowchart's node.
    Node,
    /// A subgraph's box.
    Cluster,
    /// A participant of a sequence diagram.
    Actor,
    /// A note of a sequence diagram.
    Note,
    /// A `loop`/`alt`/`opt`… box.
    Frame,
    /// The tab naming a frame's kind.
    Tab,
    /// An edge's label (its background and text).
    Label,
    /// A slice of a pie (`0..6`, colours cycle).
    Slice(u8),
    /// The diagram's own text: titles, legends.
    Title,
    /// A solid mark of a state diagram: its start, its end, a fork.
    Terminal,
    /// A Gantt task that is finished.
    TaskDone,
    /// A critical Gantt task.
    TaskCrit,
    /// The band behind a section of a Gantt chart.
    Band,
    /// A solid line.
    Edge,
    /// A dotted line.
    Dotted,
    /// A thick line.
    Thick,
    /// A participant's lifeline, a frame's dividers.
    Lifeline,
    /// A line in the colour of a section or series (`0..6`).
    Series(u8),
    /// A flow of a Sankey diagram, a paler [`Role::Series`] (`0..6`).
    Flow(u8),
}

/// Number of slice colours.
pub const SLICE_COLORS: u8 = 6;

impl Role {
    /// Every role (one slice per colour), for the theme.
    pub const ALL: [Role; 34] = [
        Role::Node,
        Role::Cluster,
        Role::Actor,
        Role::Note,
        Role::Frame,
        Role::Tab,
        Role::Label,
        Role::Slice(0),
        Role::Slice(1),
        Role::Slice(2),
        Role::Slice(3),
        Role::Slice(4),
        Role::Slice(5),
        Role::Title,
        Role::Terminal,
        Role::TaskDone,
        Role::TaskCrit,
        Role::Band,
        Role::Edge,
        Role::Dotted,
        Role::Thick,
        Role::Lifeline,
        Role::Series(0),
        Role::Series(1),
        Role::Series(2),
        Role::Series(3),
        Role::Series(4),
        Role::Series(5),
        Role::Flow(0),
        Role::Flow(1),
        Role::Flow(2),
        Role::Flow(3),
        Role::Flow(4),
        Role::Flow(5),
    ];

    /// Its style node under `div.mermaid`: a tag and its classes (`div` itself for
    /// [`Role::Title`]).
    pub fn node(self) -> (&'static str, &'static [&'static str]) {
        const SLICES: [&[&str]; 6] =
            [&["slice-1"], &["slice-2"], &["slice-3"], &["slice-4"], &["slice-5"], &["slice-6"]];
        const SERIES: [&[&str]; 6] =
            [&["series-1"], &["series-2"], &["series-3"], &["series-4"], &["series-5"], &["series-6"]];
        const FLOWS: [&[&str]; 6] = [&["flow-1"], &["flow-2"], &["flow-3"], &["flow-4"], &["flow-5"], &["flow-6"]];
        match self {
            Role::Node => ("shape", &["node"]),
            Role::Cluster => ("shape", &["cluster"]),
            Role::Actor => ("shape", &["actor"]),
            Role::Note => ("shape", &["note"]),
            Role::Frame => ("shape", &["frame"]),
            Role::Tab => ("shape", &["tab"]),
            Role::Label => ("shape", &["label"]),
            Role::Slice(k) => ("shape", SLICES.get(usize::from(k % SLICE_COLORS)).copied().unwrap_or(&["slice-1"])),
            Role::Title => ("div", &["mermaid"]),
            Role::Terminal => ("shape", &["terminal"]),
            Role::TaskDone => ("shape", &["done"]),
            Role::TaskCrit => ("shape", &["crit"]),
            Role::Band => ("shape", &["band"]),
            Role::Edge => ("edge", &[]),
            Role::Dotted => ("edge", &["dotted"]),
            Role::Thick => ("edge", &["thick"]),
            Role::Lifeline => ("edge", &["lifeline"]),
            Role::Series(k) => ("edge", SERIES.get(usize::from(k % SLICE_COLORS)).copied().unwrap_or(&["series-1"])),
            Role::Flow(k) => ("edge", FLOWS.get(usize::from(k % SLICE_COLORS)).copied().unwrap_or(&["flow-1"])),
        }
    }
}

/// The outline of a shape, within its box.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Outline {
    /// A rectangle; `round`: its corners' radius, in pixels.
    Rect {
        /// The radius.
        round: f32,
    },
    /// `([ ])`: a rectangle with round ends.
    Stadium,
    /// A rectangle with a bar inside each side, `[[ ]]`.
    Subroutine,
    /// A database, `[( )]`.
    Cylinder,
    /// `(( ))`.
    Circle,
    /// `((( )))`.
    DoubleCircle,
    /// `{ }`.
    Diamond,
    /// `{{ }}`.
    Hexagon,
    /// `>text]`: a flag notched on the left.
    Flag,
    /// `[/text/]`, `[\text\]`.
    Lean {
        /// It leans to the right: `[/text/]`.
        right: bool,
    },
    /// `[/text\]` (wider at the bottom), `[\text/]` (wider at the top).
    Trapezoid {
        /// Wider at the top: `[\text/]`.
        top: bool,
    },
    /// A slice of a pie between two angles (radians, clockwise from 12 o'clock).
    Wedge {
        /// The first angle.
        from: f32,
        /// The last angle.
        to: f32,
    },
    /// A frame's tab: a rectangle with its bottom right corner cut.
    Tab,
    /// A state diagram's end: a ring around a [`Role::Terminal`] dot.
    Bullseye,
}

/// A filled and stroked shape: its box (top left, size) and its outline.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Shape {
    /// The left of its box.
    pub x: f32,
    /// The top of its box.
    pub y: f32,
    /// The width of its box.
    pub w: f32,
    /// The height of its box.
    pub h: f32,
    /// The outline in that box.
    pub outline: Outline,
    /// Its node in the style tree.
    pub role: Role,
}

/// How many segments approximate a quarter circle.
const ARC_STEPS: usize = 6;

fn arc(out: &mut Vec<Point>, c: Point, rx: f32, ry: f32, from: f32, to: f32, steps: usize) {
    let steps = steps.clamp(1, 256);
    for i in 0..=steps {
        let t = from + (to - from) * (i as f32 / steps as f32);
        out.push(pt(c.x + rx * t.cos(), c.y + ry * t.sin()));
    }
}

impl Shape {
    /// The middle of its box.
    pub fn center(&self) -> Point {
        pt(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// The outline as a closed polygon (arcs flattened), clockwise on screen. It is star-shaped
    /// around [`Shape::fill_center`], so a painter may fill it as a fan of triangles.
    pub fn polygon(&self) -> Vec<Point> {
        use std::f32::consts::{FRAC_PI_2, PI};
        let (x, y, w, h) = (self.x, self.y, self.w.max(0.0), self.h.max(0.0));
        let (r, b) = (x + w, y + h);
        let c = self.center();
        let mut out = Vec::new();
        match self.outline {
            Outline::Rect { round } => {
                let rad = round.max(0.0).min(w / 2.0).min(h / 2.0);
                if rad <= 0.01 {
                    out.extend([pt(x, y), pt(r, y), pt(r, b), pt(x, b)]);
                } else {
                    arc(&mut out, pt(r - rad, y + rad), rad, rad, -FRAC_PI_2, 0.0, ARC_STEPS);
                    arc(&mut out, pt(r - rad, b - rad), rad, rad, 0.0, FRAC_PI_2, ARC_STEPS);
                    arc(&mut out, pt(x + rad, b - rad), rad, rad, FRAC_PI_2, PI, ARC_STEPS);
                    arc(&mut out, pt(x + rad, y + rad), rad, rad, PI, PI + FRAC_PI_2, ARC_STEPS);
                }
            }
            Outline::Subroutine => out.extend([pt(x, y), pt(r, y), pt(r, b), pt(x, b)]),
            Outline::Stadium => {
                let rad = (h / 2.0).min(w / 2.0);
                arc(&mut out, pt(r - rad, c.y), rad, h / 2.0, -FRAC_PI_2, FRAC_PI_2, ARC_STEPS * 2);
                arc(&mut out, pt(x + rad, c.y), rad, h / 2.0, FRAC_PI_2, PI + FRAC_PI_2, ARC_STEPS * 2);
            }
            Outline::Circle | Outline::DoubleCircle | Outline::Bullseye => {
                arc(&mut out, c, w / 2.0, h / 2.0, 0.0, 2.0 * PI, ARC_STEPS * 4);
                out.pop();
            }
            Outline::Cylinder => {
                let ry = cylinder_ry(w, h);
                // The top's back half, the right side, the bottom's front half, the left side.
                arc(&mut out, pt(c.x, y + ry), w / 2.0, ry, PI, 2.0 * PI, ARC_STEPS * 2);
                arc(&mut out, pt(c.x, b - ry), w / 2.0, ry, 0.0, PI, ARC_STEPS * 2);
            }
            Outline::Diamond => out.extend([pt(c.x, y), pt(r, c.y), pt(c.x, b), pt(x, c.y)]),
            Outline::Hexagon => {
                let d = (h / 4.0).min(w / 4.0);
                out.extend([pt(x + d, y), pt(r - d, y), pt(r, c.y), pt(r - d, b), pt(x + d, b), pt(x, c.y)]);
            }
            Outline::Flag => {
                let d = (h / 4.0).min(w / 4.0);
                out.extend([pt(x, y), pt(r, y), pt(r, b), pt(x, b), pt(x + d, c.y)]);
            }
            Outline::Lean { right } => {
                let d = (h / 2.0).min(w / 4.0);
                if right {
                    out.extend([pt(x + d, y), pt(r, y), pt(r - d, b), pt(x, b)]);
                } else {
                    out.extend([pt(x, y), pt(r - d, y), pt(r, b), pt(x + d, b)]);
                }
            }
            Outline::Trapezoid { top } => {
                let d = (h / 2.0).min(w / 4.0);
                if top {
                    out.extend([pt(x, y), pt(r, y), pt(r - d, b), pt(x + d, b)]);
                } else {
                    out.extend([pt(x + d, y), pt(r - d, y), pt(r, b), pt(x, b)]);
                }
            }
            Outline::Wedge { from, to } => {
                let rad = w.min(h) / 2.0;
                out.push(c);
                let steps = (((to - from).abs() / (PI / 24.0)).ceil() as usize).clamp(1, 96);
                // Angles are clockwise from 12 o'clock: screen angle = a - π/2.
                arc(&mut out, c, rad, rad, from - FRAC_PI_2, to - FRAC_PI_2, steps);
            }
            Outline::Tab => {
                let d = (h / 2.0).min(w / 3.0);
                out.extend([pt(x, y), pt(r, y), pt(r, b - d), pt(r - d, b), pt(x, b)]);
            }
        }
        out
    }

    /// A point the polygon is star-shaped around (its centre, a wedge's middle).
    pub fn fill_center(&self) -> Point {
        match self.outline {
            Outline::Wedge { from, to } => {
                let c = self.center();
                let rad = self.w.min(self.h) / 2.0;
                let mid = (from + to) / 2.0 - std::f32::consts::FRAC_PI_2;
                let k = if (to - from).abs() > std::f32::consts::PI { 0.0 } else { 0.5 };
                pt(c.x + rad * k * mid.cos(), c.y + rad * k * mid.sin())
            }
            _ => self.center(),
        }
    }

    /// Strokes drawn over the filled outline: a subroutine's bars, a cylinder's front rim, a
    /// double circle's inner ring.
    pub fn details(&self) -> Vec<Vec<Point>> {
        use std::f32::consts::PI;
        let (x, y, w, h) = (self.x, self.y, self.w, self.h);
        match self.outline {
            Outline::Subroutine => {
                let d = (w / 10.0).clamp(3.0, 8.0);
                vec![vec![pt(x + d, y), pt(x + d, y + h)], vec![pt(x + w - d, y), pt(x + w - d, y + h)]]
            }
            Outline::Cylinder => {
                let ry = cylinder_ry(w, h);
                let mut rim = Vec::new();
                arc(&mut rim, pt(x + w / 2.0, y + ry), w / 2.0, ry, 0.0, PI, ARC_STEPS * 2);
                vec![rim]
            }
            Outline::DoubleCircle => {
                let mut ring = Vec::new();
                let g = 4.0f32.min(w / 4.0);
                arc(&mut ring, self.center(), w / 2.0 - g, h / 2.0 - g, 0.0, 2.0 * PI, ARC_STEPS * 4);
                vec![ring]
            }
            _ => Vec::new(),
        }
    }
}

fn cylinder_ry(w: f32, h: f32) -> f32 {
    (w / 12.0).clamp(2.0, h / 4.0)
}

/// A line (open polyline); `dashed`: drawn in dashes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Line {
    /// Its points, in order.
    pub points: Vec<Point>,
    /// Its node in the style tree.
    pub role: Role,
    /// Drawn in dashes.
    pub dashed: bool,
}

/// A filled arrow head (or a circle at an edge's end): a polygon in the line's colour.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Head {
    /// The polygon.
    pub points: Vec<Point>,
    /// Its node in the style tree.
    pub role: Role,
}

/// How a text sits on its point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Anchor {
    /// Centred on the point.
    Middle,
    /// Starting at the point (vertically centred).
    Start,
}

/// One or more lines of text centred vertically on `at`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Text {
    /// Where it sits.
    pub at: Point,
    /// Its lines.
    pub lines: Vec<String>,
    /// Its node in the style tree.
    pub role: Role,
    /// How it sits on `at`.
    pub anchor: Anchor,
    /// A multiple of the font size.
    pub size: f32,
    /// Bold.
    pub bold: bool,
    /// The widest line's width, as measured by the layout.
    pub width: f32,
}

/// One thing to paint.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Item {
    /// A box.
    Shape(Shape),
    /// A line.
    Line(Line),
    /// An arrow head.
    Head(Head),
    /// A text.
    Text(Text),
}

/// A laid-out diagram: its size and its items in paint order, in pixels at `font_size`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Geometry {
    /// Its width.
    pub width: f32,
    /// Its height.
    pub height: f32,
    /// The size of its text, what the sizes are multiples of.
    pub font_size: f32,
    /// A text line's height, as a multiple of the font size.
    pub line_height: f32,
    /// What to paint, in order.
    pub items: Vec<Item>,
}

impl Geometry {
    /// Move everything so the items start at `margin` from the top left, and size to fit.
    fn fit(&mut self, margin: f32) {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut grow = |p: Point| {
            if p.x.is_finite() && p.y.is_finite() {
                x0 = x0.min(p.x);
                y0 = y0.min(p.y);
                x1 = x1.max(p.x);
                y1 = y1.max(p.y);
            }
        };
        for it in &self.items {
            match it {
                Item::Shape(s) => {
                    grow(pt(s.x, s.y));
                    grow(pt(s.x + s.w, s.y + s.h));
                }
                Item::Line(l) => l.points.iter().copied().for_each(&mut grow),
                Item::Head(h) => h.points.iter().copied().for_each(&mut grow),
                Item::Text(t) => {
                    let half = t.lines.len() as f32 * self.line_height * self.font_size * t.size / 2.0;
                    let (x0, x1) = match t.anchor {
                        Anchor::Middle => (t.at.x - t.width / 2.0, t.at.x + t.width / 2.0),
                        Anchor::Start => (t.at.x, t.at.x + t.width),
                    };
                    grow(pt(x0, t.at.y - half));
                    grow(pt(x1, t.at.y + half));
                }
            }
        }
        if x0 > x1 {
            (x0, y0, x1, y1) = (0.0, 0.0, 0.0, 0.0);
        }
        let (dx, dy) = (margin - x0, margin - y0);
        let shift = |p: &mut Point| {
            p.x += dx;
            p.y += dy;
        };
        for it in &mut self.items {
            match it {
                Item::Shape(s) => {
                    s.x += dx;
                    s.y += dy;
                }
                Item::Line(l) => l.points.iter_mut().for_each(shift),
                Item::Head(h) => h.points.iter_mut().for_each(shift),
                Item::Text(t) => shift(&mut t.at),
            }
        }
        self.width = (x1 - x0 + 2.0 * margin).max(1.0);
        self.height = (y1 - y0 + 2.0 * margin).max(1.0);
    }
}

/// How wide a text is, at a font size of 1: a rough per-character metric for a sans-serif
/// font, for when no real measurement is at hand. Painters measure with their own fonts.
pub fn approx_width(text: &str) -> f32 {
    text.chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' | 'I' | ' ' => 0.28,
            'f' | 't' | 'r' | '(' | ')' | '[' | ']' | '-' | '"' => 0.36,
            'm' | 'w' | 'M' | 'W' | '@' => 0.85,
            c if c.is_ascii_uppercase() => 0.67,
            c if c.is_ascii() => 0.55,
            c if unicode_wide(c) => 1.0,
            _ => 0.6,
        })
        .sum()
}

fn unicode_wide(c: char) -> bool {
    matches!(u32::from(c), 0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0x1F300..=0x1FAFF)
}

/// What a layout needs: the font size, the text line height, and how wide a line of text is
/// at that size.
pub struct Metrics<'a> {
    /// The font size, in pixels.
    pub font_size: f32,
    /// A text line's height, as a multiple of the font size.
    pub line_height: f32,
    /// How wide a line of text is, in pixels.
    pub measure: &'a dyn Fn(&str) -> f32,
}

impl Metrics<'_> {
    /// The width of the widest line and the height of `lines`.
    fn text_size(&self, lines: &[String], scale: f32) -> (f32, f32) {
        let w = lines.iter().map(|l| (self.measure)(l) * scale).fold(0.0f32, f32::max);
        let w = if w.is_finite() { w.clamp(0.0, 100_000.0) } else { 0.0 };
        (w, lines.len().max(1) as f32 * self.line_h() * scale)
    }

    fn line_h(&self) -> f32 {
        self.font_size * self.line_height
    }

    fn fs(&self) -> f32 {
        self.font_size
    }
}

/// Parse a diagram's source.
pub fn parse(src: &str) -> Result<Diagram, Error> {
    if src.len() > MAX_SOURCE_BYTES {
        return Err(Error::new(1, format!("the diagram is larger than {} KiB", MAX_SOURCE_BYTES / 1024)));
    }
    let lines = source_lines(src)?;
    let Some((first, header)) = lines.iter().find(|(_, l)| !l.is_empty()) else {
        return Err(Error::new(1, "the diagram is empty"));
    };
    let word = header.split_whitespace().next().unwrap_or("");
    match word {
        "flowchart" | "graph" | "flowchart-elk" => flowchart::parse(&lines).map(Diagram::Flowchart),
        "sequenceDiagram" => sequence::parse(&lines).map(Diagram::Sequence),
        "stateDiagram" | "stateDiagram-v2" => state::parse(&lines).map(Diagram::State),
        "classDiagram" | "classDiagram-v2" => class::parse(&lines).map(Diagram::Class),
        "erDiagram" => er::parse(&lines).map(Diagram::Er),
        "gantt" => gantt::parse(&lines).map(Diagram::Gantt),
        "journey" => journey::parse(&lines).map(Diagram::Journey),
        "timeline" => timeline::parse(&lines).map(Diagram::Timeline),
        "mindmap" => mindmap::parse(src).map(Diagram::Mindmap),
        "quadrantChart" => quadrant::parse(&lines).map(Diagram::Quadrant),
        "requirementDiagram" => requirement::parse(&lines).map(Diagram::Requirement),
        "C4Context" | "C4Container" | "C4Component" | "C4Dynamic" | "C4Deployment" => {
            c4::parse(&lines).map(|(graph, title)| Diagram::C4(graph, title))
        }
        "sankey-beta" | "sankey" => sankey::parse(&lines).map(Diagram::Sankey),
        "xychart-beta" | "xychart" => xychart::parse(&lines).map(Diagram::XyChart),
        w if w.starts_with("gitGraph") => gitgraph::parse(&lines).map(Diagram::GitGraph),
        w if w == "pie" || w.starts_with("pie") => pie::parse(&lines).map(Diagram::Pie),
        w => Err(Error::new(*first, format!("`{}` diagrams aren't supported yet", clip(w, 40)))),
    }
}

/// The source's lines with their numbers, without comments (`%%`), directives (`%%{…}%%`)
/// and the front matter (`---` … `---`), trimmed.
fn source_lines(src: &str) -> Result<Vec<(usize, String)>, Error> {
    let mut out = Vec::new();
    let mut front = false;
    for (i, raw) in src.lines().enumerate() {
        let n = i.saturating_add(1);
        if n > MAX_LINES {
            return Err(Error::new(n, format!("the diagram has more than {MAX_LINES} lines")));
        }
        if raw.chars().count() > MAX_LINE_CHARS {
            return Err(Error::new(n, format!("the line is longer than {MAX_LINE_CHARS} characters")));
        }
        let t = raw.trim();
        if t == "---" && (front || out.iter().all(|(_, l): &(usize, String)| l.is_empty())) {
            front = !front;
            out.push((n, String::new()));
            continue;
        }
        if front || t.starts_with("%%") {
            out.push((n, String::new()));
            continue;
        }
        out.push((n, t.to_string()));
    }
    Ok(out)
}

/// At most `max` characters of `s`.
pub(crate) fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

/// Where a relation's line is in `st`, as bytes: the first `--` or `..` outside quotes.
pub(crate) fn relation_line(st: &str) -> Option<(usize, bool)> {
    let mut quoted = false;
    let mut last = None;
    for (k, c) in st.char_indices() {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && (c == '-' || c == '.') && last == Some(c) {
            return Some((k.saturating_sub(1), c == '.'));
        }
        last = Some(c);
    }
    None
}

/// A label as shown: quotes and Markdown backticks off, `<br>` as line breaks, a few entities
/// decoded, each line trimmed, at most [`MAX_LABEL_CHARS`].
pub(crate) fn label_lines(raw: &str) -> Vec<String> {
    let mut s = raw.trim();
    if let Some(inner) = s.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        s = inner;
    }
    if let Some(inner) = s.strip_prefix('`').and_then(|r| r.strip_suffix('`')) {
        s = inner;
    }
    let s = clip(s, MAX_LABEL_CHARS);
    let mut text = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while !rest.is_empty() {
        let lower = rest.get(..6.min(rest.len())).map(str::to_ascii_lowercase).unwrap_or_default();
        if lower.starts_with("<br")
            && let Some(end) = rest.find('>')
        {
            text.push('\n');
            rest = rest.get(end.saturating_add(1)..).unwrap_or("");
            continue;
        }
        if rest.starts_with("\\n") {
            text.push('\n');
            rest = rest.get(2..).unwrap_or("");
            continue;
        }
        let entity = [("#quot;", "\""), ("#amp;", "&"), ("#lt;", "<"), ("#gt;", ">"), ("#35;", "#"), ("&nbsp;", " ")]
            .iter()
            .find(|(e, _)| rest.starts_with(e));
        if let Some((e, v)) = entity {
            text.push_str(v);
            rest = rest.get(e.len()..).unwrap_or("");
            continue;
        }
        let Some(c) = rest.chars().next() else { break };
        if !c.is_control() || c == '\n' {
            text.push(c);
        }
        rest = rest.get(c.len_utf8()..).unwrap_or("");
    }
    let lines: Vec<String> = text.split('\n').map(|l| l.trim().to_string()).take(20).collect();
    if lines.is_empty() { vec![String::new()] } else { lines }
}

/// Lay a parsed diagram out.
pub fn layout(d: &Diagram, m: &Metrics<'_>) -> Result<Geometry, Error> {
    let fs = m.font_size;
    if !(fs.is_finite() && (4.0..=200.0).contains(&fs)) || !(m.line_height.is_finite() && m.line_height > 0.5) {
        return Err(Error::new(1, "the font size is out of range"));
    }
    let m = Metrics { font_size: fs, line_height: m.line_height.min(3.0), measure: m.measure };
    let mut g = match d {
        Diagram::Flowchart(f) | Diagram::State(f) | Diagram::Class(f) | Diagram::Er(f) | Diagram::Requirement(f) => {
            graph::layout(f, &m)?
        }
        Diagram::C4(f, title) => {
            let mut g = graph::layout(f, &m)?;
            // (Over the left of the chart: its width comes when it is fitted.)
            if let Some(t) = title {
                let at = pt((m.measure)(t) * 0.6, -m.line_h());
                g.items.push(draw::text(at, t.clone(), Role::Title, Anchor::Middle, 1.2, true));
            }
            g
        }
        Diagram::Sequence(s) => sequence::layout(s, &m),
        Diagram::Pie(p) => pie::layout(p, &m),
        Diagram::Gantt(c) => gantt::layout(c, &m),
        Diagram::Journey(j) => journey::layout(j, &m),
        Diagram::Timeline(t) => timeline::layout(t, &m),
        Diagram::Mindmap(t) => mindmap::layout(t, &m),
        Diagram::GitGraph(c) => gitgraph::layout(c, &m),
        Diagram::Quadrant(q) => quadrant::layout(q, &m),
        Diagram::Sankey(s) => sankey::layout(s, &m),
        Diagram::XyChart(c) => xychart::layout(c, &m),
    };
    g.font_size = fs;
    g.line_height = m.line_height;
    for it in &mut g.items {
        if let Item::Text(t) = it {
            t.width = m.text_size(&t.lines, t.size).0;
        }
    }
    g.fit(fs * 0.5);
    Ok(g)
}

/// Parse and lay out a diagram's source.
pub fn render(src: &str, m: &Metrics<'_>) -> Result<Geometry, Error> {
    layout(&parse(src)?, m)
}

/// A ```` ```mermaid ```` fence of a document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fence {
    /// What it holds.
    pub kind: FenceKind,
    /// Its blocks, fences included (an unclosed fence runs to the end of the note).
    pub blocks: Range<usize>,
    /// The blocks of its source (between the fences).
    pub body: Range<usize>,
}

impl Fence {
    /// The diagram's source.
    pub fn source(&self, doc: &Document) -> String {
        let mut out = String::new();
        for i in self.body.clone() {
            if out.len() > MAX_SOURCE_BYTES {
                break;
            }
            if let Some(b) = doc.block(i) {
                out.push_str(&b.text);
                out.push('\n');
            }
        }
        out
    }
}

/// What a fence that isn't shown as code holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum FenceKind {
    /// A Mermaid diagram.
    Diagram,
    /// An embedded search.
    Query,
    /// A base (`bases`), its YAML in the fence.
    Base,
    /// A block a module draws.
    Extension,
}

/// What a fence's info string names, if it is shown as something else than code.
fn kind_of(open_line: &str) -> Option<FenceKind> {
    let info = open_line.trim_start().trim_start_matches(['`', '~']);
    let word = info.split_whitespace().next()?.trim_matches(['{', '}', '.']);
    if word.eq_ignore_ascii_case("mermaid") {
        Some(FenceKind::Diagram)
    } else if word.eq_ignore_ascii_case("query") {
        Some(FenceKind::Query)
    } else if word.eq_ignore_ascii_case("base") {
        Some(FenceKind::Base)
    } else {
        None
    }
}

/// What a fence's first line says after its marks: its language, then what follows it.
pub fn fence_info(open_line: &str) -> &str {
    open_line.trim_start().trim_start_matches(['`', '~']).trim()
}

/// The fences of a document that show as something else than code: those Pyrite draws, and those
/// `extends` says a module does (given [`fence_info`]).
pub fn drawn_fences(doc: &Document, extends: impl Fn(&str) -> bool) -> Vec<Fence> {
    doc.fences()
        .into_iter()
        .filter_map(|f| {
            let open = &doc.block(f.open())?.text;
            let kind = kind_of(open).or_else(|| extends(fence_info(open)).then_some(FenceKind::Extension))?;
            Some(Fence { kind, body: f.body(), blocks: f.lines })
        })
        .collect()
}

/// The Mermaid fences of a document.
pub fn fences(doc: &Document) -> Vec<Fence> {
    drawn_fences(doc, |_| false).into_iter().filter(|f| f.kind == FenceKind::Diagram).collect()
}

#[cfg(test)]
mod tests;
