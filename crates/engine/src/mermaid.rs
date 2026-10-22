//! Mermaid diagrams for the engine: the theme's look for them (`div.mermaid` and its `shape`
//! and `edge` nodes) and a note's diagrams laid out with approximate text widths (the UI lays
//! them out again with its fonts). See [`pyrite_render::mermaid`].

use pyrite_model::Document;
use pyrite_render::mermaid::{self, Error, Fence, Geometry, Look, Metrics, Paint, Role};
use pyrite_style::{ComputedStyle, Node, Rgba, Theme};

/// The most diagrams of a note laid out by one command.
pub const MAX_DIAGRAMS: usize = 50;

fn rgba(c: Rgba) -> [u8; 4] {
    [c.r, c.g, c.b, c.a]
}

/// How a role paints, from its computed style: `background` fills, the top border strokes,
/// `color` is the text.
pub fn paint_of(st: &ComputedStyle) -> Paint {
    Paint {
        fill: rgba(st.background),
        stroke: rgba(st.border_color.top),
        stroke_width: st.border_width.top.clamp(0.0, 20.0),
        text: rgba(st.color),
    }
}

/// The style path of a diagram's frame (`.error`: a diagram that can't be drawn).
pub fn frame_style(theme: &Theme, error: bool) -> ComputedStyle {
    let scheme = [theme.scheme_class()];
    let classes: &[&str] = if error { &["mermaid", "error"] } else { &["mermaid"] };
    theme.compute(&[Node::with("app", &scheme), Node::new("editor"), Node::with("div", classes)])
}

/// The computed style of a role.
pub fn role_style(theme: &Theme, role: Role) -> ComputedStyle {
    let scheme = [theme.scheme_class()];
    let (tag, classes) = role.node();
    let root = Node::with("app", &scheme);
    let div = Node::with("div", &["mermaid"]);
    if tag == "div" {
        return theme.compute(&[root, Node::new("editor"), div]);
    }
    theme.compute(&[root, Node::new("editor"), div, Node::with(tag, classes)])
}

/// The theme's look for diagrams (SVG export).
pub fn look(theme: &Theme) -> Look {
    let frame = frame_style(theme, false);
    let page = theme.compute(&[Node::with("app", &[theme.scheme_class()]), Node::new("editor")]);
    let background = if frame.background.a > 0 { frame.background } else { page.background };
    Look {
        background: rgba(background),
        font_family: frame.font_family.join(", "),
        paints: Role::ALL.iter().map(|r| (*r, paint_of(&role_style(theme, *r)))).collect(),
    }
}

/// Lay a parsed diagram out at the theme's diagram font size, text measured approximately.
pub fn layout(theme: &Theme, d: &mermaid::Diagram) -> Result<Geometry, Error> {
    let frame = frame_style(theme, false);
    let fs = frame.font_size.clamp(6.0, 64.0);
    let measure = move |s: &str| mermaid::approx_width(s) * fs;
    mermaid::layout(d, &Metrics { font_size: fs, line_height: 1.35, measure: &measure })
}

/// Parse and lay a diagram's source out (see [`layout`]).
pub fn render(theme: &Theme, src: &str) -> Result<Geometry, Error> {
    layout(theme, &mermaid::parse(src)?)
}

/// A note's diagrams, laid out (at most [`MAX_DIAGRAMS`]).
pub fn diagrams(theme: &Theme, doc: &Document) -> Vec<(Fence, Result<Geometry, Error>)> {
    mermaid::fences(doc)
        .into_iter()
        .take(MAX_DIAGRAMS)
        .map(|f| {
            let g = render(theme, &f.source(doc));
            (f, g)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every role's node is in the style tree, and the built-in theme gives nodes a fill and
    /// edges a stroke.
    #[test]
    fn roles_are_styled_by_the_theme() {
        use pyrite_style::vocab::{knows_class, knows_tag};
        for r in Role::ALL {
            let (tag, classes) = r.node();
            assert!(knows_tag(tag), "{tag}");
            for c in classes {
                assert!(knows_class(Some(tag), c), "{tag}.{c}");
            }
        }
        let theme = Theme::default();
        let l = look(&theme);
        assert!(l.paint(Role::Node).fill[3] > 0);
        assert!(l.paint(Role::Edge).stroke_width > 0.0);
        assert!(l.paint(Role::Thick).stroke_width > l.paint(Role::Edge).stroke_width);
        assert_eq!(l.paint(Role::Frame).fill[3], 0);
        let svg = mermaid::svg(&render(&theme, "graph LR\nA-->B").unwrap(), &l);
        assert!(svg.contains("<path"));
    }
}
