use std::path::PathBuf;

use serde_json::{Value, json};

use super::*;
use crate::model::Document;

/// Our own notes, of known subjects (`crates/atlas/src/tests`): each `=== subject | title`, then its text.
const NOTES: &str = include_str!("../../../atlas/src/tests/notes_en.txt");

/// A vault of these notes, in no folder that says their subject, and its session, which keeps its maps.
fn vault(name: &str) -> (PathBuf, Session) {
    let dir = std::env::temp_dir().join(format!("pyrite-map-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("vault")).unwrap();
    for note in NOTES.split("=== ").skip(1) {
        let (head, body) = note.split_once('\n').unwrap();
        let title = head.split_once(" | ").unwrap().1;
        std::fs::write(dir.join("vault").join(format!("{title}.md")), body).unwrap();
    }
    let s = opened(&dir);
    (dir, s)
}

fn opened(dir: &std::path::Path) -> Session {
    let mut s = Session::new(Document::new());
    s.maps = Some(dir.join("cache"));
    s.run("vault.open", &json!({"path": dir.join("vault").to_str().unwrap()})).unwrap();
    s
}

fn subject(path: &str) -> &'static str {
    let title = path.trim_end_matches(".md");
    let heads = NOTES.split("=== ").skip(1).filter_map(|n| n.lines().next()?.split_once(" | "));
    heads.into_iter().find(|(_, t)| *t == title).map_or("?", |(s, _)| s)
}

fn paths(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|n| n["path"].as_str().unwrap().to_string()).collect()
}

#[test]
fn a_question_goes_among_the_notes_that_answer_it() {
    let (dir, mut s) = vault("question");
    for (question, wanted) in [
        ("kneading the dough of a loaf", "bread"),
        ("planets in the telescope", "stars"),
        ("senate and citizens", "rome"),
    ] {
        let r = s.run("map.search", &json!({"query": question})).unwrap();
        let near = paths(&r["near"]);
        assert_eq!(subject(&near[0]), wanted, "{question}: {near:?}");
        let map = shown(&s).unwrap();
        let first = map.notes[map.find(&near[0]).unwrap()].at;
        let (x, y) = (r["x"].as_f64().unwrap() as f32, r["y"].as_f64().unwrap() as f32);
        assert!((first.0 - x).hypot(first.1 - y) < 200.0, "{question}: {first:?} {x} {y}");
    }
    // A word of one note alone isn't one of the map's: the note that says it answers.
    let r = s.run("map.search", &json!({"query": "Frontinus"})).unwrap();
    assert_eq!(paths(&r["near"]), ["Aqueducts.md"]);
    let r = s.run("map.search", &json!({"query": "zzyzx"})).unwrap();
    assert_eq!((r["found"].clone(), s.vault_map.question.clone()), (json!(false), None));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn related_notes_put_first_those_not_linked_yet() {
    let (dir, mut s) = vault("related");
    let root = dir.join("vault");
    let body = std::fs::read_to_string(root.join("Rye and spelt.md")).unwrap();
    std::fs::write(root.join("Rye and spelt.md"), format!("{body}\nSee [[Sourdough starter]].\n")).unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    let r = s.run("link.related", &json!({"path": "Sourdough starter.md"})).unwrap();
    let all = r["related"].as_array().unwrap();
    let linked: Vec<bool> = all.iter().map(|n| n["linked"].as_bool().unwrap()).collect();
    assert!(!linked[0] && linked.is_sorted(), "{r}");
    assert_eq!(subject(all[0]["path"].as_str().unwrap()), "bread", "{r}");
    let last = all.last().unwrap();
    assert_eq!((last["path"].as_str(), last["linked"].as_bool()), (Some("Rye and spelt.md"), Some(true)), "{r}");
    assert!(last["words"].as_array().unwrap().iter().any(|w| w == "Rye" || w == "flour"), "{r}");
    assert!(s.run("link.related", &json!({"path": "Nowhere.md"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The graph's commands answer the map: a region for each note, the regions' names, a picture.
#[test]
fn the_graph_is_laid_out_on_the_map() {
    let (dir, mut s) = vault("graph");
    assert_eq!(s.run("graph.data", &json!({})).unwrap().get("regions"), None, "by its links until told otherwise");
    let r = s.run("graph.data", &json!({"map": true})).unwrap();
    assert!(r["regions"].as_array().unwrap().len() >= 4, "{}", r["regions"]);
    assert!(r["nodes"].as_array().unwrap().iter().any(|n| n["region"] == json!(0)));
    let svg = s.run("graph.exportSvg", &json!({"map": true})).unwrap();
    let svg = svg["svg"].as_str().unwrap();
    let word = r["regions"][0]["words"][0].as_str().unwrap();
    assert!(svg.contains("<path d=\"M") && svg.contains(&format!(">{word}</text>")));
    // Kept with the vault.
    s.run("graph.openMap", &json!({})).unwrap();
    let mut again = opened(&dir);
    assert!(again.run("graph.data", &json!({})).unwrap().get("regions").is_some());
    let one = again.run("map.regions", &json!({"region": 0})).unwrap();
    assert_eq!(one["paths"].as_array().unwrap().len() as u64, one["notes"].as_u64().unwrap());
    assert!(again.run("map.regions", &json!({"region": 999})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The next session finds the map again, and an edit moves the note edited alone.
#[test]
fn the_map_is_found_again_and_stays_put() {
    let (dir, mut s) = vault("kept");
    let first = current(&mut s).unwrap();
    let mut again = opened(&dir);
    // (Its cache is what is read: without the places in it, the test would only show that drawing is stable.)
    let files = std::fs::read_dir(dir.join("cache")).unwrap().count();
    assert_eq!(files, 1);
    again.run("file.open", &json!({"path": "Slugs.md"})).unwrap();
    again.run("text.insert", &json!({"text": "Lettuce and compost. "})).unwrap();
    again.run("file.save", &json!({})).unwrap();
    let then = current(&mut again).unwrap();
    assert_eq!(then.changes(), 1);
    let moved: Vec<&str> =
        first.notes.iter().zip(&then.notes).filter(|(a, b)| a.at != b.at).map(|(a, _)| a.id.as_str()).collect();
    assert!(moved.is_empty() || moved == ["Slugs.md"], "{moved:?}");
    // Drawn from nothing: no note counts as changed any more.
    again.run("map.redraw", &json!({})).unwrap();
    assert_eq!(shown(&again).unwrap().changes(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A window's thread never draws: its commands take the last map, or say that it comes.
#[test]
fn a_window_is_never_held() {
    let (dir, mut s) = vault("window");
    s.vault_map.background = true;
    let e = s.run("map.regions", &json!({})).unwrap_err();
    assert!(matches!(e, CmdError::Disabled(_)) && s.vault_map.wanted, "{e}");
    let done = work(&mut s).unwrap().run(&|_| true).unwrap();
    take(&mut s, done);
    assert!(work(&mut s).is_none() && !s.vault_map.wanted);
    s.run("map.regions", &json!({})).unwrap();
    // Told to stop, it gives nothing.
    s.run("map.redraw", &json!({})).unwrap();
    assert!(work(&mut s).unwrap().run(&|_| false).is_none());
    // Another vault: the map is no longer this one's.
    s.vault_root = Some(dir.clone());
    assert!(shown(&s).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Vectors from elsewhere: a source that knows the subjects, whatever the words, draws them as regions.
#[test]
fn vectors_given_from_outside_draw_the_map() {
    let (dir, mut s) = vault("vectors");
    let missing = s.run("map.missingVectors", &json!({"model": "scripted"})).unwrap();
    let notes = missing["notes"].as_array().unwrap();
    assert_eq!(missing["missing"], json!(42));
    assert!(notes[0]["text"].as_str().unwrap().len() > 40);
    assert!(s.run("map.setSource", &json!({"model": "scripted"})).is_err(), "no vectors yet");
    let subjects = ["bread", "stars", "garden", "bicycle", "rome", "music"];
    let vector = |i: usize, path: &str| -> Vec<f32> {
        let own = subjects.iter().position(|x| *x == subject(path)).unwrap();
        let noise = |j: usize| ((i * 31 + j * 17) % 13) as f32 * 0.02;
        (0..32).map(|j| if j == own { 1.0 } else { 0.3 + noise(j) }).collect()
    };
    let mut given: Vec<Value> = notes
        .iter()
        .enumerate()
        .map(|(i, n)| json!({"path": n["path"], "of": n["of"], "vector": vector(i, n["path"].as_str().unwrap())}))
        .collect();
    // One is late: it stands among the notes whose words are near its own.
    let late = given.pop().unwrap();
    given.push(json!({"path": "Nowhere.md", "of": "0", "vector": [1.0]}));
    let r = s.run("map.giveVectors", &json!({"model": "scripted", "notes": given})).unwrap();
    assert_eq!((r["kept"].clone(), r["refused"].clone()), (json!(41), json!(["Nowhere.md"])));
    s.run("map.setSource", &json!({"model": "scripted"})).unwrap();
    let map = current(&mut s).unwrap();
    assert_eq!(map.model(), "scripted");
    assert_eq!(map.regions.len(), 6);
    let region = |path: &str| map.notes[map.find(path).unwrap()].region;
    for n in map.notes.iter().filter(|n| Some(&*n.id) != late["path"].as_str()) {
        let same = map.notes.iter().find(|m| subject(&m.id) == subject(&n.id)).unwrap();
        assert_eq!(region(&n.id), region(&same.id), "{}", n.id);
    }
    // Kept for the model: a note that changed is the only one asked for again.
    std::fs::write(dir.join("vault/Pedal.md"), "Half pedal, always.").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    let left = s.run("map.missingVectors", &json!({"model": "scripted"})).unwrap();
    let left = paths(&left["notes"]);
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.contains(&"Pedal.md".into()));
    // Back to the words.
    s.run("map.setSource", &json!({"model": ""})).unwrap();
    assert_eq!(current(&mut s).unwrap().model(), "");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A vault too big has no map, says why, and nothing tries to draw it.
#[test]
fn a_vault_too_big_has_no_map() {
    let (dir, mut s) = vault("big");
    for i in 0..=most_notes(false) {
        s.graph.index_note(&pyrite_model::VaultPath::new(&format!("n{i}.md")).unwrap(), "");
    }
    assert!(work(&mut s).is_none());
    for (id, params) in [("graph.openMap", json!({})), ("graph.setLayout", json!({"layout": "subjects"}))] {
        let e = s.run(id, &params).unwrap_err().to_string();
        assert!(e.contains("too many notes for a map"), "{id}: {e}");
    }
    assert!(most_notes(true) < most_notes(false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_note_is_told_without_what_isnt_language() {
    let text = "---\naliases: [Levain]\ntags: pain\n---\n# Le pain\nDu [[Cuisine/Four|bon four]] et du #blé, $x^2$ et 5 $ de farine.\n\
                ![[photo.png|200]] voir [ce site](https://example.org/a) https://example.org <b>gras</b>\n```rust\nfn main() {}\n```\n\
                $$\n\\frac{1}{2}\n$$\nFin (ou presque).";
    let r = fields("Notes/Pain.md", text);
    assert_eq!(r.title, "Pain · Levain");
    assert_eq!(r.tags, ["blé", "pain"]);
    assert_eq!(r.headings, "# Le pain\n");
    assert_eq!(r.body, "Du bon four et du ,  et 5 $ de farine.\n! voir [ce site]  gras\nFin (ou presque).\n");
    // Whatever the text, it is read.
    for odd in ["", "---", "---\n", "[[", "$", "$$", "<", "(", "#", "![[a.b", "é[[é]]é$é$", "```"] {
        fields("a.md", odd);
    }
}

/// The graph's switch (Settings › Core plugins) takes its map away with it.
#[test]
fn the_graphs_switch_switches_its_map() {
    let (dir, mut s) = vault("switch");
    s.run("plugins.setCorePlugin", &json!({"plugin": "graph", "on": false})).unwrap();
    for id in ["graph.openMap", "map.search", "map.regions"] {
        assert!(matches!(s.run(id, &json!({})), Err(CmdError::Disabled(_))), "{id}");
    }
    s.run("link.related", &json!({"path": "Slugs.md"})).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
