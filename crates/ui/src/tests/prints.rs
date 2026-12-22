//! What the window paints, written to files: a refactoring that changes nothing leaves them
//! the same. Not a test of its own (nothing says which print is right), a tool:
//!
//! ```text
//! PYRITE_PRINTS=before cargo test -p pyrite-ui prints -- --ignored
//! (the refactoring)
//! PYRITE_PRINTS=after cargo test -p pyrite-ui prints -- --ignored
//! diff -r before after
//! ```

use std::hash::{Hash, Hasher};

use super::*;

/// A note with a line of everything the editor lays out in its own way.
const NOTE: &str = r##"---
tags: [a, b]
due: 2026-11-05
done: true
---
# Title with `code` and **bold**
A plain paragraph long enough to go on several rows when the window is narrow, with *italic*, ~~struck~~, ==marked==, `code`, a [[Other|link]], a [[Nowhere]], a [site](https://example.org), #tag, a note[^1] and $\frac{a}{b}$ inline.
Its second line, joined in Reading view when breaks are strict.

## A list
- a point
	- a point inside it, with **bold** words
		- [ ] a task
		- [x] a task done
1. first
2. second with $x^2$

> A quote
> with `code`
> > inside another

> [!tip]- Folded
> Its text is hidden.

> [!warning] A callout
> with a list:
> - [ ] one
> - two
>
> $$
> \sum_{i=0}^n i
> $$

| Fruit | Colour | **Weight** |
| :-- | :-: | --: |
| Lemon | yellow | 1 |
| Plum with a long name that makes the column wide and then wider | `purple` | $x_1$ |
| [[Other\|Fig]] | | 12 |

```rust
fn main() {
    println!("hello"); // a comment
}
```

$$
\int_0^1 \sqrt{x}\,dx
$$

```mermaid
flowchart LR
A[One] --> B{Two}
```

---

שלום עולם with `code` and [[Other]]
- مرحبا بالعالم **مهم**

| שם | גיל |
| --- | --- |
| דנה | 12 |

![[Other]]

<b>html</b> and a comment %%hidden%% and a trailing\
break

[^1]: The note's text, with *italic*.
"##;

/// One line a shape: its kind, its place, its text, and a hash of all of it.
fn print(h: &Harness<'static, App>) -> String {
    fn walk(shape: &egui::Shape, out: &mut String) {
        if let egui::Shape::Vec(all) = shape {
            return all.iter().for_each(|s| walk(s, out));
        }
        let all = format!("{shape:?}");
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        all.hash(&mut hash);
        let kind = all.split(['(', ' ', '{']).next().unwrap_or("");
        let text = if let egui::Shape::Text(t) = shape { t.galley.text() } else { "" };
        out.push_str(&format!("{kind} {:?} {text:?} {:x}\n", shape.visual_bounding_rect(), hash.finish()));
    }
    let mut out = String::new();
    h.output().shapes.iter().for_each(|s| {
        out.push_str(&format!("clip {:?}\n", s.clip_rect));
        walk(&s.shape, &mut out);
    });
    out
}

/// Run a command as the window does: a scene whose command fails would show nothing of it.
fn run(h: &mut Harness<'static, App>, id: &str, params: serde_json::Value) {
    h.state_mut().run_with(id, params).unwrap_or_else(|e| panic!("{id}: {e}"));
}

/// The main button pressed at `from`, moved to `to`, released there, a frame each time; the
/// scene `name`-held, then `name`.
fn dragged(h: &mut Harness<'static, App>, name: &str, from: egui::Pos2, to: egui::Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let moved = egui::Event::PointerMoved;
    for event in [moved(from), button(from, true), moved(from.lerp(to, 0.5)), moved(to)] {
        h.event(event);
        h.step();
    }
    h.step();
    keep(h, &format!("{name}-held"));
    h.event(button(to, false));
    h.run_steps(4);
    keep(h, name);
}

/// Write the scene `name`, as the window shows it now.
fn keep(h: &Harness<'static, App>, name: &str) {
    let to = std::path::PathBuf::from(std::env::var("PYRITE_PRINTS").expect("PYRITE_PRINTS names a folder"));
    // A test runs in its crate's folder: the path is read from the repository's.
    let to = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(to);
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(to.join(format!("{name}.txt")), print(h)).unwrap();
}

/// The empty folder of a vault of the same name at each run (the vault's name shows).
fn vault_named(name: &str) -> std::path::PathBuf {
    let dir = temp_root().join("pyrite-prints").join(name).join("Vault");
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// A session on such a vault, its note open.
fn session(name: &str) -> Session {
    let dir = vault_named(name);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("Note.md"), NOTE).unwrap();
    std::fs::write(dir.join("Other.md"), "---\nstatus: done\n---\n# Other\nback to [[Note]]\n- [ ] do").unwrap();
    std::fs::write(dir.join("sub/Third.md"), "---\nstatus: todo\n---\n[[Other]] and [[Note]]").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir})).unwrap();
    s.run("file.open", &json!({"path": "Note.md"})).unwrap();
    s
}

/// A window of `size` on `s`; a phone's when touched.
fn window(s: Session, size: (f32, f32), touched: bool) -> Harness<'static, App> {
    let app = if touched { App::new(s).touch_screen() } else { App::new(s) };
    Harness::builder().with_size(egui::vec2(size.0, size.1)).build_ui_state(frame, app)
}

/// The note in its three views, the caret on each line in turn, then selections.
#[test]
#[ignore = "a tool: see the top of the file"]
fn prints_of_the_editor() {
    for (screen, size, touched) in
        [("wide", (1200.0, 2400.0), false), ("narrow", (620.0, 3600.0), false), ("phone", (412.0, 4000.0), true)]
    {
        let mut h = window(session(&format!("editor-{screen}")), size, touched);
        h.run_steps(4);
        for option in ["", "editor.setStrictLineBreaks", "editor.setLineNumbers"] {
            if !option.is_empty() {
                run(&mut h, option, json!({"value": true}));
            }
            for mode in ["livePreview", "source", "reading"] {
                run(&mut h, "workspace.setViewMode", json!({"mode": mode}));
                h.run_steps(3);
                keep(&h, &format!("editor-{screen}-{mode}-{}", option.trim_start_matches("editor.set")));
            }
        }
        run(&mut h, "workspace.setViewMode", json!({"mode": "livePreview"}));
        let lines = h.state().session.tab.doc.blocks.len();
        for k in 0..lines {
            let off = h.state().session.tab.doc.block(k).map_or(0, |b| b.text.len()) / 2;
            let off = (0..=off).rev().find(|o| h.state().session.tab.doc.block(k).unwrap().text.is_char_boundary(*o));
            let at = json!({"block": k, "off": off.unwrap_or(0)});
            run(&mut h, "select.set", json!({"anchor": at, "focus": at}));
            h.run_steps(2);
            keep(&h, &format!("editor-{screen}-caret-{k:02}"));
        }
        for (a, b) in [(1, 12), (20, 40), (30, 33), (0, lines - 1)] {
            run(&mut h, "select.set", json!({"anchor": {"block": a, "off": 1}, "focus": {"block": b, "off": 0}}));
            h.run_steps(2);
            keep(&h, &format!("editor-{screen}-selection-{a}-{b}"));
        }
    }
}

/// The windows the scenes are shown in: a desktop's, a narrow one, a phone's (touched).
const SCREENS: [(&str, (f32, f32), bool); 3] =
    [("wide", (1200.0, 800.0), false), ("narrow", (620.0, 800.0), false), ("phone", (412.0, 900.0), true)];

/// What stands around the note, by name: the commands that show each.
fn scenes() -> Vec<(&'static str, Vec<(&'static str, serde_json::Value)>)> {
    let none = || json!({});
    vec![
        ("note", vec![]),
        ("files", vec![("workspace.showFiles", none())]),
        ("search", vec![("workspace.showSearch", none())]),
        ("tags", vec![("workspace.showTags", none())]),
        ("bookmarks", vec![("workspace.showBookmarks", none())]),
        ("backlinks", vec![("workspace.showBacklinks", none())]),
        ("outline", vec![("workspace.showOutline", none())]),
        ("properties", vec![("workspace.showProperties", none())]),
        ("split", vec![("workspace.splitVertical", none()), ("workspace.splitHorizontal", none())]),
        ("empty", vec![("workspace.newTab", none())]),
        ("palette", vec![("workspace.commandPalette", none())]),
        ("settings", vec![("workspace.openSettings", none())]),
        ("graph", vec![("graph.open", none())]),
        (
            "base",
            vec![
                ("bases.new", json!({"name": "Library", "folder": ""})),
                ("bases.setColumns", json!({"columns": ["file.name", "status"]})),
                ("bases.select", json!({"row": 0, "col": 1})),
            ],
        ),
        (
            "canvas",
            vec![
                ("canvas.new", json!({"name": "Board"})),
                ("canvas.addCard", json!({"text": "# One\n- [ ] do", "x": 0, "y": 0, "width": 200, "height": 100})),
                ("canvas.addCard", json!({"text": "Two", "x": 300, "y": 60, "width": 120, "height": 60})),
            ],
        ),
    ]
}

/// The window on the vault named `name`, in `language`, once the scene's commands ran.
fn staged(
    name: &str,
    language: &str,
    (size, touched): ((f32, f32), bool),
    commands: &[(&str, serde_json::Value)],
) -> Harness<'static, App> {
    let mut h = window(session(name), size, touched);
    run(&mut h, "app.setLanguage", json!({"language": language}));
    h.run_steps(3);
    for (id, params) in commands {
        run(&mut h, id, params.clone());
        h.run_steps(3);
    }
    h.run_steps(3);
    h
}

/// The window around the note: its panels, menus, dialogs and other kinds of tabs.
#[test]
#[ignore = "a tool: see the top of the file"]
fn prints_of_the_window() {
    for (screen, size, touched) in SCREENS {
        for language in ["en", "ar"] {
            for (name, commands) in scenes() {
                let name = format!("{screen}-{language}-{name}");
                keep(&staged(&name, language, (size, touched), &commands), &format!("window-{name}"));
            }
        }
        let canvas = scenes().pop().unwrap().1;
        let mut h = staged(&format!("{screen}-gestures"), "en", (size, touched), &canvas);
        // A card pressed, dragged, dropped, then a box drawn over the board's empty place.
        for (name, from, by) in [
            ("card", (0.45, 0.5), (60.0, 40.0)),
            ("corner", (0.3, 0.45), (30.0, 30.0)),
            ("box", (0.3, 0.8), (300.0, -400.0)),
        ] {
            let from = egui::pos2(size.0 * from.0, size.1 * from.1);
            dragged(&mut h, &format!("window-{screen}-canvas-{name}"), from, from + egui::vec2(by.0, by.1));
        }
        // Two tabs and the explorer: a tab dragged over the note, a file onto a folder, the menu
        // of a tab and of a folder.
        let two = [
            ("workspace.newTab", json!({})),
            ("file.open", json!({"path": "Other.md"})),
            ("workspace.showFiles", json!({})),
        ];
        let mut h = staged(&format!("{screen}-rows"), "en", (size, touched), &two);
        for (name, label, to) in [("tab", "Note", None), ("folder", "sub", None), ("file", "Other", Some("sub"))] {
            // The explorer's rows are on the left, the tabs at the top.
            let place = |h: &Harness<'static, App>, label: &str| {
                let all: Vec<_> = h.query_all_by_label(label).map(|n| n.rect().center()).collect();
                all.iter().copied().find(|p| (p.y < 45.0) == (name == "tab"))
            };
            let Some(from) = place(&h, label) else { continue };
            // (A file's menu says when it was changed: never the same print.)
            if name != "file" {
                press(&mut h, from, egui::PointerButton::Secondary, Modifiers::NONE);
                h.run_steps(3);
                keep(&h, &format!("window-{screen}-row-{name}-menu"));
                h.key_press(Key::Escape);
                h.run_steps(3);
            }
            let to = to.and_then(|to| place(&h, to)).unwrap_or(egui::pos2(size.0 * 0.6, size.1 * 0.5));
            dragged(&mut h, &format!("window-{screen}-row-{name}"), from, to);
        }
        let mut h = staged(&format!("{screen}-menus"), "en", (size, touched), &[]);
        for (name, at) in [("menu-text", (0.5, 0.5)), ("menu-title", (0.5, 0.02)), ("menu-side", (0.1, 0.3))] {
            let at = egui::pos2(size.0 * at.0, size.1 * at.1);
            press(&mut h, at, egui::PointerButton::Secondary, Modifiers::NONE);
            h.run_steps(3);
            keep(&h, &format!("window-{screen}-{name}"));
            h.key_press(Key::Escape);
            h.run_steps(3);
        }
        run(&mut h, "select.set", json!({"anchor": {"block": 1, "off": 2}, "focus": {"block": 1, "off": 7}}));
        h.run_steps(4);
        keep(&h, &format!("window-{screen}-selected"));
        for row in 0..8 {
            let at = egui::pos2(size.0 * 0.5, 120.0 + 60.0 * row as f32);
            press(&mut h, at, egui::PointerButton::Primary, Modifiers::NONE);
            h.run_steps(3);
            keep(&h, &format!("window-{screen}-click-{row}"));
        }
    }
}

/// The settings, each page; a PDF searched; the chat, what is typed in it, its answer.
#[test]
#[ignore = "a tool: see the top of the file"]
fn prints_of_the_tools() {
    for (screen, size, touched) in SCREENS {
        let mut h = staged(&format!("{screen}-pages"), "en", (size, touched), &[("workspace.openSettings", json!({}))]);
        let sections = pyrite_engine::cmd::settings::describe(&h.state().session)["sections"].as_array().unwrap().len();
        for i in 0..sections {
            h.state_mut().settings.as_mut().unwrap().section = i;
            h.run_steps(3);
            keep(&h, &format!("tools-{screen}-settings-{i:02}"));
        }
        let mut s = session(&format!("{screen}-pdf"));
        let doc = pyrite_engine::model::Document::from_text(&NOTE.repeat(4)).unwrap();
        let (pdf, _) = pyrite_engine::pdf::export(&doc, &pyrite_engine::pdf::Options::default()).unwrap();
        std::fs::write(s.vault_root.as_ref().unwrap().join("Paper.pdf"), pdf).unwrap();
        s.run("file.open", &json!({"path": "Paper.pdf"})).unwrap();
        let mut h = window(s, size, touched);
        h.run_steps(5);
        keep(&h, &format!("tools-{screen}-pdf"));
        run(&mut h, "media.find", json!({"text": "Fruit"}));
        h.run_steps(5);
        keep(&h, &format!("tools-{screen}-pdf-found"));
    }
    let answer = vec![pyrite_harness::testing::says("In **May**, see [[Choir/Spring]].")];
    for (name, typed) in [("typed", "When is it?"), ("commands", "/m"), ("command", "/model ")] {
        let mut h = super::chat::window_on(&vault_named(&format!("chat-{name}")), answer.clone());
        h.event(egui::Event::Text(typed.into()));
        h.run_steps(5);
        keep(&h, &format!("tools-chat-{name}"));
    }
    let mut h = super::chat::window_on(&vault_named("chat"), answer);
    run(&mut h, "chat.send", json!({"text": "When is the concert?"}));
    h.run_steps(8);
    keep(&h, "tools-chat-answer");
}

/// Nothing asked for, nothing painted: whatever shows, in a language of either way, the window
/// ends up waiting (one that never does empties a phone's battery).
#[test]
fn every_view_lets_the_window_rest() {
    let mut awake = Vec::new();
    for (screen, size, touched) in SCREENS {
        for language in ["en", "ar"] {
            for (name, commands) in scenes() {
                let mut h = staged(&format!("rest-{screen}-{language}-{name}"), language, (size, touched), &commands);
                // (A graph settles in a few seconds.)
                if !(0..600).any(|_| {
                    h.step();
                    super::transition::at_rest(&h)
                }) {
                    awake.push(format!("{screen} {language} {name}: {:?}", h.ctx.repaint_causes()));
                }
            }
        }
    }
    pyrite_i18n::set_language(pyrite_i18n::Lang::En);
    assert!(awake.is_empty(), "{awake:#?}");
}
