//! LaTeX math: `$…$` inline and `$$…$$` display (one line, or a block of lines like a code
//! fence). A subset of TeX is parsed ([`parse`]) and laid out in boxes ([`layout`]): glyphs
//! placed in em units, rules (fraction bars, overlines) and stroked paths (radical signs, tall
//! delimiters, wide accents), with simplified TeX metrics. The desktop UI and the PDF export
//! paint the same [`MathLayout`]; [`linear`] is a one-line Unicode form for agents and plain
//! text (`x² + 1`, `(a+b)/c`, `√x`).
//!
//! Glyphs come from STIX Two Math ([`FONT`], SIL OFL 1.1): the bundled Liberation fonts lack
//! most math symbols (∈ ⇒ ∀ ∪ ℝ…). Letters are written as Unicode math alphanumerics (𝑥, 𝐱,
//! ℝ, 𝒜), so one font draws every style.
//!
//! The source is hostile: it is capped ([`MAX_SOURCE`]), nesting is bounded ([`MAX_DEPTH`]),
//! the output too ([`MAX_ITEMS`]); an unknown command is laid out as its source, flagged as an
//! error (the painter colours it), and nothing panics.

use std::ops::Range;

use pyrite_model::{BlockKind, Document, line};
use serde::Serialize;

/// STIX Two Math 2.13 (SIL OFL 1.1, see ATTRIBUTION.md): the glyphs of rendered math.
pub const FONT: &[u8] = include_bytes!("../../../assets/fonts/STIXTwoMath-Regular.otf");

/// The longest formula laid out, in bytes (a longer one shows as source, as an error).
pub const MAX_SOURCE: usize = 4000;
/// The deepest nesting of groups and commands.
pub const MAX_DEPTH: usize = 24;
/// The most items (glyphs, rules, paths) of one layout.
pub const MAX_ITEMS: usize = 6000;
/// The most lines of a `$$` block.
pub const MAX_BLOCK_LINES: usize = 200;
/// The most cells of an environment (`matrix`, `aligned`…).
pub const MAX_CELLS: usize = 1000;

/// One painted piece of a formula. Coordinates are in em of the formula's font size, from its
/// origin: the left end of its baseline, `y` growing downwards.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Item {
    /// Text of the math font: its baseline starts at `(x, y)`; `size` is its font size in em.
    /// `error`: source Pyrite can't lay out (an unknown command), to colour as an error.
    Glyph { x: f32, y: f32, size: f32, text: String, error: bool },
    /// A filled rectangle (fraction bar, overline): top-left corner and size.
    Rule { x: f32, y: f32, w: f32, h: f32 },
    /// A stroked polyline (radical sign, tall delimiter, wide accent) of `width`.
    Path { points: Vec<(f32, f32)>, width: f32 },
}

impl Item {
    fn shift(&mut self, dx: f32, dy: f32) {
        match self {
            Item::Glyph { x, y, .. } | Item::Rule { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Item::Path { points, .. } => {
                for p in points {
                    p.0 += dx;
                    p.1 += dy;
                }
            }
        }
    }
}

/// A laid-out formula, in em: its width, how far it rises above its baseline and falls below.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MathLayout {
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
    pub items: Vec<Item>,
    /// Some of it couldn't be laid out (shown as source, in error glyphs).
    pub error: bool,
}

// ---------------------------------------------------------------------------------------------
// Blocks

/// A display formula written over lines: `$$` opens it on its line (text may follow), the line
/// ending with `$$` closes it; or one line `$$…$$` alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MathBlock {
    pub blocks: Range<usize>,
    /// The TeX between the `$$`s, lines joined by `\n`.
    pub tex: String,
}

/// The `$$` blocks of a document (never inside a code block; only plain lines).
pub fn blocks(doc: &Document) -> Vec<MathBlock> {
    let mut out = Vec::new();
    let plain = |i: usize| {
        doc.blocks
            .get(i)
            .is_some_and(|b| b.kind == BlockKind::Normal && line::classify(&b.text).kind == BlockKind::Normal)
    };
    let mut i = 0usize;
    let n = doc.blocks.len();
    while i < n {
        let Some(text) = doc.blocks.get(i).map(|b| b.text.trim()) else { break };
        if !plain(i) || !text.starts_with("$$") {
            i = i.saturating_add(1);
            continue;
        }
        let after = text.get(2..).unwrap_or("");
        // One line: `$$x$$` (and nothing else of the kind on it).
        if let Some(inner) = after.strip_suffix("$$") {
            if !inner.contains("$$") {
                out.push(MathBlock { blocks: i..i.saturating_add(1), tex: inner.trim().to_string() });
            }
            i = i.saturating_add(1);
            continue;
        }
        if after.contains("$$") {
            i = i.saturating_add(1);
            continue;
        }
        // Lines up to the one ending with `$$`.
        let mut tex = after.to_string();
        let mut closed = None;
        let mut j = i.saturating_add(1);
        while j < n && j.saturating_sub(i) < MAX_BLOCK_LINES && plain(j) {
            let t = doc.blocks.get(j).map_or("", |b| b.text.trim());
            if let Some(before) = t.strip_suffix("$$") {
                if !before.contains("$$") {
                    tex.push('\n');
                    tex.push_str(before);
                    closed = Some(j);
                }
                break;
            }
            if t.contains("$$") {
                break;
            }
            tex.push('\n');
            tex.push_str(t);
            j = j.saturating_add(1);
        }
        match closed {
            Some(end) => {
                out.push(MathBlock { blocks: i..end.saturating_add(1), tex: tex.trim().to_string() });
                i = end.saturating_add(1);
            }
            None => i = i.saturating_add(1),
        }
    }
    out
}

/// Whether the inline math at `range` of `text` is written `$$…$$` (laid out in display style).
pub fn display_inline(text: &str, range: &Range<usize>) -> bool {
    text.get(..range.start).is_some_and(|t| t.ends_with("$$"))
}

// ---------------------------------------------------------------------------------------------
// Parsing

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Ord,
    Op,
    Bin,
    Rel,
    Open,
    Close,
    Punct,
    Inner,
}

impl Class {
    fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Font {
    /// Letters italic, digits and Greek capitals upright (TeX's default).
    Normal,
    Roman,
    Bold,
    Italic,
    BoldItalic,
    Double,
    Script,
    Fraktur,
    Sans,
    Mono,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Limits {
    /// Above and below in display style, beside otherwise.
    Auto,
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Accent {
    Glyph(char),
    Wide(char),
    Bar,
    Over,
    Under,
    Arrow,
    OverBrace,
    UnderBrace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Env {
    Matrix(Option<char>, Option<char>),
    Small,
    Cases,
    Aligned,
    Gathered,
    Array,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    D,
    T,
    S,
    SS,
}

impl Style {
    fn size(self) -> f32 {
        match self {
            Style::D | Style::T => 1.0,
            Style::S => 0.7,
            Style::SS => 0.5,
        }
    }
    fn script(self) -> Style {
        match self {
            Style::D | Style::T => Style::S,
            Style::S | Style::SS => Style::SS,
        }
    }
    fn frac(self) -> Style {
        match self {
            Style::D => Style::T,
            Style::T => Style::S,
            Style::S | Style::SS => Style::SS,
        }
    }
    fn tight(self) -> bool {
        matches!(self, Style::S | Style::SS)
    }
}

#[derive(Clone, Debug)]
enum Node {
    Sym(String, Class),
    Op { text: String, limits: Limits, big: bool, integral: bool },
    Group(Vec<Node>),
    Scripts { base: Box<Node>, sup: Option<Box<Node>>, sub: Option<Box<Node>> },
    Frac { num: Box<Node>, den: Box<Node>, bar: bool, style: Option<Style>, delims: Option<(char, char)> },
    Sqrt { index: Option<Box<Node>>, body: Box<Node> },
    Fenced { left: Option<char>, right: Option<char>, body: Vec<Node> },
    Middle(Option<char>),
    Big { delim: Option<char>, size: f32, class: Class },
    Accent { kind: Accent, body: Box<Node> },
    Stack { base: Box<Node>, over: Option<Box<Node>>, under: Option<Box<Node>>, class: Class },
    Space(f32),
    Text(String),
    Array { env: Env, aligns: Vec<Align>, rows: Vec<Vec<Vec<Node>>> },
    SetStyle(Style),
    Error(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tok<'a> {
    Cmd(&'a str),
    Char(char),
    Open,
    Close,
    Sup,
    Sub,
    Amp,
    Prime,
    End,
}

/// What ended a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Eof,
    Brace,
    Right,
    Amp,
    Row,
    EndEnv,
}

/// Where a list may end besides the end of the source.
#[derive(Clone, Copy, Debug, Default)]
struct Until {
    brace: bool,
    cell: bool,
    right: bool,
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    depth: usize,
    font: Font,
    cells: usize,
    /// Too deep or too big: the caller shows the source instead.
    failed: bool,
}

/// Greek letters: name, lowercase or capital.
const GREEK: &[(&str, char)] = &[
    ("alpha", 'α'),
    ("beta", 'β'),
    ("gamma", 'γ'),
    ("delta", 'δ'),
    ("epsilon", 'ϵ'),
    ("varepsilon", 'ε'),
    ("zeta", 'ζ'),
    ("eta", 'η'),
    ("theta", 'θ'),
    ("vartheta", 'ϑ'),
    ("iota", 'ι'),
    ("kappa", 'κ'),
    ("varkappa", 'ϰ'),
    ("lambda", 'λ'),
    ("mu", 'μ'),
    ("nu", 'ν'),
    ("xi", 'ξ'),
    ("omicron", 'ο'),
    ("pi", 'π'),
    ("varpi", 'ϖ'),
    ("rho", 'ρ'),
    ("varrho", 'ϱ'),
    ("sigma", 'σ'),
    ("varsigma", 'ς'),
    ("tau", 'τ'),
    ("upsilon", 'υ'),
    ("phi", 'ϕ'),
    ("varphi", 'φ'),
    ("chi", 'χ'),
    ("psi", 'ψ'),
    ("omega", 'ω'),
    ("Gamma", 'Γ'),
    ("Delta", 'Δ'),
    ("Theta", 'Θ'),
    ("Lambda", 'Λ'),
    ("Xi", 'Ξ'),
    ("Pi", 'Π'),
    ("Sigma", 'Σ'),
    ("Upsilon", 'Υ'),
    ("Phi", 'Φ'),
    ("Psi", 'Ψ'),
    ("Omega", 'Ω'),
    ("varGamma", 'Γ'),
    ("varDelta", 'Δ'),
    ("varTheta", 'Θ'),
    ("varLambda", 'Λ'),
    ("varPi", 'Π'),
    ("varSigma", 'Σ'),
    ("varPhi", 'Φ'),
    ("varPsi", 'Ψ'),
    ("varOmega", 'Ω'),
];

use Class::{Bin, Close, Inner, Open, Ord, Punct, Rel};

/// Symbols: name, text, class.
const SYMBOLS: &[(&str, &str, Class)] = &[
    // Binary operators.
    ("pm", "±", Bin),
    ("mp", "∓", Bin),
    ("times", "×", Bin),
    ("div", "÷", Bin),
    ("cdot", "⋅", Bin),
    ("ast", "∗", Bin),
    ("star", "⋆", Bin),
    ("circ", "∘", Bin),
    ("bullet", "∙", Bin),
    ("cap", "∩", Bin),
    ("cup", "∪", Bin),
    ("setminus", "∖", Bin),
    ("smallsetminus", "∖", Bin),
    ("wedge", "∧", Bin),
    ("land", "∧", Bin),
    ("vee", "∨", Bin),
    ("lor", "∨", Bin),
    ("oplus", "⊕", Bin),
    ("ominus", "⊖", Bin),
    ("otimes", "⊗", Bin),
    ("oslash", "⊘", Bin),
    ("odot", "⊙", Bin),
    ("dagger", "†", Bin),
    ("ddagger", "‡", Bin),
    ("sqcup", "⊔", Bin),
    ("sqcap", "⊓", Bin),
    ("uplus", "⊎", Bin),
    ("amalg", "⨿", Bin),
    ("wr", "≀", Bin),
    ("diamond", "⋄", Bin),
    ("triangleleft", "◁", Bin),
    ("triangleright", "▷", Bin),
    ("bigtriangleup", "△", Bin),
    ("bigtriangledown", "▽", Bin),
    ("bigcirc", "◯", Bin),
    ("cdotp", "⋅", Punct),
    ("ltimes", "⋉", Bin),
    ("rtimes", "⋊", Bin),
    // Relations.
    ("le", "≤", Rel),
    ("leq", "≤", Rel),
    ("ge", "≥", Rel),
    ("geq", "≥", Rel),
    ("leqslant", "⩽", Rel),
    ("geqslant", "⩾", Rel),
    ("ne", "≠", Rel),
    ("neq", "≠", Rel),
    ("approx", "≈", Rel),
    ("equiv", "≡", Rel),
    ("sim", "∼", Rel),
    ("simeq", "≃", Rel),
    ("cong", "≅", Rel),
    ("propto", "∝", Rel),
    ("ll", "≪", Rel),
    ("gg", "≫", Rel),
    ("lesssim", "≲", Rel),
    ("gtrsim", "≳", Rel),
    ("prec", "≺", Rel),
    ("succ", "≻", Rel),
    ("preceq", "⪯", Rel),
    ("succeq", "⪰", Rel),
    ("subset", "⊂", Rel),
    ("supset", "⊃", Rel),
    ("subseteq", "⊆", Rel),
    ("supseteq", "⊇", Rel),
    ("subsetneq", "⊊", Rel),
    ("supsetneq", "⊋", Rel),
    ("nsubseteq", "⊈", Rel),
    ("nsupseteq", "⊉", Rel),
    ("sqsubseteq", "⊑", Rel),
    ("sqsupseteq", "⊒", Rel),
    ("in", "∈", Rel),
    ("notin", "∉", Rel),
    ("ni", "∋", Rel),
    ("owns", "∋", Rel),
    ("perp", "⊥", Rel),
    ("parallel", "∥", Rel),
    ("nparallel", "∦", Rel),
    ("mid", "∣", Rel),
    ("nmid", "∤", Rel),
    ("vdash", "⊢", Rel),
    ("dashv", "⊣", Rel),
    ("models", "⊨", Rel),
    ("doteq", "≐", Rel),
    ("asymp", "≍", Rel),
    ("bowtie", "⋈", Rel),
    ("smile", "⌣", Rel),
    ("frown", "⌢", Rel),
    ("nleq", "≰", Rel),
    ("ngeq", "≱", Rel),
    ("nless", "≮", Rel),
    ("ngtr", "≯", Rel),
    ("nsim", "≁", Rel),
    ("ncong", "≇", Rel),
    ("coloneqq", "≔", Rel),
    ("triangleq", "≜", Rel),
    ("to", "→", Rel),
    ("rightarrow", "→", Rel),
    ("leftarrow", "←", Rel),
    ("gets", "←", Rel),
    ("leftrightarrow", "↔", Rel),
    ("Rightarrow", "⇒", Rel),
    ("Leftarrow", "⇐", Rel),
    ("Leftrightarrow", "⇔", Rel),
    ("iff", "⟺", Rel),
    ("implies", "⟹", Rel),
    ("impliedby", "⟸", Rel),
    ("mapsto", "↦", Rel),
    ("longmapsto", "⟼", Rel),
    ("longrightarrow", "⟶", Rel),
    ("longleftarrow", "⟵", Rel),
    ("longleftrightarrow", "⟷", Rel),
    ("Longrightarrow", "⟹", Rel),
    ("Longleftarrow", "⟸", Rel),
    ("Longleftrightarrow", "⟺", Rel),
    ("uparrow", "↑", Rel),
    ("downarrow", "↓", Rel),
    ("updownarrow", "↕", Rel),
    ("Uparrow", "⇑", Rel),
    ("Downarrow", "⇓", Rel),
    ("Updownarrow", "⇕", Rel),
    ("nearrow", "↗", Rel),
    ("searrow", "↘", Rel),
    ("nwarrow", "↖", Rel),
    ("swarrow", "↙", Rel),
    ("hookrightarrow", "↪", Rel),
    ("hookleftarrow", "↩", Rel),
    ("rightleftharpoons", "⇌", Rel),
    ("leftrightharpoons", "⇋", Rel),
    ("rightharpoonup", "⇀", Rel),
    ("leftharpoonup", "↼", Rel),
    ("twoheadrightarrow", "↠", Rel),
    ("leadsto", "⇝", Rel),
    // Ordinary symbols.
    ("infty", "∞", Ord),
    ("partial", "∂", Ord),
    ("nabla", "∇", Ord),
    ("forall", "∀", Ord),
    ("exists", "∃", Ord),
    ("nexists", "∄", Ord),
    ("emptyset", "∅", Ord),
    ("varnothing", "∅", Ord),
    ("neg", "¬", Ord),
    ("lnot", "¬", Ord),
    ("angle", "∠", Ord),
    ("measuredangle", "∡", Ord),
    ("triangle", "△", Ord),
    ("hbar", "ℏ", Ord),
    ("hslash", "ℏ", Ord),
    ("ell", "ℓ", Ord),
    ("Re", "ℜ", Ord),
    ("Im", "ℑ", Ord),
    ("aleph", "ℵ", Ord),
    ("beth", "ℶ", Ord),
    ("wp", "℘", Ord),
    ("prime", "′", Ord),
    ("top", "⊤", Ord),
    ("bot", "⊥", Ord),
    ("surd", "√", Ord),
    ("flat", "♭", Ord),
    ("sharp", "♯", Ord),
    ("natural", "♮", Ord),
    ("clubsuit", "♣", Ord),
    ("diamondsuit", "♢", Ord),
    ("heartsuit", "♡", Ord),
    ("spadesuit", "♠", Ord),
    ("imath", "𝚤", Ord),
    ("jmath", "𝚥", Ord),
    ("degree", "°", Ord),
    ("checkmark", "✓", Ord),
    ("square", "□", Ord),
    ("Box", "□", Ord),
    ("blacksquare", "■", Ord),
    ("backslash", "∖", Ord),
    ("therefore", "∴", Rel),
    ("because", "∵", Rel),
    ("complement", "∁", Ord),
    ("mho", "℧", Ord),
    ("eth", "ð", Ord),
    ("dots", "…", Inner),
    ("ldots", "…", Inner),
    ("cdots", "⋯", Inner),
    ("dotsb", "⋯", Inner),
    ("dotsc", "…", Inner),
    ("vdots", "⋮", Ord),
    ("ddots", "⋱", Inner),
    ("colon", ":", Punct),
    ("vert", "|", Ord),
    ("Vert", "‖", Ord),
    ("|", "‖", Ord),
    ("lbrace", "{", Open),
    ("rbrace", "}", Close),
    ("{", "{", Open),
    ("}", "}", Close),
    ("langle", "⟨", Open),
    ("rangle", "⟩", Close),
    ("lfloor", "⌊", Open),
    ("rfloor", "⌋", Close),
    ("lceil", "⌈", Open),
    ("rceil", "⌉", Close),
    ("lvert", "|", Open),
    ("rvert", "|", Close),
    ("lVert", "‖", Open),
    ("rVert", "‖", Close),
    ("lbrack", "[", Open),
    ("rbrack", "]", Close),
    ("#", "#", Ord),
    ("$", "$", Ord),
    ("%", "%", Ord),
    ("&", "&", Ord),
    ("_", "_", Ord),
];

/// Big operators: name, glyph, whether it is an integral (scripts beside it).
const BIG_OPS: &[(&str, &str, bool)] = &[
    ("sum", "∑", false),
    ("prod", "∏", false),
    ("coprod", "∐", false),
    ("bigcup", "⋃", false),
    ("bigcap", "⋂", false),
    ("bigoplus", "⨁", false),
    ("bigotimes", "⨂", false),
    ("bigodot", "⨀", false),
    ("bigvee", "⋁", false),
    ("bigwedge", "⋀", false),
    ("biguplus", "⨄", false),
    ("bigsqcup", "⨆", false),
    ("int", "∫", true),
    ("iint", "∬", true),
    ("iiint", "∭", true),
    ("oint", "∮", true),
    ("oiint", "∯", true),
    ("intop", "∫", true),
];

/// Named operators: name, whether they take limits (in display style).
const FUNCTIONS: &[(&str, bool)] = &[
    ("lim", true),
    ("liminf", true),
    ("limsup", true),
    ("max", true),
    ("min", true),
    ("sup", true),
    ("inf", true),
    ("det", true),
    ("gcd", true),
    ("Pr", true),
    ("argmax", true),
    ("argmin", true),
    ("sin", false),
    ("cos", false),
    ("tan", false),
    ("cot", false),
    ("sec", false),
    ("csc", false),
    ("arcsin", false),
    ("arccos", false),
    ("arctan", false),
    ("sinh", false),
    ("cosh", false),
    ("tanh", false),
    ("coth", false),
    ("log", false),
    ("ln", false),
    ("lg", false),
    ("exp", false),
    ("arg", false),
    ("deg", false),
    ("dim", false),
    ("hom", false),
    ("ker", false),
    ("tr", false),
    ("rank", false),
    ("sgn", false),
];

const ACCENTS: &[(&str, Accent)] = &[
    ("hat", Accent::Glyph('ˆ')),
    ("check", Accent::Glyph('ˇ')),
    ("tilde", Accent::Glyph('˜')),
    ("acute", Accent::Glyph('´')),
    ("grave", Accent::Glyph('`')),
    ("dot", Accent::Glyph('˙')),
    ("ddot", Accent::Glyph('¨')),
    ("breve", Accent::Glyph('˘')),
    ("mathring", Accent::Glyph('˚')),
    ("widehat", Accent::Wide('^')),
    ("widetilde", Accent::Wide('~')),
    ("bar", Accent::Bar),
    ("overline", Accent::Over),
    ("underline", Accent::Under),
    ("vec", Accent::Arrow),
    ("overrightarrow", Accent::Arrow),
    ("overbrace", Accent::OverBrace),
    ("underbrace", Accent::UnderBrace),
];

/// A letter or digit in a font, as its Unicode math alphanumeric.
fn styled(c: char, font: Font) -> char {
    let upper = c.is_ascii_uppercase();
    let lower = c.is_ascii_lowercase();
    let digit = c.is_ascii_digit();
    let off = |base: u32, from: char| char::from_u32(base.saturating_add((c as u32).saturating_sub(from as u32)));
    let latin = |caps: u32, small: u32| {
        if upper {
            off(caps, 'A')
        } else if lower {
            off(small, 'a')
        } else {
            None
        }
    };
    let greek_lower = ('α'..='ω').contains(&c);
    let greek_upper = ('Α'..='Ω').contains(&c);
    let greek_var = |base: u32| -> Option<char> {
        // ϵ ϑ ϰ ϕ ϱ ϖ follow the lowercase alphabet (and ∂).
        let k = match c {
            'ϵ' => 1,
            'ϑ' => 2,
            'ϰ' => 3,
            'ϕ' => 4,
            'ϱ' => 5,
            'ϖ' => 6,
            _ => return None,
        };
        char::from_u32(base.saturating_add(25).saturating_add(k))
    };
    let mapped = match font {
        Font::Normal | Font::Italic => {
            if c == 'h' {
                Some('ℎ')
            } else if upper || lower {
                latin(0x1D434, 0x1D44E)
            } else if greek_lower {
                off(0x1D6FC, 'α')
            } else if greek_upper && font == Font::Italic {
                off(0x1D6E2, 'Α')
            } else {
                greek_var(0x1D6FC)
            }
        }
        Font::Roman => None,
        Font::Bold => {
            if digit {
                off(0x1D7CE, '0')
            } else if greek_lower {
                off(0x1D6C2, 'α')
            } else if greek_upper {
                off(0x1D6A8, 'Α')
            } else {
                latin(0x1D400, 0x1D41A).or_else(|| greek_var(0x1D6C2))
            }
        }
        Font::BoldItalic => {
            if greek_lower {
                off(0x1D736, 'α')
            } else if greek_upper {
                off(0x1D71C, 'Α')
            } else {
                latin(0x1D468, 0x1D482).or_else(|| greek_var(0x1D736))
            }
        }
        Font::Double => match c {
            'C' => Some('ℂ'),
            'H' => Some('ℍ'),
            'N' => Some('ℕ'),
            'P' => Some('ℙ'),
            'Q' => Some('ℚ'),
            'R' => Some('ℝ'),
            'Z' => Some('ℤ'),
            _ if digit => off(0x1D7D8, '0'),
            _ => latin(0x1D538, 0x1D552),
        },
        Font::Script => match c {
            'B' => Some('ℬ'),
            'E' => Some('ℰ'),
            'F' => Some('ℱ'),
            'H' => Some('ℋ'),
            'I' => Some('ℐ'),
            'L' => Some('ℒ'),
            'M' => Some('ℳ'),
            'R' => Some('ℛ'),
            'e' => Some('ℯ'),
            'g' => Some('ℊ'),
            'o' => Some('ℴ'),
            _ => latin(0x1D49C, 0x1D4B6),
        },
        Font::Fraktur => match c {
            'C' => Some('ℭ'),
            'H' => Some('ℌ'),
            'I' => Some('ℑ'),
            'R' => Some('ℜ'),
            'Z' => Some('ℨ'),
            _ => latin(0x1D504, 0x1D51E),
        },
        Font::Sans => {
            if digit {
                off(0x1D7E2, '0')
            } else {
                latin(0x1D5A0, 0x1D5BA)
            }
        }
        Font::Mono => {
            if digit {
                off(0x1D7F6, '0')
            } else {
                latin(0x1D670, 0x1D68A)
            }
        }
    };
    mapped.unwrap_or(c)
}

/// The plain letter of a default (italic) math letter, for the linear form.
fn plain(c: char) -> char {
    let u = c as u32;
    let back = |base: u32, to: char| char::from_u32((to as u32).saturating_add(u.saturating_sub(base))).unwrap_or(c);
    match u {
        0x1D434..=0x1D44D => back(0x1D434, 'A'),
        0x1D44E..=0x1D467 => back(0x1D44E, 'a'),
        0x1D6FC..=0x1D714 => back(0x1D6FC, 'α'),
        0x1D716 => 'ϵ',
        0x1D717 => 'ϑ',
        0x1D718 => 'ϰ',
        0x1D719 => 'ϕ',
        0x1D71A => 'ϱ',
        0x1D71B => 'ϖ',
        0x210E => 'h',
        _ => c,
    }
}

impl<'a> Parser<'a> {
    fn new(src: &'a str, depth: usize, font: Font) -> Self {
        Parser { src, pos: 0, depth, font, cells: 0, failed: false }
    }

    fn rest(&self) -> &'a str {
        self.src.get(self.pos..).unwrap_or("")
    }

    /// Skip spaces and `%` comments.
    fn skip_space(&mut self) {
        loop {
            let rest = self.rest();
            let trimmed = rest.trim_start();
            self.pos = self.pos.saturating_add(rest.len().saturating_sub(trimmed.len()));
            if trimmed.starts_with('%') {
                let skip = trimmed.find('\n').unwrap_or(trimmed.len());
                self.pos = self.pos.saturating_add(skip);
                continue;
            }
            break;
        }
    }

    /// The token at the current position and its length.
    fn token(&self) -> (Tok<'a>, usize) {
        let rest = self.rest();
        let Some(c) = rest.chars().next() else { return (Tok::End, 0) };
        let tok = match c {
            '\\' => {
                let after = rest.get(1..).unwrap_or("");
                let letters = after.bytes().take_while(u8::is_ascii_alphabetic).count();
                if letters > 0 {
                    let name = after.get(..letters).unwrap_or("");
                    // `\operatorname*`, `\tag*`: the star is part of the name.
                    let star = after.get(letters..).is_some_and(|r| r.starts_with('*'))
                        && matches!(name, "operatorname" | "tag");
                    let len = letters.saturating_add(usize::from(star));
                    return (Tok::Cmd(after.get(..len).unwrap_or(name)), len.saturating_add(1));
                }
                match after.chars().next() {
                    Some(c2) => {
                        let n = c2.len_utf8();
                        return (Tok::Cmd(after.get(..n).unwrap_or("")), n.saturating_add(1));
                    }
                    None => Tok::Char('\\'),
                }
            }
            '{' => Tok::Open,
            '}' => Tok::Close,
            '^' => Tok::Sup,
            '_' => Tok::Sub,
            '&' => Tok::Amp,
            '\'' => Tok::Prime,
            c => Tok::Char(c),
        };
        (tok, c.len_utf8())
    }

    fn peek(&mut self) -> Tok<'a> {
        self.skip_space();
        self.token().0
    }

    fn next(&mut self) -> Tok<'a> {
        self.skip_space();
        let (t, n) = self.token();
        self.pos = self.pos.saturating_add(n).min(self.src.len());
        t
    }

    /// A braced argument as raw text (`\text{…}`, `\begin{…}`), or one token's text.
    fn raw_arg(&mut self) -> String {
        self.skip_space();
        let rest = self.rest();
        if !rest.starts_with('{') {
            let (_, n) = self.token();
            let s = rest.get(..n).unwrap_or("").to_string();
            self.pos = self.pos.saturating_add(n).min(self.src.len());
            return s;
        }
        let mut depth = 0usize;
        let mut end = rest.len();
        let mut escaped = false;
        for (i, c) in rest.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            match c {
                '\\' => escaped = true,
                '{' => depth = depth.saturating_add(1),
                '}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        end = i;
                        break;
                    }
                }
                _ => {}
            }
        }
        let inner = rest.get(1..end).unwrap_or("").to_string();
        self.pos = self.pos.saturating_add(end.saturating_add(1)).min(self.src.len());
        inner
    }

    /// An optional `[…]` argument (`\sqrt[3]`), as raw text.
    fn optional_arg(&mut self) -> Option<String> {
        self.skip_space();
        let rest = self.rest();
        if !rest.starts_with('[') {
            return None;
        }
        let mut depth = 0usize;
        let mut end = None;
        for (i, c) in rest.char_indices().skip(1) {
            match c {
                '{' => depth = depth.saturating_add(1),
                '}' => depth = depth.saturating_sub(1),
                ']' if depth == 0 => {
                    end = Some(i);
                    break;
                }
                _ => {}
            }
        }
        let end = end?;
        let inner = rest.get(1..end).unwrap_or("").to_string();
        self.pos = self.pos.saturating_add(end.saturating_add(1)).min(self.src.len());
        Some(inner)
    }

    /// Parse a piece of source on its own (an optional argument), at this depth.
    fn sub_parse(&mut self, src: &str) -> Node {
        let mut p = Parser::new(src, self.depth, self.font);
        let (nodes, _) = p.list(Until::default());
        if p.failed {
            self.failed = true;
        }
        Node::Group(nodes)
    }

    /// Nodes up to the end, or to what `until` allows to end the list.
    fn list(&mut self, until: Until) -> (Vec<Node>, Stop) {
        let font = self.font;
        let mut out = Vec::new();
        let stop = loop {
            if self.failed {
                break Stop::Eof;
            }
            match self.peek() {
                Tok::End => break Stop::Eof,
                Tok::Close => {
                    self.next();
                    if until.brace {
                        break Stop::Brace;
                    }
                    out.push(Node::Error("}".into()));
                }
                Tok::Amp => {
                    self.next();
                    if until.cell {
                        break Stop::Amp;
                    }
                    out.push(Node::Error("&".into()));
                }
                Tok::Cmd("\\" | "cr" | "newline") => {
                    self.next();
                    if until.cell {
                        break Stop::Row;
                    }
                }
                Tok::Cmd("end") if until.cell => break Stop::EndEnv,
                Tok::Cmd("right") => {
                    self.next();
                    if until.right {
                        break Stop::Right;
                    }
                    let _ = self.delim();
                    out.push(Node::Error("\\right".into()));
                }
                _ => {
                    let n = self.atom_with_scripts();
                    out.push(n);
                }
            }
        };
        self.font = font;
        (out, stop)
    }

    fn enter(&mut self) -> bool {
        self.depth = self.depth.saturating_add(1);
        if self.depth > MAX_DEPTH {
            self.failed = true;
            self.pos = self.src.len();
        }
        !self.failed
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn atom_with_scripts(&mut self) -> Node {
        let mut base = match self.peek() {
            Tok::Sup | Tok::Sub => Node::Group(Vec::new()),
            _ => self.atom(),
        };
        loop {
            match self.peek() {
                Tok::Cmd("limits") => {
                    self.next();
                    if let Node::Op { limits, .. } = &mut base {
                        *limits = Limits::Always;
                    }
                }
                Tok::Cmd("nolimits") => {
                    self.next();
                    if let Node::Op { limits, .. } = &mut base {
                        *limits = Limits::Never;
                    }
                }
                _ => break,
            }
        }
        let mut sup: Vec<Node> = Vec::new();
        let mut sub: Option<Node> = None;
        let mut has_sup = false;
        loop {
            match self.peek() {
                Tok::Sup => {
                    self.next();
                    let a = self.arg();
                    sup.push(a);
                    has_sup = true;
                }
                Tok::Sub => {
                    self.next();
                    let a = self.arg();
                    sub = Some(match sub.take() {
                        None => a,
                        Some(old) => Node::Group(vec![old, a]),
                    });
                }
                Tok::Prime => {
                    self.next();
                    sup.push(Node::Sym("′".into(), Ord));
                    has_sup = true;
                }
                _ => break,
            }
        }
        if !has_sup && sub.is_none() {
            return base;
        }
        let sup = has_sup.then(|| Box::new(if sup.len() == 1 { sup.remove(0) } else { Node::Group(sup) }));
        Node::Scripts { base: Box::new(base), sup, sub: sub.map(Box::new) }
    }

    /// One argument: a braced group or a single token (`\frac12`).
    fn arg(&mut self) -> Node {
        match self.peek() {
            Tok::End | Tok::Close | Tok::Amp => Node::Group(Vec::new()),
            _ => self.atom(),
        }
    }

    fn atom(&mut self) -> Node {
        if !self.enter() {
            self.leave();
            return Node::Group(Vec::new());
        }
        let n = self.atom_inner();
        self.leave();
        n
    }

    fn atom_inner(&mut self) -> Node {
        match self.next() {
            Tok::End => Node::Group(Vec::new()),
            Tok::Open => Node::Group(self.list(Until { brace: true, ..Until::default() }).0),
            Tok::Close => Node::Error("}".into()),
            Tok::Amp => Node::Error("&".into()),
            Tok::Sup => Node::Error("^".into()),
            Tok::Sub => Node::Error("_".into()),
            Tok::Prime => Node::Sym("′".into(), Ord),
            Tok::Char(c) => self.char_node(c),
            Tok::Cmd(name) => self.command(name),
        }
    }

    fn char_node(&self, c: char) -> Node {
        let sym = |s: &str, class: Class| Node::Sym(s.to_string(), class);
        match c {
            '~' => Node::Space(0.333),
            '+' => sym("+", Bin),
            '-' => sym("−", Bin),
            '*' => sym("∗", Bin),
            '=' | '<' | '>' | ':' => Node::Sym(c.to_string(), Rel),
            ',' | ';' => Node::Sym(c.to_string(), Punct),
            '(' | '[' => Node::Sym(c.to_string(), Open),
            ')' | ']' | '!' | '?' => Node::Sym(c.to_string(), Close),
            _ if c.is_ascii_alphanumeric() => Node::Sym(styled(c, self.font).to_string(), Ord),
            _ => {
                // A symbol typed as Unicode: its class as if written by name.
                let mut buf = [0u8; 4];
                let s: &str = c.encode_utf8(&mut buf);
                let class = SYMBOLS.iter().find(|(_, t, _)| *t == s).map_or(Ord, |(_, _, k)| *k);
                if BIG_OPS.iter().any(|(_, t, _)| *t == s) {
                    let integral = BIG_OPS.iter().any(|(_, t, i)| *t == s && *i);
                    let limits = if integral { Limits::Never } else { Limits::Auto };
                    return Node::Op { text: s.to_string(), limits, big: true, integral };
                }
                Node::Sym(styled(c, self.font).to_string(), class)
            }
        }
    }

    fn with_font(&mut self, font: Font) -> Node {
        let old = self.font;
        self.font = font;
        let a = self.arg();
        self.font = old;
        a
    }

    fn text(&mut self, font: Font) -> Node {
        let raw = self.raw_arg();
        let mut out = String::with_capacity(raw.len());
        let mut chars = raw.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    // `\ `, `\{`, `\$`… stand for themselves; other commands are dropped.
                    if let Some(&n) = chars.peek()
                        && !n.is_ascii_alphabetic()
                    {
                        out.push(n);
                        chars.next();
                    } else {
                        while chars.peek().is_some_and(char::is_ascii_alphabetic) {
                            chars.next();
                        }
                    }
                }
                '{' | '}' | '$' => {}
                '~' => out.push('\u{a0}'),
                '\n' | '\t' => out.push(' '),
                c if font == Font::Roman => out.push(c),
                c => out.push(styled(c, font)),
            }
        }
        Node::Text(out)
    }

    /// A delimiter after `\left`, `\right`, `\big`…: `None` for `.`.
    fn delim(&mut self) -> Option<char> {
        match self.next() {
            Tok::Char(c) => match c {
                '(' | ')' | '[' | ']' | '|' | '/' => Some(c),
                '<' => Some('⟨'),
                '>' => Some('⟩'),
                '.' => None,
                c => Some(c),
            },
            Tok::Cmd(name) => match name {
                "{" | "lbrace" => Some('{'),
                "}" | "rbrace" => Some('}'),
                "langle" => Some('⟨'),
                "rangle" => Some('⟩'),
                "|" | "Vert" | "lVert" | "rVert" => Some('‖'),
                "vert" | "lvert" | "rvert" | "mid" => Some('|'),
                "lfloor" => Some('⌊'),
                "rfloor" => Some('⌋'),
                "lceil" => Some('⌈'),
                "rceil" => Some('⌉'),
                "backslash" => Some('\\'),
                "lbrack" => Some('['),
                "rbrack" => Some(']'),
                "uparrow" => Some('↑'),
                "downarrow" => Some('↓'),
                "updownarrow" => Some('↕'),
                "Uparrow" => Some('⇑'),
                "Downarrow" => Some('⇓'),
                _ => None,
            },
            _ => None,
        }
    }

    fn environment(&mut self) -> Node {
        let name = self.raw_arg();
        let env = match name.trim() {
            "matrix" => Some(Env::Matrix(None, None)),
            "pmatrix" => Some(Env::Matrix(Some('('), Some(')'))),
            "bmatrix" => Some(Env::Matrix(Some('['), Some(']'))),
            "Bmatrix" => Some(Env::Matrix(Some('{'), Some('}'))),
            "vmatrix" => Some(Env::Matrix(Some('|'), Some('|'))),
            "Vmatrix" => Some(Env::Matrix(Some('‖'), Some('‖'))),
            "smallmatrix" => Some(Env::Small),
            "cases" | "dcases" => Some(Env::Cases),
            "aligned" | "align" | "align*" | "alignat" | "alignat*" | "split" | "eqnarray" | "eqnarray*" => {
                Some(Env::Aligned)
            }
            "gathered" | "gather" | "gather*" | "equation" | "equation*" | "multline" | "multline*" => {
                Some(Env::Gathered)
            }
            "array" | "darray" => Some(Env::Array),
            _ => None,
        };
        let known = env.is_some();
        let env = env.unwrap_or(Env::Gathered);
        if matches!(name.trim(), "alignat" | "alignat*") {
            let _ = self.raw_arg();
        }
        let mut aligns = Vec::new();
        if env == Env::Array {
            for c in self.raw_arg().chars() {
                match c {
                    'l' => aligns.push(Align::Left),
                    'c' => aligns.push(Align::Center),
                    'r' => aligns.push(Align::Right),
                    _ => {}
                }
            }
        }
        let mut rows: Vec<Vec<Vec<Node>>> = Vec::new();
        let mut row: Vec<Vec<Node>> = Vec::new();
        loop {
            self.cells = self.cells.saturating_add(1);
            if self.cells > MAX_CELLS {
                self.failed = true;
                self.pos = self.src.len();
            }
            let (cell, stop) = self.list(Until { cell: true, ..Until::default() });
            row.push(cell);
            match stop {
                Stop::Amp => {}
                Stop::Row => rows.push(std::mem::take(&mut row)),
                Stop::EndEnv => {
                    self.next();
                    let _ = self.raw_arg();
                    break;
                }
                _ => break,
            }
        }
        // A last `\\` leaves an empty row.
        if !(row.len() == 1 && row.first().is_some_and(Vec::is_empty)) || rows.is_empty() {
            rows.push(row);
        }
        let array = Node::Array { env, aligns, rows };
        if known { array } else { Node::Group(vec![Node::Error(format!("\\begin{{{name}}}")), array]) }
    }

    fn command(&mut self, name: &'a str) -> Node {
        let sym = |s: &str, class: Class| Node::Sym(s.to_string(), class);
        match name {
            "," | "thinspace" => return Node::Space(3.0 / 18.0),
            ":" | ">" | "medspace" => return Node::Space(4.0 / 18.0),
            ";" | "thickspace" => return Node::Space(5.0 / 18.0),
            "!" | "negthinspace" => return Node::Space(-3.0 / 18.0),
            " " => return Node::Space(0.25),
            "quad" => return Node::Space(1.0),
            "qquad" => return Node::Space(2.0),
            "enspace" => return Node::Space(0.5),
            "hspace" | "hspace*" | "kern" | "mkern" | "mskip" | "hskip" => {
                let raw = if self.rest().trim_start().starts_with('{') { self.raw_arg() } else { String::new() };
                return Node::Space(length(&raw));
            }
            "\\" | "hline" | "hdashline" | "limits" | "nolimits" | "displaylimits" | "nonumber" | "notag" | "label"
            | "relax" | "strut" => {
                if name == "label" {
                    let _ = self.raw_arg();
                }
                return Node::Space(0.0);
            }
            "displaystyle" => return Node::SetStyle(Style::D),
            "textstyle" => return Node::SetStyle(Style::T),
            "scriptstyle" => return Node::SetStyle(Style::S),
            "scriptscriptstyle" => return Node::SetStyle(Style::SS),
            "rm" | "mathrm" | "textrm" | "textnormal" | "text" | "mbox" | "textup" | "operatorname"
            | "operatorname*" | "it" | "mathit" | "textit" | "bf" | "mathbf" | "textbf" | "cal" | "mathcal"
            | "mathscr" | "mathbb" | "Bbb" | "mathfrak" | "frak" | "mathsf" | "textsf" | "sf" | "mathtt" | "texttt"
            | "tt" | "boldsymbol" | "bm" | "mathbfit" | "mathnormal" => return self.font_command(name),
            _ => {}
        }
        if let Some((_, c)) = GREEK.iter().find(|(n, _)| *n == name) {
            let up = c.is_uppercase() && !name.starts_with("var");
            let font = if up && self.font == Font::Normal { Font::Roman } else { self.font };
            let font = if name.starts_with("var") && c.is_uppercase() { Font::Italic } else { font };
            return Node::Sym(styled(*c, font).to_string(), Ord);
        }
        if let Some((_, t, class)) = SYMBOLS.iter().find(|(n, _, _)| *n == name) {
            return Node::Sym((*t).to_string(), *class);
        }
        if let Some((_, t, integral)) = BIG_OPS.iter().find(|(n, _, _)| *n == name) {
            let limits = if *integral { Limits::Never } else { Limits::Auto };
            return Node::Op { text: (*t).to_string(), limits, big: true, integral: *integral };
        }
        if let Some((_, limits)) = FUNCTIONS.iter().find(|(n, _)| *n == name) {
            let limits = if *limits { Limits::Auto } else { Limits::Never };
            let text = match name {
                "liminf" => "lim inf",
                "limsup" => "lim sup",
                "argmax" => "arg max",
                "argmin" => "arg min",
                n => n,
            };
            return Node::Op { text: text.to_string(), limits, big: false, integral: false };
        }
        if let Some((_, kind)) = ACCENTS.iter().find(|(n, _)| *n == name) {
            let body = self.arg();
            return Node::Accent { kind: *kind, body: Box::new(body) };
        }
        match name {
            "frac" | "dfrac" | "tfrac" | "cfrac" | "binom" | "dbinom" | "tbinom" => {
                let num = self.arg();
                let den = self.arg();
                let style = match name {
                    "dfrac" | "cfrac" | "dbinom" => Some(Style::D),
                    "tfrac" | "tbinom" => Some(Style::T),
                    _ => None,
                };
                let binom = name.ends_with("binom");
                Node::Frac {
                    num: Box::new(num),
                    den: Box::new(den),
                    bar: !binom,
                    style,
                    delims: binom.then_some(('(', ')')),
                }
            }
            "sqrt" => {
                let index = self.optional_arg().map(|s| Box::new(self.sub_parse(&s)));
                let body = self.arg();
                Node::Sqrt { index, body: Box::new(body) }
            }
            "left" => {
                let left = self.delim();
                if !self.enter() {
                    self.leave();
                    return Node::Group(Vec::new());
                }
                let (body, stop) = self.list(Until { right: true, ..Until::default() });
                self.leave();
                let right = if stop == Stop::Right { self.delim() } else { None };
                Node::Fenced { left, right, body }
            }
            "middle" => Node::Middle(self.delim()),
            "big" | "bigl" | "bigr" | "bigm" | "Big" | "Bigl" | "Bigr" | "Bigm" | "bigg" | "biggl" | "biggr"
            | "biggm" | "Bigg" | "Biggl" | "Biggr" | "Biggm" => {
                let size = match name.trim_end_matches(['l', 'r', 'm']) {
                    "big" => 1.2,
                    "Big" => 1.8,
                    "bigg" => 2.4,
                    _ => 3.0,
                };
                let class = match name.chars().last() {
                    Some('l') => Open,
                    Some('r') => Close,
                    Some('m') => Rel,
                    _ => Ord,
                };
                Node::Big { delim: self.delim(), size, class }
            }
            "overset" | "underset" | "stackrel" => {
                let script = self.arg();
                let base = self.arg();
                let (over, under) = if name == "underset" { (None, Some(script)) } else { (Some(script), None) };
                let class = if name == "stackrel" { Rel } else { Ord };
                Node::Stack { base: Box::new(base), over: over.map(Box::new), under: under.map(Box::new), class }
            }
            "not" => match self.atom() {
                Node::Sym(s, _) => {
                    let negated = match s.as_str() {
                        "=" => "≠",
                        "∈" => "∉",
                        "<" => "≮",
                        ">" => "≯",
                        "≤" => "≰",
                        "≥" => "≱",
                        "⊂" => "⊄",
                        "⊃" => "⊅",
                        "⊆" => "⊈",
                        "⊇" => "⊉",
                        "∼" => "≁",
                        "≡" => "≢",
                        "≈" => "≉",
                        "≅" => "≇",
                        "∣" => "∤",
                        "∥" => "∦",
                        _ => "",
                    };
                    if negated.is_empty() { Node::Sym(format!("{s}\u{338}"), Rel) } else { sym(negated, Rel) }
                }
                other => other,
            },
            "begin" => {
                if !self.enter() {
                    self.leave();
                    return Node::Group(Vec::new());
                }
                let n = self.environment();
                self.leave();
                n
            }
            "end" => {
                let env = self.raw_arg();
                Node::Error(format!("\\end{{{env}}}"))
            }
            "color" => {
                let _ = self.raw_arg();
                Node::Space(0.0)
            }
            "textcolor" | "colorbox" => {
                let _ = self.raw_arg();
                self.arg()
            }
            "boxed" | "mathop" | "mathord" | "mathbin" | "mathrel" | "mathopen" | "mathclose" | "mathpunct"
            | "mathinner" | "displaylines" | "smash" | "mathstrut" | "underset*" => self.arg(),
            "pmod" => {
                let a = self.arg();
                Node::Group(vec![
                    Node::Space(0.5),
                    sym("(", Open),
                    Node::Op { text: "mod".into(), limits: Limits::Never, big: false, integral: false },
                    Node::Space(1.0 / 3.0),
                    a,
                    sym(")", Close),
                ])
            }
            "bmod" | "mod" => Node::Group(vec![Node::Space(0.2), sym("mod", Bin), Node::Space(0.2)]),
            "tag" | "tag*" => {
                let raw = self.raw_arg();
                let t = if name == "tag" { format!("({raw})") } else { raw };
                Node::Group(vec![Node::Space(2.0), Node::Text(t)])
            }
            _ => Node::Error(format!("\\{name}")),
        }
    }

    fn font_command(&mut self, name: &str) -> Node {
        let font = match name {
            "rm" | "mathrm" | "textrm" | "textnormal" | "text" | "mbox" | "textup" | "operatorname"
            | "operatorname*" => Font::Roman,
            "it" | "mathit" | "textit" => Font::Italic,
            "bf" | "mathbf" | "textbf" => Font::Bold,
            "boldsymbol" | "bm" | "mathbfit" => Font::BoldItalic,
            "cal" | "mathcal" | "mathscr" => Font::Script,
            "mathbb" | "Bbb" => Font::Double,
            "mathfrak" | "frak" => Font::Fraktur,
            "mathsf" | "textsf" | "sf" => Font::Sans,
            "mathtt" | "texttt" | "tt" => Font::Mono,
            _ => Font::Normal,
        };
        match name {
            // Switches: the rest of the group.
            "rm" | "it" | "bf" | "cal" | "sf" | "tt" | "frak" => {
                self.font = font;
                Node::Space(0.0)
            }
            "text" | "textrm" | "textnormal" | "mbox" | "textup" | "textit" | "textbf" | "textsf" | "texttt" => {
                self.text(font)
            }
            "operatorname" | "operatorname*" => {
                let raw = self.raw_arg();
                let text: String = raw.chars().filter(|c| !matches!(c, '{' | '}' | '\\')).collect();
                let limits = if name.ends_with('*') { Limits::Auto } else { Limits::Never };
                Node::Op { text, limits, big: false, integral: false }
            }
            _ => self.with_font(font),
        }
    }
}

/// A TeX length (`1em`, `3mu`, `5pt`, `0.5ex`) in em.
fn length(raw: &str) -> f32 {
    let t = raw.trim();
    let split = t.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(t.len());
    let (num, unit) = (t.get(..split).unwrap_or(""), t.get(split..).unwrap_or("").trim());
    let v: f32 = num.parse().unwrap_or(0.0);
    let em = match unit {
        "em" => v,
        "ex" => v * 0.45,
        "mu" => v / 18.0,
        "pt" => v / 10.0,
        "px" => v / 16.0,
        _ => 0.0,
    };
    if em.is_finite() { em.clamp(-2.0, 10.0) } else { 0.0 }
}

/// Parse TeX: its nodes, and whether it was too deep or too big to lay out.
fn parse(tex: &str) -> (Vec<Node>, bool) {
    let mut p = Parser::new(tex, 0, Font::Normal);
    let (nodes, _) = p.list(Until::default());
    (nodes, p.failed)
}

// ---------------------------------------------------------------------------------------------
// Metrics

/// The math font's face, parsed once.
fn face() -> Option<&'static ttf_parser::Face<'static>> {
    static FACE: std::sync::OnceLock<Option<ttf_parser::Face<'static>>> = std::sync::OnceLock::new();
    FACE.get_or_init(|| ttf_parser::Face::parse(FONT, 0).ok()).as_ref()
}

/// A character's advance, top and bottom (above the baseline, in em; bottom is negative below).
fn metrics(c: char) -> (f32, f32, f32) {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CACHE: std::sync::OnceLock<Mutex<HashMap<char, (f32, f32, f32)>>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(m) = cache.lock()
        && let Some(v) = m.get(&c)
    {
        return *v;
    }
    let v = match face() {
        Some(f) => {
            let em = f32::from(f.units_per_em().max(1));
            match f.glyph_index(c) {
                Some(g) => {
                    let adv = f32::from(f.glyph_hor_advance(g).unwrap_or(0)) / em;
                    let (top, bottom) = f
                        .glyph_bounding_box(g)
                        .map_or((0.0, 0.0), |b| (f32::from(b.y_max) / em, f32::from(b.y_min) / em));
                    (adv, top, bottom)
                }
                None if c.is_whitespace() => (0.25, 0.0, 0.0),
                None => (0.5, 0.7, 0.0),
            }
        }
        None => (0.5, 0.7, 0.0),
    };
    if let Ok(mut m) = cache.lock()
        && m.len() < 4096
    {
        m.insert(c, v);
    }
    v
}

// ---------------------------------------------------------------------------------------------
// Layout

const AXIS: f32 = 0.25;
const RULE: f32 = 0.055;
const XH: f32 = 0.45;

#[derive(Default)]
struct Ctx {
    items: usize,
    overflow: bool,
    error: bool,
}

impl Ctx {
    fn take(&mut self, n: usize) -> bool {
        self.items = self.items.saturating_add(n);
        if self.items > MAX_ITEMS {
            self.overflow = true;
        }
        !self.overflow
    }
}

#[derive(Clone, Debug, Default)]
struct Bx {
    w: f32,
    h: f32,
    d: f32,
    items: Vec<Item>,
}

impl Bx {
    fn empty(w: f32) -> Bx {
        Bx { w, ..Bx::default() }
    }

    /// Put `b` with its origin at `(dx, dy)` (y down).
    fn place(&mut self, b: Bx, dx: f32, dy: f32) {
        self.h = self.h.max(b.h - dy);
        self.d = self.d.max(b.d + dy);
        for mut it in b.items {
            it.shift(dx, dy);
            self.items.push(it);
        }
    }

    /// Append `b` on the right, its baseline `dy` lower.
    fn push(&mut self, b: Bx, dy: f32) {
        let (x, w) = (self.w, b.w);
        self.place(b, x, dy);
        self.w += w;
    }

    fn rule(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.h = self.h.max(-y);
        self.d = self.d.max(y + h);
        self.items.push(Item::Rule { x, y, w, h });
    }

    fn path(&mut self, points: Vec<(f32, f32)>, width: f32) {
        for p in &points {
            self.h = self.h.max(-p.1 + width / 2.0);
            self.d = self.d.max(p.1 + width / 2.0);
        }
        self.items.push(Item::Path { points, width });
    }
}

fn glyph(text: &str, size: f32, error: bool, ctx: &mut Ctx) -> Bx {
    if text.is_empty() || !ctx.take(1) {
        return Bx::default();
    }
    let (mut w, mut top, mut bottom) = (0.0f32, 0.0f32, 0.0f32);
    for c in text.chars() {
        let (a, t, b) = metrics(c);
        w += a;
        top = top.max(t);
        bottom = bottom.min(b);
    }
    Bx {
        w: w * size,
        h: top * size,
        d: -bottom * size,
        items: vec![Item::Glyph { x: 0.0, y: 0.0, size, text: text.to_string(), error }],
    }
}

/// TeX's spacing between atoms, in mu (negative: only in display and text styles).
const SPACING: [[i8; 8]; 8] = [
    [0, 1, -2, -3, 0, 0, 0, -1],
    [1, 1, 0, -3, 0, 0, 0, -1],
    [-2, -2, 0, 0, -2, 0, 0, -2],
    [-3, -3, 0, 0, -3, 0, 0, -3],
    [0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, -2, -3, 0, 0, 0, -1],
    [-1, -1, 0, -1, -1, -1, -1, -1],
    [-1, 1, -2, -3, -1, 0, -1, -1],
];

fn gap(l: Class, r: Class, style: Style) -> f32 {
    let code = SPACING.get(l.index()).and_then(|row| row.get(r.index())).copied().unwrap_or(0);
    if code < 0 && style.tight() {
        return 0.0;
    }
    let mu = match code.unsigned_abs() {
        1 => 3.0,
        2 => 4.0,
        3 => 5.0,
        _ => 0.0,
    };
    mu / 18.0 * style.size()
}

fn class_of(n: &Node) -> Option<Class> {
    Some(match n {
        Node::Sym(_, c) => *c,
        Node::Op { .. } => Class::Op,
        Node::Scripts { base, .. } => class_of(base).unwrap_or(Ord),
        Node::Frac { .. } | Node::Fenced { .. } => Inner,
        Node::Big { class, .. } | Node::Stack { class, .. } => *class,
        Node::Space(_) | Node::SetStyle(_) => return None,
        _ => Ord,
    })
}

enum Entry {
    Atom(Class, Bx),
    Space(f32),
    Middle(Option<char>, Style),
}

/// Lay out a list of nodes side by side, with TeX's spacing. `lead`: the class before the
/// first node (an `aligned` cell after `&` behaves as if something preceded it).
fn layout_list(nodes: &[Node], style: Style, ctx: &mut Ctx, lead: Option<Class>) -> Bx {
    let mut style = style;
    let mut entries: Vec<(Entry, Style)> = Vec::with_capacity(nodes.len());
    for n in nodes {
        if ctx.overflow {
            break;
        }
        match n {
            Node::SetStyle(s) => style = *s,
            Node::Middle(d) => entries.push((Entry::Middle(*d, style), style)),
            Node::Space(w) => entries.push((Entry::Space(w * style.size()), style)),
            _ => {
                let class = class_of(n).unwrap_or(Ord);
                entries.push((Entry::Atom(class, layout_node(n, style, ctx)), style));
            }
        }
    }
    // A binary operator with nothing to operate on is ordinary (`-x`, `(+`, `a+=`).
    let mut prev: Option<Class> = lead;
    let mut last_atom: Option<usize> = None;
    for k in 0..entries.len() {
        let Some((Entry::Atom(class, _), _)) = entries.get(k) else { continue };
        let mut c = *class;
        if c == Bin && matches!(prev, None | Some(Bin | Class::Op | Rel | Open | Punct)) {
            c = Ord;
        }
        if matches!(c, Rel | Close | Punct)
            && let Some(j) = last_atom
            && let Some((Entry::Atom(pc, _), _)) = entries.get_mut(j)
            && *pc == Bin
        {
            *pc = Ord;
        }
        if let Some((Entry::Atom(class, _), _)) = entries.get_mut(k) {
            *class = c;
        }
        prev = Some(c);
        last_atom = Some(k);
    }
    if let Some(j) = last_atom
        && let Some((Entry::Atom(pc, _), _)) = entries.get_mut(j)
        && *pc == Bin
    {
        *pc = Ord;
    }
    // `\middle` is as tall as the rest.
    let (mut h, mut d) = (0.0f32, 0.0f32);
    for (e, _) in &entries {
        if let Entry::Atom(_, b) = e {
            h = h.max(b.h);
            d = d.max(b.d);
        }
    }
    let mut out = Bx::default();
    let mut prev: Option<Class> = lead;
    for (e, st) in entries {
        match e {
            Entry::Space(w) => out.w += w,
            Entry::Atom(class, b) => {
                if let Some(p) = prev {
                    out.w += gap(p, class, st);
                }
                out.push(b, 0.0);
                prev = Some(class);
            }
            Entry::Middle(delim, st) => {
                let b = delimiter(delim, fence_height(h, d, st), st, ctx);
                if prev.is_some() {
                    out.w += gap(Rel, Ord, st) / 2.0;
                }
                out.push(b, 0.0);
                out.w += gap(Rel, Ord, st) / 2.0;
                prev = None;
            }
        }
    }
    out
}

/// The height of delimiters around content `h` above and `d` below the baseline (TeX's rule:
/// 90% of the content, at most 0.5em short).
fn fence_height(h: f32, d: f32, style: Style) -> f32 {
    let a = AXIS * style.size();
    let delta = (h - a).max(d + a).max(0.0);
    (2.0 * delta * 0.901).max(2.0 * delta - 0.5 * style.size())
}

fn has_limits(base: &Node, style: Style) -> bool {
    match base {
        Node::Op { limits, .. } => *limits == Limits::Always || (*limits == Limits::Auto && style == Style::D),
        Node::Accent { kind: Accent::OverBrace | Accent::UnderBrace, .. } => true,
        _ => false,
    }
}

fn is_char(n: &Node) -> bool {
    match n {
        Node::Sym(s, _) => s.chars().count() == 1,
        _ => false,
    }
}

fn layout_node(n: &Node, style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    match n {
        Node::Sym(t, _) => glyph(t, s, false, ctx),
        Node::Text(t) => glyph(t, s, false, ctx),
        Node::Error(t) => {
            ctx.error = true;
            glyph(t, s, true, ctx)
        }
        Node::Op { text, big, integral, .. } => {
            let scale = match (*big, style, *integral) {
                (true, Style::D, true) => 1.6,
                (true, Style::D, false) => 1.4,
                _ => 1.0,
            };
            let g = glyph(text, s * scale, false, ctx);
            if !*big {
                return g;
            }
            // Centred on the math axis.
            let shift = (g.h - g.d) / 2.0 - AXIS * s;
            let mut b = Bx::empty(g.w);
            b.place(g, 0.0, shift);
            b
        }
        Node::Group(list) => layout_list(list, style, ctx, None),
        Node::Space(w) => Bx::empty(w * s),
        Node::SetStyle(_) | Node::Middle(_) => Bx::default(),
        Node::Scripts { base, sup, sub } => scripts(base, sup.as_deref(), sub.as_deref(), style, ctx),
        Node::Frac { num, den, bar, style: fs, delims } => {
            let b = fraction(num, den, *bar, fs.unwrap_or(style), ctx);
            match delims {
                Some((l, r)) => fenced(Some(*l), Some(*r), b, style, ctx),
                None => b,
            }
        }
        Node::Sqrt { index, body } => radical(index.as_deref(), body, style, ctx),
        Node::Fenced { left, right, body } => {
            let inner = layout_list(body, style, ctx, None);
            fenced(*left, *right, inner, style, ctx)
        }
        Node::Big { delim, size, .. } => delimiter(*delim, size * s, style, ctx),
        Node::Accent { kind, body } => accent(*kind, body, style, ctx),
        Node::Stack { base, over, under, .. } => {
            let b = layout_node(base, style, ctx);
            let o = over.as_ref().map(|o| layout_node(o, style.script(), ctx));
            let u = under.as_ref().map(|u| layout_node(u, style.script(), ctx));
            limits(b, o, u, style)
        }
        Node::Array { env, aligns, rows } => array(*env, aligns, rows, style, ctx),
    }
}

/// Scripts above and below (`\sum` in display style, `\lim`, `\overbrace`).
fn limits(b: Bx, over: Option<Bx>, under: Option<Bx>, style: Style) -> Bx {
    let s = style.size();
    let w = b.w.max(over.as_ref().map_or(0.0, |o| o.w)).max(under.as_ref().map_or(0.0, |u| u.w));
    let mut out = Bx::empty(w);
    let (bh, bd, bw) = (b.h, b.d, b.w);
    out.place(b, (w - bw) / 2.0, 0.0);
    if let Some(o) = over {
        let up = bh + (0.111 * s).max(0.2 * s - o.d) + o.d;
        let ow = o.w;
        out.place(o, (w - ow) / 2.0, -up);
        out.h += 0.1 * s;
    }
    if let Some(u) = under {
        let down = bd + (0.167 * s).max(0.6 * s - u.h) + u.h;
        let uw = u.w;
        out.place(u, (w - uw) / 2.0, down);
        out.d += 0.1 * s;
    }
    out
}

fn scripts(base: &Node, sup: Option<&Node>, sub: Option<&Node>, style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    let b = layout_node(base, style, ctx);
    let ss = style.script();
    let x = sup.map(|n| layout_node(n, ss, ctx));
    let y = sub.map(|n| layout_node(n, ss, ctx));
    if has_limits(base, style) {
        let (over, under) = match base {
            Node::Accent { kind: Accent::UnderBrace, .. } => (None, y.or(x)),
            Node::Accent { kind: Accent::OverBrace, .. } => (x.or(y), None),
            _ => (x, y),
        };
        return limits(b, over, under, style);
    }
    let single = is_char(base);
    let mut u = if single { 0.0 } else { b.h - 0.386 * ss.size() };
    let mut v = if single { 0.0 } else { b.d + 0.05 * ss.size() };
    let integral = matches!(base, Node::Op { integral: true, .. });
    let bw = b.w;
    let mut out = b;
    let sup_x = bw;
    let sub_x = if integral && style == Style::D { (bw - 0.4 * s).max(bw * 0.5) } else { bw };
    match (x, y) {
        (Some(x), None) => {
            u = u.max(if style == Style::D { 0.413 } else { 0.363 } * s).max(x.d + XH * s / 4.0);
            let xw = x.w;
            out.place(x, sup_x, -u);
            out.w = (sup_x + xw).max(bw);
        }
        (None, Some(y)) => {
            v = v.max(0.15 * s).max(y.h - 0.8 * XH * s);
            let yw = y.w;
            out.place(y, sub_x, v);
            out.w = (sub_x + yw).max(bw);
        }
        (Some(x), Some(y)) => {
            u = u.max(if style == Style::D { 0.413 } else { 0.363 } * s).max(x.d + XH * s / 4.0);
            v = v.max(0.247 * s);
            let gap = (u - x.d) - (y.h - v);
            let min = 4.0 * RULE * s;
            if gap < min {
                v += min - gap;
                let psi = 0.8 * XH * s - (u - x.d);
                if psi > 0.0 {
                    u += psi;
                    v -= psi;
                }
            }
            let (xw, yw) = (x.w, y.w);
            out.place(x, sup_x, -u);
            out.place(y, sub_x, v);
            out.w = (sup_x + xw).max(sub_x + yw).max(bw);
        }
        (None, None) => {}
    }
    out.w += 0.05 * s;
    out
}

fn fraction(num: &Node, den: &Node, bar: bool, style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    let n = layout_node(num, style.frac(), ctx);
    let d = layout_node(den, style.frac(), ctx);
    let display = style == Style::D;
    let t = RULE * s;
    let a = AXIS * s;
    let (mut u, mut v);
    if bar {
        u = if display { 0.677 } else { 0.394 } * s;
        v = if display { 0.686 } else { 0.345 } * s;
        let clr = if display { 3.0 * t } else { t };
        let above = (u - n.d) - (a + t / 2.0);
        if above < clr {
            u += clr - above;
        }
        let below = (a - t / 2.0) - (d.h - v);
        if below < clr {
            v += clr - below;
        }
    } else {
        u = if display { 0.677 } else { 0.444 } * s;
        v = if display { 0.686 } else { 0.345 } * s;
        let clr = if display { 7.0 * t } else { 3.0 * t };
        let phi = (u - n.d) - (d.h - v);
        if phi < clr {
            u += (clr - phi) / 2.0;
            v += (clr - phi) / 2.0;
        }
    }
    let pad = 0.12 * s;
    let inner = n.w.max(d.w);
    let mut out = Bx::empty(inner + 2.0 * pad);
    let (nw, dw) = (n.w, d.w);
    out.place(n, pad + (inner - nw) / 2.0, -u);
    out.place(d, pad + (inner - dw) / 2.0, v);
    if bar && ctx.take(1) {
        out.rule(pad * 0.5, -(a + t / 2.0), inner + pad, t);
    }
    out
}

fn radical(index: Option<&Node>, body: &Node, style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    let b = layout_node(body, style, ctx);
    let t = RULE * s;
    let clr = if style == Style::D { t + XH * s / 4.0 } else { t * 1.25 };
    let top = -(b.h + clr + t / 2.0);
    let bot = b.d + 0.08 * s;
    let tall = bot - top;
    let sw = (0.5 + 0.06 * (tall / s - 1.0).clamp(0.0, 4.0)) * s;
    // Room on the left for an index.
    let ix = index.map(|n| layout_node(n, Style::SS, ctx));
    let lead = ix.as_ref().map_or(0.0, |i| (i.w - 0.5 * sw + 0.05 * s).max(0.0));
    let mut out = Bx::default();
    if let Some(i) = ix {
        let raise = bot - 0.62 * tall;
        let iw = i.w;
        out.place(i, (lead + 0.5 * sw - iw).max(0.0), raise);
    }
    let x0 = lead;
    let y_hook = bot - 0.42 * tall;
    let p0 = (x0 + 0.02 * sw, y_hook + 0.04 * s);
    let p1 = (x0 + 0.2 * sw, y_hook - 0.04 * s);
    let p2 = (x0 + 0.5 * sw, bot);
    let p3 = (x0 + sw, top);
    let p4 = (x0 + sw + b.w + 0.1 * s, top);
    if ctx.take(3) {
        out.path(vec![p0, p1], t);
        out.path(vec![p1, p2], t * 1.9);
        out.path(vec![p2, p3, p4], t);
    }
    let bw = b.w;
    out.place(b, x0 + sw + 0.05 * s, 0.0);
    out.w = x0 + sw + bw + 0.1 * s + 0.05 * s;
    out.h = out.h.max(-top + t);
    out
}

fn fenced(left: Option<char>, right: Option<char>, inner: Bx, style: Style, ctx: &mut Ctx) -> Bx {
    let h = fence_height(inner.h, inner.d, style);
    let mut out = Bx::default();
    out.push(delimiter(left, h, style, ctx), 0.0);
    out.push(inner, 0.0);
    out.push(delimiter(right, h, style, ctx), 0.0);
    out
}

/// A delimiter `h` tall, centred on the axis: its glyph when that is tall enough, else drawn.
fn delimiter(c: Option<char>, h: f32, style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    let a = AXIS * s;
    let Some(c) = c else { return Bx::empty(0.12 * s) };
    let mut buf = [0u8; 4];
    let text: &str = c.encode_utf8(&mut buf);
    let g = glyph(text, s, false, ctx);
    let natural = g.h + g.d;
    let centre = |g: Bx| {
        let shift = (g.h - g.d) / 2.0 - a;
        let mut b = Bx::empty(g.w);
        b.place(g, 0.0, shift);
        b
    };
    if h <= natural * 1.05 || natural <= 0.0 {
        return centre(g);
    }
    let rel = h / s;
    let (w, strokes): (f32, Vec<Vec<(f32, f32)>>) = match c {
        '(' | ')' => {
            let pts = (0..=16)
                .map(|k| {
                    let t = k as f32 / 16.0;
                    let x = (1.0 - t) * (1.0 - t) * 0.85 + 2.0 * t * (1.0 - t) * -0.65 + t * t * 0.85;
                    (x, t)
                })
                .collect();
            ((0.3 + 0.05 * rel).min(0.6), vec![pts])
        }
        '[' | ']' => (0.35, vec![vec![(0.9, 0.0), (0.25, 0.0), (0.25, 1.0), (0.9, 1.0)]]),
        '{' | '}' => {
            let upper = [(0.9, 0.0), (0.68, 0.02), (0.55, 0.08), (0.5, 0.16), (0.5, 0.38), (0.44, 0.46), (0.12, 0.5)];
            let mut pts: Vec<(f32, f32)> = upper.to_vec();
            pts.extend(upper.iter().rev().skip(1).map(|(u, v)| (*u, 1.0 - v)));
            ((0.4 + 0.04 * rel).min(0.7), vec![pts])
        }
        '|' => (0.25, vec![vec![(0.5, 0.0), (0.5, 1.0)]]),
        '‖' => (0.4, vec![vec![(0.3, 0.0), (0.3, 1.0)], vec![(0.7, 0.0), (0.7, 1.0)]]),
        '⟨' | '⟩' => ((0.3 + 0.06 * rel).min(0.7), vec![vec![(0.85, 0.0), (0.15, 0.5), (0.85, 1.0)]]),
        '⌊' | '⌋' => (0.4, vec![vec![(0.25, 0.0), (0.25, 1.0), (0.9, 1.0)]]),
        '⌈' | '⌉' => (0.4, vec![vec![(0.9, 0.0), (0.25, 0.0), (0.25, 1.0)]]),
        '/' => ((0.25 * rel).clamp(0.4, 1.2), vec![vec![(0.85, 0.0), (0.15, 1.0)]]),
        '\\' => ((0.25 * rel).clamp(0.4, 1.2), vec![vec![(0.15, 0.0), (0.85, 1.0)]]),
        _ => {
            // Another glyph: scaled whole.
            let scale = (h / natural).min(8.0);
            return centre(glyph(text, s * scale, false, ctx));
        }
    };
    let mirror = matches!(c, ')' | ']' | '}' | '⟩' | '⌋' | '⌉');
    let w = w * s;
    let width = (0.055 + 0.006 * rel).min(0.09) * s;
    let top = -a - h / 2.0;
    let margin = 0.05 * s;
    let mut out = Bx::empty(w);
    out.h = out.h.max(-top);
    out.d = out.d.max(top + h);
    if !ctx.take(strokes.len()) {
        return out;
    }
    for st in strokes {
        let pts = st
            .into_iter()
            .map(|(u, v)| {
                let u = if mirror { 1.0 - u } else { u };
                (margin + u * (w - 2.0 * margin), top + v * h)
            })
            .collect();
        out.path(pts, width);
    }
    out
}

fn accent(kind: Accent, body: &Node, style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    let b = layout_node(body, style, ctx);
    let t = RULE * s;
    let skew = if is_char(body) { 0.05 * s } else { 0.0 };
    let (bw, bh, bd) = (b.w, b.h, b.d);
    let mut out = Bx::empty(bw);
    out.place(b, 0.0, 0.0);
    match kind {
        Accent::Glyph(c) => {
            let mut buf = [0u8; 4];
            let a = glyph(c.encode_utf8(&mut buf), s, false, ctx);
            let up = (bh - XH * s).max(0.0);
            let aw = a.w;
            out.place(a, (bw - aw) / 2.0 + skew, -up);
        }
        Accent::Wide(c) if bw > 0.7 * s && ctx.take(1) => {
            let y0 = -(bh + 0.08 * s);
            let hgt = 0.18 * s;
            let pts = if c == '^' {
                vec![(0.0, y0), (bw / 2.0, y0 - hgt), (bw, y0)]
            } else {
                (0..=16)
                    .map(|k| {
                        let f = k as f32 / 16.0;
                        (f * bw, y0 - hgt / 2.0 - (f * std::f32::consts::TAU).sin() * hgt / 2.5)
                    })
                    .collect()
            };
            out.path(pts, t);
        }
        Accent::Wide(c) => {
            let mut buf = [0u8; 4];
            let ch = if c == '^' { 'ˆ' } else { '˜' };
            let a = glyph(ch.encode_utf8(&mut buf), s, false, ctx);
            let up = (bh - XH * s).max(0.0);
            let aw = a.w;
            out.place(a, (bw - aw) / 2.0 + skew, -up);
        }
        Accent::Bar => {
            let w = (bw * 0.8).max(0.3 * s);
            if ctx.take(1) {
                out.rule((bw - w) / 2.0 + skew, -(bh.max(XH * s) + 0.1 * s + t), w, t);
            }
        }
        Accent::Over => {
            if ctx.take(1) {
                out.rule(0.0, -(bh + 3.0 * t + t), bw, t);
                out.h += t;
            }
        }
        Accent::Under => {
            if ctx.take(1) {
                out.rule(0.0, bd + 2.0 * t, bw, t);
                out.d += t;
            }
        }
        Accent::Arrow => {
            let w = if is_char(body) { (0.5 * s).max(bw) } else { bw };
            let x0 = (bw - w) / 2.0 + skew;
            let y = -(bh.max(XH * s) + 0.15 * s);
            let head = 0.12 * s;
            if ctx.take(2) {
                out.path(vec![(x0, y), (x0 + w, y)], t * 0.9);
                out.path(vec![(x0 + w - head, y - head * 0.7), (x0 + w, y), (x0 + w - head, y + head * 0.7)], t * 0.9);
            }
        }
        Accent::OverBrace | Accent::UnderBrace => {
            let over = kind == Accent::OverBrace;
            let hgt = 0.2 * s;
            let half = [(0.0, 0.0), (0.02, 0.55), (0.08, 0.7), (0.42, 0.7), (0.48, 0.85), (0.5, 1.0)];
            let mut pts: Vec<(f32, f32)> = half.to_vec();
            pts.extend(half.iter().rev().skip(1).map(|(u, v)| (1.0 - u, *v)));
            let (base, dir) = if over { (-(bh + 0.1 * s), -1.0) } else { (bd + 0.1 * s, 1.0) };
            if ctx.take(1) {
                out.path(pts.into_iter().map(|(u, v)| (u * bw, base + dir * v * hgt)).collect(), t);
            }
        }
    }
    out
}

fn array(env: Env, aligns: &[Align], rows: &[Vec<Vec<Node>>], style: Style, ctx: &mut Ctx) -> Bx {
    let s = style.size();
    let cell_style = match env {
        Env::Aligned | Env::Gathered => Style::D,
        Env::Small => style.script(),
        _ => {
            if style.tight() {
                style
            } else {
                Style::T
            }
        }
    };
    let cs = cell_style.size();
    let ncols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut grid: Vec<Vec<Bx>> = Vec::with_capacity(rows.len());
    for row in rows {
        let mut out = Vec::with_capacity(row.len());
        for (j, cell) in row.iter().enumerate() {
            let lead = (env == Env::Aligned && j % 2 == 1).then_some(Ord);
            out.push(layout_list(cell, cell_style, ctx, lead));
        }
        grid.push(out);
    }
    let mut widths = vec![0.0f32; ncols];
    for row in &grid {
        for (j, b) in row.iter().enumerate() {
            if let Some(w) = widths.get_mut(j) {
                *w = w.max(b.w);
            }
        }
    }
    let align = |j: usize| match env {
        Env::Cases => Align::Left,
        Env::Aligned => {
            if j.is_multiple_of(2) {
                Align::Right
            } else {
                Align::Left
            }
        }
        Env::Array => aligns.get(j).copied().unwrap_or(Align::Center),
        _ => Align::Center,
    };
    let colgap = |j: usize| match env {
        Env::Aligned if j.is_multiple_of(2) => 0.0,
        Env::Small => 0.5 * s,
        _ => 1.0 * s,
    };
    let rowgap = match env {
        Env::Aligned | Env::Gathered => 0.3 * cs,
        _ => 0.15 * cs,
    };
    // Each row's height and depth (with a strut), then the rows from the top.
    let extent: Vec<(f32, f32)> =
        grid.iter().map(|row| row.iter().fold((0.75 * cs, 0.3 * cs), |(h, d), b| (h.max(b.h), d.max(b.d)))).collect();
    let total: f32 = extent.iter().map(|(h, d)| h + d).sum::<f32>() + rowgap * (extent.len().saturating_sub(1)) as f32;
    let a = AXIS * s;
    let top = -(a + total / 2.0);
    let mut out = Bx::default();
    let mut y = top;
    let mut xs = Vec::with_capacity(ncols);
    let mut x = 0.0f32;
    for (j, w) in widths.iter().enumerate() {
        xs.push(x);
        x += w + if j.saturating_add(1) < ncols { colgap(j) } else { 0.0 };
    }
    out.w = x;
    for (row, (h, d)) in grid.into_iter().zip(&extent) {
        let baseline = y + h;
        for (j, b) in row.into_iter().enumerate() {
            let cw = widths.get(j).copied().unwrap_or(0.0);
            let x0 = xs.get(j).copied().unwrap_or(0.0);
            let dx = match align(j) {
                Align::Left => 0.0,
                Align::Center => (cw - b.w) / 2.0,
                Align::Right => cw - b.w,
            };
            out.place(b, x0 + dx, baseline);
        }
        y = baseline + d + rowgap;
    }
    out.h = out.h.max(-top);
    out.d = out.d.max(top + total);
    let pad = 0.1 * s;
    let mut padded = Bx::empty(out.w + 2.0 * pad);
    let ow = out.w;
    padded.place(out, pad, 0.0);
    padded.w = ow + 2.0 * pad;
    let (l, r) = match env {
        Env::Matrix(l, r) => (l, r),
        Env::Cases => (Some('{'), None),
        _ => return padded,
    };
    if l.is_none() && r.is_none() {
        return padded;
    }
    let h = (total + 0.1 * s).max(fence_height(padded.h, padded.d, style));
    let mut fenced = Bx::default();
    fenced.push(delimiter(l, h, style, ctx), 0.0);
    fenced.push(padded, 0.0);
    fenced.push(delimiter(r, h, style, ctx), 0.0);
    fenced
}

/// The source shown in place of a formula Pyrite can't lay out.
fn error_layout(tex: &str) -> MathLayout {
    let shown: String = tex.chars().take(200).map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut ctx = Ctx::default();
    let b = glyph(shown.trim(), 1.0, true, &mut ctx);
    MathLayout { width: b.w, ascent: b.h, descent: b.d, items: b.items, error: true }
}

/// Lay out TeX, in display style (`$$`) or text style (`$`).
pub fn layout(tex: &str, display: bool) -> MathLayout {
    if tex.len() > MAX_SOURCE {
        return error_layout(tex);
    }
    let (nodes, failed) = parse(tex);
    if failed {
        return error_layout(tex);
    }
    let mut ctx = Ctx::default();
    let b = layout_list(&nodes, if display { Style::D } else { Style::T }, &mut ctx, None);
    if ctx.overflow {
        return error_layout(tex);
    }
    let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
    MathLayout { width: finite(b.w), ascent: finite(b.h), descent: finite(b.d), items: b.items, error: ctx.error }
}

// ---------------------------------------------------------------------------------------------
// Linear form

fn superscript(c: char) -> Option<char> {
    Some(match c {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '−' | '-' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'n' => 'ⁿ',
        'i' => 'ⁱ',
        '′' => '′',
        _ => return None,
    })
}

fn subscript(c: char) -> Option<char> {
    Some(match c {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '−' | '-' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'o' => 'ₒ',
        'x' => 'ₓ',
        'h' => 'ₕ',
        'k' => 'ₖ',
        'l' => 'ₗ',
        'm' => 'ₘ',
        'n' => 'ₙ',
        'p' => 'ₚ',
        's' => 'ₛ',
        't' => 'ₜ',
        'i' => 'ᵢ',
        'j' => 'ⱼ',
        'r' => 'ᵣ',
        'u' => 'ᵤ',
        'v' => 'ᵥ',
        _ => return None,
    })
}

/// `s` in parentheses unless it is one character or a number.
fn wrap(s: &str) -> String {
    let t = s.trim();
    if t.chars().count() <= 1 || t.chars().all(|c| c.is_ascii_digit() || c == '.') {
        t.to_string()
    } else {
        format!("({t})")
    }
}

fn script_text(s: &str, map: fn(char) -> Option<char>, mark: char) -> String {
    let t = s.trim();
    let mapped: Option<String> = t.chars().filter(|c| *c != ' ').map(map).collect();
    match mapped {
        Some(m) if !m.is_empty() => m,
        _ => format!("{mark}{}", wrap(t)),
    }
}

fn lin_list(nodes: &[Node], out: &mut String) {
    let mut prev: Option<Class> = None;
    for n in nodes {
        let class = class_of(n);
        match n {
            // A sign, not an operation: `-1`, `(+x)`.
            Node::Sym(t, Bin) if matches!(prev, None | Some(Bin | Class::Op | Rel | Open | Punct)) => out.push_str(t),
            _ => lin_node(n, out),
        }
        if let Some(c) = class {
            prev = Some(if c == Bin && matches!(prev, None | Some(Bin | Class::Op | Rel | Open | Punct)) {
                Ord
            } else {
                c
            });
        }
    }
}

fn lin_of(n: &Node) -> String {
    let mut s = String::new();
    lin_node(n, &mut s);
    s
}

fn lin_node(n: &Node, out: &mut String) {
    match n {
        Node::Sym(t, class) => {
            let t: String = t.chars().map(plain).collect();
            match class {
                Bin | Rel => {
                    out.push(' ');
                    out.push_str(&t);
                    out.push(' ');
                }
                Punct => {
                    out.push_str(&t);
                    out.push(' ');
                }
                _ => out.push_str(&t),
            }
        }
        Node::Op { text, big, .. } => {
            out.push_str(text);
            if !big {
                out.push(' ');
            }
        }
        Node::Group(list) => lin_list(list, out),
        Node::Scripts { base, sup, sub } => {
            out.push_str(lin_of(base).trim_end());
            if let Some(b) = sub {
                out.push_str(&script_text(&lin_of(b), subscript, '_'));
            }
            if let Some(p) = sup {
                out.push_str(&script_text(&lin_of(p), superscript, '^'));
            }
            if matches!(**base, Node::Op { .. }) {
                out.push(' ');
            }
        }
        Node::Frac { num, den, bar, .. } => {
            if *bar {
                out.push_str(&wrap(&lin_of(num)));
                out.push('/');
                out.push_str(&wrap(&lin_of(den)));
            } else {
                out.push_str(&format!("({} choose {})", lin_of(num).trim(), lin_of(den).trim()));
            }
        }
        Node::Sqrt { index, body } => {
            if let Some(i) = index {
                out.push_str(&script_text(&lin_of(i), superscript, '^'));
            }
            out.push('√');
            out.push_str(&wrap(&lin_of(body)));
        }
        Node::Fenced { left, right, body } => {
            if let Some(l) = left {
                out.push(*l);
            }
            lin_list(body, out);
            if let Some(r) = right {
                out.push(*r);
            }
        }
        Node::Middle(d) | Node::Big { delim: d, .. } => {
            if let Some(c) = d {
                out.push(*c);
            }
        }
        Node::Accent { kind, body } => {
            out.push_str(lin_of(body).trim());
            let mark = match kind {
                Accent::Glyph('ˆ') | Accent::Wide('^') => Some('\u{302}'),
                Accent::Glyph('˜') | Accent::Wide(_) => Some('\u{303}'),
                Accent::Glyph('ˇ') => Some('\u{30c}'),
                Accent::Glyph('´') => Some('\u{301}'),
                Accent::Glyph('`') => Some('\u{300}'),
                Accent::Glyph('˙') => Some('\u{307}'),
                Accent::Glyph('¨') => Some('\u{308}'),
                Accent::Glyph('˘') => Some('\u{306}'),
                Accent::Glyph('˚') => Some('\u{30a}'),
                Accent::Bar | Accent::Over => Some('\u{305}'),
                Accent::Under => Some('\u{332}'),
                Accent::Arrow => Some('\u{20d7}'),
                _ => None,
            };
            if let Some(m) = mark {
                out.push(m);
            }
        }
        Node::Stack { base, over, under, .. } => {
            out.push_str(lin_of(base).trim());
            if let Some(u) = under {
                out.push_str(&script_text(&lin_of(u), subscript, '_'));
            }
            if let Some(o) = over {
                out.push_str(&script_text(&lin_of(o), superscript, '^'));
            }
        }
        Node::Space(w) => {
            if *w > 0.1 {
                out.push(' ');
            }
        }
        Node::Text(t) => out.push_str(t),
        Node::Error(t) => out.push_str(t),
        Node::SetStyle(_) => {}
        Node::Array { env, rows, .. } => {
            let (l, r) = match env {
                Env::Matrix(l, r) => (*l, *r),
                Env::Cases => (Some('{'), None),
                _ => (None, None),
            };
            if let Some(l) = l {
                out.push(l);
            }
            let sep = if *env == Env::Aligned { "" } else { " " };
            let rows: Vec<String> = rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|cell| {
                            let mut s = String::new();
                            lin_list(cell, &mut s);
                            s.trim().to_string()
                        })
                        .collect::<Vec<_>>()
                        .join(sep)
                })
                .collect();
            out.push_str(&rows.join("; "));
            if let Some(r) = r {
                out.push(r);
            }
        }
    }
}

/// The formula on one line in Unicode (`x² + y²`, `(a+b)/2`, `√x`, `∑_(i=1)ⁿ i`): what an
/// agent, a search or plain text sees. The source itself when it can't be parsed.
pub fn linear(tex: &str) -> String {
    if tex.len() > MAX_SOURCE {
        return tex.to_string();
    }
    let (nodes, failed) = parse(tex);
    if failed {
        return tex.to_string();
    }
    let mut out = String::new();
    lin_list(&nodes, &mut out);
    let mut clean = String::with_capacity(out.len());
    for c in out.trim().chars() {
        if c == ' ' && clean.ends_with(' ') {
            continue;
        }
        clean.push(c);
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyphs(l: &MathLayout) -> Vec<String> {
        l.items
            .iter()
            .filter_map(|i| match i {
                Item::Glyph { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn letters_are_italic_and_symbols_known() {
        let l = layout(r"x + \alpha \le \infty", false);
        assert_eq!(glyphs(&l), vec!["𝑥", "+", "𝛼", "≤", "∞"]);
        assert!(!l.error);
        assert!(l.width > 1.5 && l.ascent > 0.3);
        assert_eq!(
            glyphs(&layout(r"\mathbb{R} \mathbf{v} \mathcal{L} \mathrm{d}x \Gamma", false)),
            vec!["ℝ", "𝐯", "ℒ", "d", "𝑥", "Γ"]
        );
        assert_eq!(glyphs(&layout(r"\sin x", false)), vec!["sin", "𝑥"]);
        assert_eq!(glyphs(&layout(r"\text{if } x", false)), vec!["if ", "𝑥"]);
    }

    #[test]
    fn spacing_follows_tex() {
        // A relation gets thick spaces, a binary operator medium ones; a leading minus none.
        let x = |s: &str| {
            layout(s, false)
                .items
                .iter()
                .filter_map(|i| if let Item::Glyph { x, .. } = i { Some(*x) } else { None })
                .collect::<Vec<_>>()
        };
        let rel = x("a=b");
        let bin = x("a+b");
        let unary = x("-b");
        let (aw, _, _) = metrics('𝑎');
        assert!((rel[1] - aw - 5.0 / 18.0).abs() < 1e-3, "{rel:?}");
        assert!((bin[1] - aw - 4.0 / 18.0).abs() < 1e-3, "{bin:?}");
        let (mw, _, _) = metrics('−');
        assert!((unary[1] - mw).abs() < 1e-3, "{unary:?}");
    }

    #[test]
    fn scripts_fractions_and_radicals() {
        let sup = layout("x^2", false);
        let two = sup.items.iter().find_map(|i| match i {
            Item::Glyph { y, size, text, .. } if text == "2" => Some((*y, *size)),
            _ => None,
        });
        let (y, size) = two.unwrap();
        assert!(y < -0.3 && (size - 0.7).abs() < 1e-6);
        let sub = layout("x_i", false);
        assert!(sub.descent > 0.1);

        let f = layout(r"\frac{a}{b}", true);
        assert!(f.items.iter().any(|i| matches!(i, Item::Rule { .. })));
        assert!(f.ascent > 0.8 && f.descent > 0.5, "{f:?}");
        let r = layout(r"\sqrt[3]{x}", false);
        assert_eq!(r.items.iter().filter(|i| matches!(i, Item::Path { .. })).count(), 3);
        assert!(glyphs(&r).contains(&"3".to_string()));
    }

    #[test]
    fn big_operators_take_limits_in_display() {
        let d = layout(r"\sum_{i=1}^n i", true);
        let t = layout(r"\sum_{i=1}^n i", false);
        // Limits above and below make the display formula taller and narrower.
        assert!(d.ascent > t.ascent && d.descent > t.descent);
        assert!(d.width < t.width + 0.5);
        let lim = layout(r"\lim_{x \to 0} f(x)", true);
        assert!(lim.descent > 0.5);
    }

    #[test]
    fn delimiters_grow_and_environments_lay_out() {
        let small = layout(r"\left( x \right)", false);
        assert!(small.items.iter().all(|i| matches!(i, Item::Glyph { .. })));
        let tall = layout(r"\left( \frac{\frac{a}{b}}{\frac{c}{d}} \right)", true);
        assert!(tall.items.iter().filter(|i| matches!(i, Item::Path { .. })).count() >= 2);
        let m = layout(r"\begin{pmatrix} 1 & 2 \\ 3 & 4 \end{pmatrix}", true);
        assert!(!m.error);
        assert_eq!(glyphs(&m).iter().filter(|g| g.len() == 1).count(), 4);
        let c = layout(r"f(x) = \begin{cases} 1 & x > 0 \\ 0 & \text{otherwise} \end{cases}", true);
        assert!(!c.error && c.ascent > 0.8);
        let a = layout("\\begin{aligned} a &= b \\\\ c &= d \\end{aligned}", true);
        assert!(!a.error);
        assert_eq!(linear(r"\begin{bmatrix} a & b \\ c & d \end{bmatrix}"), "[a b; c d]");
    }

    #[test]
    fn unknown_commands_show_as_errors() {
        let l = layout(r"x + \foo{y}", false);
        assert!(l.error);
        assert!(l.items.iter().any(|i| matches!(i, Item::Glyph { text, error: true, .. } if text == "\\foo")));
        assert_eq!(linear(r"\foo"), "\\foo");
        assert!(layout(r"\begin{nope} x \end{nope}", false).error);
    }

    #[test]
    fn the_linear_form_reads_like_text() {
        assert_eq!(linear("x^2 + y^2 = z^2"), "x² + y² = z²");
        assert_eq!(linear(r"\frac{a+b}{2}"), "(a + b)/2");
        assert_eq!(linear(r"\sqrt{x}"), "√x");
        assert_eq!(linear(r"\alpha_i \in \mathbb{R}"), "αᵢ ∈ ℝ");
        assert_eq!(linear(r"e^{i\pi} = -1"), "e^(iπ) = −1");
        assert_eq!(linear(r"\sum_{k=1}^n k"), "∑ₖ₌₁ⁿ k");
        assert_eq!(linear(r"\vec{v} \cdot \hat{n}"), "v\u{20d7} ⋅ n\u{302}");
    }

    #[test]
    fn hostile_input_never_panics() {
        let deep = "{".repeat(10_000);
        assert!(layout(&deep, true).error);
        let fracs = r"\frac{".repeat(500);
        let _ = layout(&fracs, true);
        let lefts = r"\left(".repeat(300) + &r"\right)".repeat(300);
        assert!(layout(&lefts, true).error);
        let long = "x".repeat(MAX_SOURCE + 1);
        assert!(layout(&long, false).error);
        let many = "x^2+".repeat(900);
        let l = layout(&many, false);
        assert!(l.items.len() <= MAX_ITEMS);
        let cells = format!(r"\begin{{matrix}}{}\end{{matrix}}", "&".repeat(3000));
        let _ = layout(&cells, true);
        for s in [
            "\\",
            "\\left",
            "\\right)",
            "^",
            "_",
            "x^",
            "\\frac",
            "\\sqrt[",
            "\\sqrt[3",
            "}",
            "{",
            "&",
            "\\\\",
            "\\begin",
            "\\begin{",
            "\\end{matrix}",
            "\\not",
            "\\text{",
            "x''''",
            "\\hspace{1e30em}",
            "\\middle|",
            "é\\ç",
            "\\big",
            "\\overbrace{x}^",
            "%",
            "$$",
            "\\operatorname*{",
            "\\tag{",
        ] {
            let l = layout(s, true);
            assert!(l.width.is_finite() && l.ascent.is_finite() && l.descent.is_finite(), "{s:?}");
            let _ = linear(s);
        }
    }

    #[test]
    fn blocks_span_lines_like_fences() {
        let doc = Document::from_text("a\n$$\nx^2\n$$\n$$y$$\n```\n$$\n```\n$$ open\nnever closed").unwrap();
        let b = blocks(&doc);
        assert_eq!(b, vec![MathBlock { blocks: 1..4, tex: "x^2".into() }, MathBlock { blocks: 4..5, tex: "y".into() }]);
        let doc = Document::from_text("$$\\begin{aligned}\na &= b \\\\\nc &= d\n\\end{aligned}$$").unwrap();
        assert_eq!(blocks(&doc).first().map(|b| b.blocks.clone()), Some(0..4));
    }

    proptest::proptest! {
        #[test]
        fn any_tex_lays_out(s in "[\\\\a-z{}^_&$()\\[\\] 0-9|.,=+-]{0,60}") {
            let l = layout(&s, true);
            proptest::prop_assert!(l.width.is_finite());
            let _ = linear(&s);
        }
    }
}
