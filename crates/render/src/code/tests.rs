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
    assert_eq!(tokens("yaml", "font-size: 12 # c"), vec![t("font-size", Property), t("12", Number), t("# c", Comment)]);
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
    let samples =
        ["'", "'\\", "\"\\", "$", "${", "@", "#", "<", "</", "<!--", "&", "é'é'", "'é", "0x", ".5", "a:", "\u{2028}"];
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
