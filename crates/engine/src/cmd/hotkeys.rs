//! Hotkeys: the key of each command ([`crate::hotkeys`]), listed and changed; saved with the
//! vault's options.

use serde_json::{Value, json};

use crate::hotkeys::{KeyProblem, assignable, canonical};
use crate::params::NoParams;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

params! {
    pub struct SetHotkey {
        /// The command's id.
        command: String,
        /// `Mod+Shift+K`, `Alt+J`, `F6`. None: the command has no key.
        key: Option<String>,
        /// Take the key from the command that has it.
        replace: Option<bool>,
    }
}

params! {
    pub struct ResetHotkey {
        /// The command's id.
        command: String,
        /// Take its default key back from the command that has it now.
        replace: Option<bool>,
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("hotkeys.list", "List Hotkeys", "Settings › Hotkeys", list).keeps_document(),
        CommandSpec::new("hotkeys.set", "Set Hotkey", "Settings › Hotkeys", set)
            .not_in_palette()
            .note("a key another command has is refused without replace; no key: the command has none")
            .example(r#"{"command": "format.bold", "key": "Mod+Alt+Shift+B"}"#)
            .keeps_document(),
        CommandSpec::new("hotkeys.reset", "Reset Hotkey", "Settings › Hotkeys", reset)
            .not_in_palette()
            .example(r#"{"command": "format.bold"}"#)
            .keeps_document(),
    ]
}

fn done(s: &Session, mut v: Value) -> CmdResult {
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    if let Some(o) = v.as_object_mut() {
        o.insert("settings".into(), report);
    }
    Ok(v)
}

fn list(s: &mut Session, _: NoParams) -> CmdResult {
    let rows: Vec<Value> = s
        .hotkeys()
        .iter()
        .map(|h| json!({"id": h.spec_id, "label": h.label, "key": h.key, "default": h.default, "custom": h.custom}))
        .collect();
    Ok(json!({"hotkeys": rows}))
}

/// The command `id`, when its key is the user's to choose.
fn command(s: &Session, id: &str) -> Result<&'static str, CmdError> {
    let shown: String = id.chars().take(80).collect();
    let spec = s.registry().get(id).ok_or_else(|| CmdError::Params(format!("no command `{shown}`")))?;
    if assignable(spec) { Ok(spec.id) } else { Err(CmdError::Params(format!("`{shown}` keeps its key"))) }
}

/// Give a key to a command, unless it can't have it.
fn give(s: &mut Session, id: &'static str, key: &str, replace: bool) -> CmdResult {
    let refused = |why: String| Err(CmdError::Params(why));
    match s.key_problem(id, key).filter(|_| !key.is_empty()) {
        Some(KeyProblem::Reserved) => return refused(format!("`{key}` can't be given to a command")),
        Some(KeyProblem::UsedBy(owner)) if !replace => return refused(format!("`{owner}` has `{key}`")),
        _ => {}
    }
    let spec = s.registry().get(id).cloned().ok_or_else(|| CmdError::Params("no such command".into()))?;
    s.assign_key(&spec, key);
    done(s, json!({"command": id, "key": key}))
}

fn set(s: &mut Session, v: SetHotkey) -> CmdResult {
    let id = command(s, &v.command)?;
    let key = v.key.as_deref().unwrap_or("");
    let key = if key.is_empty() {
        String::new()
    } else {
        let shown: String = key.chars().take(40).collect();
        canonical(key).ok_or_else(|| CmdError::Params(format!("`{shown}` can't be given to a command")))?
    };
    give(s, id, &key, v.replace == Some(true))
}

fn reset(s: &mut Session, v: ResetHotkey) -> CmdResult {
    let id = command(s, &v.command)?;
    let key = s.registry().get(id).map_or("", |spec| spec.shortcut);
    give(s, id, key, v.replace == Some(true))
}
