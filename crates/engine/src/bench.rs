//! The engine's performance benchmarks: colossal vaults, notes, canvases and tab sets, every
//! operation timed through `Session::run` as the window, the CLI and agents run it.
//!
//! Ignored tests, run in release by `cargo xtask bench` (see [`crate::synthetic::bench`] for
//! the report format and the budgets, `docs/performance.md` for the last results). Sizes are
//! the documented caps or beyond what a person keeps: 20,000 notes of 60 lines with 10 links
//! each (200,000 links), a note of 200,000 lines, a canvas of 10,000 cards and 5,000 arrows (half
//! the cap on its items), 100 tabs (the cap). The fixtures are generated once and kept
//! (`synthetic::bench`); the benchmarks that save into one spoil it, so it is made again.

use pyrite_model::Document;
use serde_json::{Value, json};

use crate::Session;
use crate::synthetic::bench::{
    Samples, big_vault, big_vault_named, canvas_vault, forget_peak, huge_note_file, notes, peak_mb, sized, spoil,
    told_vault,
};
use crate::synthetic::{self, note_name};

fn session() -> Session {
    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    s
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn vault_session() -> Session {
    let mut s = session();
    run(&mut s, "vault.open", json!({"path": big_vault().unwrap()}));
    s
}

#[test]
#[ignore]
fn bench_vault_open() {
    let dir = big_vault().unwrap();
    let mut t = Samples::new();
    for _ in 0..3 {
        let mut s = session();
        t.time(|| run(&mut s, "vault.open", json!({"path": dir})));
    }
    t.report("vault.open (20k notes, 200k links)", 2000.0);
}

#[test]
#[ignore]
fn bench_vault_queries() {
    let mut s = vault_session();
    let mut search = Samples::new();
    let mut tag = Samples::new();
    let mut regex = Samples::new();
    let mut rare = Samples::new();
    let mut switcher = Samples::new();
    let mut suggest = Samples::new();
    let mut backlinks = Samples::new();
    for i in 0..5 {
        search.time(|| run(&mut s, "search.global", json!({"query": "copper lantern"})));
        tag.time(|| run(&mut s, "search.global", json!({"query": format!("tag:#tag{i}")})));
        regex.time(|| run(&mut s, "search.global", json!({"query": "/amber.*sig/"})));
        // Found nowhere: every note is read.
        rare.time(|| run(&mut s, "search.global", json!({"query": format!("zebra{i}")})));
        // A keystroke in the Quick Switcher and in `[[` suggestions: fuzzy over every name.
        switcher.time(|| run(&mut s, "nav.quickSwitcher", json!({"query": format!("note 1{i}")})));
        suggest.time(|| run(&mut s, "link.suggest", json!({"query": format!("Note 2{i}")})));
        let path = synthetic::note_path(i * 7, notes());
        backlinks.time(|| run(&mut s, "link.showBacklinks", json!({"path": path})));
    }
    search.report("search.global words (20k notes)", 200.0);
    tag.report("search.global tag: (20k notes)", 200.0);
    regex.report("search.global /regex/ (20k notes)", 300.0);
    rare.report("search.global, no match: reads all (20k notes)", 300.0);
    switcher.report("nav.quickSwitcher keystroke (20k notes)", 16.0);
    suggest.report("link.suggest keystroke (20k notes)", 16.0);
    backlinks.report("link.showBacklinks (20k notes)", 16.0);
    let mut mentions = Samples::new();
    run(&mut s, "file.open", json!({"path": synthetic::note_path(3, notes())}));
    mentions.time(|| run(&mut s, "link.mentions", json!({})));
    mentions.report("link.mentions unlinked (reads the vault)", 1000.0);
}

#[test]
#[ignore]
fn bench_vault_changes() {
    let dir = big_vault_named("-changed").unwrap();
    spoil(&dir).unwrap();
    let mut s = session();
    run(&mut s, "vault.open", json!({"path": dir}));
    // Typing in a vault note: the index follows each change on save, not each key.
    run(&mut s, "file.open", json!({"path": synthetic::note_path(11, notes())}));
    let mut typing = Samples::new();
    for _ in 0..200 {
        typing.time(|| run(&mut s, "text.insert", json!({"text": "x"})));
    }
    typing.report("text.insert in a vault note", 2.0);
    let mut save = Samples::new();
    for i in 0..5 {
        run(&mut s, "text.insert", json!({"text": format!(" [[{}]]", note_name(i))}));
        save.time(|| run(&mut s, "file.save", json!({})));
    }
    save.report("file.save (reindexes the note)", 50.0);
    // Renaming a note many notes link to rewrites each of them.
    let mut rename = Samples::new();
    let target = synthetic::note_path(42, notes());
    let backlinks = run(&mut s, "link.showBacklinks", json!({"path": target}));
    let n = backlinks.get("backlinks").and_then(Value::as_array).map_or(0, Vec::len);
    rename.time(|| run(&mut s, "file.rename", json!({"from": target, "to": "Renamed 42.md"})));
    rename.report(&format!("file.rename with {n} backlinks"), 500.0);
    let mut refresh = Samples::new();
    for _ in 0..3 {
        refresh.time(|| run(&mut s, "vault.refresh", json!({})));
    }
    refresh.report("vault.refresh, nothing changed (20k notes)", 500.0);
}

#[test]
#[ignore]
fn bench_graph() {
    let mut s = vault_session();
    let mut open = Samples::new();
    open.time(|| run(&mut s, "graph.openGlobal", json!({})));
    open.report("graph.openGlobal (20k notes)", 200.0);
    let mut data = Samples::new();
    data.time(|| run(&mut s, "graph.data", json!({})));
    data.report("graph.data (20k notes, JSON)", 500.0);
    // The simulation the graph pane advances once per frame.
    let q = crate::graph_view::GraphQuery::default();
    let g = crate::graph_view::build(&s.graph, &q);
    let mut layout = crate::graph_view::Layout::new(g.nodes.len());
    let mut tick = Samples::new();
    for _ in 0..20 {
        tick.time(|| layout.tick(&g));
    }
    tick.report(&format!("graph tick ({} dots, {} links)", g.nodes.len(), g.links.len()), 16.0);
}

/// The map of the vault: from nothing, found again in the cache, after a note changed, and what is asked of it.
/// Each size in a line of its own, with the memory it took at most beside the budget's.
#[test]
#[ignore]
fn bench_map() {
    let cache = std::env::temp_dir().join("pyrite-bench/maps");
    for count in [1_000, 5_000, 20_000].map(sized) {
        let dir = told_vault(count).unwrap();
        let _ = std::fs::remove_dir_all(&cache);
        let open = || {
            let mut s = session();
            s.maps = Some(cache.clone());
            run(&mut s, "vault.open", json!({"path": dir}));
            s
        };
        let mut s = open();
        let (mut whole, mut again, mut edited, mut asked) = Default::default();
        forget_peak();
        let before = peak_mb();
        Samples::time(&mut whole, || crate::vault_map::current(&mut s).unwrap());
        println!("the map of {count} notes: {:.0} MB more at its peak", peak_mb() - before);
        Samples::report(&whole, &format!("map drawn from nothing ({count} notes)"), 10_000.0);
        for _ in 0..3 {
            let mut s = open();
            Samples::time(&mut again, || crate::vault_map::current(&mut s).unwrap());
        }
        Samples::report(&again, &format!("map found in the cache ({count} notes)"), 500.0);
        let note = s.graph.notes().nth(count / 2).unwrap().clone();
        let text = std::fs::read_to_string(dir.join(note.as_str())).unwrap();
        for i in 0..5 {
            std::fs::write(dir.join(note.as_str()), format!("{text}\nedited {i}")).unwrap();
            run(&mut s, "vault.refresh", json!({}));
            Samples::time(&mut edited, || crate::vault_map::current(&mut s).unwrap());
        }
        std::fs::write(dir.join(note.as_str()), &text).unwrap();
        Samples::report(&edited, &format!("map after an edit ({count} notes)"), 200.0);
        for _ in 0..5 {
            Samples::time(&mut asked, || run(&mut s, "link.related", json!({"path": note.as_str()})));
        }
        Samples::report(&asked, &format!("link.related ({count} notes)"), 16.0);
        let bytes: u64 = std::fs::read_dir(&cache)
            .unwrap()
            .flatten()
            .flat_map(|d| std::fs::read_dir(d.path()).unwrap())
            .flatten()
            .map(|f| f.metadata().unwrap().len())
            .sum();
        println!("kept in {:.1} MB", bytes as f64 / 1e6);
    }
}

/// A note of `lines` lines, opened from a file (as people meet one: a log, an export).
fn huge_session(lines: usize) -> (Session, std::path::PathBuf) {
    let file = huge_note_file(lines).unwrap();
    // The benchmarks save into it.
    spoil(file.parent().unwrap()).unwrap();
    (session(), file)
}

#[test]
#[ignore]
fn bench_huge_note() {
    let lines = sized(200_000);
    let (mut s, file) = huge_session(lines);
    let mut open = Samples::new();
    open.time(|| run(&mut s, "file.open", json!({"path": file})));
    open.report("file.open (200k lines)", 300.0);
    let middle = s.tab.doc.blocks.len() / 2;
    run(&mut s, "select.set", json!({"anchor": {"block": middle, "off": 0}}));
    let mut typing = Samples::new();
    for _ in 0..300 {
        typing.time(|| run(&mut s, "text.insert", json!({"text": "x"})));
    }
    typing.report("text.insert (200k lines)", 4.0);
    let mut enter = Samples::new();
    let mut backspace = Samples::new();
    let mut caret = Samples::new();
    for _ in 0..50 {
        enter.time(|| run(&mut s, "text.enter", json!({})));
        backspace.time(|| run(&mut s, "text.backspace", json!({})));
        caret.time(|| run(&mut s, "caret.down", json!({})));
    }
    enter.report("text.enter (200k lines)", 4.0);
    backspace.report("text.backspace (200k lines)", 4.0);
    caret.report("caret.down (200k lines)", 1.0);
    let mut undo = Samples::new();
    let mut redo = Samples::new();
    for _ in 0..20 {
        undo.time(|| run(&mut s, "edit.undo", json!({})));
        redo.time(|| run(&mut s, "edit.redo", json!({})));
    }
    undo.report("edit.undo (200k lines)", 16.0);
    redo.report("edit.redo (200k lines)", 16.0);
    let mut fence = Samples::new();
    for _ in 0..10 {
        // Opening a fence changes the kind of every line below it.
        fence.time(|| run(&mut s, "text.insert", json!({"text": "```"})));
        run(&mut s, "edit.undo", json!({}));
    }
    fence.report("typing ``` (reclassifies 100k lines)", 16.0);
    let mut select_all = Samples::new();
    select_all.time(|| run(&mut s, "select.all", json!({})));
    select_all.report("select.all (200k lines)", 16.0);
    let mut copy = Samples::new();
    copy.time(|| run(&mut s, "edit.copy", json!({})));
    copy.report("edit.copy all (200k lines)", 100.0);
    let mut queries = [
        ("find.find", json!({"query": "lantern"}), "find.find (200k lines)", 100.0),
        ("document.outline", json!({}), "document.outline (200k lines)", 50.0),
        ("tools.wordCount", json!({}), "tools.wordCount (200k lines)", 100.0),
        ("format.state", json!({}), "format.state (200k lines)", 1.0),
    ];
    for (id, p, name, budget) in &mut queries {
        let mut t = Samples::new();
        for _ in 0..3 {
            t.time(|| run(&mut s, id, p.clone()));
        }
        t.report(name, *budget);
    }
    let mut replace = Samples::new();
    replace.time(|| run(&mut s, "find.replace", json!({"find": "copper", "replace": "brass", "all": true})));
    replace.report("find.replace all (200k lines)", 300.0);
    let mut save = Samples::new();
    for _ in 0..3 {
        run(&mut s, "text.insert", json!({"text": "y"}));
        save.time(|| run(&mut s, "file.save", json!({})));
    }
    save.report("file.save (200k lines, atomic)", 200.0);
}

#[test]
#[ignore]
fn bench_pdf_export() {
    let (mut s, file) = huge_session(sized(10_000));
    run(&mut s, "file.open", json!({"path": file}));
    let out = std::env::temp_dir().join(format!("pyrite-bench-{}.pdf", std::process::id()));
    let mut t = Samples::new();
    t.time(|| run(&mut s, "file.exportPdf", json!({"path": out})));
    t.report("file.exportPdf (10k lines)", 3000.0);
    let _ = std::fs::remove_file(out);
}

#[test]
#[ignore]
fn bench_canvas() {
    let cards = sized(20_000).min(crate::canvas::MAX_ITEMS / 2);
    let dir = canvas_vault(cards).unwrap();
    spoil(&dir).unwrap();
    let mut s = session();
    run(&mut s, "vault.open", json!({"path": dir}));
    let mut open = Samples::new();
    open.time(|| run(&mut s, "canvas.open", json!({"path": "Board.canvas"})));
    open.report(&format!("canvas.open ({cards} cards)"), 300.0);
    let mut moves = Samples::new();
    for i in 0..30 {
        moves.time(|| run(&mut s, "canvas.moveCard", json!({"id": format!("c{i}"), "x": i * 3, "y": 7})));
    }
    moves.report(&format!("canvas.moveCard ({cards} cards, saved)"), 16.0);
    let mut add = Samples::new();
    for _ in 0..10 {
        add.time(|| run(&mut s, "canvas.addCard", json!({"text": "new"})));
    }
    add.report(&format!("canvas.addCard ({cards} cards)"), 16.0);
    let mut undo = Samples::new();
    for _ in 0..10 {
        undo.time(|| run(&mut s, "canvas.undo", json!({})));
    }
    undo.report(&format!("canvas.undo ({cards} cards)"), 16.0);
}

#[test]
#[ignore]
fn bench_many_tabs() {
    // Kept tabs are saved in the vault's `.pyrite` folder.
    let dir = big_vault_named("-changed").unwrap();
    spoil(&dir).unwrap();
    let mut s = session();
    run(&mut s, "vault.open", json!({"path": dir}));
    s.remember_workspace();
    let tabs = crate::tabs::MAX_TABS - 1;
    let mut open = Samples::new();
    for i in 0..tabs {
        let path = synthetic::note_path(i, notes());
        open.time(|| run(&mut s, "file.open", json!({"path": path, "newTab": true})));
    }
    open.report("file.open newTab (up to 100 tabs)", 16.0);
    let mut typing = Samples::new();
    for _ in 0..100 {
        typing.time(|| run(&mut s, "text.insert", json!({"text": "x"})));
    }
    typing.report("text.insert with 100 tabs kept", 2.0);
    let mut switch = Samples::new();
    for _ in 0..100 {
        switch.time(|| run(&mut s, "workspace.nextTab", json!({})));
    }
    switch.report("workspace.nextTab (100 tabs)", 16.0);
}
