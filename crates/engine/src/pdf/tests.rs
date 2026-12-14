use super::*;

fn read_xref(pdf: &[u8]) -> usize {
    let tail = String::from_utf8_lossy(pdf.get(pdf.len().saturating_sub(40)..).unwrap_or(&[])).to_string();
    tail.split("startxref").nth(1).and_then(|r| r.split_whitespace().next()).and_then(|n| n.parse().ok()).unwrap()
}

#[test]
fn a_note_becomes_a_valid_pdf() {
    let doc = Document::from_text(
        "# Title\nSome **bold**, *italic*, `code`, ~~gone~~, ==marked== and [[link]]. Été ✓ 漢\n- [ ] task\n- item\n> quote\n---\n```\nlet x = 1;\n```",
    )
    .unwrap();
    let (pdf, pages) = export(&doc, &Options { title: Some("My note".into()), ..Options::default() }).unwrap();
    assert_eq!(pages, 1);
    assert!(pdf.starts_with(b"%PDF-1.7"));
    let xref = read_xref(&pdf);
    assert_eq!(pdf.get(xref..xref + 4), Some(&b"xref"[..]));
    let text = String::from_utf8_lossy(&pdf);
    for needle in [
        "/Type /Catalog",
        "/Count 1",
        "/LibertinusSerif-Regular",
        "/LibertinusSerif-Bold",
        "/LibertinusSans-Bold",
        "/LiberationMono",
        "/ToUnicode",
        "/Identity-H",
    ] {
        assert!(text.contains(needle), "{needle}");
    }
    assert!(!text.contains("/LiberationSans"), "serif by default");
    // Sans throughout when asked.
    let (pdf, _) = export(&doc, &Options { serif: false, ..Options::default() }).unwrap();
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/LiberationSans-Bold") && !text.contains("/LibertinusSerif"));
    // Every object's offset in the table is where the object starts.
    let table = text.split("xref\n").last().unwrap();
    for (i, line) in table.lines().skip(2).take_while(|l| l.ends_with(" n ")).enumerate() {
        let off: usize = line.get(..10).unwrap().parse().unwrap();
        assert!(pdf[off..].starts_with(format!("{} 0 obj", i + 1).as_bytes()), "object {}", i + 1);
    }
}

/// Every content stream of a PDF, inflated.
fn contents(pdf: &[u8]) -> String {
    let mut out = String::new();
    let mut at = 0;
    while let Some(i) = pdf[at..].windows(10).position(|w| w == b">>\nstream\n") {
        let start = at + i + 10;
        let Some(len) = pdf[start..].windows(10).position(|w| w == b"\nendstream") else { break };
        if let Ok(d) = miniz_oxide::inflate::decompress_to_vec_zlib(&pdf[start..start + len]) {
            out.push_str(&String::from_utf8_lossy(&d));
        }
        at = start + len;
    }
    out
}

/// #18: code blocks in the theme's `--code-*` colours, callouts in their colour (bar and
/// title), footnotes numbered and gathered at the end as in Reading view.
#[test]
fn code_callouts_and_footnotes_are_printed_in_colour() {
    let doc = Document::from_text(
        "```rust\nfn main() { let x = 1; }\n```\n> [!warning] Careful\n> body\nClaim[^src].\n[^src]: Second\nend",
    )
    .unwrap();
    let opts = Options::default();
    let (pdf, _) = export(&doc, &opts).unwrap();
    let c = contents(&pdf);
    let pal = &opts.palette;
    let keyword = pal.code("code-keyword").unwrap();
    assert_ne!(keyword, TEXT);
    assert!(c.contains(&color_op(keyword, false)), "keywords in --code-keyword");
    assert!(c.contains(&color_op(pal.code("code-number").unwrap(), false)));
    let (warning, _) = pal.callout("callout-warning").unwrap();
    assert!(c.contains(&format!("{} {:.2}", color_op(warning, false), 56.0 + 2.0)), "the bar in its colour");
    assert!(c.matches(&color_op(warning, false)).count() >= 2, "the bar and the title");
    // The footnote's number is raised; its definition comes after the note's last line.
    assert!(c.contains(&format!("{:.2} Ts", 11.0 * 0.35)));
    let mut f = Fonts::new();
    let (end, second) = (f.encode(FontKey::Serif, "end"), f.encode(FontKey::Serif, "Second"));
    let (e, s) = (c.find(&format!("<{end}>")).unwrap(), c.find(&format!("<{second}>")).unwrap());
    assert!(e < s, "gathered at the end");
    // A dark theme prints its light colours.
    let mut dark = crate::appearance::Appearance::default();
    dark.scheme_mode = crate::appearance::SchemeMode::Dark;
    dark.rebuild();
    assert_eq!(Palette::of(&dark), *pal);
}

/// #13: a picture alone on its line is drawn at the width asked for (a pixel is ¾ point),
/// never wider than the text; an embed inside text stays text; page numbers at the foot.
#[test]
fn pictures_and_page_numbers() {
    let doc = Document::from_text("![[a.png|200]]\nsee ![[a.png]] here\n![[big.png]]").unwrap();
    let mut opts = Options { page_numbers: true, ..Options::default() };
    let pic = |w: u32, h: u32| Picture { width: w, height: h, rgb: vec![9; (w * h * 3) as usize], alpha: None };
    opts.pictures.insert("a.png|200".into(), pic(10, 5));
    opts.pictures.insert("big.png".into(), pic(4000, 1000));
    let (pdf, pages) = export(&doc, &opts).unwrap();
    assert_eq!(pages, 1);
    let c = contents(&pdf);
    assert!(c.contains("q 150.00 0 0 75.00 56.00"), "200 px asked: 150 pt wide");
    let width = A4.0 - 112.0;
    assert!(c.contains(&format!("q {width:.2} 0 0 {:.2} 56.00", width / 4.0)), "too wide: the text's width");
    assert_eq!(c.matches(" Do Q").count(), 2);
    assert!(c.contains(" 28.00 Td"), "the page number at the foot");
    assert!(!String::from_utf8_lossy(&pdf).contains("/SMask"));
    for junk in ["![[", "![[]]", "![]()", "![a](b", "![[a]] ![[b]]", "![x](![y](z))"] {
        let _ = picture_embed(junk);
    }
}

/// #13: the margin is the room around the text (a picture as wide as the text starts there);
/// page numbers keep their room at the foot even without one.
#[test]
fn the_margin_sets_the_room_around_the_text() {
    let doc = Document::from_text(
        "![[wide.png]]
Text.",
    )
    .unwrap();
    let pic = Picture { width: 4000, height: 1000, rgb: vec![9; 4000 * 1000 * 3], alpha: None };
    for (margin, at) in [(MARGIN, "56.00"), (MARGIN / 2.0, "28.00"), (0.0, "0.00")] {
        let mut opts = Options { margin, page_numbers: true, ..Options::default() };
        opts.pictures.insert("wide.png".into(), pic.clone());
        let c = contents(&export(&doc, &opts).unwrap().0);
        let width = A4.0 - 2.0 * margin;
        assert!(c.contains(&format!("q {width:.2} 0 0 {:.2} {at} ", width / 4.0)), "margin {margin}: {c}");
        // The number sits halfway down its room: never off the page.
        assert!(c.contains(" 14.00 Td") || c.contains(&format!(" {:.2} Td", margin / 2.0)), "margin {margin}");
    }
}

/// Mermaid diagrams are drawn (paths and their labels); one that can't be drawn stays code.
#[test]
fn mermaid_diagrams_are_drawn() {
    let doc =
        Document::from_text("```mermaid\ngraph TD\nStart-->Finish\n```\n```mermaid\ngraph TD\nA[oops\n```").unwrap();
    assert_eq!(figures(&doc, 11.0).len(), 1);
    let mut fonts = Fonts::new();
    let mut page = String::new();
    let (_, g) = figures(&doc, 11.0).into_iter().next().unwrap();
    draw_figure(&mut page, &mut fonts, &g, &Palette::default().mermaid, 56.0, 700.0, 1.0);
    assert!(page.contains(" B") && page.contains(" Tj ET"), "{page}");
    let (pdf, pages) = export(&doc, &Options::default()).unwrap();
    assert_eq!(pages, 1);
    assert!(pdf.starts_with(b"%PDF"));
}

/// Math (#18) is drawn from its layout in the embedded math font.
#[test]
fn math_is_drawn() {
    let doc =
        Document::from_text("Euler: $e^{i\\pi} + 1 = 0$\n$$\n\\sum_{k=1}^n k = \\frac{n(n+1)}{2}\n$$\nafter").unwrap();
    let (pdf, pages) = export(&doc, &Options::default()).unwrap();
    assert_eq!(pages, 1);
    let text = String::from_utf8_lossy(&pdf);
    for needle in ["/STIXTwoMath-Regular", "/CIDFontType0", "/FontFile3", "/Subtype /OpenType"] {
        assert!(text.contains(needle), "{needle}");
    }
    assert!(text.contains("/F6 "), "the math font is a page resource");
}

#[test]
fn long_notes_take_pages_and_long_words_are_cut() {
    let text = format!("{}\n{}", "word ".repeat(4000), "x".repeat(3000));
    let doc = Document::from_text(&text).unwrap();
    let (_, pages) = export(&doc, &Options::default()).unwrap();
    assert!(pages > 2, "{pages}");
    assert!(export(&doc, &Options { page: (1.0, f32::NAN), ..Options::default() }).is_err());
    let (_, pages) = export(&Document::new(), &Options::default()).unwrap();
    assert_eq!(pages, 1);
}

/// Strict line breaks (owner's request, 2026-11-03): a paragraph's lines print as one
/// paragraph; two spaces or a blank line break it; off, each line is a paragraph.
#[test]
fn strict_line_breaks_join_a_paragraphs_lines() {
    let doc = Document::from_text("one\ntwo  \nthree\nfour\n\n- item\nfive").unwrap();
    let texts = |strict: bool| -> Vec<String> {
        let opts = Options { strict_line_breaks: strict, ..Options::default() };
        paragraphs(&doc, &opts, 11.0)
            .iter()
            .map(|p| p.spans.iter().map(|s| s.text.as_str()).collect::<String>())
            .filter(|t| !t.trim().is_empty())
            .collect()
    };
    assert_eq!(texts(true), ["one two  ", "three four", "item", "five"], "(the bullet is drawn)");
    assert_eq!(texts(false).len(), 6);
}

/// A book's look (owner's request, 2026-11-03): prose lines fill the measure except a
/// paragraph's last; headings and code don't; apostrophes are typographic outside code.
#[test]
fn prose_is_justified_with_typographic_apostrophes() {
    let long = "l'été arrive ".repeat(30);
    let doc = Document::from_text(&format!("# A heading\n{long}\n`it's`")).unwrap();
    let opts = Options::default();
    let paras = paragraphs(&doc, &opts, 11.0);
    let mut fonts = Fonts::new();
    let body = paras.iter().find(|p| p.justify).expect("the paragraph");
    assert!(body.spans.iter().any(|s| s.text.contains("l’été")));
    let width = 400.0;
    let lines = layout::break_lines(&mut fonts, body, width);
    assert!(lines.len() > 2);
    let end = |l: &layout::PlacedLine, fonts: &mut Fonts| {
        let (x, s, _) = l.pieces.last().unwrap();
        x + fonts.width(s.font, s.text.trim_end(), layout::span_size(body, s))
    };
    for l in &lines[..lines.len() - 1] {
        assert!((end(l, &mut fonts) - width).abs() < 0.5, "a full line");
    }
    assert!(end(lines.last().unwrap(), &mut fonts) < width - 1.0, "the last one ragged");
    assert!(paras.iter().filter(|p| !p.justify).any(|p| p.spans.iter().any(|s| s.text == "A heading")));
    assert!(paras.iter().any(|p| p.spans.iter().any(|s| s.text.contains("it's"))), "code as typed");
}

/// A `$$` block in a callout (#18) is drawn in its frame: its bar goes on past the title.
#[test]
fn a_formula_in_a_callout_is_in_its_frame() {
    let bars = |text: &str| {
        let (pdf, _) = export(&Document::from_text(text).unwrap(), &Options::default()).unwrap();
        contents(&pdf).lines().filter(|l| l.ends_with("re f") && l.contains(" 2.5 ")).count()
    };
    assert_eq!(bars("> [!warning] Careful\n> $$\n> x^2\n> $$"), 2);
    assert_eq!(bars("> $$x^2$$"), 1);
    assert_eq!(bars("- item\n  $$x^2$$"), 0);
}

/// A tall inline formula (#18) makes its line taller in the PDF too: the same lines take more
/// pages with a matrix in each than with a letter.
#[test]
fn a_tall_inline_formula_makes_room_in_the_pdf() {
    let pages = |formula: &str| {
        let text = vec![format!("A line with {formula} in it."); 60].join("\n\n");
        export(&Document::from_text(&text).unwrap(), &Options::default()).unwrap().1
    };
    let (plain, tall) = (pages("$x$"), pages("$\\begin{pmatrix} a \\\\ b \\\\ c \\end{pmatrix}$"));
    assert!(tall > plain, "{plain} {tall}");
}

/// #5 review (owner's, 2026-11-04): a task's box is drawn (ticked when done), not written
/// `[x]`; a bullet is a dot where a box is, so that their texts start together; a callout's
/// title has its type's icon.
#[test]
fn boxes_bullets_and_callout_icons_are_drawn() {
    let doc = Document::from_text("- [ ] todo\n- [x] done\n- item\n\n> [!note] Title\n> body").unwrap();
    let (pdf, _) = export(&doc, &Options::default()).unwrap();
    let page = contents(&pdf);
    // Each glyph is drawn between `q` and `Q` lines.
    let mut glyphs: Vec<String> = Vec::new();
    let mut inside: Option<String> = None;
    for line in page.lines() {
        match (line, inside.as_mut()) {
            ("q", None) => inside = Some(String::new()),
            ("Q", Some(_)) => glyphs.extend(inside.take()),
            (l, Some(g)) => {
                g.push_str(l);
                g.push('\n');
            }
            _ => {}
        }
    }
    // (The fonts' streams are inflated too: only the page's text counts.)
    glyphs.retain(|g| g.is_ascii() && (g.contains(" rg") || g.contains(" RG")));
    assert_eq!(glyphs.len(), 4, "two boxes, a bullet, an icon: {glyphs:#?}");
    assert!(glyphs[0].contains(" re S") && !glyphs[0].contains("1 1 1 RG"), "an empty box");
    assert!(glyphs[1].contains(" re f") && glyphs[1].contains("1 1 1 RG"), "a ticked box");
    assert!(glyphs[2].trim_end().ends_with("c f"), "a dot");
    assert!(glyphs[3].matches(" l ").count() > 4, "the note icon's outline");
    // The texts of the three items start at the same x.
    let xs: Vec<f32> = page
        .lines()
        .filter(|l| l.starts_with("BT ") && l.contains(" Td "))
        .filter_map(|l| l.split(" Td ").next()?.split_whitespace().rev().nth(1)?.parse().ok())
        .take(3)
        .collect();
    assert!(xs.len() == 3 && xs.iter().all(|x| (x - xs[0]).abs() < 0.01), "{xs:?}");
}

/// #5 review (owner's, 2026-11-04): a table prints as a table, not its pipes: one paragraph
/// of rows (the delimiter row gone), its cells rendered, its columns' alignments kept; each
/// cell a box of the grid.
#[test]
fn tables_print_as_tables() {
    let doc = Document::from_text("Before\n| a | b |\n|:-:|--:|\n| **1** | [[x]] |\n| 3 | 4 |\nAfter").unwrap();
    let paras = paragraphs(&doc, &Options::default(), 11.0);
    let tables: Vec<_> = paras.iter().filter_map(|p| p.table.as_ref()).collect();
    assert_eq!(tables.len(), 1);
    let t = tables[0];
    use pyrite_render::table::Align;
    assert_eq!(t.aligns, [Align::Center, Align::Right]);
    let text = |cells: &[Vec<Span>]| -> Vec<String> {
        cells.iter().map(|c| c.iter().map(|s| s.text.as_str()).collect()).collect()
    };
    let rows: Vec<(bool, Vec<String>)> = t.rows.iter().map(|(h, c)| (*h, text(c))).collect();
    assert_eq!(
        rows,
        [
            (true, vec!["a".into(), "b".into()]),
            (false, vec!["1".into(), "x".into()]),
            (false, vec!["3".into(), "4".into()])
        ]
    );
    let (pdf, _) = export(&doc, &Options::default()).unwrap();
    let page = contents(&pdf);
    assert_eq!(page.matches(" re S").count(), 6, "a box for each of the six cells");
    let spans = paras.iter().flat_map(|p| {
        p.spans.iter().chain(p.table.iter().flat_map(|t| t.rows.iter().flat_map(|(_, c)| c.iter().flatten())))
    });
    assert!(spans.clone().all(|s| !s.text.contains('|')), "no pipes printed");
}

/// Columns that don't fit: those that want less than an equal share keep their width, the
/// others share what is left.
#[test]
fn table_columns_fit_the_page() {
    assert_eq!(fit_columns(&[10.0, 20.0], 100.0), [10.0, 20.0]);
    assert_eq!(fit_columns(&[10.0, 20.0, 300.0], 100.0), [10.0, 20.0, 70.0]);
    assert_eq!(fit_columns(&[200.0, 300.0], 100.0), [50.0, 50.0]);
    let w = fit_columns(&[40.0, 60.0, 500.0, 500.0], 300.0);
    assert!((w.iter().sum::<f32>() - 300.0).abs() < 0.01 && w[0] == 40.0 && w[1] == 60.0, "{w:?}");
}

/// #34: Hebrew and Arabic printed as the window shows them: a line from the right, its words in
/// their order, Arabic in its own face and shaped (joined forms written with their moves).
#[test]
fn hebrew_and_arabic_are_printed_from_the_right() {
    let doc = Document::from_text("שלום Pyrite עולם\n\nمرحبا بالعالم").unwrap();
    let opts = Options::default();
    let paras = paragraphs(&doc, &opts, 11.0);
    let mut fonts = Fonts::new();
    let width = 400.0;
    let find = |needle: &str| paras.iter().find(|p| p.spans.iter().any(|s| s.text.contains(needle))).unwrap();
    let lines = layout::break_lines(&mut fonts, find("שלום"), width);
    let words: Vec<&str> = lines[0].pieces.iter().map(|(_, s, _)| s.text.trim()).collect();
    assert_eq!(words, ["עולם", "Pyrite", "שלום"], "from the left as shown");
    let (x, _, w) = lines[0].pieces.last().unwrap();
    assert!((x + w - width).abs() < 1.0, "against the right: {}", x + w);
    let hebrew = fonts.glyph(FontKey::Serif, 'ש', 1.0).0;
    assert_ne!(hebrew, fonts.glyph(FontKey::Serif, '?', 1.0).0, "the text face draws Hebrew");
    let lines = layout::break_lines(&mut fonts, find("مرحبا"), width);
    assert!(lines[0].pieces.iter().all(|(_, s, _)| s.font == FontKey::Arabic), "Arabic in its face");
    let (pdf, _) = export(&doc, &opts).unwrap();
    assert!(String::from_utf8_lossy(&pdf).contains("/NotoSansArabic-Regular"));
    assert!(contents(&pdf).contains("] TJ"), "shaped glyphs with their moves");
}

/// #34: a right-to-left quote has its bar on the right, a list item its indent there; a table
/// whose first header cell goes right to left sets its columns from the right.
#[test]
fn right_to_left_paragraphs_and_tables_keep_to_the_right() {
    let c = |text: &str| contents(&export(&Document::from_text(text).unwrap(), &Options::default()).unwrap().0);
    let right_bar = format!("{:.2} ", A4.0 - MARGIN - 4.5);
    assert!(c("> שלום עולם").lines().any(|l| l.contains(&right_bar) && l.ends_with("re f")), "the bar on the right");
    assert!(c("> hello world").lines().any(|l| l.contains(" 58.00 ") && l.ends_with("re f")), "on the left");
    // Each cell's frame, in the order drawn: the first column's x, then the second's.
    let xs = |text: &str| -> Vec<f32> {
        c(text)
            .lines()
            .filter(|l| l.ends_with("re S"))
            .filter_map(|l| l.split(" w ").nth(1)?.split(' ').next()?.parse().ok())
            .take(2)
            .collect()
    };
    let rtl = xs("| שם | גיל |\n|---|---|\n| דן | 30 |");
    assert!(rtl[0] > rtl[1], "the first column on the right: {rtl:?}");
    let ltr = xs("| name | age |\n|---|---|\n| Dan | 30 |");
    assert!(ltr[0] < ltr[1], "{ltr:?}");
    assert!((ltr[0] - MARGIN).abs() < 0.01);
    // A header cell as wide as its word keeps it whole (a rounding cut it): the header row is
    // as tall as the other.
    let heights: Vec<String> = c("| שם | גיל |\n|---|---|\n| דן | 30 |")
        .lines()
        .filter(|l| l.ends_with("re S"))
        .filter_map(|l| l.split(" w ").nth(1)?.split(' ').nth(3).map(String::from))
        .collect();
    assert_eq!(heights.len(), 4);
    assert!(heights.iter().all(|h| *h == heights[0]), "{heights:?}");
    // A nested list item prints no `?` for its tab.
    let doc = Document::from_text("- פריט\n\t- משני").unwrap();
    let paras = paragraphs(&doc, &Options::default(), 11.0);
    assert!(paras.iter().all(|p| p.spans.iter().all(|s| !s.text.contains('\t'))), "no tab printed");
}

/// #34: a right-to-left cell under `:--` starts at its column's left; under `---` at its right
/// (where its text starts); under `:-:` in its middle.
#[test]
fn a_right_to_left_cells_alignment_is_its_columns() {
    // The x of each piece of text drawn, in order: the header's, then the body cell's.
    let xs = |delimiter: &str| -> Vec<f32> {
        let text = format!("| שלום עולם רב מאוד |\n|{delimiter}|\n| א |");
        contents(&export(&Document::from_text(&text).unwrap(), &Options::default()).unwrap().0)
            .lines()
            .filter(|l| l.ends_with("Tj ET") || l.ends_with("TJ ET"))
            .filter_map(|l| {
                let before: Vec<&str> = l.split(" Td").next()?.split(' ').collect();
                before.get(before.len().checked_sub(2)?)?.parse().ok()
            })
            .collect()
    };
    let at = |delimiter: &str| {
        let x = xs(delimiter);
        let head_left = x.iter().take(x.len() - 1).copied().fold(f32::INFINITY, f32::min);
        (x.last().copied().unwrap() - head_left, x)
    };
    let (left, x) = at(":--");
    assert!(left.abs() < 1.0, ":-- at the column's left: {x:?}");
    let (start, x) = at("---");
    assert!(start > 40.0, "--- where the text starts, at the right: {x:?}");
    let (centre, x) = at(":-:");
    assert!(centre > 10.0 && centre < start - 10.0, ":-: in the middle: {x:?}");
}
