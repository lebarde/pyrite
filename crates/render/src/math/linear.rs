//! The one-line Unicode form of a formula, for agents and plain text: `x² + 1`, `(a+b)/c`, `√x`.
//! It walks the same tree as `layout`, so what an agent reads is what the window draws,
//! and falls back on `^(…)` where Unicode has no superscript for a character.

use super::MAX_SOURCE;
use super::layout::class_of;
use super::node::Class::{Bin, Open, Ord, Punct, Rel};
use super::node::{Accent, Class, Env, Node};
use super::parse::parse;
use super::symbols::plain;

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
