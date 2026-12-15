//! The views beside notes: the graph (local and global, zoom, the time-lapse) and canvases.

use super::*;

/// Owner's bug « Graph view: this note / everything »: the graph button opens the open note's
/// local graph (depth: the setting, 2 by default), else the whole vault's; Mod+click opens
/// the whole vault's in a new tab. Each tab keeps its own graph.
#[test]
fn the_graph_button_opens_the_local_graph_of_the_open_note() {
    let (dir, mut s) = temp_vault("graphbutton");
    std::fs::write(dir.join("A.md"), "[[B]]").unwrap();
    std::fs::write(dir.join("B.md"), "[[C]]").unwrap();
    std::fs::write(dir.join("C.md"), "[[D]]").unwrap();
    std::fs::write(dir.join("D.md"), "end").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    // No note: the whole vault.
    let r = s.run("graph.open", &json!({})).unwrap();
    assert_eq!(r["view"]["local"], json!(false));
    assert_eq!(tab_titles(&s), ["Graph view"]);
    s.run("graph.close", &json!({})).unwrap();
    // A note: its neighbourhood, two links deep (A, B, C; not D).
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let r = s.run("graph.open", &json!({})).unwrap();
    assert_eq!(r["view"]["local"], json!(true));
    assert_eq!(r["view"]["query"]["depth"], json!(2));
    assert_eq!(r["nodes"], json!(3));
    assert_eq!(tab_titles(&s), ["Local graph · A"]);
    // The setting changes the depth, and is saved with the vault.
    s.run("graph.close", &json!({})).unwrap();
    s.run("graph.setLocalDepth", &json!({"depth": 3})).unwrap();
    assert_eq!(s.run("graph.open", &json!({})).unwrap()["nodes"], json!(4));
    assert!(s.run("graph.setLocalDepth", &json!({"depth": 9})).is_err());
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(t.options.local_graph_depth, 3);
    // Mod+click: the whole vault in a new tab; the local graph stays in its tab.
    s.run("graph.open", &json!({"global": true, "newTab": true})).unwrap();
    assert_eq!(tab_titles(&s), ["Local graph · A", "Graph view"]);
    assert_eq!(s.tabs()[1].graph, Some("global"));
    assert!(s.tab.graph_view.as_ref().is_some_and(|g| !g.local) && s.tab.path.is_none());
    s.run("workspace.prevTab", &json!({})).unwrap();
    assert!(s.tab.graph_view.as_ref().is_some_and(|g| g.local));
    assert!(s.tab.path.as_ref().is_some_and(|p| p.ends_with("A.md")));
    // Closing a graph tab with no note leaves its note tab.
    s.run("workspace.closeTab", &json!({"index": 1})).unwrap();
    assert_eq!(s.tab_count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « Graph view: zoom »: commands zoom the graph (the window applies each once).
/// Owner's bug (found testing on the owner's phone, 2026-12-15): a graph tab's title is in the
/// interface's language, « Local graph » included, with the note's name in it.
#[test]
fn the_graph_tab_titles_are_translated() {
    let (dir, mut s) = temp_vault("graphtitles");
    std::fs::write(dir.join("Test liens.md"), "[[B]]").unwrap();
    std::fs::write(dir.join("B.md"), "b").unwrap();
    s.run("file.open", &json!({"path": "Test liens.md"})).unwrap();
    pyrite_i18n::set_language(pyrite_i18n::Lang::Fr);
    s.run("graph.open", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["Graphe local · Test liens"]);
    s.run("graph.close", &json!({})).unwrap();
    s.run("graph.open", &json!({"global": true})).unwrap();
    assert_eq!(tab_titles(&s), ["Vue graphique"]);
    pyrite_i18n::set_language(pyrite_i18n::Lang::En);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn zoom_commands_ask_the_graph_view_to_zoom() {
    let (dir, mut s) = temp_vault("graphzoom");
    assert!(s.run("graph.zoomIn", &json!({})).is_err(), "no graph view open");
    s.run("graph.openGlobal", &json!({})).unwrap();
    let a = s.run("graph.zoomIn", &json!({})).unwrap();
    let b = s.run("graph.zoomOut", &json!({})).unwrap();
    let c = s.run("graph.zoomToFit", &json!({})).unwrap();
    assert_eq!(
        (a["zoom"]["step"].clone(), b["zoom"]["step"].clone(), c["zoom"]["step"].clone()),
        (json!(1), json!(-1), json!(0))
    );
    assert_eq!(c["zoom"]["serial"], json!(3));
    // Mod+= zooms the window elsewhere (`app.zoomIn`); over the graph, the graph's binding wins.
    assert_eq!(s.registry().get("app.zoomIn").map(|c| c.shortcut), Some("Mod+="));
    let graph = s.registry().get("graph.zoomIn").expect("graph.zoomIn");
    assert!(graph.bindings.iter().any(|b| b.key == "Mod+="));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The time-lapse: notes appear in the order they were made (their `created` or `date`
/// property, else their file's date), each growing out of a linked note born before it; tags
/// appear with their first note; the SVG export can play it.
#[test]
fn the_time_lapse_replays_the_vault_growing() {
    let (dir, mut s) = temp_vault("timelapse");
    std::fs::write(dir.join("Seed.md"), "---\ncreated: 2024-01-05\n---\nthe first #idea").unwrap();
    std::fs::write(dir.join("Branch.md"), "---\ndate: 2024-03-01 10:30\n---\n[[Seed]]").unwrap();
    std::fs::write(dir.join("Leaf.md"), "---\ncreated: \"2025-02-01\"\ndate: 2020-01-01\n---\n[[Branch]] #idea")
        .unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let r = s.run("graph.timelapse", &json!({"tags": true})).unwrap();
    let ids: Vec<&str> = r["steps"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["Seed.md", "#idea", "Branch.md", "Leaf.md"]);
    assert_eq!(r["from"], json!("2024-01-05"));
    assert_eq!(r["to"], json!("2025-02-01"), "`created` wins over `date`");
    let leaf = &r["steps"][3];
    assert_eq!(
        (leaf["born"].clone(), leaf["from"].clone(), leaf["at"].clone()),
        (json!("2025-02-01"), json!("Branch.md"), json!(1.0))
    );
    assert_eq!(r["steps"][0]["at"], json!(0.0));
    assert_eq!(r["playing"], json!(false));
    // The graph view plays it (once per command).
    s.run("graph.openGlobal", &json!({})).unwrap();
    s.run("graph.timelapse", &json!({})).unwrap();
    assert_eq!(s.tab.graph_view.as_ref().map(|g| g.timelapse), Some(1));
    // An animated SVG: everything hidden first, then fading in.
    let svg = s.run("graph.exportSvg", &json!({"animate": true, "seconds": 10})).unwrap()["svg"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(svg.contains(r#"attributeName="opacity""#) && svg.contains(r#"begin="10.00s""#), "{svg}");
    assert!(!s.run("graph.exportSvg", &json!({})).unwrap()["svg"].as_str().unwrap().contains("<animate"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Dates come from the frontmatter only; anything else is no date.
#[test]
fn dates_are_read_from_the_frontmatter() {
    use crate::graph_view::date_from_frontmatter as d;
    assert_eq!(d("---\ncreated: 1970-01-02\n---\n"), Some(86_400));
    assert_eq!(d("---\ndate: '1970-01-01T01:00'\n---"), Some(3600));
    assert_eq!(d("---\ncreated: 1970-01-01 00:00:05+02:00\n---"), Some(5));
    for none in [
        "",
        "created: 2024-01-01",
        "---\ntitle: x\n---\ncreated: 2024-01-01",
        "---\ncreated: soon\n---",
        "---\ncreated: 2024-02-30\n---",
    ] {
        assert_eq!(d(none), None, "{none}");
    }
}

/// Copied vaults (every note with the same date) still unfold: out from the most linked note.
#[test]
fn a_vault_without_dates_grows_from_its_hub() {
    use crate::graph_view::{GraphQuery, build, timeline};
    let mut g = crate::graph::LinkGraph::new();
    for (p, t) in [("A.md", "[[Hub]]"), ("B.md", "[[Hub]]"), ("Hub.md", "[[C]]"), ("C.md", ""), ("Lone.md", "")] {
        g.index_note(&pyrite_model::VaultPath::new(p).unwrap(), t);
    }
    let d = build(&g, &GraphQuery::default());
    let t = timeline(&d, &vec![Some(1_000); d.nodes.len()]);
    let first = t.order.first().map(|&i| d.nodes[i as usize].id.as_str());
    assert_eq!(first, Some("Hub.md"));
    let lone = d.index_of("Lone.md").unwrap();
    assert_eq!(t.order.last().copied(), Some(lone as u32), "an island comes last");
    assert!(t.parent[lone].is_none());
    let a = d.index_of("A.md").unwrap();
    assert_eq!(t.parent[a], Some(d.index_of("Hub.md").unwrap() as u32));
    // Hostile input: no dates, empty graph, a short `born` list.
    let _ = timeline(&d, &[]);
    let _ = timeline(&crate::graph_view::GraphData::default(), &[]);
}

/// Canvas: a new board opens in its tab; cards, notes, links, groups and arrows are added,
/// moved (a group takes its cards), resized, edited, removed; every change is saved as JSON
/// Canvas and can be undone; the tab, file.open and the saved tabs know canvases.
#[test]
fn canvases_hold_cards_and_arrows() {
    let (dir, mut s) = temp_vault("canvas");
    std::fs::write(dir.join("notes/Idea.md"), "# Idea").unwrap();
    let r = s.run("canvas.new", &json!({"name": "Board"})).unwrap();
    assert_eq!(r["created"], json!("Board.canvas"));
    assert_eq!(s.tabs()[0].title, "Board");
    assert!(s.tabs()[0].canvas && !s.tab_is_empty());
    let a =
        s.run("canvas.addCard", &json!({"text": "First", "x": 0, "y": 0})).unwrap()["id"].as_str().unwrap().to_string();
    let b = s.run("canvas.addNote", &json!({"file": "notes/Idea.md"})).unwrap()["id"].as_str().unwrap().to_string();
    assert!(s.run("canvas.addNote", &json!({"file": "nope.md"})).is_err());
    s.run("canvas.addLink", &json!({"url": "https://example.org", "x": 0, "y": 500})).unwrap();
    let e = s.run("canvas.connect", &json!({"from": a, "to": b, "fromSide": "right", "toSide": "left"})).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(s.run("canvas.connect", &json!({"from": a, "to": "zz"})).is_err());
    let g = s.run("canvas.addGroup", &json!({"label": "Start", "around": [a]})).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    // Saved as JSON Canvas: the note card is to the right of the first card.
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("Board.canvas")).unwrap()).unwrap();
    assert_eq!(saved["nodes"].as_array().unwrap().len(), 4);
    assert_eq!(saved["nodes"][0]["type"], json!("group"), "groups first");
    assert_eq!(saved["edges"][0]["fromNode"], json!(a));
    assert!(saved["nodes"][2]["x"].as_i64().unwrap() >= 250);
    // Moving the group takes its card along.
    let gx = s.tab.canvas.as_ref().unwrap().canvas.card(&g).unwrap().x;
    s.run("canvas.moveCard", &json!({"id": g, "x": gx + 100, "y": 0})).unwrap();
    assert_eq!(s.tab.canvas.as_ref().unwrap().canvas.card(&a).unwrap().x, 100);
    s.run("canvas.resizeCard", &json!({"id": a, "width": 300, "height": 5})).unwrap();
    assert_eq!(s.tab.canvas.as_ref().unwrap().canvas.card(&a).unwrap().height, 20);
    s.run("canvas.editCard", &json!({"id": a, "text": "Changed", "color": "4"})).unwrap();
    assert!(s.run("canvas.editCard", &json!({"id": a, "color": "red"})).is_err());
    // Removing a card takes its arrows; undo brings them back.
    let r = s.run("canvas.removeCard", &json!({"id": b})).unwrap();
    assert_eq!(r["arrows"], json!(1));
    s.run("canvas.undo", &json!({})).unwrap();
    assert!(s.tab.canvas.as_ref().unwrap().canvas.edges.iter().any(|x| x.id == e));
    s.run("canvas.redo", &json!({})).unwrap();
    assert!(s.tab.canvas.as_ref().unwrap().canvas.edges.is_empty());
    // Opening a note leaves the canvas; file.open brings it back.
    s.run("file.open", &json!({"path": "notes/Idea.md"})).unwrap();
    assert!(s.tab.canvas.is_none());
    s.run("file.open", &json!({"path": "Board.canvas", "newTab": true})).unwrap();
    assert_eq!(s.tab.canvas.as_ref().unwrap().canvas.card(&a).unwrap().text.as_deref(), Some("Changed"));
    assert_eq!(s.tabs()[1].title, "Board");
    // R3: a parameter of the wrong type is refused, naming it (it used to be ignored).
    let bad = s.run("canvas.addCard", &json!({"x": "far"})).unwrap_err().to_string();
    assert!(bad.contains("`x`"), "{bad}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « Merged top bar »: a canvas takes a medium of the vault (Add media from
/// vault): without a file, the vault's pictures, PDFs, sounds and videos to choose from; a
/// note or a missing file is refused.
#[test]
fn a_canvas_adds_a_medium_of_the_vault() {
    let (dir, mut s) = temp_vault("canvas-media");
    std::fs::create_dir_all(dir.join("pictures")).unwrap();
    std::fs::write(dir.join("pictures/photo.png"), b"png").unwrap();
    std::fs::write(dir.join("talk.mp3"), b"mp3").unwrap();
    std::fs::write(dir.join("notes/Idea.md"), "# Idea").unwrap();
    s.run("canvas.new", &json!({"name": "Board"})).unwrap();
    let r = s.run("canvas.addMedia", &json!({})).unwrap();
    assert_eq!(r["media"], json!(["pictures/photo.png", "talk.mp3"]));
    let id =
        s.run("canvas.addMedia", &json!({"file": "pictures/photo.png"})).unwrap()["id"].as_str().unwrap().to_string();
    let card = s.tab.canvas.as_ref().unwrap().canvas.card(&id).unwrap().clone();
    assert_eq!((card.kind.as_str(), card.file.as_deref()), ("file", Some("pictures/photo.png")));
    assert!(s.run("canvas.addMedia", &json!({"file": "notes/Idea.md"})).is_err());
    assert!(s.run("canvas.addMedia", &json!({"file": "nope.png"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Strict line breaks (Settings › Editor): Reading view joins a paragraph's lines, which
/// `document.render` tells agents (`joinsNext`); saved in the vault.
#[test]
fn strict_line_breaks_join_a_paragraphs_lines_in_reading_view() {
    let mut s = session("one\ntwo  \nthree\n\nfour");
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    let joins = |s: &mut Session| -> Vec<bool> {
        let r = s.run("document.render", &json!({})).unwrap();
        r["lines"].as_array().unwrap().iter().map(|l| l["joinsNext"] == json!(true)).collect()
    };
    assert_eq!(joins(&mut s), [false; 5]);
    s.run("editor.setStrictLineBreaks", &json!({"value": true})).unwrap();
    assert_eq!(joins(&mut s), [true, false, false, false, false]);
}

/// The graph's settings: forces and display within their ranges, saved with the vault, used
/// by `graph.data`; Reset leaves the groups. Colour groups: a search and a colour, the first
/// group that finds a note wins, by name, tag, text or property.
#[test]
fn the_graph_has_forces_and_colour_groups() {
    let (dir, mut s) = temp_vault("graph-settings");
    std::fs::write(dir.join("A.md"), "---\nstatus: draft\n---\n[[B]] alpha #work\n").unwrap();
    std::fs::write(dir.join("B.md"), "beta\n").unwrap();
    std::fs::write(dir.join("C.md"), "gamma\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("graph.setForces", &json!({"repel": 300, "distance": 1e9})).unwrap();
    s.run("graph.setDisplay", &json!({"nodeSize": 2, "arrows": true})).unwrap();
    let g = &s.options.graph;
    assert_eq!((g.repel, g.distance, g.node_size, g.arrows), (300.0, 500.0, 2.0, true), "kept in range");

    s.run("graph.addGroup", &json!({"query": "tag:#work", "color": "#FF0000"})).unwrap();
    s.run("graph.addGroup", &json!({"query": "beta"})).unwrap();
    s.run("graph.addGroup", &json!({"query": "file:C"})).unwrap();
    assert!(s.run("graph.addGroup", &json!({"query": "x", "color": "red"})).is_err());
    let colours = |s: &mut Session| -> Vec<(String, serde_json::Value)> {
        let d = s.run("graph.data", &json!({"layout": false})).unwrap();
        d["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| (n["id"].as_str().unwrap().to_string(), n["color"].clone()))
            .collect()
    };
    let got = colours(&mut s);
    let of = |id: &str| got.iter().find(|(n, _)| n == id).map(|(_, c)| c.clone()).unwrap();
    assert_eq!(of("A.md"), json!([255, 0, 0]));
    assert_eq!(of("B.md"), json!([62, 127, 191]), "by its text, in the next colour");
    assert_ne!(of("C.md"), json!(null));

    s.run("graph.setGroup", &json!({"index": 0, "query": "[status:draft]", "color": "#00ff00"})).unwrap();
    let got = colours(&mut s);
    assert_eq!(
        got.iter().find(|(n, _)| n == "A.md").map(|(_, c)| c.clone()),
        Some(json!([0, 255, 0])),
        "by a property"
    );
    s.run("graph.removeGroup", &json!({"index": 2})).unwrap();
    assert!(s.run("graph.removeGroup", &json!({"index": 9})).is_err());
    assert!(s.run("graph.setGroup", &json!({"index": 9, "query": "x"})).is_err());

    let saved = std::fs::read_to_string(dir.join(".pyrite/options.json")).unwrap();
    assert!(saved.contains("\"repel\": 300.0") && saved.contains("status:draft"), "{saved}");
    let mut again = Session::new(Document::new());
    again.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(again.options.graph, s.options.graph, "the vault keeps them");

    s.run("graph.setForces", &json!({"repel": 10, "save": false})).unwrap();
    assert!(
        std::fs::read_to_string(dir.join(".pyrite/options.json")).unwrap().contains("\"repel\": 300.0"),
        "not saved"
    );
    s.run("graph.resetSettings", &json!({})).unwrap();
    assert_eq!(s.options.graph.repel, 140.0);
    assert_eq!(s.options.graph.groups.len(), 2, "the groups stay");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A line knows which way its link goes, both ways when each note links to the other.
#[test]
fn the_graphs_lines_know_their_direction() {
    use crate::graph_view::{BACKWARD, FORWARD};
    let (dir, mut s) = temp_vault("graph-ways");
    std::fs::write(dir.join("A.md"), "[[B]]\n").unwrap();
    std::fs::write(dir.join("B.md"), "[[C]]\n").unwrap();
    std::fs::write(dir.join("C.md"), "[[B]]\n").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let d = crate::graph_view::build(&s.graph, &crate::graph_view::GraphQuery::default());
    let way = |x: &str, y: &str| {
        let (a, b) = (d.index_of(x).unwrap() as u32, d.index_of(y).unwrap() as u32);
        let at = d.links.iter().position(|l| *l == (a.min(b), a.max(b))).unwrap();
        (d.ways[at], a < b)
    };
    assert_eq!(way("B.md", "C.md").0, FORWARD | BACKWARD);
    let (ab, forward) = way("A.md", "B.md");
    assert_eq!(ab, if forward { FORWARD } else { BACKWARD });
    let _ = std::fs::remove_dir_all(&dir);
}

/// Colours on cards and arrows, one undo step for several; an arrow's label, ends and
/// direction, an end moved to another card; several cards moved and removed at once, a group
/// taking what lies inside it along. All saved in the `.canvas` file.
#[test]
fn a_canvas_is_edited_after_the_fact() {
    let (dir, mut s) = temp_vault("canvas-edit");
    s.run("canvas.new", &json!({"name": "Board"})).unwrap();
    let id = |r: serde_json::Value| r["id"].as_str().unwrap().to_string();
    let a = id(s.run("canvas.addCard", &json!({"text": "A", "x": 0, "y": 0, "width": 100, "height": 50})).unwrap());
    let b = id(s.run("canvas.addCard", &json!({"text": "B", "x": 300, "y": 0, "width": 100, "height": 50})).unwrap());
    let c = id(s.run("canvas.addCard", &json!({"text": "C", "x": 600, "y": 0, "width": 100, "height": 50})).unwrap());
    let e = id(s.run("canvas.connect", &json!({"from": a, "to": b})).unwrap());
    let card = |s: &Session, i: &str| s.tab.canvas.as_ref().unwrap().canvas.card(i).unwrap().clone();
    let arrow = |s: &Session| s.tab.canvas.as_ref().unwrap().canvas.edges[0].clone();

    s.run("canvas.setColor", &json!({"ids": [a, e], "color": "3"})).unwrap();
    assert_eq!(card(&s, &a).color.as_deref(), Some("3"));
    assert_eq!(arrow(&s).color.as_deref(), Some("3"));
    s.run("canvas.undo", &json!({})).unwrap();
    assert_eq!((card(&s, &a).color, arrow(&s).color), (None, None), "one undo step");
    s.run("canvas.setColor", &json!({"ids": [a], "color": "#ff8800"})).unwrap();
    s.run("canvas.setColor", &json!({"ids": [a], "color": ""})).unwrap();
    assert_eq!(card(&s, &a).color, None, "no colour");
    assert!(s.run("canvas.setColor", &json!({"ids": [a], "color": "red"})).is_err());
    assert!(s.run("canvas.setColor", &json!({"ids": ["nope"], "color": "1"})).is_err());

    s.run("canvas.editArrow", &json!({"id": e, "label": "leads to", "fromEnd": "arrow", "toEnd": "none"})).unwrap();
    let got = arrow(&s);
    assert_eq!(
        (got.label.as_deref(), got.from_end.as_deref(), got.to_end.as_deref()),
        (Some("leads to"), Some("arrow"), Some("none"))
    );
    s.run("canvas.editArrow", &json!({"id": e, "label": ""})).unwrap();
    assert_eq!(arrow(&s).label, None);
    s.run("canvas.editArrow", &json!({"id": e, "reverse": true})).unwrap();
    assert_eq!((arrow(&s).from_node, arrow(&s).to_node), (b.clone(), a.clone()));
    s.run("canvas.editArrow", &json!({"id": e, "to": c, "toSide": "left"})).unwrap();
    assert_eq!((arrow(&s).to_node, arrow(&s).to_side.as_deref().map(str::to_string)), (c.clone(), Some("left".into())));
    assert!(s.run("canvas.editArrow", &json!({"id": e, "to": "nope"})).is_err());
    assert!(s.run("canvas.editArrow", &json!({"id": e, "to": b})).is_err(), "not to itself");

    let g =
        id(s.run("canvas.addGroup", &json!({"label": "G", "x": -10, "y": -10, "width": 200, "height": 100})).unwrap());
    s.run("canvas.moveCards", &json!({"ids": [g, c], "dx": 10, "dy": 5})).unwrap();
    assert_eq!((card(&s, &a).x, card(&s, &a).y), (10, 5), "inside the group");
    assert_eq!(card(&s, &c).x, 610);
    assert_eq!(card(&s, &b).x, 300, "not selected");
    s.run("canvas.undo", &json!({})).unwrap();
    assert_eq!((card(&s, &a).x, card(&s, &c).x), (0, 600), "one undo step");

    s.run("canvas.removeCards", &json!({"ids": [b, c]})).unwrap();
    let saved = std::fs::read_to_string(dir.join("Board.canvas")).unwrap();
    assert!(!saved.contains(&b) && saved.contains(&a));
    assert!(s.tab.canvas.as_ref().unwrap().canvas.edges.is_empty(), "their arrows went too");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Obsidian's Slides: the open note one slide at a time, cut at its `---` lines (not inside
/// code, not the properties' fences); the keys of a slide shown turn the pages, Escape ends.
#[test]
fn a_note_is_presented_one_slide_at_a_time() {
    let mut s = Session::new(Document::new());
    let text = "---\ntags: [x]\n---\n# One\nfirst\n\n---\n\n## Two\n```\n---\n```\n---\nThree";
    s.tab.doc = Document::from_text(text).unwrap();
    assert!(s.run("slides.next", &json!({})).is_err(), "nothing is being presented");
    let r = s.run("slides.start", &json!({})).unwrap();
    assert_eq!((&r["slide"], &r["count"], &r["text"]), (&json!(0), &json!(3), &json!("# One\nfirst")));
    assert_eq!(s.bound_key("Right"), Some(("slides.next", json!({}))));
    let r = s.run("slides.next", &json!({})).unwrap();
    assert_eq!(r["text"], json!("## Two\n```\n---\n```"));
    s.run("slides.next", &json!({})).unwrap();
    assert_eq!(s.run("slides.next", &json!({})).unwrap()["slide"], json!(2), "the last stays");
    let (id, params) = s.bound_key("Home").unwrap();
    assert_eq!(s.run(id, &params).unwrap()["slide"], json!(0));
    assert_eq!(s.run("slides.previous", &json!({})).unwrap()["slide"], json!(0), "the first stays");
    let (id, params) = s.bound_key("End").unwrap();
    assert_eq!(s.run(id, &params).unwrap()["text"], json!("Three"));
    let (id, _) = s.bound_key("Escape").unwrap();
    assert_eq!(id, "slides.stop");
    s.run(id, &json!({})).unwrap();
    assert!(s.presentation.is_none() && s.bound_key("Right").is_none());
    // A note without a rule is one slide; past the last, the last.
    s.tab.doc = Document::from_text("only").unwrap();
    let r = s.run("slides.start", &json!({"slide": 9})).unwrap();
    assert_eq!((&r["slide"], &r["count"]), (&json!(0), &json!(1)));
}
