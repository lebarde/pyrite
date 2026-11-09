//! The vault's options that aren't looks ([`crate::options`]): files and links, templates.
//! Each is saved in the vault as it changes, like the appearance.

use pyrite_model::VaultPath;
use serde_json::{Value, json};

use crate::options::{FileSort, LinkFormat, MAX_INDENT_WIDTH, MAX_SETTING, NewNoteLocation};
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

crate::choice! {
    pub enum NewLinkFormat {
        Shortest = "shortest",
        Relative = "relative",
        Absolute = "absolute",
    }
}

params! {
    pub struct SetLinkFormat {
        /// How a new link names its note.
        format: NewLinkFormat,
    }
}

params! {
    pub struct Folding {
        /// A heading can hide its section.
        headings: Option<bool>,
        /// A list item can hide what is nested under it.
        lists: Option<bool>,
    }
}

params! {
    pub struct IndentWidth {
        /// Spaces in a level of indent.
        width: usize,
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
        CommandSpec::new(
            "files.setNewLinkFormat",
            "New Link Format",
            "Settings › Files and links",
            set_new_link_format,
        )
        .example(r#"{"format": "relative"}"#)
        .keeps_document(),
        CommandSpec::new("files.setUseWikilinks", "Use Wikilinks", "Settings › Files and links", |s, v: Toggle| {
            toggled(s, v, "useWikilinks", |o| &mut o.use_wikilinks)
        })
        .example(r#"{"value": true}"#)
        .keeps_document(),
        editor_toggle("editor.setSmartLists", "Smart Lists", |s, v| {
            toggled(s, v, "smartLists", |o| &mut o.smart_lists)
        }),
        editor_toggle("editor.setFocusNewTabs", "Always Focus New Tabs", |s, v| {
            toggled(s, v, "focusNewTabs", |o| &mut o.focus_new_tabs)
        }),
        editor_toggle("editor.setIndentGuides", "Show Indentation Guides", |s, v| {
            toggled(s, v, "indentGuides", |o| &mut o.indent_guides)
        }),
        editor_toggle("editor.setConvertHtml", "Convert Pasted HTML to Markdown", |s, v| {
            toggled(s, v, "convertHtml", |o| &mut o.convert_html)
        }),
        CommandSpec::new("editor.setFolding", "Folding of Headings and Lists", "Settings › Editor", set_folding)
            .note("what is folded of a kind turned off opens")
            .example(r#"{"lists": false}"#),
        editor_toggle("editor.setAutoPairBrackets", "Auto-pair Brackets", |s, v| {
            toggled(s, v, "autoPairBrackets", |o| &mut o.auto_pair_brackets)
        }),
        editor_toggle("editor.setAutoPairMarkdown", "Auto-pair Markdown Syntax", |s, v| {
            toggled(s, v, "autoPairMarkdown", |o| &mut o.auto_pair_markdown)
        }),
        editor_toggle("editor.setIndentTabs", "Indent Using Tabs", |s, v| {
            toggled(s, v, "indentTabs", |o| &mut o.indent_tabs)
        }),
        editor_toggle("editor.setReadableLength", "Readable Line Length", |s, v| {
            toggled(s, v, "readableLength", |o| &mut o.readable_length)
        }),
        editor_toggle("editor.setLineNumbers", "Show Line Numbers", |s, v| {
            toggled(s, v, "lineNumbers", |o| &mut o.line_numbers)
        }),
        CommandSpec::new("editor.setIndentWidth", "Indent Width", "Settings › Editor", set_indent_width)
            .example(r#"{"width": 4}"#)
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

/// One of the editor's on/off settings: it changes no note.
fn editor_toggle(
    id: &'static str,
    label: &'static str,
    run: impl Fn(&mut Session, Toggle) -> CmdResult + Send + Sync + 'static,
) -> CommandSpec {
    CommandSpec::new(id, label, "Settings › Editor", run).example(r#"{"value": true}"#).keeps_document()
}

/// Flip or set the option `field` picks, save, and answer with it under `name`.
fn toggled(s: &mut Session, v: Toggle, name: &str, field: fn(&mut crate::options::Options) -> &mut bool) -> CmdResult {
    let option = field(&mut s.options);
    *option = v.value.unwrap_or(!*option);
    let value = *option;
    done(s, json!({ name: value }))
}

fn set_new_link_format(s: &mut Session, v: SetLinkFormat) -> CmdResult {
    s.options.new_link_format = match v.format {
        NewLinkFormat::Shortest => LinkFormat::Shortest,
        NewLinkFormat::Relative => LinkFormat::Relative,
        NewLinkFormat::Absolute => LinkFormat::Absolute,
    };
    done(s, json!({"format": s.options.new_link_format.name()}))
}

/// Turning a kind of fold off opens what is folded of that kind.
fn set_folding(s: &mut Session, v: Folding) -> CmdResult {
    s.options.fold_headings = v.headings.unwrap_or(s.options.fold_headings);
    s.options.fold_lists = v.lists.unwrap_or(s.options.fold_lists);
    let (headings, lists) = (s.options.fold_headings, s.options.fold_lists);
    let keeps =
        |kind: pyrite_model::BlockKind| (kind.heading_level().is_some() && headings) || (kind.is_list_item() && lists);
    let closing: Vec<usize> = s
        .tab
        .doc
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| b.folded && b.kind != pyrite_model::BlockKind::Quote && !keeps(b.kind))
        .map(|(i, _)| i)
        .collect();
    for i in closing {
        let p = pyrite_model::Pos::new(i, 0);
        s.tab.doc.update_blocks(p, p, |b| b.folded = false)?;
    }
    done(s, json!({"headings": headings, "lists": lists}))
}

fn set_indent_width(s: &mut Session, v: IndentWidth) -> CmdResult {
    if !(1..=MAX_INDENT_WIDTH).contains(&v.width) {
        return Err(CmdError::Params(format!("`width` is 1 to {MAX_INDENT_WIDTH}")));
    }
    s.options.indent_width = v.width;
    done(s, json!({"width": v.width}))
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
