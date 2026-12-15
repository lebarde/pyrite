//! A `.canvas` file.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    if let Ok(board) = pyrite_engine::canvas::Canvas::parse(text) {
        let ids: Vec<String> = board.nodes.iter().map(|c| c.id.clone()).collect();
        let _ = pyrite_engine::canvas::layout::bounds_of(&board, &ids);
        let _ = pyrite_engine::canvas::inside(&board, &ids);
        let _ = pyrite_engine::canvas::layout::tops(&board, &ids);
    }
});
