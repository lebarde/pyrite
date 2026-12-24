//! The modules, from outside: which there are, their settings, what they draw. The switch is with
//! the core plugins' (`plugins.setCorePlugin`): one list, whatever a plugin is made of.

use pyrite_extend::{SettingKind, Side, command_id};
use serde_json::{Value, json};

use crate::params::NoParams;
use crate::plugins::{Loaded, Subject, is_on, language_of, modules};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

params! {
    pub struct Set {
        /// An extension that is on.
        plugin: String,
        /// The setting's name (`plugins.list` gives them).
        setting: String,
        /// What it becomes; none: its default.
        value: Option<Value>,
    }
}

params! {
    pub struct Draw {
        /// A view of a side panel, by the command that shows it.
        view: Option<String>,
        /// A code block's language.
        language: Option<String>,
        /// Its lines, with `language`.
        source: Option<String>,
        /// The note it is drawn for (default: the open one).
        note: Option<String>,
    }
}

const AREA: &str = "Settings › Extensions";

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("plugins.list", "List Extensions", AREA, list)
            .not_in_palette()
            .note("each with whether it is on, its commands, the code blocks it draws, its views and its settings")
            .keeps_document(),
        CommandSpec::new("plugins.set", "Set an Extension's Setting", AREA, set)
            .not_in_palette()
            .note("kept with the vault")
            .example(r#"{"plugin": "tasks", "setting": "doneDate", "value": false}"#)
            .keeps_document(),
        CommandSpec::new("plugins.draw", "Draw with an Extension", AREA, draw)
            .not_in_palette()
            .note("what a window shows, as a tree of widgets: a view, a code block, or without parameters every block of the open note that an extension draws, and the note's own view if it has one")
            .example(r#"{"language": "dataview", "source": "LIST"}"#)
            .keeps_document(),
    ]
}

/// A module as `plugins.list` answers it.
fn about(s: &Session, l: &Loaded) -> Value {
    let (a, c) = (&l.about, &l.contributes);
    let on = is_on(s, &a.id);
    let values = s.settings_of(l);
    let settings: Vec<Value> = c
        .settings
        .iter()
        .map(|set| json!({"name": set.name, "label": set.label, "kind": set.kind, "default": set.default, "value": values.get(&set.name)}))
        .collect();
    json!({
        "id": a.id, "name": a.name, "description": a.description, "on": on, "onAtFirst": a.on,
        "commands": c.commands.iter().map(|k| command_id(&a.id, &k.name)).collect::<Vec<_>>(),
        "views": c.views.iter().map(|v| command_id(&a.id, &v.name)).collect::<Vec<_>>(),
        "blocks": c.blocks, "notes": c.notes, "settings": settings,
    })
}

fn list(s: &mut Session, _: NoParams) -> CmdResult {
    Ok(json!({"extensions": modules(s).map(|l| about(s, l)).collect::<Vec<_>>()}))
}

fn set(s: &mut Session, v: Set) -> CmdResult {
    s.set_plugin_setting(&v.plugin, &v.setting, v.value.unwrap_or(Value::Null))
}

fn draw(s: &mut Session, v: Draw) -> CmdResult {
    s.vault_now();
    let note = match &v.note {
        Some(n) => Some(std::sync::Arc::from(n.as_str())),
        None => s.open_note(),
    };
    let drawn = |s: &Session, subject: Subject| s.drawing(subject, note.clone()).map(|d| d.draw());
    if let Some(id) = v.view {
        let widget = drawn(s, Subject::View { id: id.clone() });
        let widget = widget.ok_or_else(|| CmdError::Params(format!("no extension that is on has a view `{id}`")))?;
        return Ok(json!({"view": id, "widget": widget}));
    }
    if let Some(info) = v.language {
        let source = v.source.unwrap_or_default();
        let widget = drawn(s, Subject::Block { info: info.clone(), source });
        let widget = widget.ok_or_else(|| CmdError::Params(format!("no extension that is on draws `{info}`")))?;
        return Ok(json!({"language": language_of(&info).0, "widget": widget}));
    }
    let mut out = Vec::new();
    for f in s.tab.doc.fences() {
        let Some(info) = s.tab.doc.block(f.open()).map(|b| fence_info(&b.text).to_string()) else { continue };
        let lines = s.tab.doc.blocks.get(f.body()).unwrap_or_default();
        let source = lines.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join("\n");
        let language = language_of(&info).0;
        if let Some(widget) = drawn(s, Subject::Block { info, source }) {
            out.push(json!({"block": f.open(), "language": language, "widget": widget}));
        }
    }
    let text = crate::recovery::text_of(&s.tab.doc).unwrap_or_default();
    let own = drawn(s, Subject::Note { text: text.into() });
    Ok(json!({"blocks": out, "note": own}))
}

/// What a fence's first line says after its marks.
fn fence_info(line: &str) -> &str {
    line.trim_start().trim_start_matches(['`', '~']).trim()
}

/// The settings of a module that is on, as rows of the settings window.
fn setting_rows(s: &Session, l: &Loaded) -> Vec<Value> {
    let values = s.settings_of(l);
    let row = |set: &pyrite_extend::Setting| {
        let params = json!({"plugin": l.about.id, "setting": set.name});
        let mut row = json!({
            "id": format!("plugin:{}:{}", l.about.id, set.name), "label": set.label, "doc": set.description,
            "value": values.get(&set.name), "command": "plugins.set", "param": "value", "params": params,
            "of": l.about.id,
        });
        let fields = match &set.kind {
            SettingKind::Toggle => json!({"kind": "toggle"}),
            SettingKind::Text => json!({"kind": "text", "placeholder": ""}),
            SettingKind::Number { min, max } => json!({"kind": "number", "min": min, "max": max}),
            SettingKind::Choice(of) => {
                let option = |c: &pyrite_extend::Choice| {
                    let params = json!({"plugin": l.about.id, "setting": set.name, "value": c.value});
                    json!({"value": c.value, "label": c.label, "params": params})
                };
                json!({"kind": "choice", "options": of.iter().map(option).collect::<Vec<_>>()})
            }
            SettingKind::Hidden => return None,
        };
        if let (Some(row), Some(fields)) = (row.as_object_mut(), fields.as_object()) {
            row.extend(fields.clone());
        }
        Some(row)
    };
    l.contributes.settings.iter().filter_map(row).collect()
}

/// The settings' section: a switch for each module, its settings under it while it is on.
pub(crate) fn section(s: &Session) -> Value {
    let mut rows = Vec::new();
    for l in modules(s) {
        let on = is_on(s, &l.about.id);
        rows.push(json!({
            "id": format!("plugin:{}", l.about.id), "label": l.about.name, "doc": l.about.description, "kind": "toggle",
            "value": on, "command": "plugins.setCorePlugin", "param": "on", "params": {"plugin": l.about.id},
        }));
        if on {
            rows.extend(setting_rows(s, l).into_iter().map(|mut row| {
                // (Shown as the module's: indented under its name.)
                if let Some(row) = row.as_object_mut() {
                    row.insert("within".into(), json!(true));
                }
                row
            }));
        }
    }
    json!({"id": "extensions", "label": "Extensions", "settings": rows})
}

/// The modules' commands in a context menu.
pub fn in_menu(s: &Session, menu: pyrite_extend::Menu) -> Vec<&'static str> {
    let on = s.plugins.on().iter().flat_map(|l| {
        let mine = l.contributes.commands.iter().filter(move |c| c.menus.contains(&menu));
        mine.map(move |c| command_id(&l.about.id, &c.name))
    });
    on.filter_map(|id| s.registry().get(&id).map(|c| c.id)).collect()
}

/// The commands that show the modules' views in a panel, each with its icon's name.
pub fn views(s: &Session, side: Side) -> Vec<&'static str> {
    let on = s.plugins.on().iter().flat_map(|l| {
        let mine = l.contributes.views.iter().filter(move |v| v.side == side);
        mine.map(move |v| command_id(&l.about.id, &v.name))
    });
    on.filter_map(|id| s.registry().get(&id).map(|c| c.id)).collect()
}
