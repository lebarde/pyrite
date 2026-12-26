//! Structural tests: properties every command must have. A new command is covered by all of
//! them without writing anything (keep its `example` meaningful).

use std::sync::Arc;

use serde_json::{Value, json};

use crate::sample::sample_document;
use crate::{CmdError, CommandSpec, FileAccess, Registry, Session, cmd, model};

fn session() -> Session {
    let mut s = Session::new(sample_document());
    s.access = FileAccess::deny_all(); // tests never touch the user's files
    s
}

#[test]
fn ids_are_unique_and_namespaced() {
    let reg = cmd::registry();
    let mut ids: Vec<&str> = reg.all().iter().map(|s| s.id).collect();
    for id in &ids {
        let (area, name) = id.split_once('.').unwrap_or(("", ""));
        assert!(!area.is_empty() && !name.is_empty(), "`{id}`: ids are `area.camelCase`");
        assert!(id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'), "`{id}`");
        assert!(name.chars().next().unwrap().is_ascii_lowercase(), "`{id}`");
    }
    let n = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(n, ids.len(), "duplicate command id");
}

#[test]
fn every_command_is_documented() {
    for s in cmd::registry().all() {
        assert!(!s.label.is_empty() && !s.location.is_empty(), "{}", s.id);
        assert!(s.params.starts_with('{'), "{}: params describe an object", s.id);
        let ex: Value =
            serde_json::from_str(s.example).unwrap_or_else(|e| panic!("{}: example is not JSON: {e}", s.id));
        assert!(ex.is_object(), "{}: example is an object", s.id);
    }
}

/// Owner's bug: every command has its icon, so menus show an icon beside each label.
#[test]
fn every_command_has_an_icon() {
    let s = session();
    for spec in s.registry().all() {
        assert!(crate::icons::path(spec.icon).is_some(), "{}: no icon (`{}`)", spec.id, spec.icon);
    }
    let names: std::collections::HashSet<&str> = crate::icons::ICONS.iter().map(|(n, _)| *n).collect();
    assert_eq!(names.len(), crate::icons::ICONS.len(), "icon names are unique");
}

#[test]
fn shortcuts_are_unique() {
    let reg = cmd::registry();
    let mut keys: Vec<String> = reg
        .all()
        .iter()
        .flat_map(|s| std::iter::once(s.shortcut).chain(s.also.iter().copied()))
        .filter(|k| !k.is_empty())
        .map(|k| k.to_ascii_lowercase())
        .collect();
    let n = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(n, keys.len(), "two commands share a shortcut");
    // The keys are found as the window looks them up (the user's choices first, `hotkeys`).
    let s = session();
    assert_eq!(s.by_shortcut("mod+b").map(|s| s.id), Some("format.bold"));
    // The palette: Mod+P as in Obsidian, and Mod+Shift+P (owner's request, 2026-10).
    assert_eq!(s.by_shortcut("Mod+P").map(|s| s.id), Some("workspace.commandPalette"));
    assert_eq!(s.by_shortcut("Mod+Shift+P").map(|s| s.id), Some("workspace.commandPalette"));
}

/// The never-crash test: every command, junk parameters, never a panic.
#[test]
fn hostile_params_never_panic() {
    let junk = [
        json!(null),
        json!({}),
        json!([1, 2, 3]),
        json!("text"),
        json!({"text": 5, "value": "x", "path": [], "level": -1, "steps": "no"}),
        json!({"anchor": {"block": 9_999_999, "off": 99_999}, "focus": {"block": -1, "off": 1e308}}),
        json!({"text": "é\u{0}\u{202e}\r\n\r", "occurrence": 1e300, "title": "x".repeat(5000)}),
        json!({"steps": [{"command": "tools.playMacro", "params": {"steps": []}}, {"command": "nope"}]}),
        json!({"path": "../../../../etc/passwd"}),
    ];
    for spec in cmd::registry().all() {
        for j in &junk {
            let mut s = session();
            let _ = s.run(spec.id, j);
            assert!(s.tab.doc.validate().is_ok(), "{} left an invalid document", spec.id);
            assert!(
                s.tab.doc.check(s.tab.sel.anchor).is_ok() && s.tab.doc.check(s.tab.sel.focus).is_ok(),
                "{}",
                spec.id
            );
        }
    }
}

/// R3: the never-crash test, driven by each command's schema: every field gets every kind of
/// junk (wrong types, huge, negative, fractional, unicode, traversal, nested), each required
/// field is left out, and an unknown field is refused with a message naming it.
#[test]
fn hostile_params_per_schema_never_panic() {
    let deep = (0..64).fold(json!(1), |acc, _| json!([acc]));
    let junk = [
        json!(null),
        json!(true),
        json!(0),
        json!(-1),
        json!(u64::MAX),
        json!(i64::MIN),
        json!(1e300),
        json!(0.5),
        json!(""),
        json!("é\u{0}\u{202e}\r\n\r🙂"),
        json!("x".repeat(5000)),
        json!("../../../../etc/passwd"),
        json!([]),
        json!([1, "a", null]),
        json!({}),
        json!({"block": 9_999_999, "off": 99_999}),
        deep,
    ];
    let check = |s: &Session, id: &str| {
        assert!(s.tab.doc.validate().is_ok(), "{id} left an invalid document");
        assert!(s.tab.doc.check(s.tab.sel.anchor).is_ok() && s.tab.doc.check(s.tab.sel.focus).is_ok(), "{id}");
    };
    for spec in cmd::registry().all() {
        let Some(shape) = &spec.shape else { continue };
        let example: Value = serde_json::from_str(spec.example).unwrap();
        for f in &shape.fields {
            for j in &junk {
                let mut p = example.clone();
                p[f.name.as_str()] = j.clone();
                let mut s = session();
                let _ = s.run(spec.id, &p);
                check(&s, spec.id);
            }
            if f.required {
                let mut p = example.clone();
                if let Some(m) = p.as_object_mut() {
                    m.remove(&f.name);
                }
                let mut s = session();
                match s.run(spec.id, &p) {
                    Err(CmdError::Params(e)) => assert!(e.contains(&f.name), "{}: {e}", spec.id),
                    Err(CmdError::Disabled(_)) => {}
                    other => panic!("{}: `{}` left out: {other:?}", spec.id, f.name),
                }
            }
        }
        let mut p = example.clone();
        p["zzUnknown"] = json!(1);
        let mut s = session();
        match s.run(spec.id, &p) {
            Err(CmdError::Params(e)) => assert!(e.contains("zzUnknown"), "{}: {e}", spec.id),
            Err(CmdError::Disabled(_)) => {}
            other => panic!("{}: an unknown field was accepted: {other:?}", spec.id),
        }
    }
}

/// Found by the schema-driven hostile test: a replacement with a line break put it inside a
/// block (an invalid document).
#[test]
fn replace_refuses_a_line_break() {
    let mut s = session();
    let before = s.tab.doc.clone();
    let r = s.run("find.replace", &json!({"find": "Pyrite", "replace": "a\nb", "all": true}));
    assert!(matches!(r, Err(CmdError::Params(_))), "{r:?}");
    assert_eq!(s.tab.doc, before);
}

/// R3: each example is valid for its command's type, and the schema says what the summary says.
#[test]
fn examples_fit_their_schema() {
    for spec in cmd::registry().all() {
        let example: Value = serde_json::from_str(spec.example).unwrap();
        if let Err(e) = (spec.check)(&example) {
            panic!("{}: its example doesn't fit its parameters: {e}", spec.id);
        }
        assert!(spec.shape.is_some(), "{}: its parameters are typed (CommandSpec::new)", spec.id);
        let schema = spec.schema();
        assert_eq!(schema["type"], "object", "{}", spec.id);
        if let Some(shape) = &spec.shape {
            assert_eq!(schema["additionalProperties"], json!(false), "{}", spec.id);
            for f in &shape.fields {
                assert!(spec.params.contains(&format!("\"{}\"", f.name)), "{}: {}", spec.id, spec.params);
                assert!(f.name.chars().all(|c| c.is_ascii_alphanumeric()), "{}: `{}` is camelCase", spec.id, f.name);
            }
        }
    }
}

/// Every example works on the sample, and Undo after it restores the document exactly.
#[test]
fn every_example_runs_and_undo_restores() {
    for spec in cmd::registry().all() {
        if matches!(spec.id, "edit.undo" | "edit.redo") {
            continue;
        }
        let mut s = session();
        let _ = s.run("select.text", &json!({"text": "command"}));
        let before = s.tab.doc.clone();
        let params: Value = serde_json::from_str(spec.example).unwrap();
        match s.run(spec.id, &params) {
            Ok(_) => {}
            Err(CmdError::Disabled(_) | CmdError::Access(_)) => continue,
            Err(e) => panic!("{}: its example fails: {e}", spec.id),
        }
        if spec.loads {
            // Another document: its undo history starts empty.
            assert!(!s.can_undo(), "{}: a loaded document has no undo step", spec.id);
            continue;
        }
        if spec.mutates && s.tab.doc != before {
            s.run("edit.undo", &json!({})).unwrap();
            assert_eq!(s.tab.doc, before, "{}: undo didn't restore the document", spec.id);
            s.run("edit.redo", &json!({})).unwrap();
            assert_ne!(s.tab.doc, before, "{}: redo didn't reapply it", spec.id);
        }
    }
}

#[test]
fn a_failed_command_changes_nothing() {
    let mut s = session();
    s.run("text.insert", &json!({"text": "a"})).unwrap();
    let (doc, undo) = (s.tab.doc.clone(), s.undo_labels());
    let err = s.run(
        "tools.playMacro",
        &json!({"steps": [{"command": "text.insert", "params": {"text": "b"}}, {"command": "nope"}]}),
    );
    assert!(err.is_err());
    assert_eq!(s.tab.doc, doc, "the first step was rolled back");
    assert_eq!(s.undo_labels(), undo);
    assert!(s.status.contains("nope"), "the status bar says why: {}", s.status);
}

#[test]
fn a_panicking_command_is_contained() {
    fn boom(_: &mut Session, _: &Value) -> crate::CmdResult {
        let v: Vec<u8> = Vec::new();
        #[allow(clippy::indexing_slicing)]
        let x = v[3]; // a bug
        Ok(json!(x))
    }
    let mut specs = cmd::registry().all().to_vec();
    specs.push(CommandSpec::raw("test.boom", "Boom", "Tests", boom));
    let mut s = Session::with_registry(sample_document(), Arc::new(Registry::new(specs)));
    let before = s.tab.doc.clone();
    let err = s.run("test.boom", &json!({})).unwrap_err();
    assert!(err.to_string().contains("internal error"), "{err}");
    assert_eq!(s.tab.doc, before);
    assert!(!s.can_undo(), "no undo step for a failed command");
    assert!(s.run("text.insert", &json!({"text": "still alive"})).is_ok());
}

/// A registry with three test commands: one that fails, one that succeeds after a failure it
/// ignored, and one that sets a message of its own.
fn status_registry() -> Arc<Registry> {
    fn fail(_: &mut Session, _: &Value) -> crate::CmdResult {
        Err(CmdError::Failed("test.fail: no".into()))
    }
    fn fail_inside(s: &mut Session, _: &Value) -> crate::CmdResult {
        let _ = s.run("test.fail", &json!({}));
        Ok(json!(null))
    }
    fn own_message(s: &mut Session, _: &Value) -> crate::CmdResult {
        s.status = "Done: 3 items".into();
        Ok(json!(null))
    }
    let mut specs = cmd::registry().all().to_vec();
    specs.push(CommandSpec::raw("test.fail", "Fail", "Tests", fail));
    specs.push(CommandSpec::raw("test.failInside", "Fail inside", "Tests", fail_inside));
    specs.push(CommandSpec::raw("test.ownMessage", "Own message", "Tests", own_message));
    Arc::new(Registry::new(specs))
}

#[test]
fn a_working_command_clears_the_error_a_failed_one_showed() {
    let mut s = Session::with_registry(sample_document(), status_registry());
    assert!(s.run("test.fail", &json!({})).is_err());
    assert_eq!(s.status, "test.fail: no");
    assert!(s.run("caret.docEnd", &json!({})).is_ok());
    assert!(s.status.is_empty(), "the error went: {}", s.status);
}

#[test]
fn a_nested_failure_inside_a_working_command_leaves_no_message() {
    let mut s = Session::with_registry(sample_document(), status_registry());
    assert!(s.run("test.failInside", &json!({})).is_ok());
    assert!(s.status.is_empty(), "the nested error stayed: {}", s.status);
}

#[test]
fn a_working_command_keeps_the_message_it_sets_itself() {
    let mut s = Session::with_registry(sample_document(), status_registry());
    assert!(s.run("test.fail", &json!({})).is_err());
    assert!(s.run("test.ownMessage", &json!({})).is_ok());
    assert_eq!(s.status, "Done: 3 items");
}

#[test]
fn opening_a_note_clears_the_error_of_a_note_that_would_not_open() {
    let dir = std::env::temp_dir().join(format!("pyrite-status-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), "# A\n").unwrap();
    let mut s = Session::new(model::Document::new());
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(s.run("file.open", &json!({"path": "Missing.md"})).is_err());
    assert!(!s.status.is_empty(), "the failure says why");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    assert!(s.status.is_empty(), "the error went: {}", s.status);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn typing_is_one_undo_step_and_caret_moves_split_it() {
    let mut s = session();
    s.run("caret.docEnd", &json!({})).unwrap();
    for c in ["a", "b", "c"] {
        s.run("text.insert", &json!({"text": c})).unwrap();
    }
    assert_eq!(s.undo_labels(), vec!["Type Text"]);
    s.run("caret.left", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "d"})).unwrap();
    assert_eq!(s.undo_labels().len(), 2);
}

#[test]
fn a_command_without_effect_leaves_no_undo_step() {
    let mut s = session();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("text.backspace", &json!({})).unwrap();
    assert!(!s.can_undo());
    assert!(!s.tab.dirty);
}

#[test]
fn a_macro_is_one_undo_step_and_repeat_reruns_the_last_command() {
    let mut s = session();
    s.run("tools.recordMacro", &json!({"action": "start"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    let steps = s.run("tools.recordMacro", &json!({"action": "stop"})).unwrap();
    let before = s.tab.doc.clone();
    s.run("tools.playMacro", &steps).unwrap();
    assert!(s.tab.doc.plain_text().ends_with("!!"));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc, before);
    s.run("edit.repeat", &json!({})).unwrap();
    assert!(s.tab.doc.plain_text().ends_with("!!"));
}

/// Architecture fitness: only `io.rs` touches the file system.
#[test]
fn command_modules_never_touch_the_file_system() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/cmd");
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let text = std::fs::read_to_string(e.path()).unwrap();
        for bad in ["std::fs", "fs::", "File::open", "File::create"] {
            assert!(!text.contains(bad), "{:?} uses `{bad}`: go through crate::io", e.path());
        }
    }
}

#[test]
fn the_registry_describes_every_command() {
    let reg = cmd::registry();
    let d = reg.describe();
    assert_eq!(d.as_array().map(Vec::len), Some(reg.all().len()));
}

/// Themes are session state an agent drives without a window: CSS in, computed styles out.
#[test]
fn appearance_themes_snippets_and_inspection() {
    let mut s = session();
    let accent = |s: &mut Session| s.run("appearance.inspect", &json!({"path": "editor a"})).unwrap()["color"].clone();
    // Dark by default, a warm accent in each scheme.
    assert_eq!(accent(&mut s), json!("#f0a43c"));
    s.run("appearance.setScheme", &json!({"scheme": "light"})).unwrap();
    assert_eq!(accent(&mut s), json!("#9c5a0c"));
    s.run("appearance.setScheme", &json!({"scheme": "dark"})).unwrap();
    assert_eq!(accent(&mut s), json!("#f0a43c"));

    // A theme overrides the variables; a snippet comes after the theme.
    let r = s
        .run("appearance.setTheme", &json!({"css": ":root, .theme-dark { --accent: #ff0000 }", "name": "red"}))
        .unwrap();
    assert_eq!(r["diagnostics"], json!([]));
    assert_eq!(accent(&mut s), json!("#ff0000"));
    s.run("appearance.addSnippet", &json!({"name": "blue-links", "css": "a { color: blue }"})).unwrap();
    assert_eq!(accent(&mut s), json!("#0000ff"));
    s.run("appearance.removeSnippet", &json!({"name": "blue-links"})).unwrap();
    s.run("appearance.setTheme", &json!({})).unwrap();
    assert_eq!(accent(&mut s), json!("#f0a43c"));

    let check = s.run("appearance.checkTheme", &json!({"css": "h1 { colour: red }\np[x] {}"})).unwrap();
    assert_eq!(check["ok"], json!(false));
    assert_eq!(check["diagnostics"].as_array().map(Vec::len), Some(2));
    // Nothing here is an edit: no undo step, the document is untouched.
    assert!(!s.can_undo());
    assert!(!s.tab.dirty);
}

/// Settings (accent colour, text size, fonts) set the theme's variables over any theme, and
/// what is derived from the accent follows it.
#[test]
fn theme_settings_override_every_theme() {
    let mut s = session();
    let inspect = |s: &mut Session, path: &str| s.run("appearance.inspect", &json!({"path": path})).unwrap();
    s.run(
        "appearance.setTheme",
        &json!({"css": ":root, .theme-dark { --accent: #ff0000 } editor { --font-size: 12px }"}),
    )
    .unwrap();
    s.run("appearance.setAccentColor", &json!({"color": "rebeccapurple"})).unwrap();
    assert_eq!(inspect(&mut s, "editor a")["color"], json!("#663399"));
    // The selection is mixed from the accent: it changes too (30 % in the dark scheme).
    assert_eq!(inspect(&mut s, "editor p ::selection")["background"], json!("#6633994d"));
    s.run("appearance.setFontSize", &json!({"size": 20})).unwrap();
    s.run("appearance.setFont", &json!({"role": "text", "family": "Liberation Serif"})).unwrap();
    let p = inspect(&mut s, "editor > p");
    // A theme that sets the variable deeper than the root still wins there (its choice).
    assert_eq!(p["font_size"], json!(12.0));
    assert_eq!(p["font_family"], json!(["Liberation Serif", "sans-serif"]));
    s.run("appearance.setTheme", &json!({})).unwrap();
    assert_eq!(inspect(&mut s, "editor > p")["font_size"], json!(20.0));
    let st = s.run("appearance.state", &json!({})).unwrap();
    assert_eq!(st["settings"]["accent"], json!("#663399"));
    assert_eq!(st["settings"]["fonts"]["text"], json!(["Liberation Serif"]));
    // A list (#35, M29, as Obsidian's): tried in its order, each family once.
    s.run("appearance.setFont", &json!({"role": "text", "families": ["Charter", "Liberation Serif", "charter"]}))
        .unwrap();
    assert_eq!(inspect(&mut s, "editor > p")["font_family"], json!(["Charter", "Liberation Serif", "sans-serif"]));
    assert_eq!(s.appearance.settings.fonts(crate::appearance::FontRole::Text), ["Charter", "Liberation Serif"]);
    let vars =
        s.run("appearance.inspect", &json!({"path": "editor", "vars": ["--selection", "--radius", "--nope"]})).unwrap();
    assert_eq!(vars["vars"], json!({"--selection": "#6633994d", "--radius": "4px", "--nope": null}));
    // Back to the theme's own values.
    s.run("appearance.setAccentColor", &json!({})).unwrap();
    s.run("appearance.setFont", &json!({"role": "text"})).unwrap();
    s.run("appearance.setFontSize", &json!({})).unwrap();
    assert_eq!(inspect(&mut s, "editor a")["color"], json!("#f0a43c"));
    assert_eq!(inspect(&mut s, "editor > p")["font_size"], json!(16.0));
    // A step goes one pixel from the size shown (the theme's own when none is set), within bounds.
    let r = s.run("appearance.stepFontSize", &json!({"step": "larger"})).unwrap();
    assert_eq!(r["fontSize"], json!(17.0));
    assert_eq!(inspect(&mut s, "editor > p")["font_size"], json!(17.0));
    s.run("appearance.setFontSize", &json!({"size": 8})).unwrap();
    let r = s.run("appearance.stepFontSize", &json!({"step": "smaller"})).unwrap();
    assert_eq!(r["fontSize"], json!(8.0));
    s.run("appearance.setFontSize", &json!({})).unwrap();
    // Bad values are refused, not half applied; nothing reaches the CSS unchecked.
    for (cmd, params) in [
        ("appearance.setAccentColor", json!({"color": "nope"})),
        ("appearance.setFontSize", json!({"size": 4})),
        ("appearance.setFontSize", json!({"size": "big"})),
        ("appearance.setFont", json!({"role": "text", "family": "x\"; } h1 { color: red"})),
        ("appearance.setFont", json!({"role": "headings", "family": "x"})),
        ("appearance.setFont", json!({"role": "text", "families": ["Good", "x\"; } h1 { color: red"]})),
    ] {
        assert!(s.run(cmd, &params).is_err(), "{cmd} {params}");
    }
    assert_eq!(s.run("appearance.state", &json!({})).unwrap()["settings"]["fontSize"], json!(null));
}

/// Every node the renderer produces, in every view, is in the style tree's vocabulary (so a
/// theme that only names documented nodes reaches everything).
#[test]
fn every_rendered_node_is_in_the_vocabulary() {
    use pyrite_style::vocab::{LINE_TAGS, knows_class, knows_tag};
    let mut s = session();
    for mode in ["source", "livePreview", "reading"] {
        let r = s.run("document.render", &json!({"mode": mode})).unwrap();
        for line in r["lines"].as_array().unwrap() {
            let tag = line["elem"]["tag"].as_str().unwrap();
            assert!(LINE_TAGS.contains(&tag), "{tag}");
            for c in line["elem"]["classes"].as_array().unwrap() {
                assert!(knows_class(Some(tag), c.as_str().unwrap()), "{tag}.{c}");
            }
            for run in line["runs"].as_array().unwrap() {
                for node in run["nodes"].as_array().unwrap() {
                    let t = node["tag"].as_str().unwrap();
                    assert!(knows_tag(t), "{t}");
                    for c in node["classes"].as_array().unwrap() {
                        assert!(knows_class(Some(t), c.as_str().unwrap()), "{t}.{c}");
                    }
                }
            }
        }
    }
    let v = s.run("appearance.vocabulary", &json!({"part": "variables"})).unwrap();
    assert!(v["variables"].as_array().unwrap().iter().any(|x| x["name"] == json!("--accent")));
    assert!(s.run("appearance.vocabulary", &json!({"part": "colours"})).is_err());
}

/// The theme check separates errors (skipped) from warnings (kept, but they never match).
#[test]
fn check_theme_reports_errors_and_warnings() {
    let mut s = session();
    let r = s
        .run("appearance.checkTheme", &json!({"css": "h1 { padding: 10% }\nheading { color: red }\nh2 { color: red }"}))
        .unwrap();
    assert_eq!((r["errors"].clone(), r["warnings"].clone(), r["ok"].clone()), (json!(1), json!(1), json!(false)));
    assert_eq!(r["diagnostics"][1]["level"], json!("warning"));
    assert_eq!(r["diagnostics"][1]["line"], json!(2));
}

#[test]
fn view_modes_and_rendered_lines() {
    let mut s = session();
    assert_eq!(s.run("appearance.state", &json!({})).unwrap()["mode"], json!("livePreview"));
    s.run("workspace.togglePreviewMode", &json!({})).unwrap();
    assert_eq!(s.run("appearance.state", &json!({})).unwrap()["mode"], json!("reading"));
    s.run("workspace.toggleSourceMode", &json!({})).unwrap();
    assert_eq!(s.run("appearance.state", &json!({})).unwrap()["mode"], json!("source"));
    let r = s.run("document.render", &json!({"block": 0, "mode": "reading"})).unwrap();
    assert_eq!(r["lines"][0]["elem"]["tag"], json!("h1"));
    assert_eq!(r["lines"][0]["shown"], json!("The Pyrite Handbook"));
    assert!(s.run("document.render", &json!({"block": 99})).is_err());

    // Tables render as rows with cells; their alignments are listed.
    let mut s = Session::new(pyrite_model::Document::from_text("| A | B |\n|---|--:|\n| 1 | 2 |").unwrap());
    let r = s.run("document.render", &json!({"mode": "reading"})).unwrap();
    assert_eq!(r["tables"][0]["aligns"], json!(["start", "right"]));
    assert_eq!(r["lines"][0]["elem"]["tag"], json!("tr"));
    assert_eq!(r["lines"][2]["shown"], json!("12"));

    // Callouts: listed with their type, their title line rendered (#18).
    let mut s = Session::new(pyrite_model::Document::from_text("> [!warning]- Careful\n> body").unwrap());
    let r = s.run("document.render", &json!({"mode": "reading"})).unwrap();
    assert_eq!(
        r["callouts"][0],
        json!({"blocks": [0, 2], "class": "callout-warning", "foldable": true, "folded": true})
    );
    // The icon's room before the title, the chevron's after it.
    assert_eq!(
        r["lines"][0]["shown"],
        json!(format!("{}Careful{}", pyrite_render::ICON_SLOT, pyrite_render::ICON_SLOT_AFTER))
    );
    assert_eq!(r["lines"][0]["runs"][0]["nodes"][0]["classes"], json!(["callout-icon"]));
    // A click on the title unfolds it in the view; the text doesn't change (#18).
    let before = s.tab.doc.plain_text();
    assert_eq!(s.run("format.toggleCalloutFold", &json!({"block": 1})).unwrap(), json!({"block": 0, "folded": false}));
    let r = s.run("document.render", &json!({"mode": "reading"})).unwrap();
    assert_eq!(r["callouts"][0]["folded"], json!(false));
    assert_eq!((s.tab.doc.plain_text(), s.tab.dirty), (before, false));
    s.tab.sel = crate::Selection::caret(model::Pos::new(1, 6));
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    assert!(s.tab.doc.block(0).unwrap().folded, "editing keeps the reader's fold");
    assert_eq!(s.run("format.toggleCalloutFold", &json!({"block": 0, "value": true})).unwrap()["folded"], json!(true));
    assert!(!s.tab.doc.block(0).unwrap().folded);
    let mut plain = Session::new(
        pyrite_model::Document::from_text(
            "> [!tip] Not foldable
text",
        )
        .unwrap(),
    );
    assert!(matches!(plain.run("format.toggleCalloutFold", &json!({"block": 0})), Err(CmdError::Disabled(_))));
    assert!(matches!(plain.run("format.toggleCalloutFold", &json!({"block": 1})), Err(CmdError::Disabled(_))));
    assert!(matches!(plain.run("format.toggleCalloutFold", &json!({"block": 9})), Err(CmdError::Params(_))));
    assert_eq!(r["lines"][0]["elem"]["classes"], json!(["callout", "callout-title", "callout-warning"]));
    assert_eq!(r["lines"][1]["shown"], json!("body"));

    // Code blocks: tokens of a known language are `span.code-*` runs; footnotes show their
    // labels (#18).
    let mut s = Session::new(
        pyrite_model::Document::from_text(
            "```python
return None
```
A[^1]
[^1]: B",
        )
        .unwrap(),
    );
    let r = s.run("document.render", &json!({"mode": "reading"})).unwrap();
    assert_eq!(r["lines"][1]["runs"][0]["nodes"][0]["classes"], json!(["code-keyword"]));
    assert_eq!(r["lines"][1]["runs"][2]["nodes"][0]["classes"], json!(["code-literal"]));
    assert_eq!(r["lines"][3]["shown"], json!("A1"));
    assert_eq!(r["lines"][4]["shown"], json!("1. B"));
    assert_eq!(r["lines"][4]["elem"]["classes"], json!(["footnote-def"]));
    // Reading view numbers footnotes in the order of their first reference (#18).
    let mut s = Session::new(pyrite_model::Document::from_text("A[^z] B[^a]\n[^a]: first\n[^z]: second").unwrap());
    let r = s.run("document.render", &json!({"mode": "reading"})).unwrap();
    assert_eq!(r["lines"][0]["shown"], json!("A1 B2"));
    assert_eq!(r["lines"][2]["shown"], json!("1. second"));
    assert_eq!(r["footnotes"][0], json!({"label": "z", "number": 1, "def": 2, "ref": 0}));
    s.tab.sel = crate::Selection::caret(model::Pos::new(2, 0));
    let r = s.run("document.render", &json!({"mode": "livePreview"})).unwrap();
    assert_eq!(r["lines"][0]["shown"], json!("Az Ba"), "Live Preview keeps the labels");

    // Math: inline math reads as its linear form, a `$$` block is listed and shows on its
    // first line; with the caret in it, its source shows (#18).
    let mut s = Session::new(pyrite_model::Document::from_text("Area $\\pi r^2$.\n$$\n\\frac{a}{b}\n$$").unwrap());
    let r = s.run("document.render", &json!({"mode": "reading"})).unwrap();
    assert_eq!(r["lines"][0]["shown"], json!("Area πr²."));
    assert_eq!(r["lines"][0]["runs"][2]["display"], json!({"kind": "math"}));
    assert_eq!(
        r["math"][0],
        json!({"blocks": [1, 4], "tex": "\\frac{a}{b}", "linear": "a/b", "quote": 0, "indent": 0})
    );
    assert_eq!(r["lines"][1]["elem"]["classes"], json!(["math-block"]));
    assert_eq!((r["lines"][1]["shown"].clone(), r["lines"][2]["shown"].clone()), (json!("a/b"), json!("")));
    s.run("select.set", &json!({"anchor": {"block": 2, "off": 0}, "focus": {"block": 2, "off": 0}})).unwrap();
    let r = s.run("document.render", &json!({"mode": "livePreview"})).unwrap();
    assert_eq!(r["lines"][2]["shown"], json!("\\frac{a}{b}"));

    // In a quote and in a callout (#18): the formula shows in the quote's or callout's box,
    // the `>` aren't TeX.
    let mut s = Session::new(
        pyrite_model::Document::from_text("> $$\n> x^2\n> $$\n\n> [!tip] Sum\n> $$\\sum_i i$$\n> after").unwrap(),
    );
    let r = s.run("document.render", &json!({"mode": "reading"})).unwrap();
    assert_eq!(r["math"][0], json!({"blocks": [0, 3], "tex": "x^2", "linear": "x²", "quote": 1, "indent": 0}));
    assert_eq!(r["math"][1]["blocks"], json!([5, 6]));
    assert_eq!(r["lines"][0]["elem"]["tag"], json!("blockquote"));
    assert_eq!(r["lines"][0]["shown"], json!("x²"));
    assert_eq!(r["lines"][5]["elem"]["classes"], json!(["callout", "callout-tip"]));
    assert_eq!(r["lines"][6]["elem"]["classes"], json!(["callout", "callout-tip"]));

    // Under a list item (#18): the item's content, indented; `indent` says how far.
    let mut s = Session::new(pyrite_model::Document::from_text("- item\n  $$\n  x^2\n  $$").unwrap());
    let r = s.run("document.render", &json!({"mode": "reading"})).unwrap();
    assert_eq!(r["math"][0], json!({"blocks": [1, 4], "tex": "x^2", "linear": "x²", "quote": 0, "indent": 2}));
    assert_eq!(r["lines"][1]["shown"], json!("x²"));
}

/// Owner's bug « Default vault »: `vault.open` records the vault; `vault.openLast` reopens the
/// most recent one that still exists, as the app and the CLI do at launch.
#[test]
fn the_last_opened_vault_is_reopened() {
    let base = std::env::temp_dir().join(format!("pyrite-last-vault-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (a, b) = (base.join("a"), base.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let list = base.join("cache").join(crate::recent::FILE);
    let fresh = || {
        let mut s = Session::new(model::Document::new());
        s.recent_vaults = Some(list.clone());
        s
    };

    // A session without the list neither records nor offers it.
    let mut plain = Session::new(model::Document::new());
    plain.run("vault.open", &json!({"path": a})).unwrap();
    assert!(matches!(plain.run("vault.openLast", &json!({})), Err(CmdError::Disabled(_))));
    assert!(!list.exists());

    let mut s = fresh();
    assert!(matches!(s.run("vault.openLast", &json!({})), Err(CmdError::Disabled(_))));
    assert_eq!(s.run("vault.open", &json!({"path": a})).unwrap()["remembered"], json!(true));
    s.run("vault.open", &json!({"path": b})).unwrap();

    let mut next = fresh();
    next.run("vault.openLast", &json!({})).unwrap();
    assert_eq!(next.vault_root, Some(crate::fsys::canonicalize(&b).unwrap()));
    let r = next.run("vault.recent", &json!({})).unwrap();
    assert_eq!(r["vaults"].as_array().map(Vec::len), Some(2));
    assert_eq!(r["vaults"][0]["open"], json!(true));
    assert_eq!(r["vaults"][1]["name"], json!("a"));

    // A vault whose folder is gone is skipped; forgetting one leaves its folder alone.
    std::fs::remove_dir_all(&b).unwrap();
    let mut after = fresh();
    after.run("vault.openLast", &json!({})).unwrap();
    assert_eq!(after.vault_root, Some(crate::fsys::canonicalize(&a).unwrap()));
    assert_eq!(after.run("vault.forget", &json!({"path": a})).unwrap()["forgotten"], json!(true));
    assert!(a.is_dir());
    let r = after.run("vault.recent", &json!({})).unwrap();
    assert_eq!(r["vaults"][0]["exists"], json!(false));
    let _ = std::fs::remove_dir_all(&base);
}

/// R2: the traits `Session::run` used to read from command ids are flags now; the built-in
/// commands keep the ones their area gave them.
#[test]
fn command_traits_are_flags_matching_their_areas() {
    let s = Session::new(model::Document::new());
    for spec in s.registry().all() {
        let id = spec.id;
        // Only the commands that change files tell the window to read them again: checking for
        // outside changes does when it found some, and the read-only ones never do (the file
        // explorer reads the tree with `vault.tree`: flagged, it read the vault again every
        // frame, forever).
        let read_only = [
            "vault.refresh",
            "vault.tree",
            "vault.folders",
            "vault.browse",
            "vault.completeFolder",
            "vault.recent",
            "file.revealInNavigation",
            "file.showInSystemExplorer",
            "file.openInDefaultApp",
            "file.copyUrl",
            "file.copyPath",
            "file.copySystemPath",
            "file.share",
        ];
        // The notes' commands by path that write (`cmd::notes`).
        let writes_a_note =
            ["note.edit", "note.create", "note.write", "note.move", "note.delete", "note.restore"].contains(&id);
        let files = (id.starts_with("file.") || id.starts_with("vault.")) && !read_only.contains(&id) || writes_a_note;
        // (A module's command says so itself, by what it declares it changes.)
        assert!(spec.touches_files == files || id.starts_with(pyrite_extend::PREFIX), "{id}");
        assert_eq!(spec.moves_caret, id.starts_with("caret.") || id.starts_with("select."), "{id}");
        assert_eq!(spec.recordable, !id.starts_with("tools."), "{id}");
        assert_eq!(spec.joins_typing, id == "text.insert", "{id}");
    }
}

/// R1: every command's example runs while the active tab shows a note, the graph view or a
/// canvas: nothing panics, and a command that fails leaves the tab (graph and canvas included)
/// and the layout as they were.
fn every_example_runs_on(kind: &str) {
    let dir = std::env::temp_dir().join(format!("pyrite-r1-{kind}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("example.md"), "# Example\nsome command text [[Other]]\n").unwrap();
    std::fs::write(dir.join("Other.md"), "other\n").unwrap();
    let setup = || {
        let mut s = Session::new(model::Document::new());
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        s.run("file.open", &json!({"path": "example.md"})).unwrap();
        match kind {
            "graph" => {
                s.run("graph.openGlobal", &json!({"newTab": true})).unwrap();
            }
            "canvas" => {
                s.run("canvas.new", &json!({"name": format!("Board {}", s.tab_count()), "newTab": true})).unwrap();
                s.run("canvas.addCard", &json!({"text": "card", "x": 0, "y": 0})).unwrap();
            }
            _ => {}
        }
        // Confined to the vault: examples never write elsewhere.
        s.access = FileAccess::confined(Some(&dir), Some(&dir)).unwrap();
        s
    };
    for spec in cmd::registry().all() {
        let mut s = setup();
        let before = (s.tab.clone(), s.workspace, s.tabs());
        let params: Value = serde_json::from_str(spec.example).unwrap();
        if let Err(e) = s.run(spec.id, &params) {
            assert!(!e.to_string().contains("internal error"), "{kind} tab, {}: {e}", spec.id);
            if s.tab_id() == before.0.id && spec.mutates {
                assert_eq!(s.tab.doc, before.0.doc, "{kind} tab, {}: failed but changed the note", spec.id);
                assert_eq!(s.tab.graph_view, before.0.graph_view, "{kind} tab, {}: graph half changed", spec.id);
                assert_eq!(s.tab.canvas, before.0.canvas, "{kind} tab, {}: canvas half changed", spec.id);
                assert_eq!(s.workspace, before.1, "{kind} tab, {}: layout half changed", spec.id);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// Three tests, so that they run at the same time.
#[test]
fn every_example_runs_on_a_note() {
    every_example_runs_on("note");
}

#[test]
fn every_example_runs_on_a_graph() {
    every_example_runs_on("graph");
}

#[test]
fn every_example_runs_on_a_canvas() {
    every_example_runs_on("canvas");
}

/// i18n (owner's request, 2026-11-03; step 1 French, step 2 Spanish, Portuguese, German,
/// Italian): in every language, every text the window shows from the engine's data — each command's label and location, the status bar's hints, the settings'
/// sections, names, descriptions and options — has its French entry. The texts of the code
/// (`tr("…")`) are checked by `cargo xtask i18n`.
#[test]
fn every_text_the_window_shows_is_translated() {
    use pyrite_i18n::{Lang, tr_in};
    let mut s = Session::new(sample_document());
    s.chat.available = true;
    // Every module on: its commands, its views and its settings show their texts too.
    for l in crate::plugins::built_in() {
        s.run("plugins.setCorePlugin", &serde_json::json!({"plugin": l.about.id, "on": true})).unwrap();
    }
    // The models that read the notes: their section shows where choices are kept.
    let nowhere = std::env::temp_dir().join("pyrite-no-settings");
    s.embeddings.keep_in(&nowhere, &nowhere);
    let mut missing = Vec::new();
    let langs: Vec<Lang> = Lang::ALL.iter().copied().filter(|l| *l != Lang::En).collect();
    let mut check = |t: &str, what: &str| {
        for l in &langs {
            if !t.is_empty() && tr_in(*l, None, t).is_none() {
                missing.push(format!("{}: {what}: {t:?}", l.code()));
            }
        }
    };
    for c in s.registry().all() {
        check(c.label, c.id);
        check(c.location, c.id);
    }
    crate::embeddings::offered::ALL.iter().for_each(|m| check(m.why, m.id));
    // What a form asks for, for a module's command.
    let asks = |c: &&crate::CommandSpec| {
        c.id.starts_with(pyrite_extend::PREFIX) && c.shape.iter().any(|s| s.fields.iter().any(|f| f.required))
    };
    for c in s.registry().all().iter().filter(|c| c.palette).filter(asks) {
        for f in c.shape.iter().flat_map(|shape| &shape.fields) {
            // (As the form writes it: `atTop` is At top.)
            let mut name: String = f
                .name
                .chars()
                .map(|c| if c.is_uppercase() { format!(" {}", c.to_lowercase()) } else { c.into() })
                .collect();
            name.get_mut(..1).into_iter().for_each(str::make_ascii_uppercase);
            check(&name, c.id);
            for one in f.schema["enum"].as_array().into_iter().flatten() {
                check(one.as_str().unwrap_or(""), c.id);
            }
        }
    }
    // Every context's hints: a sample of sessions in each.
    let mut contexts = vec![Session::new(sample_document())];
    let mut graph = Session::new(sample_document());
    let _ = graph.run("graph.openGlobal", &serde_json::json!({}));
    contexts.push(graph);
    use crate::hints::Field;
    for field in [Field::Commands { chat: true }, Field::List, Field::Form, Field::Chat] {
        let mut typing = Session::new(sample_document());
        typing.typing_in = Some(field);
        contexts.push(typing);
    }
    for s in &contexts {
        for h in crate::hints::hints(s) {
            check(h.label, "hint");
        }
    }
    for t in crate::properties::PropType::CHOICES {
        check(t.label(), "property type");
    }
    check(crate::properties::PropType::Tags.label(), "property type");
    for (_, label) in crate::cmd::convert::CONVERSIONS {
        check(label, "conversion");
    }
    check(crate::properties::PropType::Aliases.label(), "property type");
    // Names, the same in every language: a font, an editor's.
    let mut names = vec!["Liberation Mono", "Vim"];
    names.extend(Lang::ALL.iter().map(|l| l.name()));
    // (The system's fonts go by their own names.)
    names.extend(crate::system_fonts::families().iter().map(|f| f.name.as_str()));
    // In a vault, with a model: the assistant's settings show whole.
    s.vault_root = Some(nowhere);
    s.run("chat.setConnector", &serde_json::json!({"name": "Home", "address": "http://127.0.0.1:1/v1"})).unwrap();
    s.run("chat.addModel", &serde_json::json!({"model": "Home/small"})).unwrap();
    let desc = crate::cmd::settings::describe(&s);
    assert!(desc.to_string().contains("chat.setDreaming"));
    for sec in desc["sections"].as_array().into_iter().flatten() {
        check(sec["label"].as_str().unwrap_or(""), "section");
        for set in sec["settings"].as_array().into_iter().flatten() {
            check(set["label"].as_str().unwrap_or(""), "setting");
            check(set["doc"].as_str().unwrap_or(""), "setting's doc");
            check(set["unit"].as_str().unwrap_or(""), "unit");
            for a in set["actions"].as_array().into_iter().flatten() {
                check(a["label"].as_str().unwrap_or(""), "action");
            }
            for o in set["options"].as_array().into_iter().flatten() {
                let label = o["label"].as_str().unwrap_or("");
                if !names.contains(&label) {
                    check(label, "option");
                }
            }
        }
    }
    assert!(missing.is_empty(), "{} texts have no translation:\n{}", missing.len(), missing.join("\n"));
}
