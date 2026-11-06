//! The vault's options that aren't looks ([`crate::options`]): files and links, templates.
//! Each is saved in the vault as it changes, like the appearance.

use pyrite_model::VaultPath;
use serde_json::{Value, json};

use crate::options::{FileSort, MAX_SETTING, NewNoteLocation};
use crate::params::Toggle;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

crate::choice! {
    pub enum SortOrder {
        NameAsc = "nameAsc",
        NameDesc = "nameDesc",
        ModifiedNew = "modifiedNew",
        ModifiedOld = "modifiedOld",
        CreatedNew = "createdNew",
        CreatedOld = "createdOld",
    }
}

params! {
    pub struct SortFiles {
        /// Folders come first, in name order: the dates sort the notes.
        order: SortOrder,
    }
}

crate::choice! {
    pub enum Location {
        Root = "root",
        /// the open note's folder
        Current = "current",
        /// the `folder` setting
        Folder = "folder",
    }
}

params! {
    pub struct NewLocation {
        location: Location,
        /// With "folder": the folder, in the vault ("" for its root).
        folder: Option<String>,
    }
}

params! {
    /// The location becomes "folder".
    pub struct Folder {
        /// In the vault; "" for its root.
        folder: String,
    }
}

params! {
    pub struct NoteName {
        /// The name, without `.md` ("" for "Untitled").
        name: String,
    }
}

params! {
    pub struct AttachmentFolder {
        /// A vault folder, "" for its root, "./" or "./sub" under the open note's folder.
        folder: String,
    }
}

params! {
    pub struct TemplatesFolder {
        /// In the vault; "" for none.
        folder: String,
    }
}

params! {
    pub struct DateFormat {
        /// YYYY MM DD dddd MMMM… ; `[text]` is kept as is.
        format: String,
    }
}

params! {
    pub struct TimeFormat {
        /// HH mm ss h A…
        format: String,
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("files.setSort", "Sort Files", "Settings › Files and links", set_sort)
            .example(r#"{"order": "modifiedNew"}"#)
            .keeps_document(),
        CommandSpec::new(
            "files.setUpdateLinks",
            "Automatically Update Internal Links",
            "Settings › Files and links",
            set_update_links,
        )
        .example(r#"{"value": true}"#)
        .keeps_document(),
        CommandSpec::new(
            "files.setNewNoteLocation",
            "Default Location for New Notes",
            "Settings › Files and links",
            set_new_note_location,
        )
        .example(r#"{"location": "current"}"#)
        .keeps_document(),
        CommandSpec::new(
            "files.setNewNoteFolder",
            "Folder for New Notes",
            "Settings › Files and links",
            set_new_note_folder,
        )
        .example(r#"{"folder": "Inbox"}"#)
        .keeps_document(),
        CommandSpec::new(
            "editor.setStrictLineBreaks",
            "Strict Line Breaks",
            "Settings › Editor",
            set_strict_line_breaks,
        )
        .note("Reading view and the exports join a paragraph's lines (two spaces at a line's end break it)")
        .example(r#"{"value": true}"#)
        .keeps_document(),
        CommandSpec::new("files.setNewNoteName", "Name of New Notes", "Settings › Files and links", set_new_note_name)
            .example(r#"{"name": "Note"}"#)
            .keeps_document(),
        CommandSpec::new(
            "files.setAttachmentFolder",
            "Default Location for New Attachments",
            "Settings › Files and links",
            set_attachment_folder,
        )
        .example(r#"{"folder": "attachments"}"#)
        .keeps_document(),
        CommandSpec::new(
            "templates.setFolder",
            "Template Folder Location",
            "Settings › Templates",
            set_templates_folder,
        )
        .example(r#"{"folder": "Templates"}"#)
        .keeps_document(),
        CommandSpec::new("templates.setDateFormat", "Template Date Format", "Settings › Templates", set_date_format)
            .example(r#"{"format": "DD/MM/YYYY"}"#)
            .keeps_document(),
        CommandSpec::new("templates.setTimeFormat", "Template Time Format", "Settings › Templates", set_time_format)
            .example(r#"{"format": "HH:mm"}"#)
            .keeps_document(),
    ]
}

/// The command's result, with whether the vault's options were saved.
fn done(s: &Session, mut v: Value) -> CmdResult {
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    if let Some(o) = v.as_object_mut() {
        o.insert("settings".into(), report);
    }
    Ok(v)
}

/// A folder of the vault as a setting: `""` (the root) or a clean vault path.
fn folder(raw: &str) -> Result<String, CmdError> {
    let raw = raw.trim().trim_matches('/');
    if raw.len() > MAX_SETTING {
        return Err(CmdError::Params(format!("`folder` is at most {MAX_SETTING} bytes")));
    }
    if raw.is_empty() {
        return Ok(String::new());
    }
    Ok(VaultPath::new(raw)?.as_str().to_string())
}

fn format(f: &str) -> Result<String, CmdError> {
    if f.len() > MAX_SETTING {
        return Err(CmdError::Params(format!("`format` is at most {MAX_SETTING} bytes")));
    }
    Ok(f.to_string())
}

fn set_sort(s: &mut Session, v: SortFiles) -> CmdResult {
    s.options.file_sort = match v.order {
        SortOrder::NameAsc => FileSort::NameAsc,
        SortOrder::NameDesc => FileSort::NameDesc,
        SortOrder::ModifiedNew => FileSort::ModifiedNew,
        SortOrder::ModifiedOld => FileSort::ModifiedOld,
        SortOrder::CreatedNew => FileSort::CreatedNew,
        SortOrder::CreatedOld => FileSort::CreatedOld,
    };
    // The file explorer reads the tree again.
    s.files_version = s.files_version.wrapping_add(1);
    done(s, json!({"order": s.options.file_sort.name()}))
}

fn set_update_links(s: &mut Session, v: Toggle) -> CmdResult {
    s.options.update_links = v.value.unwrap_or(!s.options.update_links);
    done(s, json!({"updateLinks": s.options.update_links}))
}

fn set_new_note_location(s: &mut Session, v: NewLocation) -> CmdResult {
    let location = match v.location {
        Location::Root => NewNoteLocation::Root,
        Location::Current => NewNoteLocation::Current,
        Location::Folder => NewNoteLocation::Folder,
    };
    if let Some(f) = &v.folder {
        s.options.new_note_folder = folder(f)?;
    }
    s.options.new_note_location = location;
    done(s, json!({"location": location.name(), "folder": s.options.new_note_folder}))
}

fn set_new_note_folder(s: &mut Session, v: Folder) -> CmdResult {
    s.options.new_note_folder = folder(&v.folder)?;
    s.options.new_note_location = NewNoteLocation::Folder;
    done(s, json!({"location": "folder", "folder": s.options.new_note_folder}))
}

fn set_attachment_folder(s: &mut Session, v: AttachmentFolder) -> CmdResult {
    let raw = v.folder.trim();
    let folder = if raw == "." || raw.starts_with("./") {
        let rest = raw.get(1..).unwrap_or("").trim_matches('/');
        if rest.is_empty() { "./".to_string() } else { format!("./{}", VaultPath::new(rest)?.as_str()) }
    } else {
        folder(raw)?
    };
    s.options.attachment_folder = folder;
    done(s, json!({"folder": s.options.attachment_folder}))
}

fn set_strict_line_breaks(s: &mut Session, v: Toggle) -> CmdResult {
    s.options.strict_line_breaks = v.value.unwrap_or(!s.options.strict_line_breaks);
    done(s, json!({"strictLineBreaks": s.options.strict_line_breaks}))
}

fn set_new_note_name(s: &mut Session, v: NoteName) -> CmdResult {
    let name = v.name.trim();
    let name = name.strip_suffix(".md").unwrap_or(name).trim();
    if name.len() > MAX_SETTING {
        return Err(CmdError::Params(format!("`name` is at most {MAX_SETTING} bytes")));
    }
    if let Some(c) = pyrite_model::forbidden_name_char(name) {
        return Err(CmdError::Params(format!("a note's name can't contain {c}")));
    }
    if name.starts_with('.') {
        return Err(CmdError::Params("a note's name can't start with a dot (the file would be hidden)".into()));
    }
    s.options.new_note_name = if name.is_empty() { crate::options::DEFAULT_NOTE_NAME.into() } else { name.into() };
    done(s, json!({"name": s.options.new_note_name}))
}

fn set_templates_folder(s: &mut Session, v: TemplatesFolder) -> CmdResult {
    s.options.templates_folder = folder(&v.folder)?;
    done(s, json!({"folder": s.options.templates_folder}))
}

fn set_date_format(s: &mut Session, v: DateFormat) -> CmdResult {
    s.options.date_format = format(&v.format)?;
    done(s, json!({"format": s.options.date_format}))
}

fn set_time_format(s: &mut Session, v: TimeFormat) -> CmdResult {
    s.options.time_format = format(&v.format)?;
    done(s, json!({"format": s.options.time_format}))
}
