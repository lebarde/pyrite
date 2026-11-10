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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Not,
    Neg,
}

/// An expression's tree.
#[derive(Clone, Debug)]
pub enum Expr {
    Lit(Value),
    /// A name alone: `file`, `note`, `formula`, `this`, `value`…, or a note's property.
    Name(String),
    List(Vec<Expr>),
    Object(Vec<(String, Expr)>),
    Unary(UnOp, Box<Expr>),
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

const OPS: [&str; 22] = [
    "&&", "||", "==", "!=", "<=", ">=", "<", ">", "+", "-", "*", "/", "%", "!", "(", ")", "[", "]", "{", "}", ",", ".",
];
/// `:` in an object, alone.
const COLON: &str = ":";

fn tokens(src: &str) -> Result<Vec<Tok>, String> {
    if src.len() > MAX_LEN {
        return Err(format!("an expression is at most {MAX_LEN} bytes"));
    }
    let chars: Vec<char> = src.chars().collect();
    let mut out: Vec<Tok> = Vec::new();
    let mut i = 0usize;
    let at = |i: usize| chars.get(i).copied();
    while let Some(c) = at(i) {
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        // A `/` opens a regular expression where a value is expected, else it divides.
        let value_before = matches!(
            out.last(),
            Some(Tok::Num(_) | Tok::Str(_) | Tok::Name(_) | Tok::Regex(..) | Tok::Op(")" | "]" | "}"))
        );
        if c.is_ascii_digit() || (c == '.' && at(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let start = i;
            while at(i).is_some_and(|d| d.is_ascii_digit() || d == '.') {
                i += 1;
            }
            if at(i).is_some_and(|e| e == 'e' || e == 'E')
                && at(i + 1).is_some_and(|d| {
                    d.is_ascii_digit() || ((d == '-' || d == '+') && at(i + 2).is_some_and(|x| x.is_ascii_digit()))
                })
            {
                i += 2;
                while at(i).is_some_and(|d| d.is_ascii_digit()) {
                    i += 1;
                }
            }
            let t: String = chars.get(start..i).unwrap_or_default().iter().collect();
            out.push(Tok::Num(t.parse().map_err(|_| format!("`{t}` isn't a number"))?));
        } else if c == '"' || c == '\'' {
            i += 1;
            let mut s = String::new();
            loop {
                match at(i) {
                    None => return Err("a text's quote never closes".into()),
                    Some(q) if q == c => {
                        i += 1;
                        break;
                    }
                    Some('\\') => {
                        let e = at(i + 1).ok_or("a text ends with `\\`")?;
                        s.push(match e {
                            'n' => '\n',
                            't' => '\t',
                            'r' => '\r',
                            other => other,
                        });
                        i += 2;
                    }
                    Some(ch) => {
                        s.push(ch);
                        i += 1;
                    }
                }
            }
            out.push(Tok::Str(s));
        } else if c == '/' && !value_before {
            i += 1;
            let mut pat = String::new();
            let mut class = false;
            loop {
                match at(i) {
                    None => return Err("a regular expression's `/` never closes".into()),
                    Some('\\') => {
                        pat.push('\\');
                        if let Some(n) = at(i + 1) {
                            pat.push(n);
                        }
                        i += 2;
                    }
                    Some('/') if !class => {
                        i += 1;
                        break;
                    }
                    Some(ch) => {
                        if ch == '[' {
                            class = true;
                        } else if ch == ']' {
                            class = false;
                        }
                        pat.push(ch);
                        i += 1;
                    }
                }
            }
            let mut flags = String::new();
            while let Some(f) = at(i).filter(char::is_ascii_alphabetic) {
                flags.push(f);
                i += 1;
            }
            out.push(Tok::Regex(pat, flags));
        } else if c.is_alphabetic() || c == '_' || c == '$' {
            let start = i;
            while at(i).is_some_and(|d| d.is_alphanumeric() || d == '_' || d == '$') {
                i += 1;
            }
            out.push(Tok::Name(chars.get(start..i).unwrap_or_default().iter().collect()));
        } else if c == ':' {
            out.push(Tok::Op(COLON));
            i += 1;
        } else {
            let two: String = chars.get(i..i + 2).map(|s| s.iter().collect()).unwrap_or_default();
            let op = OPS
                .iter()
                .find(|o| o.len() == 2 && **o == two)
                .or_else(|| OPS.iter().find(|o| o.len() == 1 && o.starts_with(c)));
            match op {
                Some(o) => {
                    out.push(Tok::Op(o));
                    i += o.len();
                }
                None if c == '=' => return Err("`=` compares as `==`".into()),
                None => return Err(format!("`{c}` means nothing here")),
            }
        }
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
