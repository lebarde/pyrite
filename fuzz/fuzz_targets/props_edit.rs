//! A property added or changed in a note's frontmatter leaves the others as they were (their
//! YAML values; their text may be rewritten).
#![no_main]
use libfuzzer_sys::fuzz_target;
use pyrite_engine::Session;
use pyrite_formats::yaml::{self, Yaml};
use pyrite_model::Document;
use serde_json::json;

fn without(y: Yaml, key: &str) -> Vec<(String, Yaml)> {
    match y {
        Yaml::Map(m) => m.into_iter().filter(|(k, _)| k != key).collect(),
        _ => Vec::new(),
    }
}

fuzz_target!(|front: &str| {
    if front.contains("\n---") || front.starts_with("---") {
        return;
    }
    let Ok(Yaml::Map(before)) = yaml::parse(front) else { return };
    let Ok(doc) = Document::from_text(&format!("---\n{front}\n---\nBody\n")) else { return };
    let mut s = Session::new(doc);
    let first = before.first().map(|(k, _)| k.clone());
    let edits = [
        ("props.addProperty", json!({"key": "zzfuzz", "value": "v"}), "zzfuzz".to_string()),
        (
            "props.editProperty",
            json!({"key": first.clone().unwrap_or_default(), "value": "w"}),
            first.unwrap_or_default(),
        ),
    ];
    for (id, params, key) in edits {
        let old = yaml::parse(&pyrite_formats::frontmatter_source(&s.tab.doc)).unwrap_or(Yaml::Null);
        // The property it says it changed: a name with white space around it may mean another.
        let Ok(done) = s.run(id, &params) else { continue };
        let key = done.get("key").and_then(|k| k.as_str()).map_or(key, String::from);
        let source = pyrite_formats::frontmatter_source(&s.tab.doc);
        let new = yaml::parse(&source).unwrap_or_else(|e| panic!("{e:?} reading:\n{source}"));
        assert_eq!(without(new, &key), without(old, &key), "after {id}, the frontmatter:\n{source}");
    }
});
