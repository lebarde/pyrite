//! HTML on the clipboard, pasted as Markdown.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = pyrite_engine::html_paste::to_markdown(text);
});
