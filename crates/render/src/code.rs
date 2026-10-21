//! Code blocks' syntax highlighting: the fence's language (```` ```rust ````) picks a small
//! description of the language (its keywords, comments, strings…), and each line of the block
//! is cut into tokens: keywords, strings, comments, numbers, literals (`true`, `None`…),
//! types, function names, variables (`$HOME`) and properties (`key:` in YAML, JSON, CSS).
//! Each token is a `span.code-*` node, so a theme colours it (`--code-keyword`…).
//!
//! Lines are independent except for what a line leaves open: a block comment, a string over
//! several lines (Python's `"""`, JavaScript's `` ` ``), an HTML tag. [`lines`] walks each
//! block once and hands every line what the previous one left open ([`Carry`]). A language
//! Pyrite doesn't know renders as plain code, as Obsidian does.

use std::ops::Range;

use pyrite_model::{BlockKind, Document, line};
use serde::Serialize;

/// What a token is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Token {
    Keyword,
    String,
    Comment,
    Number,
    /// `true`, `false`, `null`, `None`…
    Literal,
    /// A capitalized name in languages that name types so.
    Type,
    /// A name followed by `(`.
    Function,
    /// `$name` in shells.
    Variable,
    /// A key: `key:` in YAML and CSS, `"key":` in JSON, `key =` in TOML, an HTML attribute.
    Property,
}

impl Token {
    /// The token's class in the style tree.
    pub fn class(self) -> &'static str {
        match self {
            Token::Keyword => "code-keyword",
            Token::String => "code-string",
            Token::Comment => "code-comment",
            Token::Number => "code-number",
            Token::Literal => "code-literal",
            Token::Type => "code-type",
            Token::Function => "code-function",
            Token::Variable => "code-variable",
            Token::Property => "code-property",
        }
    }
}

/// Every token class, for the style vocabulary.
pub const CLASSES: &[&str] = &[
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

/// How keys are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Keys {
    None,
    /// `name: ` (YAML, CSS) or `"name":` (JSON).
    Colon,
    /// `name =` (TOML).
    Equals,
}

/// A language, as far as highlighting goes.
#[derive(Debug)]
struct Spec {
    /// Names a fence may give (lower case).
    names: &'static [&'static str],
    line_comments: &'static [&'static str],
    block_comment: Option<(&'static str, &'static str)>,
    /// Quotes, longest first.
    quotes: &'static [&'static str],
    /// The quotes whose strings may run over several lines.
    multiline: &'static [&'static str],
    keywords: &'static [&'static str],
    literals: &'static [&'static str],
    /// Keywords in any case (SQL).
    any_case: bool,
    /// Capitalized names are types.
    types: bool,
    /// A name followed by `(` is a function.
    functions: bool,
    keys: Keys,
    /// `$name` is a variable (shells).
    dollar: bool,
    /// `-` inside names (CSS, YAML).
    dashes: bool,
    /// `#` starts a comment only at the start or after a space (shells, YAML).
    hash_after_space: bool,
    /// `'a'` is a character, `'a` a lifetime (Rust).
    rust_chars: bool,
    /// `@name`: a keyword (CSS at-rules) or a function (decorators).
    at: Option<Token>,
    /// Tags and attributes (HTML, XML).
    markup: bool,
}

const fn base() -> Spec {
    Spec {
        names: &[],
        line_comments: &[],
        block_comment: None,
        quotes: &["\"", "'"],
        multiline: &[],
        keywords: &[],
        literals: &[],
        any_case: false,
        types: false,
        functions: false,
        keys: Keys::None,
        dollar: false,
        dashes: false,
        hash_after_space: false,
        rust_chars: false,
        at: None,
        markup: false,
    }
}

const C_LIKE: Spec =
    Spec { line_comments: &["//"], block_comment: Some(("/*", "*/")), types: true, functions: true, ..base() };

const SPECS: &[Spec] = &[
    Spec {
        names: &["rust", "rs"],
        quotes: &["\""],
        rust_chars: true,
        keywords: &[
            "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "fn",
            "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self",
            "Self", "static", "struct", "super", "trait", "type", "unsafe", "use", "where", "while",
        ],
        literals: &["true", "false", "None", "Some", "Ok", "Err"],
        ..C_LIKE
    },
    Spec {
        names: &["c", "h", "cpp", "c++", "cc", "hpp", "cxx", "objc", "objectivec"],
        keywords: &[
            "auto",
            "break",
            "case",
            "char",
            "class",
            "const",
            "constexpr",
            "continue",
            "default",
            "delete",
            "do",
            "double",
            "else",
            "enum",
            "extern",
            "float",
            "for",
            "goto",
            "if",
            "inline",
            "int",
            "long",
            "namespace",
            "new",
            "private",
            "protected",
            "public",
            "register",
            "return",
            "short",
            "signed",
            "sizeof",
            "static",
            "struct",
            "switch",
            "template",
            "this",
            "typedef",
            "typename",
            "union",
            "unsigned",
            "using",
            "virtual",
            "void",
            "volatile",
            "while",
            "#include",
            "#define",
            "#if",
            "#ifdef",
            "#ifndef",
            "#endif",
            "#else",
            "#pragma",
        ],
        literals: &["true", "false", "NULL", "nullptr"],
        ..C_LIKE
    },
    Spec {
        names: &["java", "kotlin", "kt", "scala", "groovy", "dart", "cs", "csharp", "c#"],
        keywords: &[
            "abstract",
            "as",
            "async",
            "await",
            "boolean",
            "break",
            "byte",
            "case",
            "catch",
            "char",
            "class",
            "const",
            "continue",
            "default",
            "do",
            "double",
            "else",
            "enum",
            "extends",
            "final",
            "finally",
            "float",
            "for",
            "fun",
            "if",
            "implements",
            "import",
            "in",
            "int",
            "interface",
            "is",
            "long",
            "namespace",
            "new",
            "object",
            "override",
            "package",
            "private",
            "protected",
            "public",
            "return",
            "sealed",
            "short",
            "static",
            "string",
            "super",
            "switch",
            "this",
            "throw",
            "throws",
            "try",
            "using",
            "val",
            "var",
            "void",
            "when",
            "while",
        ],
        literals: &["true", "false", "null"],
        at: Some(Token::Function),
        ..C_LIKE
    },
    Spec {
        names: &["js", "javascript", "jsx", "mjs", "ts", "typescript", "tsx"],
        quotes: &["\"", "'", "`"],
        multiline: &["`"],
        keywords: &[
            "as",
            "async",
            "await",
            "break",
            "case",
            "catch",
            "class",
            "const",
            "continue",
            "debugger",
            "default",
            "delete",
            "do",
            "else",
            "enum",
            "export",
            "extends",
            "finally",
            "for",
            "from",
            "function",
            "get",
            "if",
            "implements",
            "import",
            "in",
            "instanceof",
            "interface",
            "let",
            "new",
            "of",
            "private",
            "protected",
            "public",
            "readonly",
            "return",
            "set",
            "static",
            "super",
            "switch",
            "this",
            "throw",
            "try",
            "type",
            "typeof",
            "var",
            "void",
            "while",
            "yield",
        ],
        literals: &["true", "false", "null", "undefined", "NaN", "Infinity"],
        ..C_LIKE
    },
    Spec {
        names: &["go", "golang"],
        quotes: &["\"", "'", "`"],
        multiline: &["`"],
        keywords: &[
            "break",
            "case",
            "chan",
            "const",
            "continue",
            "default",
            "defer",
            "else",
            "fallthrough",
            "for",
            "func",
            "go",
            "goto",
            "if",
            "import",
            "interface",
            "map",
            "package",
            "range",
            "return",
            "select",
            "struct",
            "switch",
            "type",
            "var",
        ],
        literals: &["true", "false", "nil", "iota"],
        ..C_LIKE
    },
    Spec {
        names: &["swift"],
        keywords: &[
            "as",
            "break",
            "case",
            "catch",
            "class",
            "continue",
            "default",
            "defer",
            "do",
            "else",
            "enum",
            "extension",
            "for",
            "func",
            "guard",
            "if",
            "import",
            "in",
            "init",
            "inout",
            "is",
            "let",
            "private",
            "protocol",
            "public",
            "repeat",
            "return",
            "self",
            "static",
            "struct",
            "switch",
            "throw",
            "throws",
            "try",
            "var",
            "where",
            "while",
        ],
        literals: &["true", "false", "nil"],
        at: Some(Token::Function),
        ..C_LIKE
    },
    Spec {
        names: &["python", "py", "python3"],
        line_comments: &["#"],
        quotes: &["\"\"\"", "'''", "\"", "'"],
        multiline: &["\"\"\"", "'''"],
        keywords: &[
            "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else",
            "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "nonlocal", "not",
            "or", "pass", "raise", "return", "try", "while", "with", "yield",
        ],
        literals: &["True", "False", "None"],
        types: true,
        functions: true,
        at: Some(Token::Function),
        ..base()
    },
    Spec {
        names: &["ruby", "rb"],
        line_comments: &["#"],
        keywords: &[
            "alias", "and", "begin", "break", "case", "class", "def", "do", "else", "elsif", "end", "ensure", "for",
            "if", "in", "module", "next", "not", "or", "redo", "rescue", "retry", "return", "self", "super", "then",
            "unless", "until", "when", "while", "yield", "require",
        ],
        literals: &["true", "false", "nil"],
        types: true,
        ..base()
    },
    Spec {
        names: &["lua"],
        line_comments: &["--"],
        keywords: &[
            "and", "break", "do", "else", "elseif", "end", "for", "function", "goto", "if", "in", "local", "not", "or",
            "repeat", "return", "then", "until", "while",
        ],
        literals: &["true", "false", "nil"],
        functions: true,
        ..base()
    },
    Spec {
        names: &["bash", "sh", "shell", "zsh", "fish", "console", "shellscript"],
        line_comments: &["#"],
        keywords: &[
            "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac", "in",
            "function", "return", "export", "local", "readonly", "echo", "cd", "exit", "set", "unset", "source",
        ],
        literals: &["true", "false"],
        dollar: true,
        dashes: true,
        hash_after_space: true,
        ..base()
    },
    Spec {
        names: &["powershell", "ps1", "pwsh"],
        line_comments: &["#"],
        block_comment: Some(("<#", "#>")),
        keywords: &[
            "if", "else", "elseif", "foreach", "for", "while", "do", "switch", "function", "return", "param", "try",
            "catch", "finally", "throw", "in",
        ],
        literals: &["$true", "$false", "$null"],
        any_case: true,
        dollar: true,
        dashes: true,
        ..base()
    },
    Spec {
        names: &["json", "jsonc", "json5"],
        line_comments: &["//"],
        block_comment: Some(("/*", "*/")),
        literals: &["true", "false", "null"],
        keys: Keys::Colon,
        ..base()
    },
    Spec {
        names: &["yaml", "yml"],
        line_comments: &["#"],
        literals: &["true", "false", "null", "yes", "no", "on", "off", "~"],
        keys: Keys::Colon,
        dashes: true,
        hash_after_space: true,
        ..base()
    },
    Spec {
        names: &["toml", "ini", "conf", "cfg"],
        line_comments: &["#", ";"],
        quotes: &["\"\"\"", "'''", "\"", "'"],
        multiline: &["\"\"\"", "'''"],
        literals: &["true", "false"],
        keys: Keys::Equals,
        dashes: true,
        ..base()
    },
    Spec {
        names: &["css", "scss", "less"],
        line_comments: &[],
        block_comment: Some(("/*", "*/")),
        keywords: &["!important"],
        keys: Keys::Colon,
        dashes: true,
        at: Some(Token::Keyword),
        ..base()
    },
    Spec {
        names: &["sql", "mysql", "postgresql", "postgres", "sqlite", "plsql"],
        line_comments: &["--"],
        block_comment: Some(("/*", "*/")),
        quotes: &["'", "\""],
        keywords: &[
            "select",
            "from",
            "where",
            "and",
            "or",
            "not",
            "in",
            "is",
            "as",
            "join",
            "left",
            "right",
            "inner",
            "outer",
            "full",
            "on",
            "group",
            "by",
            "order",
            "having",
            "limit",
            "offset",
            "insert",
            "into",
            "values",
            "update",
            "set",
            "delete",
            "create",
            "table",
            "view",
            "index",
            "drop",
            "alter",
            "add",
            "primary",
            "key",
            "foreign",
            "references",
            "distinct",
            "union",
            "all",
            "case",
            "when",
            "then",
            "else",
            "end",
            "with",
            "asc",
            "desc",
            "like",
            "between",
            "exists",
            "default",
            "integer",
            "int",
            "text",
            "varchar",
            "boolean",
        ],
        literals: &["true", "false", "null"],
        any_case: true,
        functions: true,
        ..base()
    },
    Spec {
        names: &["html", "xml", "svg", "xhtml", "vue", "svelte"],
        block_comment: Some(("<!--", "-->")),
        markup: true,
        ..base()
    },
];

/// A language Pyrite highlights (an index into its descriptions).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Lang(usize);

impl Lang {
    /// The language a fence names (its info string's first word, any case).
    pub fn named(info: &str) -> Option<Lang> {
        let name = info.split_whitespace().next()?.trim_matches(['{', '}', '.']).to_lowercase();
        SPECS.iter().position(|s| s.names.contains(&name.as_str())).map(Lang)
    }

    /// The name Pyrite knows it by.
    pub fn name(self) -> &'static str {
        self.spec().names.first().copied().unwrap_or("")
    }

    fn spec(self) -> &'static Spec {
        SPECS.get(self.0).unwrap_or(&C_LIKE)
    }
}

/// What a line leaves open for the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Carry {
    #[default]
    Nothing,
    /// A block comment.
    Comment,
    /// A string, closed by this quote.
    Str(&'static str),
    /// Inside an HTML tag.
    Tag,
}

/// A line inside a code block whose language Pyrite knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CodeLine {
    pub lang: Lang,
    pub carry: Carry,
}

/// For each block: its [`CodeLine`] when it is a line inside a fenced block of a known
/// language (the fences themselves are not).
pub fn lines(doc: &Document) -> Vec<Option<CodeLine>> {
    let mut out = vec![None; doc.blocks.len()];
    // The open fence, its language and what the last line left open.
    let mut open: Option<((u8, usize), Option<Lang>, Carry)> = None;
    for (i, b) in doc.blocks.iter().enumerate() {
        if b.kind != BlockKind::CodeBlock {
            open = None;
            continue;
        }
        match open {
            None => {
                if let Some(fence) = line::fence_open(&b.text) {
                    let info = b.text.trim_start().trim_start_matches(['`', '~']);
                    open = Some((fence, Lang::named(info), Carry::Nothing));
                }
            }
            Some((fence, lang, carry)) => {
                if line::fence_closes(&b.text, fence) {
                    open = None;
                    continue;
                }
                if let Some(lang) = lang {
                    if let Some(slot) = out.get_mut(i) {
                        *slot = Some(CodeLine { lang, carry });
                    }
                    open = Some((fence, Some(lang), highlight(&b.text, CodeLine { lang, carry }).1));
                }
            }
        }
    }
    out
}

fn char_at(text: &str, i: usize) -> Option<char> {
    text.get(i..)?.chars().next()
}

fn prev_char(text: &str, i: usize) -> Option<char> {
    text.get(..i)?.chars().next_back()
}

/// Where the string opened with `quote` closes (after the closing quote), from `from`;
/// a backslash escapes the next character.
fn string_end(text: &str, from: usize, quote: &str) -> Option<usize> {
    let mut i = from;
    while i < text.len() {
        let rest = text.get(i..)?;
        if rest.starts_with(quote) {
            return Some(i.saturating_add(quote.len()));
        }
        let c = rest.chars().next()?;
        i = i.saturating_add(c.len_utf8());
        if c == '\\' {
            i = i.saturating_add(char_at(text, i).map_or(0, char::len_utf8));
        }
    }
    None
}

/// The end of a name starting at `i`.
fn name_end(text: &str, i: usize, dashes: bool) -> usize {
    let mut j = i;
    while let Some(c) = char_at(text, j) {
        if !(c.is_alphanumeric() || c == '_' || (dashes && c == '-')) {
            break;
        }
        j = j.saturating_add(c.len_utf8());
    }
    j
}

/// The first character at or after `i` that isn't a space or tab.
fn next_visible(text: &str, i: usize) -> Option<(usize, char)> {
    let mut j = i;
    while let Some(c) = char_at(text, j) {
        if c != ' ' && c != '\t' {
            return Some((j, c));
        }
        j = j.saturating_add(c.len_utf8());
    }
    None
}

/// Whether a key separator follows a name or string ending at `end`.
fn is_key(text: &str, end: usize, keys: Keys, quoted: bool) -> bool {
    match (keys, next_visible(text, end)) {
        (Keys::Colon, Some((j, ':'))) => {
            // `a:hover` in CSS is a selector, `key: value` a key; a quoted key needs no space.
            quoted || char_at(text, j.saturating_add(1)).is_none_or(char::is_whitespace)
        }
        (Keys::Equals, Some((_, '='))) => true,
        _ => false,
    }
}

/// Cut a line of code into tokens; also what it leaves open for the next line. Lines longer
/// than [`crate::inline::MAX_INLINE_BYTES`] are not highlighted.
pub fn highlight(text: &str, code: CodeLine) -> (Vec<(Range<usize>, Token)>, Carry) {
    let spec = code.lang.spec();
    let mut out: Vec<(Range<usize>, Token)> = Vec::new();
    if text.len() > crate::inline::MAX_INLINE_BYTES {
        return (out, Carry::Nothing);
    }
    let len = text.len();
    let mut i = 0usize;
    let mut in_tag = false;
    // What the previous line left open.
    match code.carry {
        Carry::Nothing => {}
        Carry::Tag => in_tag = true,
        Carry::Comment => {
            let close = spec.block_comment.map_or("", |(_, c)| c);
            match text.find(close).filter(|_| !close.is_empty()) {
                Some(e) => {
                    i = e.saturating_add(close.len());
                    out.push((0..i, Token::Comment));
                }
                None => {
                    out.push((0..len, Token::Comment));
                    return (out, Carry::Comment);
                }
            }
        }
        Carry::Str(q) => match string_end(text, 0, q) {
            Some(e) => {
                out.push((0..e, Token::String));
                i = e;
            }
            None => {
                out.push((0..len, Token::String));
                return (out, Carry::Str(q));
            }
        },
    }
    while i < len {
        let Some(rest) = text.get(i..) else { break };
        let Some(c) = rest.chars().next() else { break };
        let step = i.saturating_add(c.len_utf8());
        if spec.markup && in_tag {
            if rest.starts_with("/>") || c == '>' {
                in_tag = false;
            } else if c == '"' || c == '\'' {
                let end =
                    text.get(step..).and_then(|r| r.find(c)).map_or(len, |e| step.saturating_add(e).saturating_add(1));
                out.push((i..end, Token::String));
                i = end;
                continue;
            } else if c.is_alphabetic() || c == '_' {
                let mut end = name_end(text, i, true);
                while matches!(char_at(text, end), Some(':' | '.')) {
                    end = name_end(text, end.saturating_add(1), true);
                }
                out.push((i..end, Token::Property));
                i = end;
                continue;
            }
            i = step;
            continue;
        }
        // Block comments.
        if let Some((open, close)) = spec.block_comment
            && rest.starts_with(open)
        {
            let from = i.saturating_add(open.len());
            match text.get(from..).and_then(|r| r.find(close)) {
                Some(e) => {
                    let end = from.saturating_add(e).saturating_add(close.len());
                    out.push((i..end, Token::Comment));
                    i = end;
                    continue;
                }
                None => {
                    out.push((i..len, Token::Comment));
                    return (out, Carry::Comment);
                }
            }
        }
        if spec.markup {
            if c == '<' && char_at(text, step).is_some_and(|n| n.is_alphabetic() || matches!(n, '/' | '!' | '?')) {
                let mut from = step;
                if let Some(n @ ('/' | '!' | '?')) = char_at(text, from) {
                    from = from.saturating_add(n.len_utf8());
                }
                let end = name_end(text, from, true);
                if end > from {
                    out.push((from..end, Token::Keyword));
                }
                in_tag = true;
                i = end.max(step);
                continue;
            }
            if c == '&' {
                let end = name_end(text, step, false);
                if char_at(text, end) == Some(';') {
                    out.push((i..end.saturating_add(1), Token::Literal));
                    i = end.saturating_add(1);
                    continue;
                }
            }
            i = step;
            continue;
        }
        // Line comments.
        let hash_ok = !spec.hash_after_space || prev_char(text, i).is_none_or(char::is_whitespace);
        if spec.line_comments.iter().any(|lc| rest.starts_with(lc)) && (c != '#' || hash_ok) {
            out.push((i..len, Token::Comment));
            break;
        }
        // Rust: `'a'` is a character, `'a` a lifetime.
        if spec.rust_chars && c == '\'' {
            let end = match char_at(text, step) {
                Some('\\') => {
                    text.get(step..).and_then(|r| r.get(1..)).and_then(|r| r.find('\'')).map(|e| step + 1 + e + 1)
                }
                Some(ch) if char_at(text, step.saturating_add(ch.len_utf8())) == Some('\'') => {
                    Some(step.saturating_add(ch.len_utf8()).saturating_add(1))
                }
                _ => None,
            };
            match end.filter(|e| *e <= len) {
                Some(e) => {
                    out.push((i..e, Token::String));
                    i = e;
                }
                None => i = name_end(text, step, false).max(step),
            }
            continue;
        }
        // Strings.
        if let Some(q) = spec.quotes.iter().find(|q| rest.starts_with(**q)) {
            let from = i.saturating_add(q.len());
            match string_end(text, from, q) {
                Some(end) => {
                    let kind = if is_key(text, end, spec.keys, true) { Token::Property } else { Token::String };
                    out.push((i..end, kind));
                    i = end;
                }
                None => {
                    out.push((i..len, Token::String));
                    let carry = if spec.multiline.contains(q) { Carry::Str(q) } else { Carry::Nothing };
                    return (out, carry);
                }
            }
            continue;
        }
        // Numbers (not inside a name: names are taken whole below).
        if c.is_ascii_digit() || (c == '.' && char_at(text, step).is_some_and(|n| n.is_ascii_digit())) {
            let mut end = step;
            while let Some(n) = char_at(text, end) {
                if !(n.is_ascii_alphanumeric() || n == '_' || n == '.' || n == '%') {
                    break;
                }
                end = end.saturating_add(1);
            }
            out.push((i..end, Token::Number));
            i = end;
            continue;
        }
        if spec.dollar && c == '$' {
            let end = match char_at(text, step) {
                Some('{') => text.get(step..).and_then(|r| r.find('}')).map_or(len, |e| step + e + 1),
                Some(n) if n.is_alphabetic() || n == '_' => name_end(text, step, false),
                Some(n) if n.is_ascii_digit() || matches!(n, '@' | '?' | '#' | '*' | '!' | '$' | '-') => {
                    step.saturating_add(1)
                }
                _ => step,
            };
            if end > step {
                let word = text.get(i..end).unwrap_or("");
                let kind = if spec.literals.iter().any(|l| l.eq_ignore_ascii_case(word)) {
                    Token::Literal
                } else {
                    Token::Variable
                };
                out.push((i..end, kind));
                i = end;
                continue;
            }
        }
        if let Some(kind) = spec.at
            && c == '@'
        {
            let end = name_end(text, step, true);
            if end > step {
                out.push((i..end, kind));
                i = end;
                continue;
            }
        }
        // `#include`, `!important`: a keyword with its sign.
        if (c == '#' || c == '!') && spec.keywords.iter().any(|k| k.starts_with(c)) {
            let end = name_end(text, step, false);
            let word = text.get(i..end).unwrap_or("");
            if spec.keywords.contains(&word) {
                out.push((i..end, Token::Keyword));
                i = end;
                continue;
            }
        }
        // Names.
        if c.is_alphabetic() || c == '_' {
            let end = name_end(text, i, spec.dashes);
            let word = text.get(i..end).unwrap_or("");
            let is = |list: &[&str]| {
                if spec.any_case { list.iter().any(|k| k.eq_ignore_ascii_case(word)) } else { list.contains(&word) }
            };
            let after_dot = prev_char(text, i) == Some('.');
            let kind = if is_key(text, end, spec.keys, false) && !after_dot {
                Some(Token::Property)
            } else if is(spec.keywords) && !after_dot {
                Some(Token::Keyword)
            } else if is(spec.literals) {
                Some(Token::Literal)
            } else if spec.functions && next_visible(text, end).is_some_and(|(_, n)| n == '(') {
                Some(Token::Function)
            } else if spec.types && word.chars().next().is_some_and(char::is_uppercase) {
                Some(Token::Type)
            } else {
                None
            };
            if let Some(k) = kind {
                out.push((i..end, k));
            }
            i = end;
            continue;
        }
        i = step;
    }
    (out, if in_tag { Carry::Tag } else { Carry::Nothing })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(lang: &str, text: &str) -> Vec<(String, Token)> {
        let code = CodeLine { lang: Lang::named(lang).unwrap(), carry: Carry::Nothing };
        highlight(text, code).0.into_iter().map(|(r, t)| (text[r].to_string(), t)).collect()
    }

    fn t(s: &str, k: Token) -> (String, Token) {
        (s.to_string(), k)
    }

    #[test]
    fn languages_are_named_by_the_fence() {
        assert_eq!(Lang::named("Rust ignore").map(Lang::name), Some("rust"));
        assert_eq!(Lang::named("py").map(Lang::name), Some("python"));
        assert_eq!(Lang::named("{.js}").map(Lang::name), Some("js"));
        assert_eq!(Lang::named("mermaid"), None);
        assert_eq!(Lang::named(""), None);
    }

    #[test]
    fn rust_tokens() {
        use Token::*;
        assert_eq!(
            tokens("rust", "pub fn run(x: &'a str) -> Option<u8> { let c = 'x'; Some(42) // done"),
            vec![
                t("pub", Keyword),
                t("fn", Keyword),
                t("run", Function),
                t("Option", Type),
                t("let", Keyword),
                t("'x'", String),
                t("Some", Literal),
                t("42", Number),
                t("// done", Comment),
            ]
        );
    }

    #[test]
    fn python_and_shell_and_data() {
        use Token::*;
        assert_eq!(
            tokens("python", "def f(a=None): return \"s\" # c"),
            vec![
                t("def", Keyword),
                t("f", Function),
                t("None", Literal),
                t("return", Keyword),
                t("\"s\"", String),
                t("# c", Comment)
            ]
        );
        assert_eq!(
            tokens("bash", "echo \"$HOME\" ${X} a#b # c"),
            vec![t("echo", Keyword), t("\"$HOME\"", String), t("${X}", Variable), t("# c", Comment)]
        );
        assert_eq!(
            tokens("json", "{\"a\": [1, true, \"b\"]}"),
            vec![t("\"a\"", Property), t("1", Number), t("true", Literal), t("\"b\"", String)]
        );
        assert_eq!(
            tokens("yaml", "font-size: 12 # c"),
            vec![t("font-size", Property), t("12", Number), t("# c", Comment)]
        );
        assert_eq!(
            tokens("css", "a:hover { color: #fff !important; } @media"),
            vec![t("color", Property), t("!important", Keyword), t("@media", Keyword)]
        );
        assert_eq!(tokens("sql", "SELECT name FROM t"), vec![t("SELECT", Keyword), t("FROM", Keyword)]);
        assert_eq!(
            tokens("html", "<a href=\"x\">&amp;</a> <!-- c -->"),
            vec![
                t("a", Keyword),
                t("href", Property),
                t("\"x\"", String),
                t("&amp;", Literal),
                t("a", Keyword),
                t("<!-- c -->", Comment)
            ]
        );
    }

    /// A block comment, a long string or a tag carries to the next lines.
    #[test]
    fn what_a_line_leaves_open_carries() {
        let doc = Document::from_text("```js\nlet a = `x\ny` /* c\nd */ 1\n```\n```unknown\nx\n```").unwrap();
        let ls = lines(&doc);
        assert_eq!(ls.len(), 8);
        assert_eq!(ls[0], None, "the fence is not code");
        let js = Lang::named("js").unwrap();
        assert_eq!(ls[1], Some(CodeLine { lang: js, carry: Carry::Nothing }));
        assert_eq!(ls[2], Some(CodeLine { lang: js, carry: Carry::Str("`") }));
        assert_eq!(ls[3], Some(CodeLine { lang: js, carry: Carry::Comment }));
        assert!(ls[4..].iter().all(Option::is_none), "{ls:?}");
        let (toks, carry) = highlight("d */ 1", ls[3].unwrap());
        assert_eq!(toks, vec![(0..4, Token::Comment), (5..6, Token::Number)]);
        assert_eq!(carry, Carry::Nothing);
    }

    #[test]
    fn hostile_lines_never_panic() {
        let samples = [
            "'", "'\\", "\"\\", "$", "${", "@", "#", "<", "</", "<!--", "&", "é'é'", "'é", "0x", ".5", "a:", "\u{2028}",
        ];
        for spec in SPECS {
            let lang = Lang(SPECS.iter().position(|s| std::ptr::eq(s, spec)).unwrap());
            for carry in [Carry::Nothing, Carry::Comment, Carry::Str("\"\"\""), Carry::Tag] {
                for s in samples {
                    let (toks, _) = highlight(s, CodeLine { lang, carry });
                    for (r, _) in toks {
                        assert!(s.get(r.clone()).is_some(), "{s:?} {r:?}");
                    }
                }
            }
        }
    }
}
