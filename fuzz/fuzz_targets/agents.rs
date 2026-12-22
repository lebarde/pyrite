//! A vault's `AGENTS.md`: the commands it defines, what is left for the model, a prompt filled.
#![no_main]
use libfuzzer_sys::fuzz_target;
use pyrite_engine::slash;

fuzz_target!(|text: &str| {
    let found = slash::read(text, slash::AGENTS);
    for command in &found.commands {
        assert!(!command.prompt.is_empty() && !command.name.contains('/'));
        let _ = slash::filled(&command.prompt, text);
    }
    // What is left defines nothing more: a command never reaches the model uncalled.
    // (A definition that opens a code block takes its fence with it: what followed reads anew.)
    if !text.contains("```") && !text.contains("~~~") {
        let left = slash::read(&found.told, slash::AGENTS);
        assert!(left.commands.is_empty(), "{:?}", left.commands);
    }
    let _ = slash::is_the_persons(text);
});
