//! A search typed in the search pane (operators, regular expressions, properties).
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = pyrite_engine::query::Query::parse(text, false);
    let _ = pyrite_engine::query::Query::parse(text, true);
});
