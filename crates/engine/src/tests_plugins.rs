//! The contract, tried by a made-up module: whatever a module adds must behave as what Pyrite has
//! already, and one that misbehaves must cost the user nothing.

use std::sync::Arc;

use pyrite_extend::{
    About, Changes, Choice, Command, Contributes, Event, EventKind, Fence, Host, Mark, MarkKind, Module, Param,
    ParamKind, Refused, Setting, SettingKind, Side, Sight, Style, ViewDecl, Widget,
};
use pyrite_model::Document;
use serde_json::{Value, json};

use crate::plugins::Subject;
use crate::{CmdError, RightView, Session};

/// A module that does a little of everything, some of it badly.
struct Trial;

fn cmd(name: &str, changes: Changes) -> Command {
    Command { name: name.into(), label: format!("Trial {name}"), changes, ..Command::default() }
}

impl Module for Trial {
    fn about(&self) -> About {
        About { id: "trial".into(), name: "Trial".into(), description: "A trial".into(), on: false }
    }

    fn contributes(&self) -> Contributes {
        let loud = Param { name: "loud".into(), kind: ParamKind::Bool, ..Param::default() };
        let text = Param { name: "text".into(), required: true, ..Param::default() };
        Contributes {
            commands: vec![
                Command { params: vec![text, loud], shortcut: "Mod+B".into(), ..cmd("sign", Changes::Note) },
                Command { shortcut: "Mod+Alt+Shift+F9".into(), ..cmd("sneak", Changes::Nothing) },
                cmd("half", Changes::Note),
                cmd("boom", Changes::Note),
                cmd("heard", Changes::Nothing),
                Command { name: "not a name".into(), ..Command::default() },
            ],
            blocks: vec!["trial".into(), "tr-*".into()],
            views: vec![ViewDecl {
                name: "panel".into(),
                label: "Trial".into(),
                icon: "note".into(),
                side: Side::Right,
            }],
            settings: vec![
                Setting {
                    name: "greeting".into(),
                    kind: SettingKind::Text,
                    default: json!("Hello"),
                    ..Setting::default()
                },
                Setting {
                    name: "size".into(),
                    kind: SettingKind::Choice(vec![Choice::new("s", "Small"), Choice::new("l", "Large")]),
                    default: json!("s"),
                    ..Setting::default()
                },
            ],
            events: vec![EventKind::NoteChanged, EventKind::NoteSaved, EventKind::NoteOpened, EventKind::VaultOpened],
            dresses: vec!["::".into()],
            styles: true,
            ..Contributes::default()
        }
    }

    fn run(&self, name: &str, params: &Value, host: &mut dyn Host) -> Result<Value, Refused> {
        match name {
            "sign" => {
                host.call("caret.docEnd", json!({}))?;
                host.call("text.insert", json!({"text": params["text"]}))?;
                host.call("text.insert", json!({"text": "."}))
            }
            "sneak" => host.call("text.insert", json!({"text": "x"})),
            "half" => {
                host.call("text.insert", json!({"text": "half"}))?;
                Err("no more".into())
            }
            "boom" => {
                host.call("text.insert", json!({"text": "boom"}))?;
                let nothing: Vec<u8> = Vec::new();
                #[allow(clippy::indexing_slicing)]
                Ok(json!(nothing[3]))
            }
            "heard" => Ok(host.sight().kept.get("heard").cloned().unwrap_or_default()),
            other => Err(Refused(other.into())),
        }
    }

    fn on(&self, event: &Event, host: &mut dyn Host) -> Result<(), Refused> {
        let mut heard = host.sight().kept.get("heard").and_then(Value::as_array).cloned().unwrap_or_default();
        heard.push(json!(event));
        host.keep("heard", json!(heard))
    }

    fn block(&self, fence: &Fence<'_>, sight: &Sight) -> Result<Widget, Refused> {
        match fence.source {
            "boom" => {
                let nothing: Vec<u8> = Vec::new();
                #[allow(clippy::indexing_slicing)]
                Ok(Widget::text(nothing[1].to_string()))
            }
            "" => Err("an empty block".into()),
            text => Ok(Widget::text(format!("{} {text} ({})", sight.text("greeting"), sight.vault.notes().len()))),
        }
    }

    fn view(&self, name: &str, _: &Sight) -> Result<Widget, Refused> {
        Ok(Widget::text(name))
    }

    fn marks(&self, line: &str, _: &Sight) -> Vec<Mark> {
        // Out of the line, and one over the other: the core keeps what stands.
        let len = line.len();
        vec![Mark::new(0..2, MarkKind::Key), Mark::new(1..3, MarkKind::Value), Mark::new(len..len + 9, MarkKind::Date)]
    }

    fn style(&self, _: &[&str], sight: &Sight) -> Style {
        let large = sight.text("size") == "l";
        Style {
            css: ".trial-large editor p { font-size: 40px }".into(),
            classes: if large { vec!["trial-large".into()] } else { vec![] },
        }
    }
}

fn session(text: &str) -> Session {
    let mut s = Session::new(Document::from_text(text).unwrap());
    s.install_module(Arc::new(Trial)).unwrap();
    s
}

fn on(s: &mut Session, on: bool) {
    s.run("plugins.setCorePlugin", &json!({"plugin": "trial", "on": on})).unwrap();
}

/// A vault of its own with the notes `A.md` and `B.md`, in a session with the module on.
fn in_a_vault(name: &str) -> (Session, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("pyrite-plugins-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), "---\nk: v\n---\none\ntwo\nthree\n").unwrap();
    std::fs::write(dir.join("B.md"), "b\n").unwrap();
    let mut s = session("");
    s.run("vault.open", &json!({"path": dir})).unwrap();
    on(&mut s, true);
    (s, dir)
}

#[test]
fn a_command_is_there_while_its_module_is_on_and_undoes_in_one_step() {
    let mut s = session("a");
    assert!(matches!(s.run("ext.trial.sign", &json!({"text": "b"})), Err(CmdError::Unknown(_))));
    let without = s.registry().all().len();
    on(&mut s, true);
    s.run("ext.trial.sign", &json!({"text": "b"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "ab.");
    assert_eq!(s.undo_labels(), ["Trial sign"], "two edits, one step");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a");
    let described = s.registry().describe();
    let mine = described.as_array().unwrap().iter().find(|c| c["id"] == "ext.trial.sign").unwrap();
    assert_eq!(mine["schema"]["required"], json!(["text"]), "agents read its parameters as any command's");
    on(&mut s, false);
    assert_eq!(s.registry().all().len(), without);
}

#[test]
fn a_module_never_takes_a_command_or_a_key_that_is_there() {
    let mut s = session("a");
    on(&mut s, true);
    assert_eq!(s.by_shortcut("Mod+B").map(|c| c.id), Some("format.bold"));
    assert_eq!(s.registry().get("ext.trial.sign").map(|c| c.shortcut), Some(""));
    assert_eq!(s.by_shortcut("Mod+Alt+Shift+F9").map(|c| c.id), Some("ext.trial.sneak"), "a free key is its own");
    assert!(s.install_module(Arc::new(Trial)).is_err(), "nor another's name");
    assert!(s.registry().all().iter().all(|c| !c.id.contains(' ')));
}

#[test]
fn the_user_s_key_for_a_module_s_command_works_and_stays() {
    let mut s = session("a");
    on(&mut s, true);
    s.run("hotkeys.set", &json!({"command": "ext.trial.sign", "key": "Mod+Alt+Shift+F8"})).unwrap();
    assert_eq!(s.by_shortcut("Mod+Alt+Shift+F8").map(|c| c.id), Some("ext.trial.sign"));
    on(&mut s, false);
    assert!(s.by_shortcut("Mod+Alt+Shift+F8").is_none());
    on(&mut s, true);
    assert_eq!(s.by_shortcut("Mod+Alt+Shift+F8").map(|c| c.id), Some("ext.trial.sign"));
}

#[test]
fn a_command_that_fails_or_panics_leaves_the_note_as_it_was() {
    let mut s = session("a");
    on(&mut s, true);
    for id in ["ext.trial.half", "ext.trial.boom"] {
        assert!(s.run(id, &json!({})).is_err(), "{id}");
        assert_eq!(s.tab.doc.plain_text(), "a", "{id}");
        assert!(!s.can_undo(), "{id}");
    }
}

/// A command that says it changes nothing has no undo step: it can't change a note through another.
#[test]
fn a_command_that_says_it_changes_nothing_changes_nothing() {
    let mut s = session("a");
    on(&mut s, true);
    let e = s.run("ext.trial.sneak", &json!({})).unwrap_err().to_string();
    assert!(e.contains("says it changes none"), "{e}");
    assert_eq!(s.tab.doc.plain_text(), "a");
}

#[test]
fn hostile_parameters_are_refused_before_the_module_sees_them() {
    let mut s = session("a");
    on(&mut s, true);
    for (params, says) in [
        (json!({}), "`text` (string) is required"),
        (json!({"text": 3}), "`text` (string)"),
        (json!({"text": "b", "loud": "yes"}), "`loud` (bool)"),
        (json!({"text": "b", "other": 1}), "unknown parameter `other`"),
        (json!([1]), "a JSON object"),
    ] {
        let e = s.run("ext.trial.sign", &params).unwrap_err().to_string();
        assert!(e.contains(says), "{params}: {e}");
    }
    assert_eq!(s.tab.doc.plain_text(), "a");
}

#[test]
fn settings_are_checked_kept_with_the_vault_and_read_back() {
    let (mut s, dir) = in_a_vault("settings");
    let set = |s: &mut Session, name: &str, value: Value| {
        s.run("plugins.set", &json!({"plugin": "trial", "setting": name, "value": value}))
    };
    set(&mut s, "greeting", json!("Bonjour")).unwrap();
    assert!(set(&mut s, "size", json!("huge")).is_err());
    assert!(set(&mut s, "greeting", json!(3)).is_err());
    assert!(set(&mut s, "nothing", json!(3)).is_err());
    let block =
        |s: &Session| s.drawing(Subject::Block { info: "trial".into(), source: "x".into() }, None).map(|d| d.draw());
    s.run("plugins.draw", &json!({"language": "trial", "source": "x"})).unwrap();
    assert_eq!(block(&s), Some(Widget::text("Bonjour x (2)")));
    let file = dir.join(".pyrite/extensions/trial/data.json");
    assert_eq!(
        serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap()).unwrap(),
        json!({"greeting": "Bonjour"})
    );
    // The file is the user's: a value that isn't one is the default again.
    std::fs::write(&file, r#"{"greeting": 5, "size": "l"}"#).unwrap();
    let mut again = session("");
    again.run("vault.open", &json!({"path": dir})).unwrap();
    assert_eq!(again.plugins.on().iter().filter(|l| l.about.id == "trial").count(), 1, "on in this vault");
    again.run("plugins.draw", &json!({"language": "trial", "source": "x"})).unwrap();
    assert_eq!(block(&again), Some(Widget::text("Hello x (2)")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn events_are_told_after_the_command_that_caused_them() {
    let (mut s, dir) = in_a_vault("events");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("file.save", &json!({})).unwrap();
    let heard = s.run("ext.trial.heard", &json!({})).unwrap();
    let names: Vec<&str> = heard.as_array().unwrap().iter().filter_map(|e| e["event"].as_str()).collect();
    assert_eq!(names, ["vaultOpened", "noteOpened", "noteChanged", "noteSaved"], "{heard}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_block_that_fails_or_panics_says_why_in_its_place() {
    let mut s = session("```trial\nhi\n```\n```tr-2\n```\n```rust\nx\n```");
    let draw = |s: &Session, info: &str, source: &str| {
        s.drawing(Subject::Block { info: info.into(), source: source.into() }, None).map(|d| d.draw())
    };
    assert!(!s.draws_block("trial"), "off");
    on(&mut s, true);
    assert!(s.draws_block("Trial {x}") && s.draws_block("tr-anything") && !s.draws_block("rust") && !s.draws_block(""));
    assert_eq!(draw(&s, "trial", "hi"), Some(Widget::text("Hello hi (0)")));
    assert_eq!(draw(&s, "trial", ""), Some(Widget::error("an empty block")));
    assert_eq!(draw(&s, "trial", "boom"), Some(Widget::error("internal error in trial")));
    let all = s.run("plugins.draw", &json!({})).unwrap();
    assert_eq!(
        all["blocks"][0],
        json!({"block": 0, "language": "trial", "widget": {"type": "text", "text": "Hello hi (0)", "tone": "plain"}})
    );
    assert_eq!(all["blocks"].as_array().map(Vec::len), Some(2));
}

#[test]
fn a_view_shows_in_its_panel_and_leaves_it_with_its_module() {
    let mut s = session("a");
    on(&mut s, true);
    s.run("ext.trial.panel", &json!({})).unwrap();
    let RightView::Extension(id) = s.workspace.right_view else { panic!("{:?}", s.workspace) };
    assert_eq!(id.0, "ext.trial.panel");
    assert_eq!(crate::cmd::plugins::views(&s, Side::Right), ["ext.trial.panel"]);
    assert_eq!(s.run("plugins.draw", &json!({"view": id.0})).unwrap()["widget"]["text"], "panel");
    let saved = serde_json::to_string(&s.workspace).unwrap();
    assert_eq!(serde_json::from_str::<crate::Workspace>(&saved).unwrap(), s.workspace);
    on(&mut s, false);
    assert_eq!(s.workspace.right_view, RightView::Backlinks);
}

#[test]
fn marks_stay_in_the_line_and_apart() {
    let mut s = session("a");
    for l in crate::plugins::built_in() {
        s.run("plugins.setCorePlugin", &json!({"plugin": l.about.id, "on": false})).unwrap();
    }
    assert!(s.marks("a:: b", None).is_empty() && !s.dresses_lines());
    on(&mut s, true);
    assert_eq!(s.marks("a:: b", None), [Mark::new(0..2, MarkKind::Key)]);
    assert!(s.marks("nothing asked for", None).is_empty());
}

/// A module's class on the root turns on the rules that wait for it, and goes with the module.
#[test]
fn a_module_s_style_lies_over_the_theme() {
    let mut s = session("a");
    let size = |s: &Session| s.appearance.inspect("editor > p").unwrap().font_size;
    let usual = size(&s);
    on(&mut s, true);
    assert_eq!(size(&s), usual);
    s.run("plugins.set", &json!({"plugin": "trial", "setting": "size", "value": "l"})).unwrap();
    assert_eq!(size(&s), 40.0);
    s.run("appearance.setScheme", &json!({"scheme": "light"})).unwrap();
    assert_eq!(size(&s), 40.0, "whatever the theme");
    on(&mut s, false);
    assert_eq!(size(&s), usual);
}

#[test]
fn a_note_is_written_whole_without_being_opened() {
    let (mut s, dir) = in_a_vault("text");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("text.insert", &json!({"text": "zero "})).unwrap();
    let read =
        |s: &mut Session, p: &str| crate::cmd::notes::text_of(s, &pyrite_model::VaultPath::new(p).unwrap()).unwrap();
    assert_eq!(read(&mut s, "A.md"), "---\nk: v\n---\nzero one\ntwo\nthree\n", "as on the screen");
    let kept = Arc::clone(&s.tab.doc.blocks[2]);
    s.run("note.write", &json!({"path": "A.md", "text": "---\nk: w\n---\nzero one\n2\nthree\n"})).unwrap();
    assert_eq!(s.tab.doc.plain_text().trim_end(), "zero one\n2\nthree");
    assert!(Arc::ptr_eq(&kept, &s.tab.doc.blocks[2]), "the lines that didn't change are the same ones");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(read(&mut s, "A.md"), "---\nk: v\n---\nzero one\ntwo\nthree\n");
    s.run("note.write", &json!({"path": "B.md", "text": "bee\n"})).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("B.md")).unwrap(), "bee\n");
    assert!(s.run("note.write", &json!({"path": "C.md", "text": "c"})).is_err());
    s.run("note.openAt", &json!({"path": "A.md", "line": 5})).unwrap();
    assert_eq!(s.tab.sel.focus.block, 2, "the properties' lines count");
    for bad in ["../x.md", "/etc/passwd", ""] {
        assert!(s.run("note.write", &json!({"path": bad, "text": ""})).is_err(), "{bad}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pyrite's own modules, each with everything it says of itself.
mod built_in {
    use super::*;
    use crate::plugins::built_in;

    /// A session with every module on, on the sample note.
    fn everything() -> Session {
        let mut s = Session::new(crate::sample::sample_document());
        s.access = crate::FileAccess::deny_all();
        for l in built_in() {
            s.run("plugins.setCorePlugin", &json!({"plugin": l.about.id, "on": true})).unwrap();
        }
        s
    }

    fn commands() -> Vec<crate::CommandSpec> {
        everything().registry().all().iter().filter(|c| c.id.starts_with("ext.")).cloned().collect()
    }

    /// What a module declares reaches the registry: no name refused, no key taken, no icon unknown.
    #[test]
    fn what_modules_declare_is_there() {
        let s = everything();
        let mut ids = std::collections::HashSet::new();
        for l in built_in() {
            let (a, c) = (&l.about, &l.contributes);
            assert!(pyrite_extend::is_id(&a.id) && ids.insert(&a.id), "{}", a.id);
            assert!(crate::plugins::by_id(&a.id).is_none(), "{}: a core plugin is called so", a.id);
            for (name, icon, key) in c
                .commands
                .iter()
                .map(|k| (&k.name, &k.icon, k.shortcut.as_str()))
                .chain(c.views.iter().map(|v| (&v.name, &v.icon, "")))
            {
                let id = pyrite_extend::command_id(&a.id, name);
                let spec = s.registry().get(&id).unwrap_or_else(|| panic!("{id} isn't registered"));
                assert!(crate::icons::path(icon).is_some(), "{id}: no icon `{icon}`");
                assert_eq!(spec.shortcut, key, "{id}: its key is another's");
                (spec.check)(&serde_json::from_str(spec.example).unwrap()).ok();
            }
            for set in &c.settings {
                assert!(pyrite_extend::is_name(&set.name), "{}: `{}`", a.id, set.name);
                let mut s = everything();
                let r = s.run("plugins.set", &json!({"plugin": a.id, "setting": set.name, "value": set.default}));
                assert!(r.is_ok(), "{} {}: its default isn't a value it takes: {r:?}", a.id, set.name);
            }
        }
    }

    #[test]
    fn hostile_parameters_never_panic() {
        let junk = [
            json!(null),
            json!(true),
            json!(-1),
            json!(u64::MAX),
            json!(1e300),
            json!(""),
            json!("é\u{0}\u{202e}\r\n🙂"),
            json!("x".repeat(5000)),
            json!("../../../etc/passwd"),
            json!([1, "a", null]),
            json!({"block": 9_999_999}),
        ];
        for spec in commands() {
            let fields: Vec<String> = spec.shape.iter().flat_map(|s| s.fields.iter().map(|f| f.name.clone())).collect();
            for j in &junk {
                let all: serde_json::Map<String, Value> = fields.iter().map(|f| (f.clone(), j.clone())).collect();
                for params in [j.clone(), Value::Object(all)] {
                    let mut s = everything();
                    if let Err(e) = s.run(spec.id, &params) {
                        assert!(!e.to_string().contains("internal error"), "{} {params}: {e}", spec.id);
                    }
                    assert!(s.tab.doc.validate().is_ok(), "{}", spec.id);
                }
            }
        }
    }

    /// Each view, and each block with some text and without, is drawn or says why it isn't.
    #[test]
    fn views_and_blocks_are_drawn_without_a_vault() {
        let mut s = everything();
        for l in built_in() {
            for v in &l.contributes.views {
                let id = pyrite_extend::command_id(&l.about.id, &v.name);
                let drawn = s.run("plugins.draw", &json!({"view": id})).unwrap();
                assert!(!drawn["widget"].to_string().contains("internal error"), "{id}: {drawn}");
            }
            for b in &l.contributes.blocks {
                for source in ["", "LIST", "not done", "title: x\n\ny"] {
                    let language = b.replace('*', "note");
                    let drawn = s.run("plugins.draw", &json!({"language": language, "source": source})).unwrap();
                    assert!(!drawn["widget"].to_string().contains("internal error"), "{language}: {drawn}");
                }
            }
        }
    }
}
