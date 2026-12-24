//! What a module says of itself and of what it adds, before any of it runs: data, which the core
//! registers, shows in the settings and gives to agents. An external extension writes the same
//! things in its manifest.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Who a module is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct About {
    /// Its id ([`crate::is_id`]): it names its commands and its settings' folder.
    pub id: String,
    /// Its name, in English: the window translates it where it is shown.
    pub name: String,
    /// What it does, in a sentence.
    pub description: String,
    /// On before the user chose: only for what shows better something a vault already holds.
    pub on: bool,
}

/// What a module adds. All of it goes when the module is turned off.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Contributes {
    /// Its commands.
    pub commands: Vec<Command>,
    /// The languages of the code blocks it draws (`dataview`); one ending with `*` takes every
    /// language starting so (`ad-*`).
    pub blocks: Vec<String>,
    /// The properties that give a note a view of its own (`kanban-plugin`): Live Preview and
    /// Reading view show that view, Source mode the note's text.
    pub notes: Vec<String>,
    /// Its views in the side panels.
    pub views: Vec<ViewDecl>,
    /// Its settings.
    pub settings: Vec<Setting>,
    /// The events it wants to hear of.
    pub events: Vec<EventKind>,
    /// It dresses the lines that hold one of these ([`crate::Module::marks`]): `::`, `📅`. The
    /// others are never shown to it, so they cost nothing.
    pub dresses: Vec<String>,
    /// Among those, the ones whose line needs the vault to be dressed (a query in it): the others are
    /// dressed without it being read.
    pub asks_in_lines: Vec<String>,
    /// It gives files and folders icons ([`crate::Module::icon`]).
    pub icons: bool,
    /// It adds to the theme ([`crate::Module::style`]).
    pub styles: bool,
}

/// What a command changes: what Pyrite keeps before running it, to take it back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Changes {
    /// Nothing of the user's: a view, a question answered.
    #[default]
    Nothing,
    /// Which note is open: the notes stay as they are.
    Opens,
    /// The open note: one undo step, put back whole if the command fails.
    Note,
    /// The vault's files: the panels read them again.
    Files,
}

/// A command.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Command {
    /// Its name after `ext.<id>.` ([`crate::is_name`]).
    pub name: String,
    /// What the menus call it, in English.
    pub label: String,
    /// What an agent should know that the label doesn't say.
    pub description: String,
    /// Its default key, as the registry writes them (`Mod+Alt+K`); one already taken is left out.
    pub shortcut: String,
    /// The name of its icon, among Pyrite's.
    pub icon: String,
    /// Its parameters.
    pub params: Vec<Param>,
    /// Parameters that work, for who discovers it (`null`: none).
    pub example: Value,
    /// What it changes.
    pub changes: Changes,
    /// Left out of the command palette: something else of the window runs it.
    pub hidden: bool,
    /// The context menus it is in besides, given what each is about.
    pub menus: Vec<Menu>,
}

/// A context menu, and the parameter it gives a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Menu {
    /// A file's or a folder's, in the explorer: `path`.
    File,
    /// A tag's, in the tags pane: `tag`.
    Tag,
}

impl Menu {
    /// The parameter that says what the menu is about.
    pub fn param(self) -> &'static str {
        match self {
            Menu::File => "path",
            Menu::Tag => "tag",
        }
    }
}

/// A command's parameter.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Param {
    /// Its name.
    pub name: String,
    /// What it is for.
    pub description: String,
    /// What it holds.
    pub kind: ParamKind,
    /// The command doesn't run without it: the palette asks for it.
    pub required: bool,
}

/// What a parameter holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ParamKind {
    /// A text.
    #[default]
    Text,
    /// A text of several lines.
    Lines,
    /// A whole number.
    Integer,
    /// Any number.
    Number,
    /// Yes or no.
    Bool,
    /// A path in the vault.
    Path,
    /// One of these.
    Choice(Vec<String>),
    /// Anything: the module checks it.
    Any,
}

/// A side panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    /// The left one, with the files.
    Left,
    /// The right one, with the backlinks.
    #[default]
    Right,
}

/// A view in a side panel.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ViewDecl {
    /// Its name ([`crate::is_name`]); the command `ext.<id>.<name>` shows it.
    pub name: String,
    /// What its button and its command are called, in English.
    pub label: String,
    /// The name of its icon.
    pub icon: String,
    /// The panel it is in.
    pub side: Side,
}

/// A setting.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Setting {
    /// Its name ([`crate::is_name`]).
    pub name: String,
    /// What the settings window calls it, in English.
    pub label: String,
    /// A line under it.
    pub description: String,
    /// What it holds.
    pub kind: SettingKind,
    /// Before the user chose.
    pub default: Value,
}

/// What a setting holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingKind {
    /// On or off.
    #[default]
    Toggle,
    /// A text.
    Text,
    /// A number between two others.
    Number {
        /// The least.
        min: i64,
        /// The most.
        max: i64,
    },
    /// One of these.
    Choice(Vec<Choice>),
    /// Something the settings window doesn't show: the module's own commands change it.
    Hidden,
}

/// One of a setting's choices.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choice {
    /// What is kept.
    pub value: String,
    /// What the settings window calls it, in English.
    pub label: String,
}

impl Choice {
    /// `value`, called `label`.
    pub fn new(value: &str, label: &str) -> Choice {
        Choice { value: value.into(), label: label.into() }
    }
}

/// Something that happened. Told once the command that did it is over, so a module never acts in
/// the middle of another change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "event")]
pub enum Event {
    /// A vault opened (or the module was turned on in one).
    VaultOpened,
    /// Another note is the active one.
    NoteOpened {
        /// Its path in the vault.
        note: String,
    },
    /// The open note's text changed.
    NoteChanged {
        /// Its path in the vault.
        note: String,
    },
    /// A note was written to the disk, by Pyrite or by another program.
    NoteSaved {
        /// Its path in the vault.
        note: String,
    },
    /// A note was renamed or moved.
    NoteRenamed {
        /// Where it was.
        from: String,
        /// Where it is.
        to: String,
    },
    /// A note was deleted.
    NoteDeleted {
        /// Where it was.
        note: String,
    },
}

/// The kinds of [`Event`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)] // The event of the same name says it.
pub enum EventKind {
    VaultOpened,
    NoteOpened,
    NoteChanged,
    NoteSaved,
    NoteRenamed,
    NoteDeleted,
}

impl Event {
    /// Its kind.
    pub fn kind(&self) -> EventKind {
        match self {
            Event::VaultOpened => EventKind::VaultOpened,
            Event::NoteOpened { .. } => EventKind::NoteOpened,
            Event::NoteChanged { .. } => EventKind::NoteChanged,
            Event::NoteSaved { .. } => EventKind::NoteSaved,
            Event::NoteRenamed { .. } => EventKind::NoteRenamed,
            Event::NoteDeleted { .. } => EventKind::NoteDeleted,
        }
    }
}
