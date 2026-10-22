//! Frontmatter properties commands.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use serde_json::json;

use crate::{CmdError, CmdResult, CommandSpec, Session, params};

const MAX_PROP_KEY_LEN: usize = 256;
const MAX_PROP_VAL_LEN: usize = 8192;

params! {
    pub struct Property {
        /// The property's name.
        key: String,
        /// Its value (default: empty).
        value: Option<String>,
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

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("props.addProperty", "Add Property", "Properties › Metadata", add_property)
            .example(r#"{"key": "author", "value": "Pyrite"}"#),
        CommandSpec::new("props.editProperty", "Edit Property", "Properties › Metadata", edit_property)
            .example(r#"{"key": "status", "value": "published"}"#),
        CommandSpec::new("props.removeProperty", "Remove Property", "Properties › Metadata", remove_property)
            .example(r#"{"key": "status"}"#),
        CommandSpec::new("props.addTag", "Add Tag", "Properties › Tags", add_tag).example(r#"{"tag": "project"}"#),
    ]
}

fn add_property(s: &mut Session, a: Property) -> CmdResult {
    let key = a.key.trim();
    if key.is_empty() {
        return Err(CmdError::Params("property `key` cannot be empty".into()));
    }
    if key.len() > MAX_PROP_KEY_LEN {
        return Err(CmdError::Params(format!("property key exceeds max length of {MAX_PROP_KEY_LEN} bytes")));
    }
    let val = a.value.as_deref().unwrap_or("");
    if val.len() > MAX_PROP_VAL_LEN {
        return Err(CmdError::Params(format!("property value exceeds max length of {MAX_PROP_VAL_LEN} bytes")));
    }

    if s.tab.doc.frontmatter.contains_key(key) {
        return Err(CmdError::Failed(format!("property `{key}` already exists (use props.editProperty)")));
    }

    s.tab.doc.frontmatter.insert(key.to_string(), val.to_string());
    s.tab.dirty = true;
    Ok(json!({"key": key, "value": val}))
}

fn edit_property(s: &mut Session, a: Property) -> CmdResult {
    let key = a.key.trim();
    if key.is_empty() {
        return Err(CmdError::Params("property `key` cannot be empty".into()));
    }
    let val = a.value.as_deref().unwrap_or("");
    if val.len() > MAX_PROP_VAL_LEN {
        return Err(CmdError::Params(format!("property value exceeds max length of {MAX_PROP_VAL_LEN} bytes")));
    }

    if !s.tab.doc.frontmatter.contains_key(key) {
        return Err(CmdError::Failed(format!("property `{key}` does not exist")));
    }

    s.tab.doc.frontmatter.insert(key.to_string(), val.to_string());
    s.tab.dirty = true;
    Ok(json!({"key": key, "value": val}))
}

fn remove_property(s: &mut Session, a: Key) -> CmdResult {
    let key = a.key.trim();
    let removed = s.tab.doc.frontmatter.remove(key);
    match removed {
        Some(val) => {
            s.tab.dirty = true;
            Ok(json!({"removed": key, "value": val}))
        }
        None => Err(CmdError::Failed(format!("property `{key}` does not exist"))),
    }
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

    let existing = s.tab.doc.frontmatter.get("tags").cloned().unwrap_or_default();
    let mut tags: Vec<String> =
        existing.split(',').map(str::trim).filter(|t| !t.is_empty()).map(ToString::to_string).collect();

    if !tags.iter().any(|t| t == tag) {
        tags.push(tag.to_string());
    }
    let joined = tags.join(", ");
    s.tab.doc.frontmatter.insert("tags".to_string(), joined.clone());
    s.tab.dirty = true;
    Ok(json!({"tag": tag, "tags": joined}))
}
