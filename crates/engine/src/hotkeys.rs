//! The keys of the commands, as the user chose them. A command has its default shortcut
//! ([`crate::CommandSpec::shortcut`]); [`crate::options::Options::hotkeys`] holds what differs,
//! saved with the vault. Everything that names or runs a key goes through the session
//! ([`Session::shortcut`], [`Session::by_shortcut`]), so the menus and hints follow.
//!
//! A key belongs to one command: taking one from another command is asked for explicitly.

use crate::{CommandSpec, Session};

/// The locations of commands made for keys and agents (moving the caret, deleting, setting
/// the selection). Their keys are what typing is made of: they aren't changed.
pub const KEY_LOCATIONS: &[&str] = &["Keyboard", "Agents"];
/// The clipboard's keys arrive as events of their own, which carry the system's clipboard: the
/// window handles them, a command run by another key would miss it.
const CLIPBOARD: &[&str] = &["edit.copy", "edit.cut", "edit.paste"];
/// The keys the window handles itself, whichever command has them (the tabs).
const WINDOW_KEYS: &[&str] =
    &["Mod+1", "Mod+2", "Mod+3", "Mod+4", "Mod+5", "Mod+6", "Mod+7", "Mod+8", "Mod+9", "Mod+Tab", "Mod+Shift+Tab"];
/// The longest name of a key (`ArrowRight`, `PageDown`).
const MAX_KEY_NAME: usize = 16;
/// Most changed keys kept: more than there are commands.
pub const MAX_HOTKEYS: usize = 1024;

/// Why a command can't take a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyProblem {
    /// It isn't a key a command can have: typing or the window needs it.
    Reserved,
    /// Another command has it: it can be taken from it.
    UsedBy(&'static str),
}

/// A key in the form the registry writes it, modifiers in order (`Mod+Alt+Shift+K`). `None`:
/// not a key, or one that would be text, or would stop moving the caret, without Mod or Alt
/// (only function keys go alone).
pub fn canonical(key: &str) -> Option<String> {
    let (mut command, mut alt, mut shift) = (false, false, false);
    let mut rest = key.trim();
    loop {
        let strip = |prefix: &str| {
            let head = rest.get(..prefix.len())?;
            head.eq_ignore_ascii_case(prefix).then(|| rest.get(prefix.len()..)).flatten()
        };
        // A modifier's own name ends in `+`; the key `+` itself is what is left after it.
        match (strip("Mod+"), strip("Alt+"), strip("Shift+")) {
            (Some(r), ..) if !command => (rest, command) = (r, true),
            (_, Some(r), _) if !alt => (rest, alt) = (r, true),
            (.., Some(r)) if !shift => (rest, shift) = (r, true),
            _ => break,
        }
    }
    let name = if rest.len() == 1 { rest.to_ascii_uppercase() } else { rest.to_string() };
    let function = name.strip_prefix('F').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let plain_name = !name.is_empty() && name.len() <= MAX_KEY_NAME && name.bytes().all(|b| b.is_ascii_graphic());
    if !plain_name || !(command || alt || function) {
        return None;
    }
    let held = [(command, "Mod+"), (alt, "Alt+"), (shift, "Shift+")];
    let modifiers: String = held.iter().filter(|(on, _)| *on).map(|(_, name)| *name).collect();
    Some(format!("{modifiers}{name}"))
}

/// Whether the user chooses this command's key.
pub fn assignable(spec: &CommandSpec) -> bool {
    !KEY_LOCATIONS.contains(&spec.location) && !CLIPBOARD.contains(&spec.id)
}

fn same_key(a: &str, b: &str) -> bool {
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

/// One row of the list of hotkeys.
#[derive(Clone, Debug)]
pub struct Hotkey {
    pub spec_id: &'static str,
    pub label: &'static str,
    pub location: &'static str,
    /// Its key now (`""`: none).
    pub key: String,
    /// Its default key.
    pub default: &'static str,
    /// The user changed it.
    pub custom: bool,
}

impl Session {
    /// A command's keys now: the one shown, and those that run it too.
    fn keys_of<'a>(&'a self, spec: &'a CommandSpec) -> (&'a str, &'static [&'static str]) {
        match self.options.hotkeys.get(spec.id) {
            Some(key) => (key, &[]),
            None => (spec.shortcut, spec.also),
        }
    }

    /// The key that runs a command now (`""`: none).
    pub fn shortcut<'a>(&'a self, spec: &'a CommandSpec) -> &'a str {
        self.keys_of(spec).0
    }

    /// The command a key runs now. A key the user gave goes first, for a default one that
    /// stayed on another command (a settings file edited by hand).
    pub fn by_shortcut(&self, key: &str) -> Option<&CommandSpec> {
        let chosen = self.options.hotkeys.iter().find(|(_, k)| same_key(k, key));
        chosen.and_then(|(id, _)| self.registry().get(id)).or_else(|| {
            self.registry().all().iter().find(|spec| {
                let (first, others) = self.keys_of(spec);
                same_key(first, key) || others.iter().any(|k| same_key(k, key))
            })
        })
    }

    /// The commands whose key the user can choose, as they are now.
    pub fn hotkeys(&self) -> Vec<Hotkey> {
        let rows = self.registry().all().iter().filter(|spec| assignable(spec));
        rows.map(|spec| Hotkey {
            spec_id: spec.id,
            label: spec.label,
            location: spec.location,
            key: self.shortcut(spec).to_string(),
            default: spec.shortcut,
            custom: self.options.hotkeys.contains_key(spec.id),
        })
        .collect()
    }

    /// Why `command` can't take `key` as it stands (`None`: it can).
    pub fn key_problem(&self, command: &str, key: &str) -> Option<KeyProblem> {
        let Some(key) = canonical(key) else { return Some(KeyProblem::Reserved) };
        if WINDOW_KEYS.iter().any(|k| same_key(k, &key)) || self.extends_selection(&key) {
            return Some(KeyProblem::Reserved);
        }
        match self.by_shortcut(&key) {
            Some(owner) if owner.id == command => None,
            Some(owner) if assignable(owner) => Some(KeyProblem::UsedBy(owner.id)),
            Some(_) => Some(KeyProblem::Reserved),
            None => None,
        }
    }

    /// Shift and a caret's key extend the selection, without a command of their own.
    fn extends_selection(&self, key: &str) -> bool {
        let without = |k: &str| k.replacen("Shift+", "", 1);
        key.contains("Shift+") && self.by_shortcut(&without(key)).is_some_and(|c| c.moves_caret)
    }

    /// Give `key` (`""`: none) to a command. `canonical` and [`Self::key_problem`] came first;
    /// a key used elsewhere leaves that command, which keeps another key if it has one.
    pub(crate) fn assign_key(&mut self, spec: &CommandSpec, key: &str) {
        let owner = Some(key).filter(|k| !k.is_empty()).and_then(|k| self.by_shortcut(k));
        if let Some(owner) = owner.filter(|o| o.id != spec.id) {
            let (first, others) = self.keys_of(owner);
            let left = std::iter::once(first).chain(others.iter().copied()).find(|k| !same_key(k, key));
            let kept = left.unwrap_or("").to_string();
            let id = owner.id;
            self.options.hotkeys.insert(id.to_string(), kept);
        }
        if key == spec.shortcut {
            self.options.hotkeys.remove(spec.id);
        } else {
            self.options.hotkeys.insert(spec.id.to_string(), key.to_string());
        }
    }
}
