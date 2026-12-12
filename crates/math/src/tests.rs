use super::layout::metrics;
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
    assert_eq!(
        b,
        vec![
            MathBlock { blocks: 1..4, tex: "x^2".into(), quote: 0, indent: 0 },
            MathBlock { blocks: 4..5, tex: "y".into(), quote: 0, indent: 0 }
        ]
    );
    let doc = Document::from_text("$$\\begin{aligned}\na &= b \\\\\nc &= d\n\\end{aligned}$$").unwrap();
    assert_eq!(blocks(&doc).first().map(|b| b.blocks.clone()), Some(0..4));
}

/// `$$` in a quote or a callout (gap #18): its lines start with the same `>`s, which aren't
/// TeX; a line at another depth, or out of the quote, ends it unclosed.
#[test]
fn blocks_are_found_in_quotes_and_callouts() {
    let doc = Document::from_text("> [!note] Title\n> $$\n> x^2 +\n>y\n> $$\n> $$z$$\n>> $$w$$").unwrap();
    assert_eq!(
        blocks(&doc),
        vec![
            MathBlock { blocks: 1..5, tex: "x^2 +\ny".into(), quote: 1, indent: 0 },
            MathBlock { blocks: 5..6, tex: "z".into(), quote: 1, indent: 0 },
            MathBlock { blocks: 6..7, tex: "w".into(), quote: 2, indent: 0 },
        ]
    );
    // Depths that change, or a quote that ends, leave the `$$` unclosed.
    for text in ["> $$\n>> x\n> $$", "> $$\nx\n$$", "$$\n> x\n$$"] {
        let doc = Document::from_text(text).unwrap();
        assert_eq!(blocks(&doc), vec![], "{text:?}");
    }
    assert_eq!(unquote("  > > a"), (2, "a"));
    assert_eq!(unquote("    > a"), (0, "    > a"));
}

proptest::proptest! {
    #[test]
    fn any_tex_lays_out(s in "[\\\\a-z{}^_&$()\\[\\] 0-9|.,=+-]{0,60}") {
        let l = layout(&s, true);
        proptest::prop_assert!(l.width.is_finite());
        let _ = linear(&s);
    }
}

/// `$$` under a list item (gap #18): its lines are the item's content, indented; the block
/// knows how far, so the formula is centred in the item.
#[test]
fn blocks_are_found_under_list_items() {
    let doc = Document::from_text("- item\n  $$\n  x^2\n  $$\n    1. nested\n\t$$y$$").unwrap();
    assert_eq!(
        blocks(&doc),
        vec![
            MathBlock { blocks: 1..4, tex: "x^2".into(), quote: 0, indent: 2 },
            MathBlock { blocks: 5..6, tex: "y".into(), quote: 0, indent: 4 },
        ]
    );
    assert_eq!(indent_columns(" \t x"), 6);
}
