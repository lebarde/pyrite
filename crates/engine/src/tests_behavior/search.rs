//! The search pane's options (docs/behavior-parity.md, « Search options »): the notes found
//! sorted by name or date, the query explained, more context, the results copied, the selected
//! text searched, the recent searches; kept with the vault's options.

use serde_json::{Value, json};

use super::temp_vault;

fn names(r: &Value) -> Vec<String> {
    r["results"].as_array().unwrap().iter().map(|n| n["name"].as_str().unwrap().to_string()).collect()
}

fn aged(path: &std::path::Path, secs_ago: u64) {
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(secs_ago)).unwrap();
}

#[test]
fn search_results_are_sorted_explained_and_given_context() {
    let (dir, mut s) = temp_vault("search-options");
    std::fs::write(dir.join("notes/Banana.md"), "fruit entropy\n\nbefore line\n\nthe entropy here\n\nafter line\n")
        .unwrap();
    std::fs::write(dir.join("notes/apple.md"), "entropy\n").unwrap();
    std::fs::write(dir.join("notes/Cherry.md"), "nothing\n").unwrap();
    aged(&dir.join("notes/apple.md"), 3600);
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let q = json!({"query": "entropy"});
    // By name, case aside, by default (Obsidian's "File name (A to Z)").
    assert_eq!(names(&s.run("search.global", &q).unwrap()), ["apple", "Banana"]);
    s.run("search.setSort", &json!({"order": "nameDesc"})).unwrap();
    assert_eq!(names(&s.run("search.global", &q).unwrap()), ["Banana", "apple"]);
    s.run("search.setSort", &json!({"order": "modifiedNew"})).unwrap();
    assert_eq!(names(&s.run("search.global", &q).unwrap()), ["Banana", "apple"]);
    s.run("search.setSort", &json!({"order": "modifiedOld"})).unwrap();
    let r = s.run("search.global", &q).unwrap();
    assert_eq!(names(&r), ["apple", "Banana"]);
    assert_eq!(r["sort"], "modifiedOld");
    // A sort given to the command wins for this search.
    assert_eq!(
        names(&s.run("search.global", &json!({"query": "entropy", "sort": "nameAsc"})).unwrap()),
        ["apple", "Banana"]
    );
    assert!(s.run("search.setSort", &json!({"order": "sideways"})).is_err());
    // Explained.
    assert!(s.run("search.global", &q).unwrap().get("explain").is_none());
    assert_eq!(s.run("search.setExplain", &json!({})).unwrap()["explain"], true);
    let r = s.run("search.global", &json!({"query": "entropy -fruit path:notes"})).unwrap();
    assert_eq!(
        r["explain"],
        json!({"op": "all", "children": [
            {"op": "text", "value": "\"entropy\"", "caseSensitive": false},
            {"op": "not", "children": [{"op": "text", "value": "\"fruit\"", "caseSensitive": false}]},
            {"op": "path", "value": "\"notes\"", "caseSensitive": false},
        ]}),
    );
    assert_eq!(names(&r), ["apple"]);
    // More context: the lines around each one found.
    assert_eq!(s.run("search.setContext", &json!({"value": true})).unwrap()["context"], true);
    let r = s.run("search.global", &json!({"query": "\"the entropy\""})).unwrap();
    let line = &r["results"][0]["matches"][0];
    assert_eq!(line["before"], "before line");
    assert_eq!(line["after"], "after line");
    assert_eq!(s.run("search.setCollapsed", &json!({})).unwrap()["collapsed"], true);
    // Kept with the vault: opened again, the options are back.
    let mut again = crate::Session::new(pyrite_model::Document::new());
    again.access = crate::FileAccess::Unrestricted;
    again.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let o = &again.options.search;
    assert_eq!((o.sort, o.explain, o.collapsed, o.context), (crate::options::FileSort::ModifiedOld, true, true, true));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_results_are_copied_and_searches_remembered() {
    let (dir, mut s) = temp_vault("search-copy");
    std::fs::write(dir.join("notes/Banana.md"), "the entropy rises\n").unwrap();
    std::fs::write(dir.join("notes/apple.md"), "entropy\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(s.run("search.copyResults", &json!({})).is_err(), "nothing searched yet");
    s.run("workspace.showSearch", &json!({"query": "entropy"})).unwrap();
    let c = s.run("search.copyResults", &json!({})).unwrap();
    assert_eq!(c["text"], "- [[apple]]\n- [[Banana]]\n");
    let c = s.run("search.copyResults", &json!({"format": "paths", "matches": true})).unwrap();
    assert_eq!(c["text"], "- notes/apple.md\n    - entropy\n- notes/Banana.md\n    - the entropy rises\n");
    assert!(s.run("search.copyResults", &json!({"query": "absent"})).is_err());
    // The selected text, as a phrase.
    assert!(s.run("search.selection", &json!({})).is_err(), "nothing selected");
    s.run("file.open", &json!({"path": "notes/Banana.md"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 11}})).unwrap();
    let r = s.run("search.selection", &json!({})).unwrap();
    assert_eq!(r["query"], "\"the entropy\"");
    assert_eq!(s.search_query, "\"the entropy\"");
    // Recent searches: most recent first, once each, at most ten; cleared.
    for q in ["a", "b", "a"] {
        s.run("search.recent", &json!({"add": q})).unwrap();
    }
    assert_eq!(s.run("search.recent", &json!({})).unwrap()["recent"], json!(["a", "b"]));
    for i in 0..20 {
        s.run("search.recent", &json!({"add": format!("q{i}")})).unwrap();
    }
    let r = s.run("search.recent", &json!({})).unwrap();
    assert_eq!(r["recent"].as_array().unwrap().len(), crate::options::MAX_RECENT_SEARCHES);
    assert_eq!(r["recent"][0], "q19");
    assert_eq!(s.run("search.recent", &json!({"clear": true})).unwrap()["recent"], json!([]));
    let _ = std::fs::remove_dir_all(&dir);
}
