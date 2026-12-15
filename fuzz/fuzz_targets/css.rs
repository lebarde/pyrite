//! A theme or a snippet from the vault's `.obsidian` folder.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = pyrite_style::parse(text);
    let _ = pyrite_style::parse_linted(text);
    let _ = pyrite_style::parse::parse_selector(text);
});
