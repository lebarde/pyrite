//! A Mermaid diagram: parsed, laid out, drawn.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let measure = |s: &str| s.chars().count() as f32 * 7.0;
    let m = pyrite_mermaid::Metrics { font_size: 14.0, line_height: 1.5, measure: &measure };
    let _ = pyrite_mermaid::render(text, &m);
});
