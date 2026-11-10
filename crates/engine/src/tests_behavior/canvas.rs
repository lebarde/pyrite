//! A canvas's next layer (docs/behavior-parity.md, « Canvas »): cards duplicated, lined up, set
//! out; cards and files; snapping and a read-only board; the places shown; the board as a
//! picture. Each change is one undo step of the board, saved at once.

use serde_json::{Value, json};

use super::temp_vault;
use crate::Session;
use crate::canvas::Card;

fn id(r: Value) -> String {
    r["id"].as_str().unwrap().to_string()
}

fn card(s: &Session, i: &str) -> Card {
    s.tab.canvas.as_ref().unwrap().canvas.card(i).unwrap().clone()
}

fn text_card(s: &mut Session, text: &str, x: i64, y: i64) -> String {
    id(s.run("canvas.addCard", &json!({"text": text, "x": x, "y": y, "width": 100, "height": 50})).unwrap())
}

#[test]
fn cards_are_duplicated_lined_up_and_set_out() {
    let (dir, mut s) = temp_vault("canvas-place");
    s.run("canvas.new", &json!({"name": "Board"})).unwrap();
    let a = text_card(&mut s, "A", 0, 0);
    let b = text_card(&mut s, "B", 130, 40);
    let c = text_card(&mut s, "C", 400, 90);
    s.run("canvas.connect", &json!({"from": a, "to": b})).unwrap();
    s.run("canvas.connect", &json!({"from": b, "to": c})).unwrap();

    // Copies beside the cards, with the arrow between them (not the one to C).
    let r = s.run("canvas.duplicate", &json!({"ids": [a, b]})).unwrap();
    let copies: Vec<String> = r["ids"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().into()).collect();
    assert_eq!(copies.len(), 2);
    assert_eq!(
        s.tab.canvas.as_ref().unwrap().focus.as_ref().map(|f| (f.bounds, f.select.clone())),
        Some((None, copies.clone())),
        "selected, the view stays"
    );
    let copy_a = r["copies"][&a].as_str().unwrap().to_string();
    assert_eq!((card(&s, &copy_a).x, card(&s, &copy_a).y), (270, 0), "the cards' width and 40 to the right");
    assert_eq!(card(&s, &copy_a).text.as_deref(), Some("A"));
    let board = &s.tab.canvas.as_ref().unwrap().canvas;
    assert_eq!(board.edges.len(), 3);
    assert!(board.edges.iter().any(|e| e.from_node == copy_a && copies.contains(&e.to_node)));
    s.run("canvas.undo", &json!({})).unwrap();
    assert_eq!(s.tab.canvas.as_ref().unwrap().canvas.nodes.len(), 3, "one undo step");

    s.run("canvas.align", &json!({"ids": [a, b, c], "to": "top"})).unwrap();
    assert_eq!([card(&s, &a).y, card(&s, &b).y, card(&s, &c).y], [0, 0, 0]);
    s.run("canvas.align", &json!({"ids": [a, b, c], "to": "right"})).unwrap();
    assert_eq!([card(&s, &a).x, card(&s, &b).x, card(&s, &c).x], [400, 400, 400]);
    s.run("canvas.undo", &json!({})).unwrap();
    s.run("canvas.arrange", &json!({"ids": [a, b, c], "how": "spreadX"})).unwrap();
    assert_eq!([card(&s, &a).x, card(&s, &b).x, card(&s, &c).x], [0, 200, 400], "the same space between each");
    s.run("canvas.arrange", &json!({"ids": [a, b, c], "how": "column", "gap": 10})).unwrap();
    assert_eq!([card(&s, &a).y, card(&s, &b).y, card(&s, &c).y], [0, 60, 120]);
    assert_eq!([card(&s, &a).x, card(&s, &b).x, card(&s, &c).x], [0, 0, 0]);
    assert!(s.run("canvas.align", &json!({"ids": [a, "nope"], "to": "left"})).is_err());
    assert!(s.run("canvas.arrange", &json!({"ids": [a], "how": "sideways"})).is_err());
    let saved = std::fs::read_to_string(dir.join("Board.canvas")).unwrap();
    assert!(saved.contains("\"y\": 120"), "saved at once");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cards_and_the_vaults_files() {
    let (dir, mut s) = temp_vault("canvas-files");
    std::fs::write(dir.join("notes/N.md"), "# One\nfirst\n## Two\nsecond ^blk\n").unwrap();
    std::fs::write(dir.join("notes/M.md"), "other").unwrap();
    std::fs::write(dir.join("sky.png"), [0u8; 4]).unwrap();
    s.run("canvas.new", &json!({"name": "Board"})).unwrap();

    // A text card becomes a note, named by its first line.
    let t = text_card(&mut s, "# Big idea\nwith more", 0, 0);
    let r = s.run("canvas.convertToFile", &json!({"id": t})).unwrap();
    assert_eq!(r["file"], "Big idea.md");
    assert_eq!(std::fs::read_to_string(dir.join("Big idea.md")).unwrap(), "# Big idea\nwith more");
    assert_eq!((card(&s, &t).kind.as_str(), card(&s, &t).text.clone()), ("file", None));
    assert!(s.run("canvas.convertToFile", &json!({"id": t})).is_err(), "it is a file card now");

    // A note card: another file, then part of it.
    let n = id(s.run("canvas.addNote", &json!({"file": "notes/N.md"})).unwrap());
    let files = s.run("canvas.swapFile", &json!({"id": n})).unwrap();
    assert!(files["files"].as_array().unwrap().iter().any(|f| f == "notes/M.md"));
    assert!(!files["files"].as_array().unwrap().iter().any(|f| f == "Board.canvas"));
    s.run("canvas.swapFile", &json!({"id": n, "file": "notes/M.md"})).unwrap();
    assert_eq!(card(&s, &n).file.as_deref(), Some("notes/M.md"));
    assert!(s.run("canvas.swapFile", &json!({"id": n, "file": "nowhere.md"})).is_err());
    s.run("canvas.swapFile", &json!({"id": n, "file": "notes/N.md"})).unwrap();
    let parts = s.run("canvas.narrowCard", &json!({"id": n})).unwrap();
    assert_eq!(parts["subpaths"], json!(["#One", "#Two", "#^blk"]));
    s.run("canvas.narrowCard", &json!({"id": n, "subpath": "Two"})).unwrap();
    assert_eq!(card(&s, &n).subpath.as_deref(), Some("#Two"));
    assert!(s.run("canvas.narrowCard", &json!({"id": n, "subpath": "#Three"})).is_err(), "a heading it has");
    s.run("canvas.narrowCard", &json!({"id": n, "subpath": ""})).unwrap();
    assert_eq!(card(&s, &n).subpath, None, "the whole note again");

    // A group's picture.
    let g = id(s.run("canvas.addGroup", &json!({"label": "G"})).unwrap());
    let pics = s.run("canvas.setGroupBackground", &json!({"id": g})).unwrap();
    assert_eq!(pics["pictures"], json!(["sky.png"]));
    s.run("canvas.setGroupBackground", &json!({"id": g, "file": "sky.png", "fill": "repeat"})).unwrap();
    assert_eq!(
        (card(&s, &g).background.as_deref(), card(&s, &g).background_style.as_deref()),
        (Some("sky.png"), Some("repeat"))
    );
    let saved = std::fs::read_to_string(dir.join("Board.canvas")).unwrap();
    assert!(saved.contains("\"backgroundStyle\": \"repeat\""), "JSON Canvas's names");
    s.run("canvas.setGroupBackground", &json!({"id": g, "file": ""})).unwrap();
    assert_eq!((card(&s, &g).background, card(&s, &g).background_style), (None, None));
    assert!(s.run("canvas.setGroupBackground", &json!({"id": n, "file": "sky.png"})).is_err(), "only a group");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_board_read_only_snapping_and_the_places_shown() {
    let (dir, mut s) = temp_vault("canvas-view");
    s.run("canvas.new", &json!({"name": "Board"})).unwrap();
    let a = text_card(&mut s, "A", 0, 0);
    let b = text_card(&mut s, "B", 500, 300);
    let e = id(s.run("canvas.connect", &json!({"from": a, "to": b})).unwrap());
    let g = id(s.run("canvas.addGroup", &json!({"label": "Ideas", "around": [b]})).unwrap());
    let focus = |s: &Session| s.tab.canvas.as_ref().unwrap().focus.clone().unwrap();

    s.run("canvas.zoomToSelection", &json!({"ids": [a]})).unwrap();
    assert_eq!(focus(&s).bounds, Some((0, 0, 100, 50)));
    let first = focus(&s).serial;
    s.run("canvas.zoomToSelection", &json!({})).unwrap();
    assert_eq!(focus(&s).bounds.map(|b| b.0), Some(0), "the whole board");
    assert!(focus(&s).serial != first, "each request is new");
    assert_eq!(s.run("canvas.jumpToGroup", &json!({})).unwrap()["groups"], json!(["Ideas"]));
    s.run("canvas.jumpToGroup", &json!({"group": "Ideas"})).unwrap();
    assert_eq!(focus(&s).select, vec![g.clone()]);
    assert!(s.run("canvas.jumpToGroup", &json!({"group": "Nope"})).is_err());
    s.run("canvas.followArrow", &json!({"id": e})).unwrap();
    assert_eq!(focus(&s).select, vec![b.clone()]);
    s.run("canvas.followArrow", &json!({"id": b, "toward": "from"})).unwrap();
    assert_eq!(focus(&s).select, vec![a.clone()], "back along the arrow in");
    assert!(s.run("canvas.followArrow", &json!({"id": b})).is_err(), "no arrow leaves B");

    // Snapping: on by default, saved with the vault.
    assert_eq!(s.run("canvas.setSnap", &json!({})).unwrap()["grid"], true);
    s.run("canvas.setSnap", &json!({"grid": false})).unwrap();
    assert!(!s.options.canvas_snap_grid && s.options.canvas_snap_objects);

    // Read-only: nothing changes; it pans and is shown still.
    assert_eq!(s.run("canvas.setReadOnly", &json!({})).unwrap()["readOnly"], true);
    assert!(s.run("canvas.moveCard", &json!({"id": a, "x": 5, "y": 5})).is_err());
    assert!(s.run("canvas.undo", &json!({})).is_err());
    assert!(s.run("canvas.duplicate", &json!({"ids": [a]})).is_err());
    assert!(s.run("canvas.zoomToSelection", &json!({"ids": [a]})).is_ok());
    s.run("canvas.setReadOnly", &json!({"on": false})).unwrap();
    s.run("canvas.moveCard", &json!({"id": a, "x": 5, "y": 5})).unwrap();

    // The board as a picture, beside it.
    let r = s.run("canvas.exportPng", &json!({"scale": 0.5})).unwrap();
    assert_eq!(r["path"], "Board.png");
    let png = std::fs::read(dir.join("Board.png")).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    assert!(r["width"].as_u64().unwrap() > 300);
    let _ = std::fs::remove_dir_all(&dir);
}
