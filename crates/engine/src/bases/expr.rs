//! The expressions of a base (its filters, formulas and summaries), read into a tree. The
//! syntax is the one Obsidian documents for bases (JavaScript-like): `+ - * / %`, `== != < >
//! <= >=`, `! && ||`, parentheses; texts in `"…"` or `'…'`, numbers, `true`, `false`, `null`,
//! `[lists]`, `{"objects": …}`, `/regular expressions/flags`; `name(…)` calls a function,
//! `value.name(…)` a method, `value.name` and `value["name"]` read a field.
//!
//! Precedence, lowest first: `||`, `&&`, `== !=`, `< > <= >=`, `+ -`, `* / %`, then `!` and `-`
//! in front, then fields, indexes and calls. Reading is bounded ([`MAX_LEN`], [`MAX_DEPTH`]).

use std::sync::Arc;

use super::value::{Regex, Value, text};

/// The longest expression read.
pub const MAX_LEN: usize = 16 * 1024;
/// The deepest nesting read.
pub const MAX_DEPTH: usize = 64;

/// An operator between two values.
#[allow(missing_docs)] // The names say it; `Rem` is `%`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

/// An operator before a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    /// `!x`
    Not,
    /// `-x`
    Neg,
}

/// An expression's tree.
#[derive(Clone, Debug)]
pub enum Expr {
    /// A value written as such: `3`, `"text"`, `/pattern/`.
    Lit(Value),
    /// A name alone: `file`, `note`, `formula`, `this`, `value`…, or a note's property.
    Name(String),
    /// `[a, b]`
    List(Vec<Expr>),
    /// `{"a": b}`
    Object(Vec<(String, Expr)>),
    /// An operator and its value.
    Unary(UnOp, Box<Expr>),
    /// An operator between two values.
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// `target.name`.
    Field(Box<Expr>, String),
    /// `target[index]`.
    Index(Box<Expr>, Box<Expr>),
    /// `name(args)`.
    Call(String, Vec<Expr>),
    /// `target.name(args)`.
    Method(Box<Expr>, String, Vec<Expr>),
}

impl Expr {
    /// Every `formula.x` it reads (to refuse formulas that read each other in a circle).
    pub fn formulas(&self, out: &mut Vec<String>) {
        match self {
            Expr::Field(t, name) => {
                if matches!(t.as_ref(), Expr::Name(n) if n == "formula") {
                    out.push(name.clone());
                }
                t.formulas(out);
            }
            Expr::Index(t, i) => {
                if let (Expr::Name(n), Expr::Lit(Value::Str(s))) = (t.as_ref(), i.as_ref())
                    && n == "formula"
                {
                    out.push(s.to_string());
                }
                t.formulas(out);
                i.formulas(out);
            }
            Expr::Lit(_) | Expr::Name(_) => {}
            Expr::List(items) | Expr::Call(_, items) => items.iter().for_each(|e| e.formulas(out)),
            Expr::Object(items) => items.iter().for_each(|(_, e)| e.formulas(out)),
            Expr::Unary(_, e) => e.formulas(out),
            Expr::Binary(_, a, b) => {
                a.formulas(out);
                b.formulas(out);
            }
            Expr::Method(t, _, args) => {
                t.formulas(out);
                args.iter().for_each(|e| e.formulas(out));
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Regex(String, String),
    Name(String),
    /// An operator or a bracket.
    Op(&'static str),
}

const OPS: [&str; 23] = [
    "&&", "||", "==", "!=", "<=", ">=", "<", ">", "+", "-", "*", "/", "%", "!", "(", ")", "[", "]", "{", "}", ",", ".",
    COLON,
];
/// `:` in an object, alone.
const COLON: &str = ":";

/// The characters of an expression, read one after the other.
struct Chars {
    chars: Vec<char>,
    i: usize,
}

impl Chars {
    /// The character `ahead` of the next one.
    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.i + ahead).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        self.i += 1;
        Some(c)
    }

    /// The characters that follow while `fits`.
    fn take(&mut self, fits: impl Fn(char) -> bool) -> String {
        let start = self.i;
        while self.peek(0).is_some_and(&fits) {
            self.i += 1;
        }
        self.chars.get(start..self.i).unwrap_or_default().iter().collect()
    }

    /// `12`, `1.5`, `2e-3`.
    fn number(&mut self) -> Result<Tok, String> {
        let digit = |c: Option<char>| c.is_some_and(|d| d.is_ascii_digit());
        let mut text = self.take(|c| c.is_ascii_digit() || c == '.');
        let signed = matches!(self.peek(1), Some('-' | '+'));
        if matches!(self.peek(0), Some('e' | 'E')) && (digit(self.peek(1)) || signed && digit(self.peek(2))) {
            text.extend(self.next());
            text.extend(self.next());
            text += &self.take(|c| c.is_ascii_digit());
        }
        text.parse().map(Tok::Num).map_err(|_| format!("`{text}` isn't a number"))
    }

    /// A text, after its opening `quote`.
    fn text(&mut self, quote: char) -> Result<Tok, String> {
        let mut s = String::new();
        loop {
            match self.next().ok_or("a text's quote never closes")? {
                c if c == quote => return Ok(Tok::Str(s)),
                '\\' => s.push(match self.next().ok_or("a text ends with `\\`")? {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    other => other,
                }),
                c => s.push(c),
            }
        }
    }

    /// A regular expression, after its opening `/`: a `/` in a class (`[/]`) doesn't close it.
    fn regex(&mut self) -> Result<Tok, String> {
        let (mut pattern, mut class) = (String::new(), false);
        loop {
            let c = self.next().ok_or("a regular expression's `/` never closes")?;
            match c {
                '/' if !class => break,
                '[' => class = true,
                ']' => class = false,
                _ => {}
            }
            pattern.push(c);
            if c == '\\' {
                pattern.extend(self.next());
            }
        }
        Ok(Tok::Regex(pattern, self.take(|c| c.is_ascii_alphabetic())))
    }

    /// An operator or a bracket, the longest that fits.
    fn operator(&mut self) -> Result<Tok, String> {
        let next = [self.peek(0), self.peek(1)];
        let starts = |op: &&&str| op.chars().zip(next).all(|(o, c)| Some(o) == c);
        let Some(op) = OPS.iter().filter(starts).max_by_key(|op| op.len()) else {
            return Err(match self.peek(0) {
                Some('=') => "`=` compares as `==`".into(),
                c => format!("`{}` means nothing here", c.unwrap_or(' ')),
            });
        };
        self.i += op.len();
        Ok(Tok::Op(op))
    }
}

fn tokens(src: &str) -> Result<Vec<Tok>, String> {
    if src.len() > MAX_LEN {
        return Err(format!("an expression is at most {MAX_LEN} bytes"));
    }
    let mut from = Chars { chars: src.chars().collect(), i: 0 };
    let mut out: Vec<Tok> = Vec::new();
    while let Some(c) = from.peek(0) {
        // A `/` opens a regular expression where a value is expected, else it divides.
        let after_value = matches!(
            out.last(),
            Some(Tok::Num(_) | Tok::Str(_) | Tok::Name(_) | Tok::Regex(..) | Tok::Op(")" | "]" | "}"))
        );
        out.push(match c {
            _ if c.is_whitespace() => {
                from.next();
                continue;
            }
            _ if c.is_ascii_digit() => from.number()?,
            '.' if from.peek(1).is_some_and(|d| d.is_ascii_digit()) => from.number()?,
            '"' | '\'' => {
                from.next();
                from.text(c)?
            }
            '/' if !after_value => {
                from.next();
                from.regex()?
            }
            _ if c.is_alphabetic() || c == '_' || c == '$' => {
                Tok::Name(from.take(|c| c.is_alphanumeric() || c == '_' || c == '$'))
            }
            _ => from.operator()?,
        });
    }
    Ok(out)
}

/// Read an expression.
pub fn parse(src: &str) -> Result<Expr, String> {
    let toks = tokens(src)?;
    if toks.is_empty() {
        return Err("the expression is empty".into());
    }
    let mut p = Parser { toks, at: 0, depth: 0 };
    let e = p.or()?;
    match p.toks.get(p.at) {
        None => Ok(e),
        Some(t) => Err(format!("unexpected {} after the expression", describe(t))),
    }
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Num(n) => format!("number `{n}`"),
        Tok::Str(s) => format!("text \"{s}\""),
        Tok::Regex(p, _) => format!("/{p}/"),
        Tok::Name(n) => format!("`{n}`"),
        Tok::Op(o) => format!("`{o}`"),
    }
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn peek_op(&self) -> Option<&'static str> {
        match self.toks.get(self.at) {
            Some(Tok::Op(o)) => Some(o),
            _ => None,
        }
    }

    fn eat(&mut self, op: &str) -> bool {
        if self.peek_op() == Some(op) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, op: &str) -> Result<(), String> {
        if self.eat(op) {
            return Ok(());
        }
        match self.toks.get(self.at) {
            Some(t) => Err(format!("`{op}` expected, not {}", describe(t))),
            None => Err(format!("`{op}` expected at the end")),
        }
    }

    fn deeper(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH { Err("the expression is nested too deeply".into()) } else { Ok(()) }
    }

    fn binary(&mut self, ops: &[(&str, BinOp)], next: fn(&mut Parser) -> Result<Expr, String>) -> Result<Expr, String> {
        let mut left = next(self)?;
        'outer: loop {
            for (tok, op) in ops {
                if self.eat(tok) {
                    let right = next(self)?;
                    left = Expr::Binary(*op, Box::new(left), Box::new(right));
                    continue 'outer;
                }
            }
            return Ok(left);
        }
    }

    fn or(&mut self) -> Result<Expr, String> {
        self.deeper()?;
        let e = self.binary(&[("||", BinOp::Or)], Parser::and);
        self.depth -= 1;
        e
    }

    fn and(&mut self) -> Result<Expr, String> {
        self.binary(&[("&&", BinOp::And)], Parser::equality)
    }

    fn equality(&mut self) -> Result<Expr, String> {
        self.binary(&[("==", BinOp::Eq), ("!=", BinOp::Ne)], Parser::comparison)
    }

    fn comparison(&mut self) -> Result<Expr, String> {
        self.binary(&[("<=", BinOp::Le), (">=", BinOp::Ge), ("<", BinOp::Lt), (">", BinOp::Gt)], Parser::sum)
    }

    fn sum(&mut self) -> Result<Expr, String> {
        self.binary(&[("+", BinOp::Add), ("-", BinOp::Sub)], Parser::product)
    }

    fn product(&mut self) -> Result<Expr, String> {
        self.binary(&[("*", BinOp::Mul), ("/", BinOp::Div), ("%", BinOp::Rem)], Parser::unary)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat("!") {
            self.deeper()?;
            let e = self.unary()?;
            self.depth -= 1;
            return Ok(Expr::Unary(UnOp::Not, Box::new(e)));
        }
        if self.eat("-") {
            self.deeper()?;
            let e = self.unary()?;
            self.depth -= 1;
            return Ok(match e {
                Expr::Lit(Value::Number(n)) => Expr::Lit(Value::Number(-n)),
                e => Expr::Unary(UnOp::Neg, Box::new(e)),
            });
        }
        self.postfix()
    }

    fn args(&mut self, close: &str) -> Result<Vec<Expr>, String> {
        let mut args = Vec::new();
        if self.eat(close) {
            return Ok(args);
        }
        loop {
            args.push(self.or()?);
            if self.eat(close) {
                return Ok(args);
            }
            self.expect(",")?;
        }
    }

    fn postfix(&mut self) -> Result<Expr, String> {
        let mut e = self.primary()?;
        loop {
            if self.eat(".") {
                let name = match self.toks.get(self.at) {
                    Some(Tok::Name(n)) => n.clone(),
                    _ => return Err("a name is expected after `.`".into()),
                };
                self.at += 1;
                if self.eat("(") {
                    self.deeper()?;
                    let args = self.args(")")?;
                    self.depth -= 1;
                    e = Expr::Method(Box::new(e), name, args);
                } else {
                    e = Expr::Field(Box::new(e), name);
                }
            } else if self.eat("[") {
                self.deeper()?;
                let i = self.or()?;
                self.depth -= 1;
                self.expect("]")?;
                e = Expr::Index(Box::new(e), Box::new(i));
            } else {
                return Ok(e);
            }
        }
    }

    fn primary(&mut self) -> Result<Expr, String> {
        let Some(tok) = self.toks.get(self.at).cloned() else {
            return Err("the expression ends too soon".into());
        };
        self.at += 1;
        match tok {
            Tok::Num(n) => Ok(Expr::Lit(Value::Number(n))),
            Tok::Str(s) => Ok(Expr::Lit(text(s))),
            Tok::Regex(source, flags) => {
                let insensitive = flags.contains('i');
                let re = regex::RegexBuilder::new(&source)
                    .case_insensitive(insensitive)
                    .multi_line(flags.contains('m'))
                    .dot_matches_new_line(flags.contains('s'))
                    .size_limit(1 << 20)
                    .build()
                    .map_err(|e| format!("/{source}/ isn't a regular expression: {e}"))?;
                Ok(Expr::Lit(Value::Regex(Arc::new(Regex { source, flags, re }))))
            }
            Tok::Name(n) => match n.as_str() {
                "true" => Ok(Expr::Lit(Value::Bool(true))),
                "false" => Ok(Expr::Lit(Value::Bool(false))),
                "null" | "undefined" => Ok(Expr::Lit(Value::Null)),
                _ if self.eat("(") => {
                    self.deeper()?;
                    let args = self.args(")")?;
                    self.depth -= 1;
                    Ok(Expr::Call(n, args))
                }
                _ => Ok(Expr::Name(n)),
            },
            Tok::Op("(") => {
                let e = self.or()?;
                self.expect(")")?;
                Ok(e)
            }
            Tok::Op("[") => {
                self.deeper()?;
                let items = self.args("]")?;
                self.depth -= 1;
                Ok(Expr::List(items))
            }
            Tok::Op("{") => {
                self.deeper()?;
                let mut entries = Vec::new();
                if !self.eat("}") {
                    loop {
                        let key = match self.toks.get(self.at).cloned() {
                            Some(Tok::Str(s) | Tok::Name(s)) => s,
                            Some(Tok::Num(n)) => super::value::number_text(n),
                            _ => return Err("an object's key is a name or a text".into()),
                        };
                        self.at += 1;
                        self.expect(COLON)?;
                        entries.push((key, self.or()?));
                        if self.eat("}") {
                            break;
                        }
                        self.expect(",")?;
                    }
                }
                self.depth -= 1;
                Ok(Expr::Object(entries))
            }
            other => Err(format!("unexpected {}", describe(&other))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(e: &Expr) -> String {
        match e {
            Expr::Lit(v) => v.display(),
            Expr::Name(n) => n.clone(),
            Expr::List(l) => format!("[{}]", l.iter().map(shape).collect::<Vec<_>>().join(",")),
            Expr::Object(o) => {
                format!("{{{}}}", o.iter().map(|(k, v)| format!("{k}:{}", shape(v))).collect::<Vec<_>>().join(","))
            }
            Expr::Unary(op, e) => format!("({op:?} {})", shape(e)),
            Expr::Binary(op, a, b) => format!("({} {op:?} {})", shape(a), shape(b)),
            Expr::Field(t, n) => format!("{}.{n}", shape(t)),
            Expr::Index(t, i) => format!("{}[{}]", shape(t), shape(i)),
            Expr::Call(n, a) => format!("{n}({})", a.iter().map(shape).collect::<Vec<_>>().join(",")),
            Expr::Method(t, n, a) => format!("{}.{n}({})", shape(t), a.iter().map(shape).collect::<Vec<_>>().join(",")),
        }
    }

    #[test]
    fn precedence_and_forms() {
        let p = |s: &str| shape(&parse(s).unwrap());
        assert_eq!(p("1 + 2 * 3"), "(1 Add (2 Mul 3))");
        assert_eq!(p("a || b && !c"), "(a Or (b And (Not c)))");
        assert_eq!(p("price / age > 5 == true"), "(((price Div age) Gt 5) Eq true)");
        assert_eq!(p("if(price, price.toFixed(2) + \" dollars\")"), "if(price,(price.toFixed(2) Add  dollars))");
        assert_eq!(p("note[\"my prop\"][0]"), "note[my prop][0]");
        assert_eq!(p("/ab+c/i.matches(file.name)"), "/ab+c/i.matches(file.name)");
        assert_eq!(p("x / 2 / y"), "((x Div 2) Div y)");
        assert_eq!(p("[1, 'a', {k: -2}]"), "[1,a,{k:-2}]");
        assert_eq!(p("-(a)"), "(Neg a)");
        assert_eq!(p("1e3 + .5"), "(1000 Add 0.5)");
        let mut f = Vec::new();
        parse("formula.a + formula[\"b c\"] * note.x").unwrap().formulas(&mut f);
        assert_eq!(f, ["a", "b c"]);
    }

    #[test]
    fn bad_expressions_are_errors() {
        for bad in ["", "1 +", "(1", "a = b", "'open", "/x", "a.", "f(1,", "{1 2}", "#", "1 2", "/(/"] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        assert!(parse(&"(".repeat(500)).is_err());
        assert!(parse(&"!".repeat(500)).is_err());
        assert!(parse(&"a.b".repeat(10_000)).is_err());
    }
}
