//! Vim key notation, as `.obsidian.vimrc` mappings write it.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = pyrite_engine::keymap::keys::parse(text);
});
