//! A `.base` file, and a formula evaluated over notes whose properties come from the input.
//! The input: the formula, a line `---`, the base, a line `---`, a note's text.
#![no_main]
use libfuzzer_sys::fuzz_target;
use pyrite_engine::bases::{base::Base, eval, expr, files};
use std::sync::Arc;

fuzz_target!(|text: &str| {
    let mut parts = text.splitn(3, "\n---\n");
    let formula = parts.next().unwrap_or("");
    let base_text = parts.next().unwrap_or("");
    let note = parts.next().unwrap_or("");
    let _ = Base::parse(base_text);
    let Ok(e) = expr::parse(formula) else { return };
    let mut row = files::FileRow::new("dir/Note.md");
    row.props = pyrite_formats::text_properties(note);
    row.links = pyrite_formats::extract_wikilinks(note).into_iter().map(|l| l.target).collect();
    let rows = vec![row, files::FileRow::new("Other.md"), files::FileRow::new("pic.png")];
    let all = files::Files::new(rows, Default::default());
    let mut formulas = eval::Formulas::new();
    formulas.insert("f".into(), expr::parse(formula));
    let ctx = eval::Ctx::new(&all, &formulas, Some(Arc::from("dir/Note.md")), None, 0);
    let _ = ctx.eval(&e);
});
