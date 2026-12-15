//! A note's text: parsed, written back byte for byte, every line rendered in each mode, its
//! links, tags, properties, formulas and diagrams found.
#![no_main]
use libfuzzer_sys::fuzz_target;
use pyrite_formats::Format;
use pyrite_render::Mode;

fuzz_target!(|bytes: &[u8]| {
    let Ok(text) = std::str::from_utf8(bytes) else { return };
    if let Ok(doc) = pyrite_formats::read(Format::Markdown, bytes) {
        // A note Pyrite opens and saves untouched keeps its bytes (its line ends made one kind
        // when they were mixed: Pyrite writes the first's).
        let back = pyrite_formats::write(Format::Markdown, &doc).expect("writes");
        let crlf = text.matches("\r\n").count();
        let mixed = crlf > 0 && crlf != text.matches('\n').count() || text.replace("\r\n", "").contains('\r');
        if !mixed {
            assert_eq!(back, bytes, "a note is written back as it was read");
        }
        for block in &doc.blocks {
            for mode in [Mode::Source, Mode::LivePreview, Mode::Reading] {
                let _ = pyrite_render::render_line(block, mode, false);
                let _ = pyrite_render::render_line(block, mode, true);
            }
            let _ = pyrite_render::footnote_def(&block.text);
        }
        let _ = pyrite_math::blocks(&doc);
        let _ = pyrite_mermaid::fences(&doc);
        let _ = pyrite_formats::property_order(&doc);
        let _ = pyrite_formats::frontmatter_source(&doc);
    }
    let _ = pyrite_formats::extract_wikilinks(text);
    let spans = pyrite_formats::wikilink_spans(text);
    for (range, _) in spans {
        assert!(text.get(range).is_some(), "a link's span is on char boundaries");
    }
    let _ = pyrite_formats::markdown_link_spans(text);
    let _ = pyrite_formats::extract_tags(text);
    let _ = pyrite_formats::text_properties(text);
    let _ = pyrite_formats::percent_decode(text);
});
