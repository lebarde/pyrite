//! The names TeX knows: Greek letters, symbols with their class, big operators, named
//! functions (`\sin`, `\lim`), accents; and letters written in a font as Unicode math
//! alphanumerics (𝑥, 𝐱, ℝ).

use super::node::{Accent, Class, Font};

/// Greek letters: name, lowercase or capital.
pub(super) const GREEK: &[(&str, char)] = &[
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
pub(super) const SYMBOLS: &[(&str, &str, Class)] = &[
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
pub(super) const BIG_OPS: &[(&str, &str, bool)] = &[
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
pub(super) const FUNCTIONS: &[(&str, bool)] = &[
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

pub(super) const ACCENTS: &[(&str, Accent)] = &[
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
#[allow(clippy::too_many_lines, reason = "a table: one row per case")]
pub(super) fn styled(c: char, font: Font) -> char {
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
pub(super) fn plain(c: char) -> char {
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
