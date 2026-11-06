//! The formula as a tree ([`Node`]) and what its parts are: an atom's class (TeX's spacing
//! between atoms depends on it), a letter's font, accents, environments, styles (display, text,
//! script, scriptscript).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Class {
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
    pub(super) fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Font {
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
pub(super) enum Limits {
    /// Above and below in display style, beside otherwise.
    Auto,
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Accent {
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
pub(super) enum Env {
    Matrix(Option<char>, Option<char>),
    Small,
    Cases,
    Aligned,
    Gathered,
    Array,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Align {
    Left,
    Center,
    Right,
}

/// TeX's styles, largest first: see `layout`'s first page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Style {
    /// Display: a formula on its own line.
    D,
    /// Text: within a line.
    T,
    /// Script: a superscript or a subscript.
    S,
    /// Scriptscript: a script of a script.
    SS,
}

impl Style {
    pub(super) fn size(self) -> f32 {
        match self {
            Style::D | Style::T => 1.0,
            Style::S => 0.7,
            Style::SS => 0.5,
        }
    }
    pub(super) fn script(self) -> Style {
        match self {
            Style::D | Style::T => Style::S,
            Style::S | Style::SS => Style::SS,
        }
    }
    pub(super) fn frac(self) -> Style {
        match self {
            Style::D => Style::T,
            Style::T => Style::S,
            Style::S | Style::SS => Style::SS,
        }
    }
    pub(super) fn tight(self) -> bool {
        matches!(self, Style::S | Style::SS)
    }
}

#[derive(Clone, Debug)]
pub(super) enum Node {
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
