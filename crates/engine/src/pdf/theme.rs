//! The theme's colours on paper: the note's palette (text, links, code, callouts, Mermaid) read
//! from the CSS theme in its light scheme, mixed onto white (PDF colours here are opaque).

use super::Rgb;

/// The theme's colours the PDF uses, read from its light scheme (paper is white).
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    /// Code tokens by class (`code-keyword`…).
    pub code: Vec<(&'static str, Rgb)>,
    /// Callout types by class (`callout-note`…): their colour, and their lines' tint.
    pub callout: Vec<(&'static str, Rgb, Rgb)>,
    /// Mermaid diagrams' colours (`div.mermaid` and its shapes and lines).
    pub mermaid: pyrite_render::mermaid::Look,
}

/// The token classes of a highlighted code line.
const CODE_CLASSES: &[&str] = &[
    "code-keyword",
    "code-string",
    "code-comment",
    "code-number",
    "code-literal",
    "code-type",
    "code-function",
    "code-variable",
    "code-property",
];

/// A colour over white paper.
fn on_paper(c: pyrite_style::Rgba) -> Rgb {
    let a = f32::from(c.a) / 255.0;
    let mix = |v: u8| (f32::from(v) / 255.0) * a + (1.0 - a);
    (mix(c.r), mix(c.g), mix(c.b))
}

impl Palette {
    /// The colours of `a`'s light theme (paper is light).
    pub fn of(a: &crate::appearance::Appearance) -> Palette {
        let mut light = a.clone();
        light.scheme_mode = crate::appearance::SchemeMode::Light;
        light.rebuild();
        let color = |path: &str| light.inspect(path).ok().map(|st| on_paper(st.color));
        let code = CODE_CLASSES
            .iter()
            .filter_map(|c| color(&format!("editor > pre > span.{c}")).map(|rgb| (*c, rgb)))
            .collect();
        let callout = pyrite_render::callout::CLASSES
            .iter()
            .filter(|c| !matches!(**c, "callout" | "callout-title"))
            .filter_map(|c| {
                let title = light.inspect(&format!("editor > blockquote.callout.callout-title.{c}")).ok()?;
                let body = light.inspect(&format!("editor > blockquote.callout.{c}")).ok()?;
                Some((*c, on_paper(title.color), on_paper(body.background)))
            })
            .collect();
        let mermaid = crate::mermaid::look(light.theme());
        Palette { code, callout, mermaid }
    }

    pub(super) fn code(&self, class: &str) -> Option<Rgb> {
        self.code.iter().find(|(c, _)| *c == class).map(|(_, rgb)| *rgb)
    }

    pub(super) fn callout(&self, class: &str) -> Option<(Rgb, Rgb)> {
        self.callout.iter().find(|(c, _, _)| *c == class).map(|(_, a, b)| (*a, *b))
    }
}

impl Default for Palette {
    /// The built-in theme's.
    fn default() -> Self {
        Palette::of(&crate::appearance::Appearance::default())
    }
}

/// A colour of the theme on white paper (PDF colours here have no transparency).
pub(super) fn paper(c: [u8; 4]) -> Rgb {
    let a = f32::from(c[3]) / 255.0;
    let mix = |v: u8| f32::from(v) / 255.0 * a + (1.0 - a);
    (mix(c[0]), mix(c[1]), mix(c[2]))
}
