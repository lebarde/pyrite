//! The trait a module fits, and the two things it is given: a [`Sight`] to draw from, a [`Host`]
//! to act through.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::{About, Command, Contributes, Event, Mark, Param, Vault, Widget};

/// Why a module didn't do what it was asked: a sentence for the person or the agent who asked.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Refused(pub String);

impl Refused {
    /// Refused, because of `why`.
    pub fn new(why: impl Into<String>) -> Refused {
        Refused(why.into())
    }
}

impl From<&str> for Refused {
    fn from(why: &str) -> Refused {
        Refused(why.into())
    }
}

impl From<String> for Refused {
    fn from(why: String) -> Refused {
        Refused(why)
    }
}

/// Where the daily notes are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Daily {
    /// Their folder (empty: the vault's root).
    pub folder: String,
    /// Their names' format, in Moment's tokens ([`pyrite_value::date::format()`]).
    pub format: String,
}

impl Daily {
    /// The path of a day's note.
    pub fn path(&self, day: &pyrite_value::date::DateTime) -> String {
        let name = pyrite_value::date::format(&self.format, day);
        let name = name.trim_matches('/');
        if self.folder.is_empty() { format!("{name}.md") } else { format!("{}/{name}.md", self.folder) }
    }
}

/// What a command answers when it must ask something first: the window shows a form of `questions`,
/// then runs it again with `params` and, under `answers`, what the person said, by each question's
/// name. An agent reads the same, and answers the same way.
pub fn asking(questions: Vec<Param>, params: Value) -> Value {
    serde_json::json!({"ask": questions, "params": params})
}

/// What a module sees: the vault, the note that asks, its settings, the hour. A still picture,
/// cheap to copy, that belongs to no thread.
#[derive(Clone, Debug, Default)]
pub struct Sight {
    /// The vault's notes.
    pub vault: Arc<Vault>,
    /// The note the answer is for: the one a code block is in, else the open one.
    pub note: Option<Arc<str>>,
    /// Now, on the wall clock: milliseconds since 1970 as [`pyrite_value`] counts them.
    pub now: i64,
    /// The module's settings, each with its value or its default.
    pub settings: Arc<Map<String, Value>>,
    /// What the module kept ([`Host::keep`]).
    pub kept: Arc<Map<String, Value>>,
    /// Where the daily notes are.
    pub daily: Arc<Daily>,
    /// The texts of the theme and of the snippets in use, for a module that styles.
    pub sheets: Arc<Vec<Arc<str>>>,
}

impl Sight {
    /// The day it is, at midnight.
    pub fn today(&self) -> i64 {
        self.now.div_euclid(pyrite_value::MS_DAY).saturating_mul(pyrite_value::MS_DAY)
    }

    /// A setting that is on or off.
    pub fn on(&self, setting: &str) -> bool {
        self.settings.get(setting).and_then(Value::as_bool).unwrap_or(false)
    }

    /// A setting's text (empty when it has none).
    pub fn text(&self, setting: &str) -> &str {
        self.settings.get(setting).and_then(Value::as_str).unwrap_or("")
    }

    /// A setting's number.
    pub fn number(&self, setting: &str) -> Option<i64> {
        self.settings.get(setting).and_then(Value::as_i64)
    }
}

/// A code block to draw.
#[derive(Clone, Copy, Debug)]
pub struct Fence<'a> {
    /// Its language, in small letters.
    pub language: &'a str,
    /// What follows the language on its first line.
    pub info: &'a str,
    /// Its lines, without the fences.
    pub source: &'a str,
}

/// What a module adds to the theme, over it and the snippets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// Rules.
    pub css: String,
    /// Classes of the root (`app`), which the theme's own rules may wait for.
    pub classes: Vec<String>,
}

/// What a module acts through. Everything it does is a command of Pyrite's, with its undo and its
/// checks: there is no way around.
pub trait Host {
    /// Where the module is: the open note, the hour, its settings. The vault in it is empty: reading
    /// twenty thousand notes is asked for by name ([`Host::vault`]).
    fn sight(&mut self) -> Sight;
    /// The vault as it is now, read if it must be: a moment, on a large one, that the person waits for.
    fn vault(&mut self) -> Arc<Vault>;
    /// [`Host::sight`] with the vault in it.
    fn whole_sight(&mut self) -> Sight {
        let vault = self.vault();
        Sight { vault, ..self.sight() }
    }
    /// The path of the note a link names, by its path or its name. It costs nothing.
    fn find(&mut self, link: &str) -> Option<String>;
    /// The module's settings, each with its value or its default.
    fn settings(&mut self) -> Map<String, Value>;
    /// A note's text, as it is on the screen when it is open.
    fn read(&mut self, note: &str) -> Result<String, Refused>;
    /// Run a command by its id. Inside a command of the module's, it is part of the same undo step.
    fn call(&mut self, command: &str, params: Value) -> Result<Value, Refused>;
    /// Keep a setting (checked against its declaration), with the vault.
    fn set(&mut self, setting: &str, value: Value) -> Result<(), Refused>;
    /// Remember something until Pyrite closes (the month a calendar shows): the next [`Sight`] has
    /// it. A module holds nothing itself, being the same one for every window.
    fn keep(&mut self, name: &str, value: Value) -> Result<(), Refused>;
    /// Say something in the status bar.
    fn say(&mut self, text: &str);
}

/// A part of Pyrite that can be turned on and off. What it adds is declared once
/// ([`Module::contributes`]); each function below is only called for what was declared.
///
/// Every function takes `&self`: what a module remembers, it gives the core to keep, in a setting
/// ([`Host::set`]) or until Pyrite closes ([`Host::keep`]).
pub trait Module: Send + Sync {
    /// Who it is.
    fn about(&self) -> About;

    /// What it adds.
    fn contributes(&self) -> Contributes;

    /// The commands its settings make, besides those it declares: the user's own actions. Asked again
    /// when a setting of its changes.
    fn commands(&self, settings: &Map<String, Value>) -> Vec<Command> {
        let _ = settings;
        Vec::new()
    }

    /// Run its command `name`, its parameters already checked against their declaration.
    fn run(&self, name: &str, params: &Value, host: &mut dyn Host) -> Result<Value, Refused> {
        let _ = (params, host);
        Err(Refused(format!("no command `{name}`")))
    }

    /// Something happened.
    fn on(&self, event: &Event, host: &mut dyn Host) -> Result<(), Refused> {
        let _ = (event, host);
        Ok(())
    }

    /// Draw a code block. On any thread, only from what it is given.
    fn block(&self, fence: &Fence<'_>, sight: &Sight) -> Result<Widget, Refused> {
        let _ = sight;
        Err(Refused(format!("no block `{}`", fence.language)))
    }

    /// Draw a note that has a view of its own, from its text.
    fn note(&self, text: &str, sight: &Sight) -> Result<Widget, Refused> {
        let _ = (text, sight);
        Err(Refused::new("no view of notes"))
    }

    /// Draw its view `name` of a side panel.
    fn view(&self, name: &str, sight: &Sight) -> Result<Widget, Refused> {
        let _ = sight;
        Err(Refused(format!("no view `{name}`")))
    }

    /// Dress a line that holds one of [`Contributes::dresses`]: the marks in order, none over
    /// another. Called when the line is laid out, not at each frame.
    fn marks(&self, line: &str, sight: &Sight) -> Vec<Mark> {
        let _ = (line, sight);
        Vec::new()
    }

    /// The icon of a file or a folder, by its path in the vault; `None`: the usual one.
    fn icon(&self, path: &str, sight: &Sight) -> Option<String> {
        let _ = (path, sight);
        None
    }

    /// What it adds to the theme, made again when a setting of its changes or when the `sheets` do
    /// (the texts of the theme and of the snippets in use).
    fn style(&self, sheets: &[&str], sight: &Sight) -> Style {
        let _ = (sheets, sight);
        Style::default()
    }
}
