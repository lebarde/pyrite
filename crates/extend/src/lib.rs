//! L3: the contract between Pyrite and what extends it. A module of Pyrite's own (the crate
//! `pyrite-modules`) and an extension someone else wrote say what they add in the same words, and
//! ask the core for things through the same door. This crate holds the words and the door; it
//! knows neither the engine nor the window, so a module can't reach past it: `cargo xtask layers`
//! refuses the dependency, and the compiler does the rest.
//!
//! # Where to start reading
//!
//! [`Module`], the one trait: what it contributes ([`Contributes`]), then a function for each kind
//! of thing it may be asked. Those that draw get a [`Sight`], a still picture of the vault, and
//! answer a [`Widget`]; those that act get a [`Host`].
//!
//! # Why drawing and acting are apart
//!
//! What draws reads only the `Sight` it is given: it can't change a note, and it may run on another
//! thread while the window goes on at sixty frames a second. What acts goes through
//! [`Host::call`], a command of Pyrite's by its id: an extension can do what the user can, with the
//! same undo, the same atomic save, the same refusals, and nothing else.
//!
//! # Why a tree and not a canvas
//!
//! A [`Widget`] says *a table with these cells*, never where its pixels go. The window draws it
//! with the theme's nodes, right to left when the language does, and an agent reads the same tree
//! as JSON.

mod about;
mod mark;
mod module;
mod read;
mod vault;
mod widget;

pub use about::{
    About, Changes, Choice, Command, Contributes, Event, EventKind, Menu, Param, ParamKind, Setting, SettingKind, Side,
    ViewDecl,
};
pub use mark::{Mark, MarkKind};
pub use module::{Daily, Fence, Host, Module, Refused, Sight, Style, asking};
pub use read::{
    FieldSpan, Item, Read, code_spans, fields_in, first_line, inline_fields, inline_tags, read_text, strip_fields,
};
pub use vault::{Link, Note, Vault, property_tags};
pub use widget::{Action, Card, Cell, Field, FieldKind, Lane, MAX_DEPTH, MAX_WIDGETS, Tone, Widget};

/// What an extension's command id starts with: `ext.calendar.show`. No command of Pyrite's own
/// does, so an extension can't take one's place.
pub const PREFIX: &str = "ext.";

/// The id of `command` of the extension `id`, as the registry knows it.
pub fn command_id(id: &str, command: &str) -> String {
    format!("{PREFIX}{id}.{command}")
}

/// The extension and the command an id names: `("calendar", "show")` for `ext.calendar.show`.
pub fn split_id(command: &str) -> Option<(&str, &str)> {
    command.strip_prefix(PREFIX)?.split_once('.')
}

/// Whether `id` can name an extension: small letters, digits and `-`, starting with a letter. It
/// names a folder too.
pub fn is_id(id: &str) -> bool {
    id.len() <= 64
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether `name` can name a command, a view or a setting: `camelCase`.
pub fn is_name(name: &str) -> bool {
    name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_say_whose_command_it_is() {
        assert_eq!(command_id("calendar", "show"), "ext.calendar.show");
        assert_eq!(split_id("ext.calendar.show"), Some(("calendar", "show")));
        assert_eq!(split_id("format.bold"), None);
        assert!(is_id("style-settings") && is_id("a1"));
        for bad in ["", "1a", "A", "a.b", "../a", "a b", "é"] {
            assert!(!is_id(bad), "{bad}");
        }
        assert!(is_name("nextMonth") && !is_name("next-month") && !is_name("Next") && !is_name(""));
    }
}
