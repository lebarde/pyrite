//! A formula, inline and displayed.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = pyrite_math::layout(text, false);
    let _ = pyrite_math::layout(text, true);
});
