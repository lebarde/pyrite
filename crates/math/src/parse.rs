//! Parsing TeX into [`Node`]s, by recursive descent: a list of atoms, each perhaps followed by
//! `^` and `_`; a `{…}` group is a list; a `\command` is looked up by kind ([`Parser::command`]):
//! what prints nothing, what needs no argument, what takes some. The tree says what a formula
//! *is*; `layout` decides where it goes.
//!
//! Unknown commands aren't errors that stop anything: they become [`Node::Error`], shown as
//! their source, flagged, and the rest of the formula is laid out. A typo in one symbol shouldn't
//! blank a line of mathematics. Depth and size are bounded: a source too deep or too big is
//! flagged, never followed.

use super::node::Class::{Bin, Close, Open, Ord, Punct, Rel};
use super::node::{Align, Class, Env, Font, Limits, Node, Style};
use super::symbols::{ACCENTS, BIG_OPS, FUNCTIONS, GREEK, SYMBOLS, styled};
use super::{MAX_CELLS, MAX_DEPTH};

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

    /// What a `\name` stands for: a space or a style, a symbol, or a construct with arguments.
    fn command(&mut self, name: &'a str) -> Node {
        if let Some(n) = self.spacing_or_style(name) {
            return n;
        }
        symbol_named(name, self.font).unwrap_or_else(|| self.construct(name))
    }

    /// The commands that print nothing of their own: spaces, styles, fonts, and those read and
    /// left out (`\label`, `\nonumber`).
    fn spacing_or_style(&mut self, name: &'a str) -> Option<Node> {
        Some(match name {
            "," | "thinspace" => Node::Space(3.0 / 18.0),
            ":" | ">" | "medspace" => Node::Space(4.0 / 18.0),
            ";" | "thickspace" => Node::Space(5.0 / 18.0),
            "!" | "negthinspace" => Node::Space(-3.0 / 18.0),
            " " => Node::Space(0.25),
            "quad" => Node::Space(1.0),
            "qquad" => Node::Space(2.0),
            "enspace" => Node::Space(0.5),
            "hspace" | "hspace*" | "kern" | "mkern" | "mskip" | "hskip" => {
                let raw = if self.rest().trim_start().starts_with('{') { self.raw_arg() } else { String::new() };
                Node::Space(length(&raw))
            }
            "\\" | "hline" | "hdashline" | "limits" | "nolimits" | "displaylimits" | "nonumber" | "notag" | "label"
            | "relax" | "strut" => {
                if name == "label" {
                    let _ = self.raw_arg();
                }
                Node::Space(0.0)
            }
            "displaystyle" => Node::SetStyle(Style::D),
            "textstyle" => Node::SetStyle(Style::T),
            "scriptstyle" => Node::SetStyle(Style::S),
            "scriptscriptstyle" => Node::SetStyle(Style::SS),
            "rm" | "mathrm" | "textrm" | "textnormal" | "text" | "mbox" | "textup" | "operatorname"
            | "operatorname*" | "it" | "mathit" | "textit" | "bf" | "mathbf" | "textbf" | "cal" | "mathcal"
            | "mathscr" | "mathbb" | "Bbb" | "mathfrak" | "frak" | "mathsf" | "textsf" | "sf" | "mathtt" | "texttt"
            | "tt" | "boldsymbol" | "bm" | "mathbfit" | "mathnormal" => self.font_command(name),
            _ => return None,
        })
    }

    /// The constructs: what takes arguments or builds a shape.
    #[allow(clippy::too_many_lines, reason = "a table: one row per case")]
    fn construct(&mut self, name: &'a str) -> Node {
        let sym = |s: &str, class: Class| Node::Sym(s.to_string(), class);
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
                Node::Sym(s, _) => match negation(&s) {
                    Some(negated) => sym(negated, Rel),
                    None => Node::Sym(format!("{s}\u{338}"), Rel),
                },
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
            name if ACCENTS.iter().any(|(n, _)| *n == name) => {
                let kind = ACCENTS.iter().find(|(n, _)| *n == name).map(|(_, k)| *k);
                let body = self.arg();
                match kind {
                    Some(kind) => Node::Accent { kind, body: Box::new(body) },
                    None => body,
                }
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

/// A symbol, a Greek letter, a big operator or a function name: what needs no argument.
fn symbol_named(name: &str, font: Font) -> Option<Node> {
    if let Some((_, c)) = GREEK.iter().find(|(n, _)| *n == name) {
        let up = c.is_uppercase() && !name.starts_with("var");
        let font = if up && font == Font::Normal { Font::Roman } else { font };
        let font = if name.starts_with("var") && c.is_uppercase() { Font::Italic } else { font };
        return Some(Node::Sym(styled(*c, font).to_string(), Ord));
    }
    if let Some((_, t, class)) = SYMBOLS.iter().find(|(n, _, _)| *n == name) {
        return Some(Node::Sym((*t).to_string(), *class));
    }
    if let Some((_, t, integral)) = BIG_OPS.iter().find(|(n, _, _)| *n == name) {
        let limits = if *integral { Limits::Never } else { Limits::Auto };
        return Some(Node::Op { text: (*t).to_string(), limits, big: true, integral: *integral });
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
        return Some(Node::Op { text: text.to_string(), limits, big: false, integral: false });
    }
    None
}

/// The sign of `\not` over `symbol`, where one has its own glyph.
fn negation(symbol: &str) -> Option<&'static str> {
    Some(match symbol {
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
        _ => return None,
    })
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
pub(super) fn parse(tex: &str) -> (Vec<Node>, bool) {
    let mut p = Parser::new(tex, 0, Font::Normal);
    let (nodes, _) = p.list(Until::default());
    (nodes, p.failed)
}
