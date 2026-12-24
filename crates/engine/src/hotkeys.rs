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
/// The keys the window handles itself, whichever command has them (Ctrl+Tab, which is Control
/// on macOS too). A view's keys are kept from the user's choices as well ([`crate::Binding`]).
const WINDOW_KEYS: &[&str] = &["Mod+Tab", "Mod+Shift+Tab"];
/// The longest name of a key (`ArrowRight`, `PageDown`).
const MAX_KEY_NAME: usize = 16;
/// Most changed keys kept: more than there are commands.
pub const MAX_HOTKEYS: usize = 1024;
/// Most keys a command has besides its own.
pub const MAX_MORE_KEYS: usize = 4;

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
    /// The command's id.
    pub spec_id: &'static str,
    /// Its name.
    pub label: &'static str,
    /// Its place in the window.
    pub location: &'static str,
    /// Its key now (`""`: none).
    pub key: String,
    /// The keys it has besides (`hotkeys.add`).
    pub more: Vec<String>,
    /// Its default key.
    pub default: &'static str,
    /// The user changed it.
    pub custom: bool,
}

impl Session {
    /// A command's keys now: the one shown, and those that run it too (its default ones while
    /// its own is the default, and those the user added).
    fn keys_of<'a>(&'a self, spec: &'a CommandSpec) -> (&'a str, impl Iterator<Item = &'a str> + 'a) {
        let (first, also): (&str, &[&str]) = match self.options.hotkeys.get(spec.id) {
            Some(key) => (key, &[]),
            None => (spec.shortcut, spec.also),
        };
        let added = self.options.more_hotkeys.get(spec.id).into_iter().flatten().map(String::as_str);
        (first, also.iter().copied().chain(added))
    }

    /// The keys the user added to a command.
    pub fn added_keys(&self, id: &str) -> &[String] {
        self.options.more_hotkeys.get(id).map_or(&[], Vec::as_slice)
    }

    /// The key that runs a command now (`""`: none).
    pub fn shortcut<'a>(&'a self, spec: &'a CommandSpec) -> &'a str {
        self.keys_of(spec).0
    }

    /// The key a person is told runs a command (menus, the palette, tooltips): its shortcut,
    /// else a view's key that runs it as it is ([`crate::Binding`] without parameters: Escape
    /// for Close Graph View), else none.
    pub fn key_shown<'a>(&'a self, spec: &'a CommandSpec) -> &'a str {
        let own = self.shortcut(spec);
        if !own.is_empty() {
            return own;
        }
        spec.bindings.iter().find(|b| b.params == "{}" && b.when.is_none()).map_or("", |b| b.key)
    }

    /// The command a key runs now. A key the user gave goes first, for a default one that
    /// stayed on another command (a settings file edited by hand).
    pub fn by_shortcut(&self, key: &str) -> Option<&CommandSpec> {
        let o = &self.options;
        let chosen = o.hotkeys.iter().find(|(_, k)| same_key(k, key)).map(|(id, _)| id).or_else(|| {
            o.more_hotkeys.iter().find(|(_, keys)| keys.iter().any(|k| same_key(k, key))).map(|(id, _)| id)
        });
        chosen.and_then(|id| self.registry().get(id)).or_else(|| {
            self.registry().all().iter().find(|spec| {
                let (first, mut others) = self.keys_of(spec);
                same_key(first, key) || others.any(|k| same_key(k, key))
            })
        })
    }

    /// The command a view's key runs where it is pressed now, with its parameters
    /// ([`crate::Binding`]): the first, in the registry's order, whose command is enabled and
    /// whose `when` allows. `None`: the key is the commands' shortcuts' ([`Self::by_shortcut`]).
    pub fn bound_key(&self, key: &str) -> Option<(&'static str, serde_json::Value)> {
        self.registry().all().iter().find_map(|spec| {
            let binding = spec
                .bindings
                .iter()
                .find(|b| same_key(b.key, key) && b.when.is_none_or(|when| when(self).is_none()))?;
            self.why_off(spec).is_none().then(|| (spec.id, serde_json::from_str(binding.params).unwrap_or_default()))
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
            more: self.added_keys(spec.id).to_vec(),
            default: spec.shortcut,
            custom: self.options.hotkeys.contains_key(spec.id),
        })
        .collect()
    }

    /// Why `command` can't take `key` as it stands (`None`: it can).
    pub fn key_problem(&self, command: &str, key: &str) -> Option<KeyProblem> {
        let Some(key) = canonical(key) else { return Some(KeyProblem::Reserved) };
        let bound = self.registry().all().iter().flat_map(|s| s.bindings).any(|b| same_key(b.key, &key));
        if bound || WINDOW_KEYS.iter().any(|k| same_key(k, &key)) || self.extends_selection(&key) {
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
        // Its own key taken off, a key added becomes its own.
        let promoted = if key.is_empty() { self.added_keys(spec.id).first().cloned() } else { None };
        if let Some(added) = &promoted {
            self.remove_added_key(spec.id, added);
        }
        let key = promoted.as_deref().unwrap_or(key);
        self.release_key(spec.id, key);
        if key == spec.shortcut {
            self.options.hotkeys.remove(spec.id);
        } else {
            self.options.hotkeys.insert(spec.id.to_string(), key.to_string());
        }
    }

    /// Add `key` to a command's keys (its own key, if it has none). As [`Self::assign_key`],
    /// the key leaves the command that had it. `false`: the command has as many as it can.
    pub(crate) fn add_key(&mut self, spec: &CommandSpec, key: &str) -> bool {
        let own = self.shortcut(spec);
        if own.is_empty() {
            self.assign_key(spec, key);
            return true;
        }
        if same_key(own, key) || self.added_keys(spec.id).iter().any(|k| same_key(k, key)) {
            return true;
        }
        if self.added_keys(spec.id).len() >= MAX_MORE_KEYS {
            return false;
        }
        self.release_key(spec.id, key);
        self.options.more_hotkeys.entry(spec.id.to_string()).or_default().push(key.to_string());
        true
    }

    /// Take a key the user added off a command. `false`: it wasn't one.
    pub(crate) fn remove_added_key(&mut self, id: &str, key: &str) -> bool {
        let Some(keys) = self.options.more_hotkeys.get_mut(id) else { return false };
        let before = keys.len();
        keys.retain(|k| !same_key(k, key));
        let removed = keys.len() < before;
        if keys.is_empty() {
            self.options.more_hotkeys.remove(id);
        }
        removed
    }

    /// `key` leaves whichever command has it but `id`: as a key added, it goes; as a command's
    /// own, that command takes another of its keys, if it has one.
    fn release_key(&mut self, id: &str, key: &str) {
        if key.is_empty() {
            return;
        }
        let o = &mut self.options;
        o.more_hotkeys.values_mut().for_each(|keys| keys.retain(|k| !same_key(k, key)));
        o.more_hotkeys.retain(|_, keys| !keys.is_empty());
        let Some(owner) = self.by_shortcut(key).filter(|o| o.id != id) else { return };
        let (first, others) = self.keys_of(owner);
        let kept = std::iter::once(first).chain(others).find(|k| !same_key(k, key)).unwrap_or("").to_string();
        let owner = owner.id;
        // A key added that becomes the command's own isn't added any more.
        self.remove_added_key(owner, &kept);
        self.options.hotkeys.insert(owner.to_string(), kept);
    }
}
