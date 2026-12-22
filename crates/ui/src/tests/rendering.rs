//! How a note is painted: embeds, diagrams, formulas, callouts, footnotes, Reading view, and the
//! place of the text on its line.

use super::*;

/// Embeds: a picture shows (at its `|width`), a note's section shows in a frame, a missing
/// name says so; a line of only embeds shows them in its place until the caret comes.
#[test]
fn pictures_and_notes_are_embedded() {
    let (dir, mut s) = vault("embeds");
    let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]));
    img.save(dir.join("red.png")).unwrap();
    std::fs::write(dir.join("Part.md"), "# One\nfirst\n# Two\nsecond").unwrap();
    std::fs::write(dir.join("Host.md"), "top\n![[red.png]]\n![[red.png|20]] and text\n![[Part#Two]]\n![[nowhere.png]]")
        .unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "Host.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let e = |h: &Harness<'static, App>, b: usize| h.state().editor.embeds_of(b);
    assert_eq!(e(&h, 1), (vec![("image", egui::vec2(40.0, 20.0))], true));
    let (third, hidden) = e(&h, 2);
    assert_eq!(third, vec![("image", egui::vec2(20.0, 10.0))]);
    assert!(!hidden, "text beside an embed stays");
    assert_eq!(e(&h, 3).0.first().map(|x| x.0), Some("note"));
    assert_eq!(e(&h, 4).0.first().map(|x| x.0), Some("missing"));
    // The caret on the line: its source shows, the picture under it.
    h.state_mut().run("select.set", json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 1, "off": 0}}));
    h.run();
    assert!(!e(&h, 1).1);
    // Source mode shows no embeds.
    h.state_mut().run("workspace.setViewMode", json!({"mode": "source"}));
    h.run();
    assert!(e(&h, 2).0.is_empty());
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Mermaid (#18): a fence shows its diagram in place of its code while the caret is
/// outside it (always in Reading view, never in Source mode); one that can't be drawn
/// shows why; the theme knows every node painted.
#[test]
fn mermaid_fences_show_their_diagram() {
    let text =
        "top\n```mermaid\ngraph LR\nA-->|go|B((B))\nsubgraph s\nB\nend\n```\n```mermaid\ngraph LR\nA[oops\n```\nend";
    let mut s = Session::new(pyrite_engine::model::Document::from_text(text).unwrap());
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    let blocks = |h: &Harness<'static, App>| -> Vec<usize> { h.state().editor.lines.iter().map(|l| l.block).collect() };
    let e = |h: &Harness<'static, App>, b: usize| h.state().editor.embeds_of(b);
    let (shown, hidden) = e(&h, 1);
    assert_eq!(shown.first().map(|x| x.0), Some("diagram"));
    assert!(hidden, "the diagram stands for the fence's code");
    assert!(shown[0].1.y > 40.0, "{shown:?}");
    assert!(!blocks(&h).contains(&3), "the fence's other lines are hidden: {:?}", blocks(&h));
    assert_eq!(e(&h, 8).0.first().map(|x| x.0), Some("diagram-error"));
    // The caret in the fence: its source, the diagram under its last line.
    h.state_mut().run("select.set", json!({"anchor": {"block": 3, "off": 1}, "focus": {"block": 3, "off": 1}}));
    h.run();
    assert!(e(&h, 1).0.is_empty());
    assert!(blocks(&h).contains(&3));
    let (under, hidden) = e(&h, 7);
    assert_eq!(under.first().map(|x| x.0), Some("diagram"), "previewed while it is edited");
    assert!(!hidden, "the source stays");
    // A typed mistake shows at once, under the source too.
    h.state_mut().run("select.set", json!({"anchor": {"block": 9, "off": 0}, "focus": {"block": 9, "off": 0}}));
    h.run();
    assert_eq!(e(&h, 11).0.first().map(|x| x.0), Some("diagram-error"));
    h.state_mut().run("select.set", json!({"anchor": {"block": 10, "off": 6}, "focus": {"block": 10, "off": 6}}));
    h.state_mut().run("text.insert", json!({"text": "]"}));
    h.run();
    assert_eq!(e(&h, 11).0.first().map(|x| x.0), Some("diagram"), "and follows the typing: {:?}", blocks(&h));
    assert!(e(&h, 7).0.is_empty() && !e(&h, 1).0.is_empty(), "the other fence is rendered again");
    // Reading view: always the diagram; Source mode: never.
    h.state_mut().run("workspace.setViewMode", json!({"mode": "reading"}));
    h.run();
    assert_eq!(e(&h, 1).0.first().map(|x| x.0), Some("diagram"));
    h.state_mut().run("workspace.setViewMode", json!({"mode": "source"}));
    h.run();
    assert!(e(&h, 1).0.is_empty());
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
}

/// A diagram starts from an example of its type (owner's request, 2026-11-05): the button
/// of the formatting bar lists the types; the caret ends up in the source, the diagram under.
#[test]
fn a_diagram_is_inserted_from_the_formatting_bar() {
    let mut h = harness(Session::new(pyrite_engine::model::Document::from_text("text").unwrap()));
    h.run();
    h.get_by_label("Insert Diagram").click();
    h.run();
    h.get_by_label("Pie chart").click();
    h.run();
    let text = h.state().session.tab.doc.plain_text();
    assert!(text.starts_with("text\n```mermaid\npie title"), "{text}");
    let last = h.state().session.tab.doc.blocks.len() - 1;
    let shown = h.state().editor.embeds_of(last).0;
    assert_eq!(shown.first().map(|x| x.0), Some("diagram"), "{text}");
}

/// Math (#18): inline math and a `$$` block are painted as formulas (the block's other
/// lines hidden) until the caret enters them; the theme knows every node.
#[test]
fn math_is_painted_until_edited() {
    let (dir, mut s) = vault("math");
    std::fs::write(dir.join("M.md"), "intro\nArea $\\pi r^2$ and $\\foo$.\n$$\n\\frac{a}{b}\n$$\nend").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "M.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let placed = |h: &Harness<'static, App>| -> Vec<(usize, usize)> {
        h.state().editor.lines.iter().map(|l| (l.block, l.formulas())).collect()
    };
    let lines = placed(&h);
    assert!(lines.contains(&(1, 2)), "{lines:?}");
    assert!(lines.contains(&(2, 1)), "{lines:?}");
    assert!(!lines.iter().any(|(b, _)| *b == 3 || *b == 4), "the block's other lines: {lines:?}");
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    // The caret in the block shows its source.
    h.state_mut().run("select.set", json!({"anchor": {"block": 3, "off": 0}, "focus": {"block": 3, "off": 0}}));
    h.run();
    let lines = placed(&h);
    assert!(lines.contains(&(2, 0)) && lines.contains(&(3, 0)) && lines.contains(&(4, 0)), "{lines:?}");
    assert!(lines.contains(&(1, 2)), "{lines:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Reading view shows a code block's code without its ``` fences; Live Preview too, while
/// the caret is outside the block (owner's review, 2026-11-04), with room above and below the
/// code and its language at its top right; with its fences once the caret enters.
#[test]
fn reading_view_hides_code_fences() {
    let (dir, mut s) = vault("fences");
    std::fs::write(dir.join("F.md"), "a\n```rust\nfn x() {}\n```\n~~~\n```\n~~~\nb").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "F.md"})).unwrap();
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let blocks: Vec<usize> = h.state().editor.lines.iter().map(|l| l.block).collect();
    assert_eq!(blocks, vec![0, 2, 5, 7], "a ``` inside a ~~~ block is code");
    h.state_mut().run("workspace.setViewMode", json!({"mode": "livePreview"}));
    h.run();
    let blocks = |h: &Harness<'static, App>| h.state().editor.lines.iter().map(|l| l.block).collect::<Vec<_>>();
    assert_eq!(blocks(&h), vec![0, 2, 5, 7], "the caret is on the first line");
    // The code has room above and below it, and names its language at its top right.
    let style = |h: &Harness<'static, App>, b: usize| {
        h.state().editor.lines.iter().find(|l| l.block == b).map(|l| l.style().padding).unwrap()
    };
    assert!(style(&h, 2).top > 0.0 && style(&h, 2).bottom > 0.0, "{:?}", style(&h, 2));
    assert_eq!(h.state().editor.code_label_of(2).as_deref(), Some("rust"));
    assert_eq!(h.state().editor.code_label_of(5), None, "a fence without a language");
    h.state_mut().run("select.set", json!({"anchor": {"block": 2, "off": 0}, "focus": {"block": 2, "off": 0}}));
    h.run();
    assert_eq!(blocks(&h), vec![0, 1, 2, 3, 5, 7], "the caret's block shows its fences");
    assert_eq!(h.state().editor.code_label_of(2), None, "the fence names it");
    assert_eq!(style(&h, 2).top, 0.0);
    h.state_mut().run("workspace.setViewMode", json!({"mode": "source"}));
    h.run();
    assert_eq!(h.state().editor.lines.len(), 8);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Callouts (#18): the title line shows its title in the type's colour, the body its
/// text; a folded callout shows only its title until the caret enters it; the theme knows
/// every node.
#[test]
fn callouts_show_their_title_and_fold() {
    let (dir, mut s) = vault("callouts");
    std::fs::write(dir.join("C.md"), "intro\n> [!tip] Remember\n> the **body**\n\n> [!faq]-\n> hidden answer\nend")
        .unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "C.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    let shown = |h: &Harness<'static, App>| -> Vec<(usize, String)> {
        h.state().editor.lines.iter().map(|l| (l.block, l.shown_text().to_string())).collect()
    };
    let lines = shown(&h);
    let (slot, after) = (pyrite_engine::render::ICON_SLOT, pyrite_engine::render::ICON_SLOT_AFTER);
    assert!(lines.contains(&(1, format!("{slot}Remember"))), "{lines:?}");
    assert!(lines.contains(&(2, "the body".into())), "{lines:?}");
    assert!(lines.contains(&(4, format!("{slot}Faq{after}"))), "{lines:?}");
    // Each title shows its type's icon; a foldable one its chevron (folded: right).
    let names = |h: &Harness<'static, App>, b| -> Vec<&str> {
        h.state().editor.icons_of(b).into_iter().map(|(n, _)| n).collect()
    };
    assert_eq!(names(&h, 1), vec!["callout-tip"]);
    assert_eq!(names(&h, 4), vec!["callout-question", "chevron-right"]);
    assert!(!lines.iter().any(|(b, _)| *b == 5), "folded: {lines:?}");
    let tip = h.state().editor.lines.iter().find(|l| l.block == 1).map(|l| l.style().color);
    let body = h.state().editor.lines.iter().find(|l| l.block == 0).map(|l| l.style().color);
    assert_ne!(tip, body, "the title takes the type's colour");
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    // A click on the chevron unfolds it in the view; the note's text doesn't change.
    let text = h.state().session.tab.doc.plain_text();
    let chevron = h.state().editor.icons_of(4).get(1).map(|(_, p)| *p).unwrap();
    click(&mut h, chevron);
    h.run();
    assert!(shown(&h).iter().any(|(b, t)| *b == 5 && t.contains("hidden answer")), "{:?}", shown(&h));
    assert_eq!(names(&h, 4), vec!["callout-question", "chevron-down"]);
    assert_eq!(h.state().session.tab.doc.plain_text(), text);
    assert!(!h.state().session.tab.dirty);
    // Reading view: a click anywhere on the title folds it again.
    h.state_mut().run("workspace.setViewMode", json!({"mode": "reading"}));
    h.run();
    let title = h.state().editor.lines.iter().find(|l| l.block == 4).map(|l| l.screen_rect().center()).unwrap();
    click(&mut h, title);
    h.run();
    assert!(!shown(&h).iter().any(|(b, _)| *b == 5), "{:?}", shown(&h));
    h.state_mut().run("workspace.setViewMode", json!({"mode": "livePreview"}));
    h.run();
    // In Live Preview too (as Obsidian, observed): it unfolds, and folds again.
    let title = h.state().editor.lines.iter().find(|l| l.block == 4).map(|l| l.screen_rect().center()).unwrap();
    for open in [true, false] {
        click(&mut h, title);
        h.run();
        assert_eq!(shown(&h).iter().any(|(b, _)| *b == 5), open, "{:?}", shown(&h));
    }
    // The caret in the folded callout opens it.
    h.state_mut().run("select.set", json!({"anchor": {"block": 4, "off": 0}, "focus": {"block": 4, "off": 0}}));
    h.run();
    assert!(shown(&h).iter().any(|(b, t)| *b == 5 && t.contains("hidden answer")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Footnotes in Reading view (#18): numbered by first reference, their definitions gathered
/// at the end under a rule, each with a way back; a click on a number goes to its note and
/// back. Live Preview keeps labels and places.
#[test]
fn reading_view_gathers_footnotes() {
    let (dir, mut s) = vault("footnotes");
    std::fs::write(dir.join("F.md"), "[^b]: Bee.\nOne[^a] two[^b].\n[^a]: Ay.\n[^z]: Unused.\nend").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "F.md"})).unwrap();
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let shown = |h: &Harness<'static, App>| -> Vec<(usize, String)> {
        h.state().editor.lines.iter().map(|l| (l.block, l.shown_text().to_string())).collect()
    };
    let after = pyrite_engine::render::ICON_SLOT_AFTER;
    assert_eq!(
        shown(&h),
        vec![
            (1, "One1 two2.".into()),
            (4, "end".into()),
            (2, format!("1. Ay.{after}")),
            (0, format!("2. Bee.{after}")),
        ]
    );
    assert!(h.state().look.unknown.is_empty(), "{:?}", h.state().look.unknown);
    // The way back goes to the reference's line.
    let back = h.state().editor.icons_of(0).first().map(|(n, p)| (*n, *p)).unwrap();
    assert_eq!(back.0, "footnote-back");
    click(&mut h, back.1);
    assert_eq!(h.state().editor.jumped_to(), Some(1));
    // Live Preview: labels, in place.
    h.state_mut().run("workspace.setViewMode", json!({"mode": "livePreview"}));
    h.run();
    assert_eq!(shown(&h).iter().map(|(b, _)| *b).collect::<Vec<_>>(), vec![0, 1, 2, 3, 4]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's request (2026-11-03): the formatting bar belongs to the note's frame, above it by
/// default (as in a word processor); Settings › Editor puts it under the note or hides it.
#[test]
fn the_formatting_bar_sits_in_the_notes_frame() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    let first_line =
        |h: &Harness<'static, App>| h.state().editor.lines.first().map(|l| l.screen_rect().top()).expect("a line");
    let bold = h.get_by_label("Bold").rect();
    assert!(bold.bottom() <= first_line(&h), "above the note");
    let tabs = h.get_all_by_label("New tab").next().expect("New Tab").rect();
    assert!(bold.top() >= tabs.bottom(), "under the tabs, in the pane");
    h.state_mut().run("appearance.setFormatBar", json!({"position": "bottom"}));
    h.run();
    let bold = h.get_by_label("Bold").rect();
    assert!(bold.top() >= first_line(&h), "under the note");
    let status = h.get_by_label("Live Preview").rect();
    assert!(bold.bottom() <= status.top());
    h.state_mut().run("appearance.setFormatBar", json!({"position": "hidden"}));
    h.run();
    assert!(h.query_by_label("Bold").is_none());
}

/// Strict line breaks in Reading view (owner's request, 2026-11-03): a paragraph's second
/// line goes on after the first one's text, on its row; a click on its link follows it.
#[test]
fn strict_line_breaks_join_lines_in_reading_view() {
    let (dir, mut s) = vault("strict");
    std::fs::write(dir.join("A.md"), "one\ntwo [[B]]\n\nthree").unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let at = |h: &Harness<'static, App>, block, off| {
        let doc = &h.state().session.tab.doc;
        h.state().editor.point_of(doc, pyrite_engine::model::Pos::new(block, off)).expect("placed")
    };
    assert!(at(&h, 1, 0).y > at(&h, 0, 3).y + 4.0, "off: each line on its own row");
    h.state_mut().run("editor.setStrictLineBreaks", json!({"value": true}));
    h.run();
    let (end, next) = (at(&h, 0, 3), at(&h, 1, 0));
    assert!((next.y - end.y).abs() < 1.0 && next.x > end.x, "{end:?} {next:?}");
    assert!(at(&h, 3, 0).y > next.y + 4.0, "a blank line starts a paragraph");
    let link = at(&h, 1, 7) - egui::vec2(3.0, 0.0);
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos: link,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        });
        if !pressed {
            // Gone: resting on B's own link, it would open its preview.
            h.input_mut().events.push(egui::Event::PointerGone);
        }
        h.run();
    }
    let path = h.state().session.tab.path.clone();
    assert!(path.as_ref().is_some_and(|p| p.ends_with("sub/B.md")), "{path:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every border of a table shows (owner's bug, 2026-11-03: the columns had none): each row is
/// as wide as its columns, a border between each cell and the next, the row's own around.
#[test]
fn a_tables_columns_have_borders() {
    let doc = pyrite_engine::model::Document::from_text("intro\n| A | Bee |\n| --- | --- |\n| 1 | 2 |").unwrap();
    let mut s = Session::new(doc);
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
    let mut h = harness(s);
    h.run();
    let (cells, frame) = h.state().editor.table_cells(3).expect("a rendered row");
    assert_eq!(cells.len(), 2);
    assert!((cells[0].right() - cells[1].left()).abs() < 0.5, "the cells meet at a column border");
    assert!(frame.right() < 600.0, "the row stops at its last column, not at the note's edge");
    assert!((frame.right() - cells[1].right()).abs() < 2.0);
    let (head, _) = h.state().editor.table_cells(1).expect("the header");
    assert_eq!(head.iter().map(|r| r.left()).collect::<Vec<_>>(), cells.iter().map(|r| r.left()).collect::<Vec<_>>());
    let td = h.state_mut().look.style(&[
        pyrite_engine::style::Node::new("editor"),
        pyrite_engine::style::Node::new("tr"),
        pyrite_engine::style::Node::new("td"),
    ]);
    assert!(td.border_width.right > 0.0, "the default theme draws the column borders");
}

/// #18: a tall inline formula (a matrix) makes its line taller, above and below its text, so
/// it doesn't run into the lines around it; a small one leaves its line as it is.
#[test]
fn a_tall_inline_formula_makes_room_for_itself() {
    let doc = pyrite_engine::model::Document::from_text(
        "plain\nA $\\begin{pmatrix} a \\\\ b \\\\ c \\end{pmatrix}$ b\nsmall $x^2$\nplain",
    )
    .unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let heights: Vec<f32> = h.state().editor.lines.iter().map(|l| l.rect().height()).collect();
    let [plain, tall, small, last] = heights[..] else { panic!("{heights:?}") };
    assert!(tall > 2.0 * plain, "{heights:?}");
    // (An exponent's line was already a little taller.)
    assert!(small - plain < 3.0 && (last - plain).abs() < 0.5, "{heights:?}");
}

/// Inline code sits on the line's baseline, in a box around its glyphs (owner's review,
/// 2026-11-04: its background ran under the line, its text lower than the rest).
#[test]
fn inline_code_sits_on_the_baseline_in_its_own_box() {
    let doc = pyrite_engine::model::Document::from_text("plain\nA list with `some code` and ==marked== words").unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let (boxes, baselines) = h.state().editor.inline_boxes_of(1);
    assert_eq!(boxes.len(), 2, "the code and the highlight");
    let line = h.state().editor.lines.iter().find(|l| l.block == 1).map(|l| l.rect()).unwrap();
    let first = baselines.first().copied().unwrap();
    assert!(baselines.iter().all(|b| (b - first).abs() < 0.5), "{baselines:?}");
    for b in &boxes {
        // Around the glyphs, inside the line: the row's leading is left out of it.
        assert!(b.top() >= line.top() + 2.0 && b.bottom() <= line.bottom(), "{b:?} in {line:?}");
        assert!(b.top() < first && b.bottom() > first, "{b:?} baseline {first}");
    }
}

/// A line's leading is shared above and below its text, as in CSS: a table's cell and a
/// callout's box hold their text in the middle (owner's review, 2026-11-04: egui put it all
/// under the text). The last line of a callout has room under it, as its title above it.
#[test]
fn text_sits_in_the_middle_of_its_line() {
    let doc = pyrite_engine::model::Document::from_text(
        "A paragraph\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n> [!note] Title\n> One\n> Two",
    )
    .unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    for block in [0, 2, 4, 6, 7, 8] {
        let (room, top, bottom) = h.state().editor.text_band_of(block).unwrap();
        let (above, below) = (top - room.top(), room.bottom() - bottom);
        assert!(above > 1.0 && (above - below).abs() <= 1.5, "line {block}: {above} above, {below} below");
    }
    let pad = |b: usize| h.state().editor.lines.iter().find(|l| l.block == b).unwrap().style().padding;
    assert!(pad(6).top > 0.0 && pad(6).bottom == 0.0 && pad(7).bottom == 0.0, "{:?} {:?}", pad(6), pad(7));
    assert_eq!(pad(8).bottom, pad(6).top, "the callout's last line");
}

/// A task's box and a callout's icon are centred on the text's capitals, not on the line's
/// height with its leading (owner's review, 2026-11-04: they sat low).
#[test]
fn boxes_and_icons_are_centred_on_the_text() {
    let doc = pyrite_engine::model::Document::from_text("- [ ] Task\n- [x] Done\n\n> [!note] Title\n> Body").unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let em = h.state().editor.lines[0].style().font_size;
    for block in [0, 1, 3] {
        let (marks, baseline) = h.state().editor.marks_of(block);
        let (mark, baseline) = (marks.first().copied().expect("a mark"), baseline.unwrap());
        let (_, top, _) = h.state().editor.text_band_of(block).unwrap();
        // Half a capital (0.36 em) above the baseline; the row's middle is lower.
        let want = baseline - 0.36 * em;
        assert!((mark.center().y - want).abs() < 1.0, "line {block}: {mark:?}, baseline {baseline}");
        assert!(mark.top() > top - 3.0 && mark.bottom() < baseline + 0.25 * em, "line {block}: {mark:?}");
    }
}

/// A list item's text starts where a task's does: the bullet is drawn in the room of a box,
/// its dot where the box's centre is (owner's review, 2026-11-04: 6px apart).
#[test]
fn bullets_and_tasks_line_up() {
    let doc = pyrite_engine::model::Document::from_text("- [ ] task\n- item\n- [x] done").unwrap();
    let mut s = Session::new(doc);
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let mut h = harness(s);
    h.run();
    let (ed, doc) = (&h.state().editor, &h.state().session.tab.doc);
    let starts = [ed.x_of(doc, 0, 6), ed.x_of(doc, 1, 2), ed.x_of(doc, 2, 6)].map(Option::unwrap);
    assert!(starts.iter().all(|x| (x - starts[0]).abs() < 0.5), "{starts:?}");
    let (boxes, _) = ed.marks_of(0);
    let dot = ed.bullets_of(1);
    assert_eq!(dot.len(), 1);
    assert!((dot[0].x - boxes[0].center().x).abs() < 0.5, "{dot:?} {boxes:?}");
}

/// A panel's snippet (a backlink, a search result) shows the line rendered: links by their
/// text, tags and emphasis styled, the Markdown syntax hidden; the hits (here the link to the
/// open note) on their background (owner's review, 2026-11-04: `[[Accueil]]` showed as typed).
#[test]
fn snippets_show_their_line_rendered() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    let text = "Back to [[Home]], see **this** #tag";
    let hit = egui::Color32::YELLOW;
    let job = crate::editor::snippet_job(&mut h.state_mut().look, text, 12.0, &[(8, 16)], hit);
    assert_eq!(job.text, "Back to Home, see this #tag");
    let lit: String = job
        .sections
        .iter()
        .filter(|s| s.format.background == hit)
        .filter_map(|s| job.text.get(s.byte_range.start.0..s.byte_range.end.0))
        .collect();
    assert_eq!(lit, "Home");
    assert!(job.sections.iter().all(|s| s.format.font_id.size == 12.0));
    let colours: std::collections::HashSet<_> = job.sections.iter().map(|s| s.format.color).collect();
    assert!(colours.len() > 1, "the link and the tag in their colour");
}

/// A canvas card's done task is struck through, not underlined: its text, scaled with the board,
/// keeps a line height to its size, so egui's strike (half the row's height) crosses the letters
/// (seen in the launch screenshots, 2026-12-14).
#[test]
fn a_card_strikes_its_done_task_through_the_letters() {
    let mut h = harness(Session::new(sample_document()));
    h.run();
    let job = crate::editor::markdown_job(&mut h.state_mut().look, "- [x] Done\n- [ ] Open", 400.0, 0.5);
    let struck: Vec<_> = job.sections.iter().filter(|s| s.format.strikethrough != egui::Stroke::NONE).collect();
    assert!(!struck.is_empty(), "the done task is struck");
    for s in &job.sections {
        let (size, height) = (s.format.font_id.size, s.format.line_height.unwrap_or(0.0));
        assert!(height < size * 2.5, "a line height to the scaled size: {size} {height}");
    }
}

/// #18: in Live Preview, a `$$` block being edited shows its formula under its last line, where
/// it will show once the caret leaves; not in Source mode, nor once the caret is elsewhere.
#[test]
fn an_edited_formula_is_previewed_under_its_source() {
    let doc = pyrite_engine::model::Document::from_text("Before.\n$$\n\\frac{a}{b}\n$$\nAfter.").unwrap();
    let mut s = Session::new(doc);
    s.run("select.set", &json!({"anchor": {"block": 2, "off": 1}, "focus": {"block": 2, "off": 1}})).unwrap();
    let mut h = harness(s);
    h.run();
    assert_eq!(h.state().editor.previewed(), vec![3]);
    // The line after the block comes under the preview, the height of a fraction lower.
    let gap = |h: &Harness<'static, App>| {
        let rect = |b: usize| h.state().editor.lines.iter().find(|l| l.block == b).map(|l| l.rect()).unwrap();
        rect(4).top() - rect(3).bottom()
    };
    let (font, previewed) = (h.state().editor.lines[0].rect().height(), gap(&h));
    assert!(previewed > 1.5 * font, "{previewed} {font}");
    h.state_mut().session.run("workspace.setViewMode", &json!({"mode": "source"})).unwrap();
    h.run();
    assert_eq!(h.state().editor.previewed(), Vec::<usize>::new());
    assert!(gap(&h) < font, "{}", gap(&h));
    h.state_mut().session.run("workspace.setViewMode", &json!({"mode": "livePreview"})).unwrap();
    h.state_mut()
        .session
        .run("select.set", &json!({"anchor": {"block": 4, "off": 0}, "focus": {"block": 4, "off": 0}}))
        .unwrap();
    h.run();
    assert_eq!(h.state().editor.previewed(), Vec::<usize>::new());
}

#[test]
fn the_line_numbers_take_a_margin_and_the_readable_width_lets_go() {
    let doc = pyrite_engine::model::Document::from_text("first\nsecond").unwrap();
    // Wide enough that the readable width is narrower than the pane.
    let mut h =
        Harness::builder().with_size(egui::vec2(1800.0, 600.0)).build_ui_state(frame, App::new(Session::new(doc)));
    h.run();
    let bare = h.state().editor.lines.first().map(|l| l.origin.x).unwrap();
    h.state_mut().run("editor.setLineNumbers", json!({"value": true}));
    h.run();
    let numbered = h.state().editor.lines.first().map(|l| l.origin.x).unwrap();
    assert!(numbered > bare, "the text moves right of the numbers: {bare} then {numbered}");
    h.state_mut().run("editor.setLineNumbers", json!({"value": false}));
    h.state_mut().run("editor.setReadableLength", json!({"value": false}));
    h.run();
    let wide = h.state().editor.lines.first().map(|l| l.origin.x).unwrap();
    assert!(wide < bare, "without the readable width the note starts at the pane's left: {bare} then {wide}");
}

/// A note presented: its slide over the window, the arrows' keys and the buttons turn the
/// pages, Escape ends; the note's keys don't reach it meanwhile.
#[test]
fn a_presentation_turns_its_pages_and_ends() {
    let mut s = Session::new(sample_document());
    s.tab.doc = pyrite_engine::model::Document::from_text("# One\n---\n# Two\n---\n# Three").unwrap();
    s.run("slides.start", &json!({})).unwrap();
    let mut h = harness(s);
    h.run();
    let slide = |h: &Harness<'static, App>| h.state().session.presentation.as_ref().map(|p| p.index);
    h.key_press(Key::ArrowRight);
    h.run();
    assert_eq!(slide(&h), Some(1));
    h.get_by_label("Next Slide").click();
    h.run();
    assert_eq!(slide(&h), Some(2));
    h.key_press(Key::Home);
    h.run();
    assert_eq!(slide(&h), Some(0));
    assert!(!h.state().session.tab.dirty, "the note is untouched");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(slide(&h), None);
}

/// What shows a note without being its editor (a presentation, a page preview, the chat) is in
/// Reading view, whatever the note's own view: in Source mode, their Markdown showed raw.
#[test]
fn a_presentation_shows_no_syntax_in_source_mode() {
    let doc = pyrite_engine::model::Document::from_text("some **bold** text").unwrap();
    for mode in ["source", "livePreview", "reading"] {
        let mut h = harness(Session::new(doc.clone()));
        h.state_mut().run("workspace.setViewMode", json!({"mode": mode}));
        h.state_mut().run("slides.start", json!({}));
        h.run_steps(3);
        let texts: Vec<String> = super::transition::shapes(&h)
            .iter()
            .filter_map(|s| if let egui::Shape::Text(t) = s { Some(t.galley.text().to_string()) } else { None })
            .filter(|t| t.contains("bold"))
            .collect();
        // (The note itself may show under the slide.)
        assert_eq!(texts.last().map(String::as_str), Some("some bold text"), "{mode}");
    }
}
