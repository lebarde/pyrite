//! The vault's options that aren't looks ([`crate::options`]): files and links, templates.
//! Each is saved in the vault as it changes, like the appearance.

use pyrite_model::VaultPath;
use serde_json::{Value, json};

use crate::options::{MAX_SETTING, NewNoteLocation};
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("files.setUpdateLinks", "Automatically Update Internal Links", "Settings › Files and links", set_update_links)
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": true}"#)
            .pure(),
        CommandSpec::new("files.setNewNoteLocation", "Default Location for New Notes", "Settings › Files and links", set_new_note_location)
            .params(r#"{"location": "root" | "current" (the open note's folder) | "folder", "folder"?: string (with "folder")}"#)
            .example(r#"{"location": "current"}"#)
            .pure(),
        CommandSpec::new("files.setNewNoteFolder", "Folder for New Notes", "Settings › Files and links", set_new_note_folder)
            .params(r#"{"folder": string (in the vault; "" for its root)} (the location becomes "folder")"#)
            .example(r#"{"folder": "Inbox"}"#)
            .pure(),
        CommandSpec::new("files.setAttachmentFolder", "Default Location for New Attachments", "Settings › Files and links", set_attachment_folder)
            .params(r#"{"folder": string (a vault folder, "" for its root, "./" or "./sub" under the open note's folder)}"#)
            .example(r#"{"folder": "attachments"}"#)
            .pure(),
        CommandSpec::new("templates.setFolder", "Template Folder Location", "Settings › Templates", set_templates_folder)
            .params(r#"{"folder": string (in the vault; "" for none)}"#)
            .example(r#"{"folder": "Templates"}"#)
            .pure(),
        CommandSpec::new("templates.setDateFormat", "Template Date Format", "Settings › Templates", set_date_format)
            .params(r#"{"format": string (YYYY MM DD dddd MMMM… ; [text] is kept as is)}"#)
            .example(r#"{"format": "DD/MM/YYYY"}"#)
            .pure(),
        CommandSpec::new("templates.setTimeFormat", "Template Time Format", "Settings › Templates", set_time_format)
            .params(r#"{"format": string (HH mm ss h A…)}"#)
            .example(r#"{"format": "HH:mm"}"#)
            .pure(),
    ]
}

/// The command's result, with whether the vault's options were saved.
fn done(s: &Session, mut v: Value) -> CmdResult {
    let report = s.options.save(&s.access, s.vault_root.as_deref());
    if let Some(o) = v.as_object_mut() {
        o.insert("settings".into(), report);
    }
    Ok(v)
}

/// A folder of the vault as a setting: `""` (the root) or a clean vault path.
fn folder(v: &Value) -> Result<String, CmdError> {
    let raw = p::req_str(v, "folder")?.trim().trim_matches('/');
    if raw.len() > MAX_SETTING {
        return Err(CmdError::Params(format!("`folder` is at most {MAX_SETTING} bytes")));
    }
    if raw.is_empty() {
        return Ok(String::new());
    }
    Ok(VaultPath::new(raw)?.as_str().to_string())
}

fn format(v: &Value) -> Result<String, CmdError> {
    let f = p::req_str(v, "format")?;
    if f.len() > MAX_SETTING {
        return Err(CmdError::Params(format!("`format` is at most {MAX_SETTING} bytes")));
    }
    Ok(f.to_string())
}

fn set_update_links(s: &mut Session, v: &Value) -> CmdResult {
    s.options.update_links = p::bool(v, "value").unwrap_or(!s.options.update_links);
    done(s, json!({"updateLinks": s.options.update_links}))
}

fn set_new_note_location(s: &mut Session, v: &Value) -> CmdResult {
    let location = match p::req_str(v, "location")? {
        "root" => NewNoteLocation::Root,
        "current" => NewNoteLocation::Current,
        "folder" => NewNoteLocation::Folder,
        _ => return Err(CmdError::Params("`location` is \"root\", \"current\" or \"folder\"".into())),
    };
    if v.get("folder").is_some() {
        s.options.new_note_folder = folder(v)?;
    }
    s.options.new_note_location = location;
    done(s, json!({"location": location.name(), "folder": s.options.new_note_folder}))
}

fn set_new_note_folder(s: &mut Session, v: &Value) -> CmdResult {
    s.options.new_note_folder = folder(v)?;
    s.options.new_note_location = NewNoteLocation::Folder;
    done(s, json!({"location": "folder", "folder": s.options.new_note_folder}))
}

fn set_attachment_folder(s: &mut Session, v: &Value) -> CmdResult {
    let raw = p::req_str(v, "folder")?.trim();
    let folder = if raw == "." || raw.starts_with("./") {
        let rest = raw.get(1..).unwrap_or("").trim_matches('/');
        if rest.is_empty() { "./".to_string() } else { format!("./{}", VaultPath::new(rest)?.as_str()) }
    } else {
        folder(v)?
    };
    s.options.attachment_folder = folder;
    done(s, json!({"folder": s.options.attachment_folder}))
}

fn set_templates_folder(s: &mut Session, v: &Value) -> CmdResult {
    s.options.templates_folder = folder(v)?;
    done(s, json!({"folder": s.options.templates_folder}))
}

fn set_date_format(s: &mut Session, v: &Value) -> CmdResult {
    s.options.date_format = format(v)?;
    done(s, json!({"format": s.options.date_format}))
}

fn set_time_format(s: &mut Session, v: &Value) -> CmdResult {
    s.options.time_format = format(v)?;
    done(s, json!({"format": s.options.time_format}))
}
