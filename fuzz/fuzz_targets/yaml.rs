//! Frontmatter: Pyrite's own YAML reader, and what it writes reads back the same.
#![no_main]
use libfuzzer_sys::fuzz_target;
use pyrite_formats::yaml;

fuzz_target!(|text: &str| {
    if let Ok(v) = yaml::parse(text) {
        let written = yaml::write(&v);
        let again = yaml::parse(&written);
        assert_eq!(again.as_ref().ok(), Some(&v), "written as:\n{written}");
    }
});
