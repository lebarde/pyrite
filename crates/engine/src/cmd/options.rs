//! The vault's options that aren't looks ([`crate::options`]): files and links, templates.
//! Each is saved in the vault as it changes, like the appearance.

use pyrite_model::VaultPath;
use serde_json::{Value, json};

use crate::options::{FileSort, LinkFormat, MAX_COMMAND_ROWS, MAX_INDENT_WIDTH, MAX_SETTING, NewNoteLocation};
use crate::params::Toggle;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

params! {
    pub struct SortFiles {
        /// Folders come first, in name order: the dates sort the notes.
        order: FileSort,
    }
}

params! {
    pub struct NewLocation {
        location: NewNoteLocation,
        /// With "folder": the folder, in the vault ("" for its root).
        folder: Option<String>,
    }
}

params! {
    /// The location becomes "folder".
    pub struct Folder {
        /// In the vault; "" for its root. Without it: the vault's folders, to choose.
        folder: Option<String>,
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
        /// Where they go; with `subfolder`, `folder` is the subfolder's name (default: the
        /// one chosen before, else "attachments"); with `folder`, a folder of the vault
        /// (without it: the vault's folders, to choose).
        location: Option<crate::options::AttachmentLocation>,
        /// Without `location`: a vault folder, "" for its root, "./" or "./sub" under the open
        /// note's folder. Without either: the vault's folders, to choose.
        folder: Option<String>,
    }
}

params! {
    pub struct TemplatesFolder {
        /// In the vault; "" for none. Without it: the vault's folders, to choose.
        folder: Option<String>,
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

params! {
    pub struct SetLinkFormat {
        /// How a new link names its note.
        format: LinkFormat,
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
    pub struct CommandRows {
        /// How many commands are shown while typing.
        rows: usize,
    }
}

params! {
    pub struct IndentWidth {
        /// Spaces in a level of indent.
        width: usize,
    }
}

params! {
    pub struct KeptCursor {
        cursor: crate::options::KeptCursor,
    }
}

params! {
    pub struct DefaultMode {
        mode: crate::options::NewTabMode,
    }
}

params! {
    pub struct CorePluginSwitch {
        /// A core plugin's id (`daily-notes`); without it, the plugins to choose from.
        plugin: Option<String>,
        /// On or off; default: the other way.
        on: Option<bool>,
    }
}

#[allow(clippy::too_many_lines, reason = "a list: one entry per command")]
pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("editor.setDefaultMode", "Default View for New Tabs", "Settings › Editor", set_default_mode)
            .note("how a new tab shows its note: `editing` (the editing view the window has) or `reading`; each tab keeps its own view")
            .example(r#"{"mode": "reading"}"#)
            .keeps_document(),
        CommandSpec::new("plugins.setCorePlugin", "Core Plugin Switches", "Settings › Core plugins", set_core_plugin)
            .shows(crate::shows::Shows::Picks("plugin", crate::shows::List::Plugins))
            .note("a core plugin turned on or off, kept with the vault; off, its commands can't run and its panels' buttons are off; without `plugin`, answers `plugins` (ids), `labels` (names) and `on`")
            .example(r#"{"plugin": "slides", "on": false}"#)
            .keeps_document(),
        CommandSpec::new("files.setSort", "Sort Files", "Settings › Files and links", set_sort)
            .example(r#"{"order": "modifiedNew"}"#)
            .keeps_document(),
        CommandSpec::new(
            "files.setUpdateLinks",
            "Automatically Update Internal Links",
            "Settings › Files and links",
            set_update_links,
        )
        .note("on, renaming or moving a note rewrites the links to it; off (the default), they stay and Rename File and Move File answer them as `linksLeft`: the window asks, `vault.updateMovedLinks` rewrites them")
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
        .shows(crate::shows::Shows::Picks("folder", crate::shows::List::Folders))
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
        editor_toggle("link.setBacklinksInDocument", "Backlinks in Document", |s, v| {
            toggled(s, v, "backlinksInDocument", |o| &mut o.backlinks_in_document)
        }),
        CommandSpec::new("app.setSlowStartupAlert", "Slow Startup Alert", "Settings › General", |s, v| {
            toggled(s, v, "slowStartupAlert", |o| &mut o.slow_startup_alert)
        })
        .note("when starting took longer than 3 s (to the first frame), the status bar says how long")
        .example(r#"{"value": true}"#)
        .keeps_document(),
        CommandSpec::new("switcher.setExistingOnly", "Show Existing Only", "Settings › Quick Switcher", |s, v| {
            toggled(s, v, "existingOnly", |o| &mut o.switcher_existing_only)
        })
        .note("off (the default), the Quick Switcher also lists the names links give that no note has yet: picking one creates it")
        .example(r#"{"value": true}"#)
        .keeps_document(),
        CommandSpec::new("switcher.setShowAttachments", "Show Attachments", "Settings › Quick Switcher", |s, v| {
            toggled(s, v, "showAttachments", |o| &mut o.switcher_attachments)
        })
        .note("on (the default), the Quick Switcher lists the vault's pictures, PDFs, sound and video besides its notes, canvases and bases")
        .example(r#"{"value": false}"#)
        .keeps_document(),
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
        editor_toggle("editor.setWideTables", "Wide Tables", |s, v| {
            toggled(s, v, "wideTables", |o| &mut o.wide_tables)
        }),
        editor_toggle("editor.setLineNumbers", "Show Line Numbers", |s, v| {
            toggled(s, v, "lineNumbers", |o| &mut o.line_numbers)
        }),
        editor_toggle("editor.setRtl", "Right-to-left Text", |s, v| toggled(s, v, "rtl", |o| &mut o.rtl)),
        CommandSpec::new("editor.setKeptCursor", "Cursor Kept", "Settings › Editor", set_kept_cursor)
            .note("which of several cursors stays when the others go: `last` (the last placed, the default) or `first`")
            .example(r#"{"cursor": "first"}"#)
            .keeps_document(),
        editor_toggle("editor.setMoveAllCursors", "Caret Keys Move All Cursors", |s, v| {
            toggled(s, v, "moveAllCursors", |o| &mut o.move_all_cursors)
        })
        .note("on, an arrow, Home or End without Shift moves every cursor; off (the default), only the one kept stays, and moves"),
        CommandSpec::new("app.setCommandRows", "Commands Shown While Typing", "Settings › General", set_command_rows)
            .example(r#"{"rows": 6}"#)
            .keeps_document(),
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
        .shows(crate::shows::Shows::Picks("folder", crate::shows::List::Folders))
        .note("`root` (the vault's root), `current` (the open note's folder), `subfolder` (a subfolder of it, by its name) or `folder` (a folder of the vault); answers `location` and `folder`")
        .example(r#"{"location": "subfolder", "folder": "attachments"}"#)
        .keeps_document(),
        CommandSpec::new(
            "templates.setFolder",
            "Template Folder Location",
            "Settings › Templates",
            set_templates_folder,
        )
        .shows(crate::shows::Shows::Picks("folder", crate::shows::List::Folders))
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
    s.options.new_link_format = v.format;
    done(s, json!({"format": v.format}))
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

fn set_command_rows(s: &mut Session, v: CommandRows) -> CmdResult {
    if !(1..=MAX_COMMAND_ROWS).contains(&v.rows) {
        return Err(CmdError::Params(format!("`rows` is 1 to {MAX_COMMAND_ROWS}")));
    }
    s.options.command_rows = v.rows;
    done(s, json!({"rows": v.rows}))
}

fn set_indent_width(s: &mut Session, v: IndentWidth) -> CmdResult {
    if !(1..=MAX_INDENT_WIDTH).contains(&v.width) {
        return Err(CmdError::Params(format!("`width` is 1 to {MAX_INDENT_WIDTH}")));
    }
    s.options.indent_width = v.width;
    done(s, json!({"width": v.width}))
}

/// The command's result, with whether the vault's options were saved.
pub(crate) fn done(s: &Session, mut v: Value) -> CmdResult {
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    if let Some(o) = v.as_object_mut() {
        o.insert("settings".into(), report);
    }
    Ok(v)
}

/// A folder of the vault as a setting: `""` (the root) or a clean vault path.
pub(crate) fn folder(raw: &str) -> Result<String, CmdError> {
    let raw = raw.trim().trim_matches('/');
    if raw.len() > MAX_SETTING {
        return Err(CmdError::Params(format!("`folder` is at most {MAX_SETTING} bytes")));
    }
    if raw.is_empty() {
        return Ok(String::new());
    }
    Ok(VaultPath::new(raw)?.as_str().to_string())
}

pub(crate) fn format(f: &str) -> Result<String, CmdError> {
    if f.len() > MAX_SETTING {
        return Err(CmdError::Params(format!("`format` is at most {MAX_SETTING} bytes")));
    }
    Ok(f.to_string())
}

fn set_sort(s: &mut Session, v: SortFiles) -> CmdResult {
    s.options.file_sort = v.order;
    // The file explorer reads the tree again.
    s.files_version = s.files_version.wrapping_add(1);
    done(s, json!({"order": v.order}))
}

fn set_update_links(s: &mut Session, v: Toggle) -> CmdResult {
    s.options.update_links = v.value.unwrap_or(!s.options.update_links);
    done(s, json!({"updateLinks": s.options.update_links}))
}

fn set_new_note_location(s: &mut Session, v: NewLocation) -> CmdResult {
    let location = v.location;
    if let Some(f) = &v.folder {
        s.options.new_note_folder = folder(f)?;
    }
    s.options.new_note_location = location;
    done(s, json!({"location": location, "folder": s.options.new_note_folder}))
}

/// Without a folder, a setting of folders answers the vault's (the window lets the user
/// choose one: `Shows::Picks` with `List::Folders`).
fn folders(s: &mut Session) -> CmdResult {
    s.run("vault.folders", &json!({}))
}

fn set_new_note_folder(s: &mut Session, v: Folder) -> CmdResult {
    let Some(chosen) = v.folder.as_deref() else { return folders(s) };
    s.options.new_note_folder = folder(chosen)?;
    s.options.new_note_location = NewNoteLocation::Folder;
    done(s, json!({"location": "folder", "folder": s.options.new_note_folder}))
}

fn set_attachment_folder(s: &mut Session, v: AttachmentFolder) -> CmdResult {
    use crate::options::{ATTACHMENT_SUBFOLDER, AttachmentLocation};
    let under_note = |name: &str| -> Result<String, CmdError> {
        let name = name.trim().trim_matches('/');
        Ok(if name.is_empty() { "./".to_string() } else { format!("./{}", VaultPath::new(name)?.as_str()) })
    };
    let saved = match (v.location, v.folder.as_deref()) {
        (None, None) | (Some(AttachmentLocation::Folder), None) => return folders(s),
        (Some(AttachmentLocation::Root), _) => String::new(),
        (Some(AttachmentLocation::Current), _) => "./".to_string(),
        (Some(AttachmentLocation::Subfolder), name) => {
            let before = match s.options.attachment_location() {
                (AttachmentLocation::Subfolder, before) => before.to_string(),
                _ => ATTACHMENT_SUBFOLDER.to_string(),
            };
            let name = name.map(str::trim).filter(|n| !n.trim_matches('/').is_empty()).unwrap_or(&before);
            under_note(name)?
        }
        (Some(AttachmentLocation::Folder), Some(raw)) => folder(raw)?,
        (None, Some(raw)) => match raw.trim().strip_prefix('.') {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => under_note(rest)?,
            _ => folder(raw)?,
        },
    };
    if saved.len() > MAX_SETTING {
        return Err(CmdError::Params(format!("`folder` is at most {MAX_SETTING} bytes")));
    }
    s.options.attachment_folder = saved;
    let (location, name) = s.options.attachment_location();
    done(s, json!({"location": location.as_str(), "folder": name}))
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
    let Some(chosen) = v.folder.as_deref() else { return folders(s) };
    s.options.templates_folder = folder(chosen)?;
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

fn set_core_plugin(s: &mut Session, v: CorePluginSwitch) -> CmdResult {
    use crate::plugins::{all, by_id, is_on};
    let Some(id) = v.plugin else {
        let ids: Vec<&str> = all(s).map(|(id, ..)| id).collect();
        let labels: Vec<&str> = all(s).map(|(_, name, _)| name).collect();
        let on: Vec<bool> = all(s).map(|(id, ..)| is_on(s, id)).collect();
        return Ok(json!({"plugins": ids, "labels": labels, "on": on}));
    };
    if !all(s).any(|(known, ..)| known == id) {
        return Err(CmdError::Params(format!("no plugin `{}`", id.chars().take(60).collect::<String>())));
    }
    let id = id.as_str();
    let was_on = is_on(s, id);
    let on = v.on.unwrap_or(!was_on);
    // On at first, it is listed when off; off at first, when on.
    s.options.disabled_plugins.retain(|d| d != id);
    s.options.enabled_plugins.retain(|d| d != id);
    if is_on(s, id) != on {
        let list = if on { &mut s.options.enabled_plugins } else { &mut s.options.disabled_plugins };
        list.push(id.to_string());
        list.sort();
    }
    s.follow_plugins();
    // Turned on, it adds its ribbon button, as in Obsidian (the user may hide it again).
    if on
        && !was_on
        && by_id(id).is_some()
        && let Some(button) = crate::plugins::ribbon_button(id)
        && !s.appearance.ribbon_items.iter().any(|b| b == button)
    {
        s.run("appearance.setRibbon", &json!({"button": button}))?;
    }
    done(s, json!({"plugin": id, "on": on}))
}

fn set_kept_cursor(s: &mut Session, v: KeptCursor) -> CmdResult {
    s.options.kept_cursor = v.cursor;
    done(s, json!({"cursor": v.cursor.as_str()}))
}

fn set_default_mode(s: &mut Session, v: DefaultMode) -> CmdResult {
    s.options.new_tab_mode = v.mode;
    done(s, json!({"mode": v.mode.as_str()}))
}
