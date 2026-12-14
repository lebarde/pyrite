use egui::epaint::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, FontId, pos2};

use super::*;

/// A context with Pyrite's fonts (Liberation draws Hebrew, Noto Sans Arabic Arabic).
fn ctx() -> egui::Context {
    let ctx = egui::Context::default();
    crate::look::install_fonts(&ctx);
    for _ in 0..2 {
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
    }
    ctx
}

fn job(text: &str) -> LayoutJob {
    LayoutJob::single_section(text.into(), TextFormat::simple(FontId::proportional(14.0), Color32::WHITE))
}

fn shown(ctx: &egui::Context, text: &str, width: f32) -> shape::Shown {
    let job = job(text);
    let req = Request {
        job: &job,
        width,
        fallback: Direction::Ltr,
        base: None,
        turned: false,
        cells: &[],
        frame: Some((0.0, width, Align::Min)),
    };
    lay_out(ctx, &req).expect("right-to-left text is laid out")
}

/// Each character's left, in the text's order.
fn lefts(g: &Galley) -> Vec<f32> {
    g.rows.iter().flat_map(|r| r.row.glyphs.iter().map(move |gl| r.pos.x + gl.pos.x)).collect()
}

#[test]
fn text_without_right_to_left_is_left_to_egui() {
    let ctx = ctx();
    let job = job("Hello, Ελληνικά");
    let req = Request {
        job: &job,
        width: 300.0,
        fallback: Direction::Ltr,
        base: None,
        turned: false,
        cells: &[],
        frame: None,
    };
    assert!(lay_out(&ctx, &req).is_none());
}

#[test]
fn a_hebrew_line_reads_from_the_right_and_keeps_one_glyph_per_character() {
    let ctx = ctx();
    let s = shown(&ctx, "אב גד", 300.0);
    let g = &s.galley;
    assert_eq!(g.text(), "אב גד", "the galley's text is the text's");
    let x = lefts(g);
    assert_eq!(x.len(), 5);
    assert!(x[0] > x[1] && x[1] > x[2] && x[2] > x[3] && x[3] > x[4], "{x:?}");
    assert!(s.base_rtl && s.rtl.iter().all(|r| *r));
    // Against the right of its room.
    let right = g.rows[0].pos.x + g.rows[0].row.size.x;
    assert!((right - 300.0).abs() < 1.0, "{right}");
}

#[test]
fn hebrew_inside_a_latin_line_turns_only_itself() {
    let ctx = ctx();
    let s = shown(&ctx, "abc אב", 300.0);
    let x = lefts(&s.galley);
    assert!(x[0] < x[1] && x[1] < x[2] && x[2] < x[3], "Latin, then the space: {x:?}");
    assert!(x[4] > x[5] && x[5] > x[3], "the Hebrew word after them, from its right: {x:?}");
    assert!(!s.base_rtl && s.galley.rows[0].pos.x == 0.0);
}

#[test]
fn arabic_letters_are_joined_and_placed_from_the_right() {
    let ctx = ctx();
    let s = shown(&ctx, "سلام عليكم", 400.0);
    let g = &s.galley;
    let n = g.text().chars().count();
    assert_eq!(g.rows.iter().map(|r| r.row.glyphs.len()).sum::<usize>(), n);
    let x = lefts(g);
    // The first word on the right, its letters from the right (a lam-alef ligature shares
    // its glyph between two letters).
    assert!(x[0] > x[1] && x[1] >= x[2] && x[2] >= x[3] && x[3] > x[5], "{x:?}");
    // Caret: before the first letter, at the right; at the end, at the left.
    let first = caret_rect(g, Some(&Bidi::from(&s)), 0, false).left();
    let last = caret_rect(g, Some(&Bidi::from(&s)), n, false).left();
    assert!(first > last && first > x[0], "{first} {last}");
}

#[test]
fn a_click_puts_the_caret_by_the_side_it_lands_on() {
    let ctx = ctx();
    let s = shown(&ctx, "אב גד", 300.0);
    let (g, b) = (&s.galley, Bidi::from(&s));
    let y = g.rows[0].pos.y + 5.0;
    assert_eq!(hit(g, Some(&b), pos2(299.0, y)), 0, "the right: the start");
    assert_eq!(hit(g, Some(&b), pos2(0.0, y)), 5, "the left: the end");
    // Each caret position is found again by a click on it.
    for c in 0..=5 {
        let r = caret_rect(g, Some(&b), c, false);
        assert_eq!(hit(g, Some(&b), r.center()), c);
    }
}

#[test]
fn the_selection_of_mixed_text_is_one_rectangle_per_direction() {
    let ctx = ctx();
    let s = shown(&ctx, "abc אבג", 300.0);
    // `c` and the first Hebrew letter: apart on screen.
    let r = selection(&s.galley, Some(&Bidi::from(&s)), 2, 5, false);
    assert_eq!(r.len(), 2, "{r:?}");
    let r = selection(&s.galley, Some(&Bidi::from(&s)), 0, 7, true);
    assert_eq!(r.len(), 2, "the text, and the line break's mark: {r:?}");
}

#[test]
fn a_long_paragraph_wraps_by_its_order_each_row_from_the_right() {
    let ctx = ctx();
    let text = "אבג דהו זחט יכל מנס עפצ קרש תאב גדה וזח טיכ למנ";
    let s = shown(&ctx, text, 80.0);
    let g = &s.galley;
    assert!(g.rows.len() > 2, "{}", g.rows.len());
    assert_eq!(g.rows.iter().map(|r| r.row.glyphs.len()).sum::<usize>(), text.chars().count());
    // The first row holds the first word, at its right.
    assert_eq!(g.rows[0].row.glyphs.first().map(|gl| gl.chr), Some('א'));
    for r in &g.rows {
        assert!(!r.ends_with_newline);
        assert!(r.row.size.x <= 80.0 + 12.0, "{}", r.row.size.x);
    }
}

#[test]
fn table_cells_stay_in_their_columns() {
    let ctx = ctx();
    let format = TextFormat::simple(FontId::proportional(14.0), Color32::WHITE);
    let mut job = LayoutJob::default();
    job.append("אב", 0.0, format.clone());
    job.append("גד", 100.0, format);
    let req = Request {
        job: &job,
        width: f32::INFINITY,
        fallback: Direction::Ltr,
        base: None,
        turned: false,
        cells: &[2],
        frame: None,
    };
    let s = lay_out(&ctx, &req).expect("laid out");
    let x = lefts(&s.galley);
    assert!(x[0] > x[1] && x[1] < 100.0, "the first cell first: {x:?}");
    assert!(x[2] > x[3] && x[3] > 100.0, "the second after its room: {x:?}");
}

#[test]
fn the_plugin_puts_labels_in_order() {
    let ctx = ctx();
    install(&ctx);
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        ui.label("שלום עולם");
    });
    out.textures_delta.clear();
    let mut found = Vec::new();
    for c in &out.shapes {
        if let Shape::Text(t) = &c.shape
            && t.galley.text() == "שלום עולם"
        {
            found = lefts(&t.galley);
        }
    }
    assert_eq!(found.len(), 9);
    assert!(found[0] > found[4] && found[4] > found[5], "the first word on the right: {found:?}");
}

#[test]
fn what_a_right_to_left_word_covers_is_its_whole_width() {
    // The spell checker's wave and inline boxes take a range's extent from `rows::covered`; from
    // the glyphs' left edges by index (`x_offset`), a Hebrew word's went backwards.
    let ctx = ctx();
    let s = shown(&ctx, "abc אבג def", 300.0);
    let b = Bidi::from(&s);
    let row = &s.galley.rows[0];
    let parts = crate::rows::covered(row, 0, 4..7, |c| b.rtl(c));
    assert_eq!(parts.len(), 1, "{parts:?}");
    let x = lefts(&s.galley);
    let (x0, x1) = parts[0];
    assert!((x0 - x[6]).abs() < 0.5 && x1 > x[4] && x1 - x0 > 10.0, "{parts:?} {x:?}");
}

#[test]
fn an_arabic_word_split_by_two_styles_stays_joined() {
    let ctx = ctx();
    let width_of = |parts: &[(&str, Color32)]| {
        let mut job = LayoutJob::default();
        for (text, color) in parts {
            job.append(text, 0.0, TextFormat::simple(FontId::proportional(14.0), *color));
        }
        let req = Request {
            job: &job,
            width: f32::INFINITY,
            fallback: Direction::Ltr,
            base: None,
            turned: false,
            cells: &[],
            frame: None,
        };
        let s = lay_out(&ctx, &req).expect("laid out");
        s.galley.rows.iter().map(|r| r.row.size.x).fold(0.0f32, f32::max)
    };
    // "كلمة": its letters join, whatever colour each half has (without, its halves take
    // their final and initial forms, some 5 points wider).
    let whole = width_of(&[("كلمة", Color32::WHITE)]);
    let split = width_of(&[("كل", Color32::WHITE), ("مة", Color32::RED)]);
    assert!((whole - split).abs() < 1.0, "joined forms: {whole} {split}");
}
