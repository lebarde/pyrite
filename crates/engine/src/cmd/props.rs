//! The properties on top of a note (its frontmatter): added, changed, renamed, removed, in this note
//! or in the whole vault.
//!
//! A property's type belongs to its name, for the whole vault, not to the note
//! (`a_property_has_a_type_in_the_whole_vault`): `due` is a date everywhere, or nothing could sort
//! by it. A few names have one that can't change (`some_names_keep_their_type`). A value is checked
//! against its type when a command writes it, never when a note is read: what a person wrote by hand
//! is shown as it is.

use pyrite_model::PropValue;
use serde_json::{Value, json};

use crate::params::NoParams;
use crate::properties::{self, PropType};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

const MAX_PROP_KEY_LEN: usize = 256;
const MAX_PROP_VAL_LEN: usize = 8192;

crate::choice! {
    pub enum TypeName {
        /// a line of text
        Text = "text",
        /// a list
        Multitext = "multitext",
        /// a number
        Number = "number",
        /// a checkbox
        Checkbox = "checkbox",
        /// `YYYY-MM-DD`
        Date = "date",
        /// `YYYY-MM-DDTHH:MM`
        Datetime = "datetime",
    }
}

params! {
    pub struct Property {
        /// The property's name.
        key: String,
        /// Its value (default: empty). For a list: its items, separated by commas.
        value: Option<String>,
        /// A list's items (an item may hold a comma).
        items: Option<Vec<String>>,
        /// The name's type in the whole vault (default: it keeps its own, or shows as its
        /// value looks).
        kind: Option<TypeName>,
    }
}

params! {
    pub struct Key {
        /// The property's name.
        key: String,
    }
}

params! {
    pub struct Tag {
        /// A tag, with or without `#` (nested: `a/b`).
        tag: String,
    }
}

params! {
    pub struct SetType {
        /// The property's name.
        key: String,
        /// Its type, in every note of the vault.
        kind: TypeName,
    }
}

params! {
    pub struct Rename {
        /// The property's name.
        key: String,
        /// Its new name.
        name: String,
    }
}

params! {
    pub struct Source {
        /// The frontmatter as YAML, without its `---` lines (empty: no frontmatter).
        yaml: String,
    }
}

params! {
    pub struct Display {
        mode: crate::options::PropertiesDisplay,
    }
}

params! {
    pub struct NoteLinks {
        /// A note of the vault; default: the open note.
        path: Option<String>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("props.markdownLinks", "Links in Properties", "Properties › Metadata", links_in_properties)
            .note("the note's property values that are links, `[[Note]]` or `[text](Note.md)` (Obsidian 1.11), each with the note it leads to (`null`: none yet); they count as backlinks and follow a rename")
            .example(r#"{}"#)
            .keeps_document(),
        CommandSpec::new("props.addProperty", "Add Property", "Properties › Metadata", add_property)
            .example(r#"{"key": "author", "value": "Pyrite"}"#),
        CommandSpec::new("props.editProperty", "Edit Property", "Properties › Metadata", edit_property)
            .not_in_palette()
            .example(r#"{"key": "status", "value": "published"}"#),
        CommandSpec::new("props.removeProperty", "Remove Property", "Properties › Metadata", remove_property)
            .not_in_palette()
            .example(r#"{"key": "status"}"#),
        CommandSpec::new(
            "props.deleteEverywhere",
            "Delete Property Everywhere",
            "Properties › Metadata",
            delete_everywhere,
        )
        .not_in_palette()
        .note("from every note of the vault that has it; each note's former text stays in its File Recovery history")
        .example(r#"{"key": "status"}"#),
        CommandSpec::new("props.renameProperty", "Rename Property", "Properties › Metadata", rename_property)
            .not_in_palette()
            .example(r#"{"key": "status", "name": "state"}"#),
        CommandSpec::new("props.setType", "Set Property Type", "Properties › Metadata", set_type)
            .not_in_palette()
            .example(r#"{"key": "status", "kind": "text"}"#)
            .keeps_document(),
        CommandSpec::new("props.list", "List Properties", "Properties › Metadata", list).keeps_document(),
        CommandSpec::new("props.listAll", "List All Properties", "Properties › Metadata", list_all).keeps_document(),
        CommandSpec::new("props.setSource", "Set Frontmatter Source", "Properties › Metadata", set_source)
            .not_in_palette()
            .example(r#"{"yaml": "status: draft"}"#),
        CommandSpec::new("props.setDisplay", "Set Properties Display", "Properties › Metadata", set_display)
            .example(r#"{"mode": "hidden"}"#)
            .keeps_document(),
        CommandSpec::new("props.addTag", "Add Tag", "Properties › Tags", add_tag).example(r#"{"tag": "project"}"#),
        CommandSpec::new("props.addAlias", "Add Alias", "Properties › Metadata", add_alias)
            .note("the note's `aliases` property, made empty if it has none; an alias given joins it")
            .example(r#"{"alias": "Another name"}"#),
        CommandSpec::new("props.clear", "Clear Properties", "Properties › Metadata", clear)
            .note("the whole frontmatter goes; one undo step brings it back"),
        CommandSpec::new("props.toggleFold", "Fold Properties", "Properties › Metadata", toggle_fold)
            .note("the properties on top of the note show their heading only; the tab keeps it")
            .keeps_document()
            .when(has_properties),
    ]
}

params! {
    pub struct Alias {
        /// Another name for the note (default: none, the property is only made).
        alias: Option<String>,
    }
}

/// The frontmatter's name for a note's other names.
const ALIASES: &str = "aliases";

/// Add Alias (Obsidian 1.15.1, observed): the note gains an empty `aliases` property if it has
/// none (the window then edits it); an alias given is added to it, once.
fn add_alias(s: &mut Session, a: Alias) -> CmdResult {
    let alias = a.alias.as_deref().map(str::trim).filter(|x| !x.is_empty());
    if alias.is_some_and(|x| x.len() > MAX_PROP_VAL_LEN) {
        return Err(CmdError::Params(format!("an alias is at most {MAX_PROP_VAL_LEN} bytes")));
    }
    let mut items = match s.tab.doc.frontmatter.get(ALIASES) {
        None => Vec::new(),
        Some(PropValue::List(items)) => items.clone(),
        Some(PropValue::Other { .. }) => {
            return Err(CmdError::Failed("`aliases` is nested: edit it in the frontmatter's source".into()));
        }
        Some(single) => single.items(),
    };
    let had = s.tab.doc.frontmatter.contains_key(ALIASES);
    let added = alias.is_some_and(|x| !items.iter().any(|i| i == x));
    if let Some(x) = alias.filter(|_| added) {
        items.push(x.to_string());
    }
    if had && !added {
        return Ok(json!({"key": ALIASES, "value": items, "changed": false}));
    }
    s.tab.doc.frontmatter.insert(ALIASES.to_string(), PropValue::List(items.clone()));
    s.tab.dirty = true;
    Ok(json!({"key": ALIASES, "value": items, "changed": true}))
}

/// Clear Properties (Obsidian 1.15.1, observed): the frontmatter goes, `---` lines and all.
fn has_properties(s: &Session) -> Option<&'static str> {
    if s.tab.doc.frontmatter.is_empty() && pyrite_formats::frontmatter_source(&s.tab.doc).is_empty() {
        Some("the note has no properties")
    } else {
        None
    }
}

/// Fold or unfold the properties on top of the note (Obsidian 1.15.1's Toggle Fold Properties).
fn toggle_fold(s: &mut Session, v: crate::params::Toggle) -> CmdResult {
    s.tab.props_folded = v.value.unwrap_or(!s.tab.props_folded);
    Ok(json!({"folded": s.tab.props_folded}))
}

fn clear(s: &mut Session, _: NoParams) -> CmdResult {
    let count = s.tab.doc.frontmatter.len();
    if count == 0 && pyrite_formats::frontmatter_source(&s.tab.doc).is_empty() {
        return Err(CmdError::Disabled("the note has no properties".into()));
    }
    pyrite_formats::set_frontmatter_source(&mut s.tab.doc, "").map_err(|e| CmdError::Failed(e.to_string()))?;
    s.tab.dirty = true;
    Ok(json!({"removed": count}))
}

fn chosen(t: TypeName) -> PropType {
    match t {
        TypeName::Text => PropType::Text,
        TypeName::Multitext => PropType::Multitext,
        TypeName::Number => PropType::Number,
        TypeName::Checkbox => PropType::Checkbox,
        TypeName::Date => PropType::Date,
        TypeName::Datetime => PropType::Datetime,
    }
}

/// A name a frontmatter line can hold.
fn check_key(key: &str) -> Result<(), CmdError> {
    if key.is_empty() {
        return Err(CmdError::Params("property `key` cannot be empty".into()));
    }
    if key.len() > MAX_PROP_KEY_LEN {
        return Err(CmdError::Params(format!("property key exceeds max length of {MAX_PROP_KEY_LEN} bytes")));
    }
    if key.contains([':', '\n', '\r']) || key.starts_with(['#', '-', '\'', '"', '[', '{']) {
        return Err(CmdError::Params(format!("`{key}` can't be a property's name")));
    }
    Ok(())
}

/// The items of a list property, cleaned up.
fn clean_items(items: impl IntoIterator<Item = String>, kind: Option<PropType>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let item = item.trim();
        let item = if kind == Some(PropType::Tags) { item.strip_prefix('#').unwrap_or(item) } else { item };
        if !item.is_empty() && !out.iter().any(|x| x == item) {
            out.push(item.to_string());
        }
    }
    out
}

/// The value a command asks for: a list where the type is one, checked against a type that was
/// chosen. `kept_list`: the value it replaces is a list, which stays one.
fn value_of(a: &Property, kind: Option<PropType>, kept_list: bool) -> Result<PropValue, CmdError> {
    let text = a.value.as_deref().unwrap_or("");
    let size = a.items.iter().flatten().map(String::len).fold(text.len(), usize::saturating_add);
    if size > MAX_PROP_VAL_LEN {
        return Err(CmdError::Params(format!("property value exceeds max length of {MAX_PROP_VAL_LEN} bytes")));
    }
    let list = kind.map_or(kept_list, PropType::is_list);
    if let Some(items) = &a.items {
        if !list && kind.is_some() {
            return Err(CmdError::Params(format!("`{}` isn't a list property", a.key)));
        }
        return Ok(PropValue::List(clean_items(items.iter().cloned(), kind)));
    }
    if list {
        return Ok(PropValue::List(clean_items(PropValue::from(text).items(), kind)));
    }
    if let Some(k) = kind.filter(|k| !properties::text_fits(*k, text)) {
        return Err(CmdError::Params(format!("`{text}` isn't a value of type {}", k.name())));
    }
    Ok(text.into())
}

/// Give a name a type, and save the vault's types.
fn assign(s: &mut Session, key: &str, kind: PropType) -> Result<Value, CmdError> {
    let name = key.to_lowercase();
    if s.property_types.get(&name) == Some(&kind) {
        return Ok(Value::Null);
    }
    if !s.property_types.contains_key(&name) && s.property_types.len() >= properties::MAX_TYPES {
        return Err(CmdError::Failed(format!("at most {} property types", properties::MAX_TYPES)));
    }
    s.property_types.insert(name, kind);
    properties::save(s)
}

fn fixed(key: &str) -> Result<(), CmdError> {
    match properties::fixed_type(key) {
        Some(kind) => Err(CmdError::Failed(format!("`{key}` is always of type {}", kind.name()))),
        None => Ok(()),
    }
}

fn add_property(s: &mut Session, a: Property) -> CmdResult {
    let key = a.key.trim().to_string();
    check_key(&key)?;
    if s.tab.doc.frontmatter.contains_key(&key) {
        return Err(CmdError::Failed(format!("property `{key}` already exists (use props.editProperty)")));
    }
    if a.kind.is_some() {
        fixed(&key)?;
    }
    let kind = a.kind.map(chosen).or_else(|| s.property_type(&key));
    let value = value_of(&a, kind, false)?;
    if let Some(t) = a.kind {
        assign(s, &key, chosen(t))?;
    }
    s.tab.doc.frontmatter.insert(key.clone(), value.clone());
    s.tab.dirty = true;
    Ok(json!({"key": key, "value": value}))
}

/// The property a name typed means: the one of exactly that name if there is one, else the
/// name without the white space around it. French writes a no-break space before a colon:
/// `status\u{a0}: done` names `status\u{a0}`, which isn't `status`.
fn meant(key: &str, exists: impl Fn(&str) -> bool) -> &str {
    if exists(key) { key } else { key.trim() }
}

/// [`meant`] in the open note.
fn of_the_note<'a>(s: &Session, key: &'a str) -> &'a str {
    meant(key, |k| s.tab.doc.frontmatter.contains_key(k))
}

fn edit_property(s: &mut Session, a: Property) -> CmdResult {
    let key = of_the_note(s, &a.key).to_string();
    if key.is_empty() {
        return Err(CmdError::Params("property `key` cannot be empty".into()));
    }
    let Some(old) = s.tab.doc.frontmatter.get(&key) else {
        return Err(CmdError::Failed(format!("property `{key}` does not exist")));
    };
    if matches!(old, PropValue::Other { .. }) {
        return Err(CmdError::Failed(format!("`{key}` is nested: edit it in the frontmatter's source")));
    }
    let kept_list = matches!(old, PropValue::List(_));
    if a.kind.is_some() {
        fixed(&key)?;
    }
    let kind = a.kind.map(chosen).or_else(|| s.property_type(&key));
    let value = value_of(&a, kind, kept_list)?;
    if let Some(t) = a.kind {
        assign(s, &key, chosen(t))?;
    }
    s.tab.doc.frontmatter.insert(key.clone(), value.clone());
    s.tab.dirty = true;
    Ok(json!({"key": key, "value": value}))
}

fn remove_property(s: &mut Session, a: Key) -> CmdResult {
    let key = of_the_note(s, &a.key);
    let removed = s.tab.doc.frontmatter.remove(key);
    match removed {
        Some(val) => {
            s.tab.dirty = true;
            Ok(json!({"removed": key, "value": val}))
        }
        None => Err(CmdError::Failed(format!("property `{key}` does not exist"))),
    }
}

fn delete_everywhere(s: &mut Session, a: Key) -> CmdResult {
    if s.vault_root.is_none() {
        return Err(CmdError::Disabled("no vault is open".into()));
    }
    let key = meant(&a.key, |k| s.tab.doc.frontmatter.contains_key(k) || !s.graph.notes_with_property(k).is_empty());
    let mut notes = s.graph.notes_with_property(key);
    notes.sort();
    // The open note as the editor has it (a property added and not saved yet counts).
    let active = s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p));
    if let Some(note) = active.filter(|n| s.tab.doc.frontmatter.contains_key(key) && !notes.contains(n)) {
        notes.push(note);
    }
    if notes.is_empty() {
        return Err(CmdError::Failed(format!("no note has the property `{key}`")));
    }
    let done = crate::rewrite::each_note(s, notes, |doc| Ok(usize::from(doc.frontmatter.remove(key).is_some())))?;
    let mut answer = done.json("removed");
    if let Some(o) = answer.as_object_mut() {
        o.insert("key".into(), json!(key));
    }
    Ok(answer)
}

fn rename_property(s: &mut Session, a: Rename) -> CmdResult {
    let (key, name) = (of_the_note(s, &a.key).to_string(), a.name.trim());
    let key = key.as_str();
    check_key(name)?;
    if name != key && s.tab.doc.frontmatter.contains_key(name) {
        return Err(CmdError::Failed(format!("property `{name}` already exists")));
    }
    if !pyrite_formats::rename_property(&mut s.tab.doc, key, name) {
        return Err(CmdError::Failed(format!("property `{key}` does not exist")));
    }
    s.tab.dirty = true;
    Ok(json!({"key": key, "name": name}))
}

fn set_type(s: &mut Session, a: SetType) -> CmdResult {
    let key = of_the_note(s, &a.key).to_string();
    let key = key.as_str();
    check_key(key)?;
    fixed(key)?;
    let kind = chosen(a.kind);
    let settings = assign(s, key, kind)?;
    // Notes aren't rewritten: a value that isn't of the type shows a warning until it's edited.
    Ok(json!({"key": key, "kind": kind.name(), "settings": settings}))
}

fn list(s: &mut Session, _: NoParams) -> CmdResult {
    let doc = &s.tab.doc;
    Ok(json!({"properties": s.properties_of(doc), "source": pyrite_formats::frontmatter_source(doc)}))
}

fn list_all(s: &mut Session, _: NoParams) -> CmdResult {
    let all: Vec<Value> = s
        .graph
        .properties
        .iter()
        .map(|(name, count)| json!({"name": name, "notes": count, "kind": s.property_type(name).map(PropType::name)}))
        .collect();
    Ok(json!({"properties": all}))
}

fn set_source(s: &mut Session, a: Source) -> CmdResult {
    if a.yaml.len() > MAX_PROP_VAL_LEN.saturating_mul(8) {
        return Err(CmdError::Params("the frontmatter is too long".into()));
    }
    pyrite_formats::set_frontmatter_source(&mut s.tab.doc, &a.yaml).map_err(|e| CmdError::Params(e.to_string()))?;
    s.tab.dirty = true;
    let doc = &s.tab.doc;
    Ok(json!({"properties": s.properties_of(doc)}))
}

fn set_display(s: &mut Session, a: Display) -> CmdResult {
    s.options.properties_display = a.mode;
    let settings = s.options.save(&s.access, s.settings_dir().as_deref());
    Ok(json!({"mode": a.mode, "settings": settings}))
}

fn add_tag(s: &mut Session, a: Tag) -> CmdResult {
    let raw_tag = a.tag.trim();
    let tag = raw_tag.strip_prefix('#').unwrap_or(raw_tag).trim();
    if tag.is_empty() {
        return Err(CmdError::Params("`tag` cannot be empty".into()));
    }
    if !tag.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == '/') {
        return Err(CmdError::Params("invalid tag name".into()));
    }

    let mut tags = s.tab.doc.frontmatter.get("tags").map(PropValue::items).unwrap_or_default();
    if !tags.iter().any(|t| t == tag) {
        tags.push(tag.to_string());
    }
    let joined = tags.join(", ");
    s.tab.doc.frontmatter.insert("tags".to_string(), PropValue::List(tags));
    s.tab.dirty = true;
    Ok(json!({"tag": tag, "tags": joined}))
}

fn links_in_properties(s: &mut Session, v: NoteLinks) -> CmdResult {
    let open = s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p));
    let (note, values) = match v.path.as_deref() {
        Some(p) if Some(p) != open.as_ref().map(|o| o.as_str()) => {
            let note = pyrite_model::VaultPath::new(p)?;
            let values = s
                .graph
                .values_of(&note)
                .cloned()
                .ok_or_else(|| CmdError::Params(format!("no note `{p}` in the vault")))?;
            (Some(note), values)
        }
        _ => (open, s.tab.doc.frontmatter.clone()),
    };
    let mut links = Vec::new();
    for (key, value) in &values {
        let items = match value {
            PropValue::Text(t) => vec![t.clone()],
            other => other.items(),
        };
        for item in items.iter().filter(|i| is_link(i)) {
            let to = properties::linked_note(s, note.as_ref(), item);
            links.push(json!({"key": key, "value": item, "path": to.as_ref().map(|t| t.as_str())}));
        }
    }
    Ok(json!({"links": links}))
}

/// A value written as one link, `[[…]]` or `[…](…)`.
fn is_link(value: &str) -> bool {
    let v = value.trim();
    (v.starts_with("[[") && v.ends_with("]]")) || (v.starts_with('[') && v.ends_with(')') && v.contains("]("))
}
