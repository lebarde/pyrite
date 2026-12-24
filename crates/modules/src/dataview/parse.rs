//! The query language, read: words, then an expression or a whole query. Written from Dataview's
//! published reference. Whatever is typed, reading ends and says what is wrong where
//! (`hostile_queries_are_refused`).

use pyrite_value::Value;

/// How deep an expression goes.
const MAX_DEPTH: usize = 64;
/// The longest query, in bytes.
const MAX_QUERY: usize = 64 * 1024;

/// An expression.
#[derive(Clone, Debug)]
pub enum Expr {
    /// A value written as it is.
    Lit(Value),
    /// A field, a binding.
    Name(String),
    /// `date(today)` and the like: known when it is computed.
    Moment(&'static str),
    /// `a.b`, `a["b"]`, `a[0]`.
    Index(Box<Expr>, Box<Expr>),
    /// A function called.
    Call(String, Vec<Expr>),
    /// `(x, y) => …`
    Lambda(Vec<String>, Box<Expr>),
    /// `[a, b]`
    List(Vec<Expr>),
    /// `{a: b}`
    Object(Vec<(String, Expr)>),
    /// Two values and what is between.
    Binary(Op, Box<Expr>, Box<Expr>),
    /// `!a`
    Not(Box<Expr>),
    /// `-a`
    Minus(Box<Expr>),
}

/// What is between two values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

/// Where the rows come from.
#[derive(Clone, Debug)]
pub enum Source {
    /// Every note.
    All,
    /// Those with this tag, or one inside it.
    Tag(String),
    /// Those of a folder, or one note.
    Path(String),
    /// Those that link to a note.
    LinksTo(String),
    /// Those a note links to.
    LinkedFrom(String),
    /// Those that aren't.
    Not(Box<Source>),
    /// In both.
    And(Box<Source>, Box<Source>),
    /// In either.
    Or(Box<Source>, Box<Source>),
}

/// An expression with its name: a column, a group.
#[derive(Clone, Debug)]
pub struct Named {
    /// As `AS` says, else as it is written.
    pub name: String,
    /// What it is.
    pub expr: Expr,
}

/// What a query shows.
#[derive(Clone, Debug)]
pub enum Show {
    /// A list; `id`: with each row's link.
    List { id: bool, more: Option<Expr> },
    /// A table.
    Table { id: bool, columns: Vec<Named> },
    /// The tasks.
    Task,
    /// A month, with a dot on each row's day.
    Calendar(Expr),
}

/// What is done to the rows, in the order written.
#[derive(Clone, Debug)]
pub enum Step {
    Where(Expr),
    /// By each, the first counting most; `true`: from the last.
    Sort(Vec<(Expr, bool)>),
    Group(Named),
    Flatten(Named),
    Limit(Expr),
}

/// A query.
#[derive(Clone, Debug)]
pub struct Query {
    /// What it shows.
    pub show: Show,
    /// Where from.
    pub source: Source,
    /// What is done on the way.
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Word(String),
    Text(String),
    Number(f64),
    Tag(String),
    Link(String),
    Mark(&'static str),
}

struct Lexed {
    token: Token,
    start: usize,
    end: usize,
}

/// The marks, the longest first.
const MARKS: &[&str] = &[
    "=>", "!=", "<=", ">=", "&&", "||", "(", ")", "[", "]", "{", "}", ",", ".", ":", "=", "<", ">", "+", "-", "*", "/",
    "%", "!", "&", "|",
];

/// Whether `c` can be in a field's name.
fn in_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || (!c.is_ascii() && !c.is_whitespace())
}

fn lex(src: &str) -> Result<Vec<Lexed>, String> {
    if src.len() > MAX_QUERY {
        return Err("the query is too long".into());
    }
    let mut out = Vec::new();
    let mut at = 0usize;
    while let Some(rest) = src.get(at..).filter(|r| !r.is_empty()) {
        let Some(c) = rest.chars().next() else { break };
        if c.is_whitespace() {
            at += c.len_utf8();
            continue;
        }
        // A comment is a line of its own.
        let line_start = src.get(..at).is_none_or(|b| b.rsplit('\n').next().unwrap_or("").trim().is_empty());
        if rest.starts_with("//") && line_start {
            at += rest.find('\n').unwrap_or(rest.len());
            continue;
        }
        let (token, len) = token(rest, c)?;
        out.push(Lexed { token, start: at, end: at + len });
        at += len;
    }
    Ok(out)
}

/// The token `rest` starts with, and its length.
fn token(rest: &str, c: char) -> Result<(Token, usize), String> {
    if c == '"' {
        return quoted(rest);
    }
    let link = rest.strip_prefix('!').unwrap_or(rest);
    if link.starts_with("[[")
        && let Some(end) = rest.find("]]")
        && !rest.get(..end).is_some_and(|l| l.contains('\n') || l.contains(','))
    {
        let inner = rest.get(rest.len() - link.len() + 2..end).unwrap_or("");
        return Ok((Token::Link(inner.to_string()), end + 2));
    }
    if c == '#' {
        let len = rest
            .get(1..)
            .and_then(|r| r.find(|c: char| !(in_name(c) || matches!(c, '-' | '/'))))
            .map_or(rest.len(), |n| n + 1);
        return Ok((Token::Tag(rest.get(1..len).unwrap_or("").to_string()), len));
    }
    if c.is_ascii_digit() {
        let mut len = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let decimals = rest
            .get(len..)
            .and_then(|r| r.strip_prefix('.'))
            .map_or(0, |r| r.bytes().take_while(u8::is_ascii_digit).count());
        if decimals > 0 {
            len += 1 + decimals;
        }
        // `2nd-field` is a name that starts with a digit.
        if !rest.get(len..).is_some_and(|r| r.starts_with(in_name)) {
            let n = rest.get(..len).and_then(|t| t.parse().ok()).ok_or("not a number")?;
            return Ok((Token::Number(n), len));
        }
    }
    if in_name(c) {
        // A dash is in a name when it goes on after it: `due-date`; `a - b` takes one from the other.
        let mut len = 0usize;
        let mut chars = rest.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            let dash = c == '-' && chars.peek().is_some_and(|(_, n)| in_name(*n));
            if !in_name(c) && !dash {
                break;
            }
            len = i + c.len_utf8();
        }
        return Ok((Token::Word(rest.get(..len).unwrap_or("").to_string()), len));
    }
    let mark = MARKS.iter().find(|m| rest.starts_with(**m)).ok_or_else(|| format!("`{c}` isn't expected here"))?;
    Ok((Token::Mark(mark), mark.len()))
}

/// A text between quotes, `\"` and `\\` in it.
fn quoted(rest: &str) -> Result<(Token, usize), String> {
    let mut out = String::new();
    let mut escaped = false;
    for (i, c) in rest.char_indices().skip(1) {
        match c {
            _ if escaped => {
                // `\d` stays as it is, for patterns.
                if !matches!(c, '"' | '\\') {
                    out.push('\\');
                }
                out.push(c);
                escaped = false;
            }
            '\\' => escaped = true,
            '"' => return Ok((Token::Text(out), i + 1)),
            c => out.push(c),
        }
    }
    Err("a text's closing quote is missing".into())
}

struct Reader<'a> {
    src: &'a str,
    tokens: Vec<Lexed>,
    at: usize,
    depth: usize,
}

/// The words that start a step: no field is called so without `row`.
const STEPS: &[&str] = &["from", "where", "sort", "group", "flatten", "limit"];

impl Reader<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at).map(|l| &l.token)
    }

    fn next(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.at).map(|l| l.token.clone());
        self.at += 1;
        t
    }

    fn mark(&mut self, m: &str) -> bool {
        let found = matches!(self.peek(), Some(Token::Mark(x)) if *x == m);
        self.at += usize::from(found);
        found
    }

    fn need(&mut self, m: &str) -> Result<(), String> {
        if self.mark(m) { Ok(()) } else { Err(format!("`{m}` was expected{}", self.here())) }
    }

    /// Where it is, for a message.
    fn here(&self) -> String {
        match self.tokens.get(self.at) {
            Some(l) => format!(
                " before `{}`",
                self.src.get(l.start..).unwrap_or("").chars().take(20).collect::<String>().trim()
            ),
            None => " at the end".into(),
        }
    }

    /// Whether the next word is `w`, whatever its case; it is taken then.
    fn word(&mut self, w: &str) -> bool {
        let found = matches!(self.peek(), Some(Token::Word(x)) if x.eq_ignore_ascii_case(w));
        self.at += usize::from(found);
        found
    }

    fn at_step(&self) -> bool {
        let Some(Token::Word(w)) = self.peek() else { return false };
        // `sort(…)` is a function too, its parenthesis against its name.
        let end = self.tokens.get(self.at).map(|l| l.end);
        let called = self.tokens.get(self.at + 1).is_some_and(|n| n.token == Token::Mark("(") && Some(n.start) == end);
        STEPS.iter().any(|s| w.eq_ignore_ascii_case(s)) && !(called && w.eq_ignore_ascii_case("sort"))
    }

    fn deeper<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
        if self.depth >= MAX_DEPTH {
            return Err("nested too deep".into());
        }
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        r
    }

    fn expr(&mut self) -> Result<Expr, String> {
        self.deeper(|r| r.binary(0))
    }

    /// The operators of a level of precedence, the loosest first.
    fn operator(&mut self, level: usize) -> Option<Op> {
        let word = |t: &Token, w: &str| matches!(t, Token::Word(x) if x.eq_ignore_ascii_case(w));
        let t = self.peek()?;
        let op = match (level, t) {
            (0, Token::Mark("||" | "|")) => Op::Or,
            (0, t) if word(t, "or") => Op::Or,
            (1, Token::Mark("&&" | "&")) => Op::And,
            (1, t) if word(t, "and") => Op::And,
            (2, Token::Mark("=")) => Op::Eq,
            (2, Token::Mark("!=")) => Op::Ne,
            (2, Token::Mark("<")) => Op::Lt,
            (2, Token::Mark("<=")) => Op::Le,
            (2, Token::Mark(">")) => Op::Gt,
            (2, Token::Mark(">=")) => Op::Ge,
            (3, Token::Mark("+")) => Op::Add,
            (3, Token::Mark("-")) => Op::Sub,
            (4, Token::Mark("*")) => Op::Mul,
            (4, Token::Mark("/")) => Op::Div,
            (4, Token::Mark("%")) => Op::Mod,
            _ => return None,
        };
        self.at += 1;
        Some(op)
    }

    fn binary(&mut self, level: usize) -> Result<Expr, String> {
        if level > 4 {
            return self.unary();
        }
        let mut left = self.binary(level + 1)?;
        // A chain is as deep as it is long: it is bounded as nesting is.
        let mut links = 0usize;
        while let Some(op) = self.operator(level) {
            links += 1;
            if links > 1000 {
                return Err("too many operators".into());
            }
            let right = self.binary(level + 1)?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.mark("!") {
            return self.deeper(|r| Ok(Expr::Not(Box::new(r.unary()?))));
        }
        if self.mark("-") {
            return self.deeper(|r| Ok(Expr::Minus(Box::new(r.unary()?))));
        }
        let mut e = self.primary()?;
        let mut links = 0usize;
        loop {
            links += 1;
            if links > MAX_DEPTH {
                return Err("nested too deep".into());
            }
            if self.mark(".") {
                let Some(Token::Word(name)) = self.next() else {
                    self.at = self.at.saturating_sub(1);
                    return Err(format!("a field's name was expected{}", self.here()));
                };
                e = Expr::Index(Box::new(e), Box::new(Expr::Lit(pyrite_value::text(name))));
            } else if self.mark("[") {
                let i = self.expr()?;
                self.need("]")?;
                e = Expr::Index(Box::new(e), Box::new(i));
            } else {
                return Ok(e);
            }
        }
    }

    fn list(&mut self, close: &str) -> Result<Vec<Expr>, String> {
        let mut out = Vec::new();
        if self.mark(close) {
            return Ok(out);
        }
        loop {
            out.push(self.expr()?);
            if self.mark(close) {
                return Ok(out);
            }
            self.need(",")?;
        }
    }

    fn primary(&mut self) -> Result<Expr, String> {
        let before = self.at;
        let Some(token) = self.next() else { return Err("the query stops before its end".into()) };
        Ok(match token {
            Token::Number(n) => Expr::Lit(Value::Number(n)),
            Token::Text(t) => Expr::Lit(pyrite_value::text(t)),
            Token::Link(t) => Expr::Lit(crate::shared::link(&format!("[[{t}]]")).unwrap_or(Value::Null)),
            Token::Tag(t) => Expr::Lit(pyrite_value::text(format!("#{t}"))),
            Token::Mark("(") => {
                if let Some(names) = self.lambda() {
                    return Ok(Expr::Lambda(names, Box::new(self.expr()?)));
                }
                let e = self.expr()?;
                self.need(")")?;
                e
            }
            Token::Mark("[") => Expr::List(self.list("]")?),
            Token::Mark("{") => self.object()?,
            Token::Word(w) if w.eq_ignore_ascii_case("true") => Expr::Lit(Value::Bool(true)),
            Token::Word(w) if w.eq_ignore_ascii_case("false") => Expr::Lit(Value::Bool(false)),
            Token::Word(w) if w.eq_ignore_ascii_case("null") => Expr::Lit(Value::Null),
            Token::Word(w) if self.mark("(") => match self.literal(&w) {
                Some(e) => e,
                None => Expr::Call(w.to_lowercase(), self.list(")")?),
            },
            Token::Word(w) if !STEPS.iter().any(|s| w.eq_ignore_ascii_case(s)) => Expr::Name(w),
            _ => {
                self.at = before;
                return Err(format!("a value was expected{}", self.here()));
            }
        })
    }

    /// After a `(`: the names of a function's arguments, up to its `=>`, if this is one.
    fn lambda(&mut self) -> Option<Vec<String>> {
        let start = self.at;
        let mut names = Vec::new();
        loop {
            match self.next() {
                Some(Token::Mark(")")) => break,
                Some(Token::Mark(",")) => {}
                Some(Token::Word(w)) => names.push(w),
                _ => {
                    self.at = start;
                    return None;
                }
            }
        }
        if self.mark("=>") {
            return Some(names);
        }
        self.at = start;
        None
    }

    fn object(&mut self) -> Result<Expr, String> {
        let mut out = Vec::new();
        while !self.mark("}") {
            if !out.is_empty() {
                self.need(",")?;
            }
            let key = match self.next() {
                Some(Token::Word(w) | Token::Text(w)) => w,
                _ => return Err("an object's key was expected".into()),
            };
            self.need(":")?;
            out.push((key, self.expr()?));
        }
        Ok(Expr::Object(out))
    }

    /// `date(2021-04-18)`, `date(today)`, `dur(1 day)`: written without quotes. The `(` is taken; what
    /// follows is left where it is when it is an expression.
    fn literal(&mut self, name: &str) -> Option<Expr> {
        let start = self.tokens.get(self.at)?.start;
        let rest = self.src.get(start..)?;
        let end = rest.find(')')?;
        let inner = rest.get(..end)?.trim();
        let found = match name.to_ascii_lowercase().as_str() {
            "date" => moment(inner).map(Expr::Moment).or_else(|| crate::shared::date(inner).map(Expr::Lit)),
            "dur" => crate::shared::duration(inner).map(|d| Expr::Lit(Value::Duration(d))),
            _ => None,
        }?;
        // Past the closing parenthesis.
        self.at = self.tokens.iter().position(|l| l.start >= start + end).map(|i| i + 1)?;
        Some(found)
    }

    fn source(&mut self) -> Result<Source, String> {
        self.deeper(|r| {
            let mut left = r.source_and()?;
            while r.mark("|") || r.mark("||") || r.word("or") {
                left = Source::Or(Box::new(left), Box::new(r.source_and()?));
            }
            Ok(left)
        })
    }

    fn source_and(&mut self) -> Result<Source, String> {
        let mut left = self.source_one()?;
        while self.mark("&") || self.mark("&&") || self.word("and") {
            left = Source::And(Box::new(left), Box::new(self.source_one()?));
        }
        Ok(left)
    }

    fn source_one(&mut self) -> Result<Source, String> {
        if self.mark("!") || self.mark("-") {
            return self.deeper(|r| Ok(Source::Not(Box::new(r.source_one()?))));
        }
        if self.mark("(") {
            let s = self.source()?;
            self.need(")")?;
            return Ok(s);
        }
        let before = self.at;
        match self.next() {
            Some(Token::Tag(t)) => Ok(Source::Tag(t)),
            Some(Token::Text(p)) => Ok(Source::Path(p)),
            Some(Token::Link(t)) => Ok(Source::LinksTo(target(&t))),
            Some(Token::Word(w)) if w.eq_ignore_ascii_case("outgoing") => {
                self.need("(")?;
                let Some(Token::Link(t)) = self.next() else { return Err("outgoing([[a note]]) names a note".into()) };
                self.need(")")?;
                Ok(Source::LinkedFrom(target(&t)))
            }
            Some(Token::Word(w)) if w.eq_ignore_ascii_case("csv") => Err("csv files aren't read as a source".into()),
            _ => {
                self.at = before;
                Err(format!("a source was expected (#tag, \"folder\", [[note]]){}", self.here()))
            }
        }
    }

    /// An expression, and the name `AS` gives it, else its own text.
    fn named(&mut self) -> Result<Named, String> {
        let start = self.tokens.get(self.at).map_or(self.src.len(), |l| l.start);
        let expr = self.expr()?;
        let end = self.at.checked_sub(1).and_then(|i| self.tokens.get(i)).map_or(start, |l| l.end);
        let written = self.src.get(start..end).unwrap_or("").trim().to_string();
        let name = if self.word("as") {
            match self.next() {
                Some(Token::Word(w) | Token::Text(w)) => w,
                _ => return Err("`AS` is followed by a name".into()),
            }
        } else {
            written
        };
        Ok(Named { name, expr })
    }

    fn show(&mut self) -> Result<Show, String> {
        let Some(Token::Word(kind)) = self.next() else {
            return Err("a query starts with LIST, TABLE, TASK or CALENDAR".into());
        };
        let kind = kind.to_ascii_lowercase();
        let mut id = true;
        if matches!(kind.as_str(), "list" | "table") && self.word("without") {
            if !self.word("id") {
                return Err("`WITHOUT` is followed by `ID`".into());
            }
            id = false;
        }
        let ends = self.peek().is_none() || self.at_step();
        match kind.as_str() {
            "list" => Ok(Show::List { id, more: if ends { None } else { Some(self.expr()?) } }),
            "table" => {
                let mut columns = if ends { Vec::new() } else { vec![self.named()?] };
                while !columns.is_empty() && self.mark(",") {
                    columns.push(self.named()?);
                }
                Ok(Show::Table { id, columns })
            }
            "task" => Ok(Show::Task),
            "calendar" if ends => Err("CALENDAR is followed by a date".into()),
            "calendar" => Ok(Show::Calendar(self.expr()?)),
            _ => Err("a query starts with LIST, TABLE, TASK or CALENDAR".into()),
        }
    }

    fn step(&mut self) -> Result<Step, String> {
        if self.word("where") {
            return Ok(Step::Where(self.expr()?));
        }
        if self.word("sort") {
            let mut keys = Vec::new();
            loop {
                let e = self.expr()?;
                let last_first = self.word("desc") || self.word("descending");
                if !last_first && !self.word("asc") {
                    self.word("ascending");
                }
                keys.push((e, last_first));
                if !self.mark(",") {
                    return Ok(Step::Sort(keys));
                }
            }
        }
        if self.word("group") {
            if !self.word("by") {
                return Err("`GROUP` is followed by `BY`".into());
            }
            return Ok(Step::Group(self.named()?));
        }
        if self.word("flatten") {
            return Ok(Step::Flatten(self.named()?));
        }
        if self.word("limit") {
            return Ok(Step::Limit(self.expr()?));
        }
        Err(format!("WHERE, SORT, GROUP BY, FLATTEN or LIMIT was expected{}", self.here()))
    }
}

/// A link's target, without the text it shows.
fn target(link: &str) -> String {
    link.split('|').next().unwrap_or("").trim().to_string()
}

/// The moments `date(…)` names.
fn moment(name: &str) -> Option<&'static str> {
    ["today", "now", "tomorrow", "yesterday", "sow", "eow", "som", "eom", "soy", "eoy", "start-of-week", "end-of-week"]
        .into_iter()
        .find(|m| name.eq_ignore_ascii_case(m))
}

fn reader(src: &str) -> Result<Reader<'_>, String> {
    Ok(Reader { src, tokens: lex(src)?, at: 0, depth: 0 })
}

/// Read a query.
pub fn query(src: &str) -> Result<Query, String> {
    let mut r = reader(src)?;
    let show = r.show()?;
    let source = if r.word("from") { r.source()? } else { Source::All };
    let mut steps = Vec::new();
    while r.peek().is_some() {
        if steps.len() >= 100 {
            return Err("too many steps".into());
        }
        steps.push(r.step()?);
    }
    Ok(Query { show, source, steps })
}

/// Read an expression alone (`` `= this.file.name` ``).
pub fn expression(src: &str) -> Result<Expr, String> {
    let mut r = reader(src)?;
    let e = r.expr()?;
    if r.peek().is_some() { Err(format!("nothing more was expected{}", r.here())) } else { Ok(e) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every query the documentation gives as an example is read.
    #[test]
    fn the_documentation_s_queries_are_read() {
        for q in [
            "LIST",
            "LIST FROM #games/mobas OR #games/crpg",
            "LIST file.folder",
            r#"LIST "File Path: " + file.folder + " _(created: " + file.cday + ")_" FROM "Games""#,
            "LIST rows.file.link GROUP BY type",
            "LIST WITHOUT ID type",
            r#"LIST WITHOUT ID length(rows) + " pages of type " + key GROUP BY type"#,
            r#"TABLE started, file.folder AS Path, file.etags AS "File Tags" FROM #games"#,
            r#"TABLE default(finished, date(today)) - started AS "Played for" FROM #games"#,
            r##"TASK WHERE !completed AND contains(tags, "#shopping")"##,
            "TASK WHERE !completed GROUP BY file.link",
            r#"CALENDAR due WHERE typeof(due) = "date""#,
            "LIST WHERE file.mtime >= date(today) - dur(1 day)",
            "LIST FROM #projects WHERE !completed AND file.ctime <= date(today) - dur(1 month)",
            r#"table T.text as "Task Text" from "Scratchpad" flatten file.tasks as T where T.text"#,
            r#"table filter(file.tasks.text, (t) => t) as "Task Text" from "Scratchpad" where file.tasks.text"#,
            r##"LIST FROM (#tag1 or #tag2) and (#tag3 or -"folder")"##,
            "LIST FROM [[]] and !outgoing([[Dashboard]])",
            "LIST\n// a comment\nFROM #a\nSORT due-date DESC, file.name\nLIMIT 5",
        ] {
            query(q).unwrap_or_else(|e| panic!("{q}\n{e}"));
        }
    }

    #[test]
    fn a_column_is_named_as_it_is_written() {
        let Show::Table { columns, .. } = query("TABLE rating , length( file.tasks ) AS Tasks").unwrap().show else {
            panic!()
        };
        assert_eq!(columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["rating", "Tasks"]);
    }

    #[test]
    fn what_is_wrong_is_said_where_it_is() {
        for (q, says) in [
            ("", "starts with LIST"),
            ("SELECT *", "starts with LIST"),
            ("LIST WHERE", "stops before its end"),
            ("LIST WHERE (a", "`)` was expected at the end"),
            ("LIST FROM", "a source was expected"),
            ("TABLE a,, b", "a value was expected before `, b`"),
            ("LIST WHERE \"a", "closing quote"),
            ("LIST FROM #a GROUP type", "followed by `BY`"),
            ("LIST a b", "WHERE, SORT, GROUP BY"),
        ] {
            let e = query(q).err().unwrap_or_default();
            assert!(e.contains(says), "{q}: {e}");
        }
    }

    #[test]
    fn hostile_queries_are_refused() {
        assert!(query(&format!("LIST WHERE {}", "(".repeat(100_000))).is_err());
        assert!(query(&format!("LIST WHERE {}a", "!".repeat(50_000))).is_err());
        assert!(query(&format!("LIST WHERE a{}", "[a".repeat(20_000))).is_err());
        assert!(query(&format!("LIST WHERE a{}", ".a".repeat(20_000))).is_err());
        assert!(query(&format!("LIST FROM {}#a", "-".repeat(50_000))).is_err());
        assert!(query(&format!("LIST WHERE a{}", "+a".repeat(20_000))).is_err());
    }

    proptest::proptest! {
        #[test]
        fn no_text_brings_the_reader_down(q in "(LIST|TABLE|TASK|CALENDAR) [a-z0-9 .,()\\[\\]{}<>=!+*/%|&#\"'\\\\é🎅-]{0,80}") {
            let _ = query(&q);
            let _ = expression(&q);
        }
    }
}
