//! What a note's properties are, beyond their text: each name has a type for the whole vault
//! (a date, a checkbox, a list…), chosen once and saved in `<vault>/.pyrite/types.json`, in the
//! shape of the `types.json` a vault may carry from Obsidian (`{"types": {"due": "date"}}`).
//! That one is read when the vault has no Pyrite list yet, and never written. A name without a
//! chosen type shows as its value looks.

use std::collections::BTreeMap;
use std::path::Path;

use pyrite_model::{Document, PropValue, VaultPath};
use serde::Serialize;
use serde_json::{Value, json};

use crate::appearance::NOT_SAVED;
use crate::{FileAccess, Session, clock, io};

const FILE: &str = "types.json";
const OBSIDIAN_FILE: &str = ".obsidian/types.json";
const MAX_BYTES: usize = 256 * 1024;
/// Most names with a chosen type in a vault.
pub const MAX_TYPES: usize = 4096;

/// A property's type. The names are the ones of Obsidian's `types.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PropType {
    /// A line of text.
    Text,
    /// A list of texts.
    Multitext,
    /// A number.
    Number,
    /// Yes or no.
    Checkbox,
    /// A day.
    Date,
    /// A day and an hour.
    Datetime,
    /// The note's tags; only `tags` is of this type.
    Tags,
    /// The note's other names; only `aliases` is of this type.
    Aliases,
}

impl PropType {
    /// The types a name can be given, in menu order (`tags` and `aliases` belong to their names).
    pub const CHOICES: [PropType; 6] =
        [PropType::Text, PropType::Multitext, PropType::Number, PropType::Checkbox, PropType::Date, PropType::Datetime];

    /// Its name in `types.json`.
    pub fn name(self) -> &'static str {
        match self {
            PropType::Text => "text",
            PropType::Multitext => "multitext",
            PropType::Number => "number",
            PropType::Checkbox => "checkbox",
            PropType::Date => "date",
            PropType::Datetime => "datetime",
            PropType::Tags => "tags",
            PropType::Aliases => "aliases",
        }
    }

    /// What the type menu calls it.
    pub fn label(self) -> &'static str {
        match self {
            PropType::Text => "Text",
            PropType::Multitext => "List",
            PropType::Number => "Number",
            PropType::Checkbox => "Checkbox",
            PropType::Date => "Date",
            PropType::Datetime => "Date & time",
            PropType::Tags => "Tags",
            PropType::Aliases => "Aliases",
        }
    }

    /// The icon of [`crate::icons::ICONS`] the type shows with.
    pub fn icon(self) -> &'static str {
        match self {
            PropType::Text => "edit",
            PropType::Multitext | PropType::Aliases => "bullet-list",
            PropType::Number => "numbered-list",
            PropType::Checkbox => "task-list",
            PropType::Date | PropType::Datetime => "calendar",
            PropType::Tags => "hash",
        }
    }

    fn parse(name: &str) -> Option<PropType> {
        [PropType::Tags, PropType::Aliases].into_iter().chain(PropType::CHOICES).find(|t| t.name() == name)
    }

    /// The value is a list.
    pub fn is_list(self) -> bool {
        matches!(self, PropType::Multitext | PropType::Tags | PropType::Aliases)
    }
}

/// The names whose type never changes: what Pyrite and Obsidian read them for.
pub fn fixed_type(key: &str) -> Option<PropType> {
    match key.to_lowercase().as_str() {
        "tags" | "tag" => Some(PropType::Tags),
        "aliases" | "alias" => Some(PropType::Aliases),
        "cssclasses" | "cssclass" => Some(PropType::Multitext),
        _ => None,
    }
}

/// The type a value looks like.
pub fn inferred(value: &PropValue) -> PropType {
    let text = match value {
        PropValue::Text(text) => text,
        PropValue::List(_) => return PropType::Multitext,
        PropValue::Other { .. } => return PropType::Text,
    };
    [PropType::Checkbox, PropType::Date, PropType::Datetime, PropType::Number]
        .into_iter()
        .find(|t| !text.is_empty() && text_fits(*t, text))
        .unwrap_or(PropType::Text)
}

/// Whether a text is a value of this type (nothing yet is always one).
pub fn text_fits(kind: PropType, text: &str) -> bool {
    text.is_empty()
        || match kind {
            PropType::Number => text.parse::<f64>().is_ok_and(f64::is_finite) && !text.starts_with('+'),
            PropType::Checkbox => matches!(text, "true" | "false"),
            PropType::Date => text.len() == 10 && clock::DateTime::parse(text).is_some(),
            PropType::Datetime => text.len() > 10 && clock::DateTime::parse(text).is_some(),
            PropType::Text | PropType::Multitext | PropType::Tags | PropType::Aliases => true,
        }
}

/// Whether a value shows as this type without losing anything.
fn fits(kind: PropType, value: &PropValue) -> bool {
    match value {
        PropValue::Text(t) => text_fits(kind, t),
        PropValue::List(_) => kind.is_list(),
        PropValue::Other { .. } => false,
    }
}

/// A note's property as the window and the agents see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Property {
    /// Its name.
    pub key: String,
    /// What it holds.
    pub value: PropValue,
    /// Its type: the one chosen for this name, else what the value looks like.
    pub kind: PropType,
    /// The name's type is fixed, or was chosen (not only read off the value).
    pub assigned: bool,
    /// The value is one of the type (else it shows as text, with a warning).
    pub fits: bool,
}

impl Session {
    /// The type a name was given, or its fixed one.
    pub fn property_type(&self, key: &str) -> Option<PropType> {
        fixed_type(key).or_else(|| self.property_types.get(&key.to_lowercase()).copied())
    }

    /// A note's properties, in the order of its file.
    pub fn properties_of(&self, doc: &Document) -> Vec<Property> {
        pyrite_formats::property_order(doc)
            .into_iter()
            .filter_map(|key| {
                let value = doc.frontmatter.get(&key)?.clone();
                let assigned = self.property_type(&key);
                let kind = assigned.unwrap_or_else(|| inferred(&value));
                let fits = fits(kind, &value);
                Some(Property { key, value, kind, assigned: assigned.is_some(), fits })
            })
            .collect()
    }
}

/// The note a property's value (or a list's item) links to: `[[Note]]`, or `[text](Note.md)`
/// as Obsidian 1.11 reads it too, alone in the value; a link in `source` is read from its
/// folder. `None`: no link, a link to nothing, a web address or an embed.
pub fn linked_note(s: &Session, source: Option<&VaultPath>, value: &str) -> Option<VaultPath> {
    let value = value.trim();
    if let Some(inner) = value.strip_prefix("[[").and_then(|v| v.strip_suffix("]]")) {
        let target = inner.split(['|', '#']).next()?;
        let target = source.map_or_else(|| target.to_string(), |from| s.graph.wiki_target(from, target));
        return s.graph.resolve(&target).cloned();
    }
    // One Markdown link, the whole value (its range is its path's).
    let links = pyrite_formats::markdown_link_spans(value);
    let [link] = links.as_slice() else { return None };
    if !(value.starts_with('[') && value.ends_with(')')) {
        return None;
    }
    let path = source.map_or_else(|| link.path.clone(), |from| s.graph.markdown_target(from, &link.path).0);
    s.graph.resolve(&path).cloned()
}

/// Read a vault's types: its own list, else the one it carries from Obsidian.
pub fn load(access: &FileAccess, root: &Path, settings: Option<&Path>) -> BTreeMap<String, PropType> {
    let ours = settings.map(|d| d.join(FILE)).filter(|f| io::exists(access, f));
    let file = ours.unwrap_or_else(|| root.join(OBSIDIAN_FILE));
    // An unreadable file: none, and it is set aside before the types are saved ([`io::write_json`]).
    let Ok(Some(v)) = io::read_json::<Value>(access, &file, MAX_BYTES) else { return BTreeMap::new() };
    let Some(types) = v.get("types").and_then(Value::as_object) else { return BTreeMap::new() };
    types.iter().filter_map(|(k, t)| Some((k.to_lowercase(), PropType::parse(t.as_str()?)?))).take(MAX_TYPES).collect()
}

/// Save a vault's types; what the answer reports (`saved`, or where it stays in memory).
pub fn save(s: &Session) -> Result<Value, crate::CmdError> {
    let Some(dir) = s.settings_dir() else { return Ok(json!({"saved": false, "reason": NOT_SAVED})) };
    let types: BTreeMap<&str, &str> = s.property_types.iter().map(|(k, t)| (k.as_str(), t.name())).collect();
    io::write_json::<Value>(&s.access, &dir.join(FILE), MAX_BYTES, &json!({"types": types}))?;
    Ok(json!({"saved": true}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_shows_as_what_it_looks_like() {
        let t = |v: &str| inferred(&v.into());
        assert_eq!(t("true"), PropType::Checkbox);
        assert_eq!(t("2026-11-05"), PropType::Date);
        assert_eq!(t("2026-11-05T10:30"), PropType::Datetime);
        assert_eq!(t("12.5"), PropType::Number);
        assert_eq!(t("-3"), PropType::Number);
        for text in ["", "yes", "2026-13-01", "NaN", "inf", "+1", "12 cm"] {
            assert_eq!(t(text), PropType::Text, "{text:?}");
        }
        assert_eq!(inferred(&PropValue::List(vec![])), PropType::Multitext);
    }

    #[test]
    fn only_a_list_type_takes_a_list() {
        let list = PropValue::List(vec!["a".into()]);
        assert!(fits(PropType::Tags, &list));
        assert!(!fits(PropType::Text, &list));
        assert!(fits(PropType::Multitext, &"a, b".into()));
        assert!(!fits(PropType::Date, &"soon".into()));
        assert!(fits(PropType::Date, &"".into()));
        assert!(!fits(PropType::Text, &PropValue::Other { raw: "k:\n  a: 1".into() }));
    }
}
