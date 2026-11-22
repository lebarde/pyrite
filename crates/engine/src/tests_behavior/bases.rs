//! Bases (docs/behavior-parity.md, « Bases »; after 1.8.10, at the owner's request): a `.base`
//! file made, opened, its views and their settings, cells edited into the notes' frontmatter
//! with undo, rows selected, copied, pasted, a new item, the results out, a base embedded.

use std::path::Path;

use serde_json::{Value, json};

use super::temp_vault;
use crate::Session;

/// A vault of three books, indexed.
fn books(name: &str) -> (std::path::PathBuf, Session) {
    let (dir, mut s) = temp_vault(name);
    std::fs::create_dir_all(dir.join("Books")).unwrap();
    for (t, status, price) in [("Dune", "done", "12"), ("Ubik", "todo", "7"), ("Solaris", "todo", "9")] {
        let text = format!("---\nstatus: {status}\nprice: {price}\ntags:\n  - book\n---\n# {t}\n\nText of {t}.\n");
        std::fs::write(dir.join(format!("Books/{t}.md")), text).unwrap();
    }
    std::fs::write(dir.join("notes/Other.md"), "No tags.\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    (dir, s)
}

fn rows(s: &mut Session) -> Vec<String> {
    let r = s.run("bases.query", &json!({})).unwrap();
    let list: Vec<Value> = match r.get("groups") {
        Some(g) => g.as_array().unwrap().iter().flat_map(|g| g["rows"].as_array().unwrap().clone()).collect(),
        None => r["rows"].as_array().unwrap().clone(),
    };
    list.iter()
        .map(|row| row["path"].as_str().unwrap().rsplit('/').next().unwrap().trim_end_matches(".md").to_string())
        .collect()
}

fn read(dir: &Path, f: &str) -> String {
    std::fs::read_to_string(dir.join(f)).unwrap()
}

#[test]
fn a_base_is_made_filtered_computed_sorted_and_grouped() {
    let (dir, mut s) = books("bases-views");
    let r = s.run("bases.new", &json!({"name": "Library", "folder": ""})).unwrap();
    assert_eq!(r["created"], "Library.base");
    assert!(s.tabs().iter().any(|t| t.base && t.title == "Library"));
    // A new base shows every file.
    assert_eq!(rows(&mut s).len(), 5, "three books, the other note, the base itself");

    s.run("bases.setFilter", &json!({"filter": {"and": ["file.hasTag(\"book\")"]}, "global": true})).unwrap();
    assert!(
        s.run("bases.setFilter", &json!({"filter": "status ==="})).is_err(),
        "a filter that can't be read is refused"
    );
    s.run("bases.setFormula", &json!({"name": "double", "formula": "price * 2"})).unwrap();
    s.run("bases.setFormula", &json!({"name": "quad", "formula": "formula.double * 2"})).unwrap();
    let e = s.run("bases.setFormula", &json!({"name": "double", "formula": "formula.quad + 1"})).unwrap_err();
    assert!(e.to_string().contains("read itself"), "{e}");
    s.run("bases.setColumns", &json!({"columns": ["file.name", "status", "formula.quad"]})).unwrap();
    s.run("bases.setSort", &json!({"sort": [{"property": "price", "direction": "DESC"}]})).unwrap();
    assert_eq!(rows(&mut s), ["Dune", "Solaris", "Ubik"]);
    let q = s.run("bases.query", &json!({})).unwrap();
    assert_eq!(q["rows"][0]["values"]["formula.quad"], 48.0);

    s.run("bases.setLimit", &json!({"limit": 2})).unwrap();
    let q = s.run("bases.query", &json!({})).unwrap();
    assert_eq!((q["shown"].as_u64(), q["total"].as_u64()), (Some(2), Some(3)));
    s.run("bases.setLimit", &json!({"limit": 0})).unwrap();

    s.run("bases.search", &json!({"text": "sol"})).unwrap();
    assert_eq!(rows(&mut s), ["Solaris"]);
    s.run("bases.search", &json!({"text": ""})).unwrap();

    s.run("bases.setGroup", &json!({"property": "status"})).unwrap();
    s.run("bases.setSummary", &json!({"property": "formula.quad", "summary": "sum"})).unwrap();
    let q = s.run("bases.query", &json!({})).unwrap();
    let groups: Vec<&str> = q["groups"].as_array().unwrap().iter().map(|g| g["group"].as_str().unwrap()).collect();
    assert_eq!(groups, ["done", "todo"]);
    assert_eq!(q["summaries"]["formula.quad"], 112.0);
    s.run("bases.setGroupOrder", &json!({"order": ["todo"]})).unwrap();
    assert_eq!(rows(&mut s), ["Solaris", "Ubik"]);

    // Views: added, shown, made the default, renamed, never the last one removed.
    s.run("bases.addView", &json!({"layout": "kanban", "name": "Board"})).unwrap();
    s.run("bases.viewCards", &json!({})).unwrap();
    s.run("bases.setDefaultView", &json!({})).unwrap();
    s.run("bases.renameView", &json!({"name": "Covers"})).unwrap();
    let text = read(&dir, "Library.base");
    assert!(text.find("name: Covers").unwrap() < text.find("name: Table").unwrap(), "{text}");
    assert!(text.contains("type: cards") && text.contains("double: price * 2"), "{text}");
    s.run("bases.removeView", &json!({})).unwrap();
    assert!(s.run("bases.removeView", &json!({})).is_err(), "a base keeps a view");
    assert!(crate::bases::Base::parse(&read(&dir, "Library.base")).is_ok());

    // Undo takes the base's changes back one by one.
    let before = read(&dir, "Library.base");
    s.run("bases.setDisplayName", &json!({"property": "status", "name": "State"})).unwrap();
    assert!(read(&dir, "Library.base").contains("displayName: State"));
    s.run("bases.undo", &json!({})).unwrap();
    assert_eq!(read(&dir, "Library.base"), before);
    s.run("bases.redo", &json!({})).unwrap();
    assert!(read(&dir, "Library.base").contains("displayName: State"));
}

#[test]
fn cells_write_the_notes_and_undo_puts_them_back() {
    let (dir, mut s) = books("bases-cells");
    s.run("bases.new", &json!({"name": "Library", "folder": ""})).unwrap();
    s.run("bases.setFilter", &json!({"filter": "file.hasTag(\"book\") && status == \"todo\"", "global": true}))
        .unwrap();
    s.run("bases.setColumns", &json!({"columns": ["file.name", "status", "price"]})).unwrap();
    let before = read(&dir, "Books/Ubik.md");

    s.run("bases.editCell", &json!({"path": "Books/Ubik.md", "property": "price", "value": "8"})).unwrap();
    let after = read(&dir, "Books/Ubik.md");
    assert_eq!(after, before.replace("price: 7", "price: 8"), "only the property changes");
    assert!(s.run("bases.editCell", &json!({"path": "Books/Ubik.md", "property": "formula.x", "value": "1"})).is_err());
    s.run("bases.undo", &json!({})).unwrap();
    assert_eq!(read(&dir, "Books/Ubik.md"), before);

    // The keyboard's selection, copied and pasted over a column.
    s.run("bases.select", &json!({"row": 0, "col": 2})).unwrap();
    s.run("bases.select", &json!({"move": "down", "extend": true})).unwrap();
    let copied = s.run("bases.copyCells", &json!({})).unwrap();
    assert_eq!(copied["text"], "9\n7", "Solaris then Ubik, in the vault's order");
    s.run("bases.select", &json!({"row": 0, "col": 1})).unwrap();
    s.run("bases.select", &json!({"move": "down", "extend": true})).unwrap();
    s.run("bases.pasteCells", &json!({"text": "reading"})).unwrap();
    assert!(read(&dir, "Books/Solaris.md").contains("status: reading"));
    assert!(read(&dir, "Books/Ubik.md").contains("status: reading"));
    assert_eq!(rows(&mut s).len(), 0, "the filter lets them go");
    s.run("bases.undo", &json!({})).unwrap();
    assert_eq!(rows(&mut s).len(), 2, "one step puts both back");

    // An outside change isn't written over by an undo.
    s.run("bases.editCell", &json!({"path": "Books/Dune.md", "property": "status", "value": "again"})).unwrap();
    std::fs::write(dir.join("Books/Dune.md"), "changed elsewhere\n").unwrap();
    assert!(s.run("bases.undo", &json!({})).is_err());
    assert_eq!(read(&dir, "Books/Dune.md"), "changed elsewhere\n");

    // A new item takes what the filters ask for.
    let r = s.run("bases.addItem", &json!({"name": "Hyperion"})).unwrap();
    let made = r["created"].as_str().unwrap().to_string();
    let text = read(&dir, &made);
    assert!(text.contains("status: todo") && text.contains("book"), "{text}");
    assert!(rows(&mut s).contains(&"Hyperion".to_string()));

    // The results out: a CSV beside the base, the clipboard, an agent's JSON.
    let r = s.run("bases.exportCsv", &json!({})).unwrap();
    let csv = read(&dir, r["path"].as_str().unwrap());
    assert!(csv.starts_with("file name,status,price\r\n"), "{csv}");
    let md = s.run("bases.copyResults", &json!({})).unwrap();
    assert!(md["text"].as_str().unwrap().starts_with("| file name | status | price |"));
    let q = s
        .run(
            "bases.query",
            &json!({"source": "views:\n  - type: table\n    order: [file.name]\n    filters: 'price > 8'"}),
        )
        .unwrap();
    assert_eq!(q["rows"].as_array().unwrap().len(), 2, "{q}");
}

#[test]
fn a_base_is_embedded_in_a_note_and_on_a_canvas() {
    let (dir, mut s) = books("bases-embed");
    s.run("bases.new", &json!({"name": "Library", "folder": ""})).unwrap();
    s.run("file.open", &json!({"path": "notes/Other.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).ok();
    s.run("bases.embed", &json!({"path": "Library.base", "view": "Table"})).unwrap();
    s.run("bases.renderBlock", &json!({})).unwrap();
    let text = s.tab.doc.plain_text();
    assert!(text.contains("![[Library.base#Table]]") && text.contains("```base\n"), "{text}");
    s.run("canvas.new", &json!({"name": "Board"})).unwrap();
    let list = s.run("canvas.addBase", &json!({})).unwrap();
    assert_eq!(list["files"], json!(["Library.base"]));
    s.run("canvas.addBase", &json!({"path": "Library.base"})).unwrap();
    let board = s.tab.canvas.as_ref().unwrap();
    assert_eq!(board.canvas.nodes[0].file.as_deref(), Some("Library.base"));
    // Opened from the explorer, a .base file is a base's tab.
    s.run("file.open", &json!({"path": "Library.base"})).unwrap();
    assert!(s.tab.base.is_some());
    let _ = dir;
}

#[test]
fn a_base_or_a_canvas_opened_over_a_note_leaves_it_unchanged() {
    let (dir, mut s) = books("bases-over-note");
    s.run("file.open", &json!({"path": "Books/Dune.md"})).unwrap();
    s.run("bases.new", &json!({"name": "Shelf"})).unwrap();
    s.run("file.open", &json!({"path": "Books/Dune.md"})).unwrap();
    s.run("file.open", &json!({"path": "Shelf.base"})).unwrap();
    assert!(!s.tab.dirty, "a view shown is no edit");
    std::fs::write(dir.join("Board.canvas"), "{}").unwrap();
    s.run("file.open", &json!({"path": "Board.canvas"})).unwrap();
    assert!(!s.tab.dirty);
    s.run("file.open", &json!({"path": "Books/Ubik.md"})).unwrap();
}

/// A map view: the notes whose `coordinates` hold a place (a list or its text), the place
/// answered to agents; another property, the center and the zoom kept in the base.
#[test]
fn a_base_shows_its_notes_on_a_map() {
    let (dir, mut s) = books("bases-map");
    std::fs::write(dir.join("Paris.md"), "---\ncoordinates: [48.85, 2.35]\nwhere: \"35.68, 139.69\"\n---\n# Paris\n")
        .unwrap();
    std::fs::write(dir.join("Nowhere.md"), "---\ncoordinates: [95, 2]\n---\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("bases.new", &json!({"name": "Places", "folder": ""})).unwrap();
    s.run("bases.viewMap", &json!({})).unwrap();
    let q = s.run("bases.query", &json!({"path": "Places.base"})).unwrap();
    let placed: Vec<&serde_json::Value> =
        q["rows"].as_array().unwrap().iter().filter(|r| r.get("coordinates").is_some()).collect();
    assert_eq!(placed.len(), 1, "a latitude past 90 is no place: {q}");
    assert_eq!(placed[0]["coordinates"], json!([48.85, 2.35]));
    s.run("bases.setCardOptions", &json!({"coordinates": "where", "center": [45, 5], "defaultZoom": 30})).unwrap();
    assert!(s.run("bases.setCardOptions", &json!({"center": [120, 5]})).is_err());
    let base = read(&dir, "Places.base");
    assert!(base.contains("type: map") && base.contains("coordinates: where"), "{base}");
    assert!(base.contains("defaultZoom: 18"), "{base}");
    let q = s.run("bases.query", &json!({"path": "Places.base"})).unwrap();
    let placed: Vec<&serde_json::Value> =
        q["rows"].as_array().unwrap().iter().filter(|r| r.get("coordinates").is_some()).collect();
    assert_eq!(placed[0]["coordinates"], json!([35.68, 139.69]));
    let _ = std::fs::remove_dir_all(&dir);
}
