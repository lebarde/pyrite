//! The settings, described as data: sections of settings, each with its current value and the
//! command (and parameters) that changes it. The window's settings dialog is drawn from this
//! description, so every setting it shows is a command an agent can run too; programmatic
//! calls never open a dialog.

use crate::shows::Shows;
use serde_json::{Value, json};

use crate::appearance::{FONT_SIZES, FontRole, Sheet};
use crate::options::AttachmentLocation;
use crate::params::NoParams;
use crate::{CmdResult, CommandSpec, Session};
use pyrite_style::Scheme;

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("workspace.openSettings", "Open Settings", "View › Settings", open_settings)
            .shows(Shows::Settings)
            .key("Mod+,")
            .keeps_document(),
        CommandSpec::new("workspace.searchSettings", "Search the Settings", "View › Settings", search_settings)
            .shows(Shows::SettingsSearch)
            .note("answers the settings whose name or description holds `query` (case and accents aside), each with its section; the window opens the settings on their search field")
            .example(r#"{"query": "font"}"#)
            .keeps_document(),
    ]
}

/// A choice between values, each option with the parameters that select it.
fn choice(
    id: &str,
    label: &str,
    doc: &str,
    value: &str,
    command: &str,
    options: Vec<(String, String, Value)>,
) -> Value {
    let options: Vec<Value> =
        options.into_iter().map(|(v, l, params)| json!({"value": v, "label": l, "params": params})).collect();
    json!({"id": id, "label": label, "doc": doc, "kind": "choice", "value": value, "command": command, "options": options})
}

/// Every setting, by section. `kind` says how a window shows it:
/// - `toggle`: `value` is a bool, set with `{param: bool}`;
/// - `choice`: `value` is one option's `value`, set with that option's `params`;
/// - `number`: `value` (or null: the theme's own) from `min` to `max` (in `unit`, if any),
///   set with `{param: n}`, reset with `{}` when `reset`;
/// - `text`: `value` is a string, set with `{param: string}` (`placeholder`: what an empty one
///   means);
/// - `color`: `value` is `#rrggbb` (or null: the theme's own), set with `{param: colour}`, reset
///   with `{}`;
/// - `actions`: no value, a button for each of `actions` (`label`, `command`, `enabled`; `confirm`:
///   what the button says after a first click, which only arms it: a second one runs it);
/// - `connectors`, `models`: the assistant's ([`crate::chat`]), as `connectors` and `models` list
///   them, changed with the `chat.*` commands;
/// - `embeddings`: the models that read the notes for the map ([`crate::embeddings`]), as
///   `embeddings.list` lists them, changed with the `embeddings.*` commands;
/// - `hotkeys`: no value: the list of [`Session::hotkeys`], changed with `hotkeys.set`.
///
/// `fills`, when there: what the places of `doc` hold (`{model}`), names that aren't translated.
/// `params`, when there: more parameters of its command. `literal`: `label` is a name of the
/// user's, not a text to translate.
#[allow(clippy::too_many_lines, reason = "a table: one row per case")]
pub fn describe(s: &Session) -> Value {
    let a = &s.appearance;
    let mode = match a.mode {
        pyrite_render::Mode::Source => "source",
        pyrite_render::Mode::LivePreview => "livePreview",
        pyrite_render::Mode::Reading => "reading",
    };
    let views = [("livePreview", "Live Preview"), ("source", "Source mode"), ("reading", "Reading view")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"mode": v})))
        .collect();
    let displays = [("visible", "Visible"), ("hidden", "Hidden"), ("source", "Source")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"mode": v})))
        .collect();
    let schemes = [("light", "Light"), ("dark", "Dark"), ("system", "Adapt to system")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"scheme": v})))
        .collect();
    let (light_theme, light_themes) = theme_choice(a.themes.light.as_ref(), Scheme::Light);
    let (dark_theme, dark_themes) = theme_choice(a.themes.dark.as_ref(), Scheme::Dark);
    // A role's families, in the order tried; those it can add: the bundled ones, then the
    // system's. None listed: the theme's own.
    let fonts = |(id, label, doc): (&str, &str, &str), role: FontRole| -> Value {
        let value = a.settings.fonts(role);
        let listed = |f: &str| value.iter().any(|v| v.eq_ignore_ascii_case(f));
        let bundled = crate::system_fonts::BUNDLED.iter().copied();
        let system = crate::system_fonts::families().iter().map(|f| f.name.as_str());
        let choices: Vec<&str> = bundled.chain(system).filter(|f| !listed(f)).collect();
        json!({
            "id": id, "label": label, "doc": doc, "kind": "fonts", "value": value, "choices": choices,
            "none": "Theme default", "command": "appearance.setFont", "params": {"role": role.name()},
            "param": "families",
        })
    };
    let o = &s.options;
    let locations = [
        ("root", "Vault folder"),
        ("current", "Same folder as current file"),
        ("folder", "In the folder specified below"),
    ]
    .into_iter()
    .map(|(v, l)| (v.to_string(), l.to_string(), json!({"location": v})))
    .collect();
    let graph_layouts = [("links", "By links"), ("subjects", "By subject")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"layout": v})))
        .collect();
    let link_formats = [
        ("shortest", "Shortest path when possible"),
        ("relative", "Relative path from the note"),
        ("absolute", "Absolute path in the vault"),
    ]
    .into_iter()
    .map(|(v, l)| (v.to_string(), l.to_string(), json!({"format": v})))
    .collect();
    // The system's trash, where Pyrite can reach it.
    let deleted_places = [
        ("system", "Move to system trash"),
        ("vault", "Move to the vault's .trash folder"),
        ("permanent", "Delete for good"),
    ]
    .into_iter()
    .filter(|(v, _)| *v != "system" || crate::system_trash::supported())
    .map(|(v, l)| (v.to_string(), l.to_string(), json!({"location": v})))
    .collect();
    let canvas_places = [
        ("root", "Vault folder"),
        ("current", "Same folder as current file"),
        ("folder", "In the folder specified below"),
    ]
    .into_iter()
    .map(|(v, l)| (v.to_string(), l.to_string(), json!({"location": v})))
    .collect();
    let wheels = [("zoom", "Zoom"), ("pan", "Scroll")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"wheel": v})))
        .collect();
    // One switch per place a hovered link shows its preview: Mod needed there or not.
    let preview_rows: Vec<Value> = crate::cmd::preview::SOURCES
        .iter()
        .map(|(id, name)| json!({"id": format!("previewMod-{id}"), "label": name, "doc": "Hovering a link here shows its preview only while Ctrl (⌘ on a Mac) is held", "kind": "toggle", "value": crate::cmd::preview::needs_mod(s, id), "command": "link.setPreviewModifier", "param": "value", "params": {"source": id}}))
        .collect();
    let merge_places = [("end", "End of the note"), ("start", "Start of the note")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"mergeAt": v})))
        .collect();
    let extract_leaves = [("link", "Link to the new note"), ("embed", "Embed the new note"), ("none", "None")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"afterExtract": v})))
        .collect();
    let config_folder = s.config_folder.clone().unwrap_or_default();
    let remote_choices = [("ask", "Ask first"), ("always", "Always"), ("never", "Never")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"value": v})))
        .collect();
    let startup_files = [
        ("last", "Last opened files"),
        ("new", "New note"),
        ("file", "Specific file"),
        ("daily", "Today's daily note"),
    ]
    .into_iter()
    .map(|(v, l)| (v.to_string(), l.to_string(), json!({"open": v})))
    .collect();
    let (attachment_location, attachment_name) = o.attachment_location();
    let attachment_locations = [
        ("root", "Vault folder"),
        ("current", "Same folder as current file"),
        ("subfolder", "In subfolder under current folder"),
        ("folder", "In the folder specified below"),
    ]
    .into_iter()
    .map(|(v, l)| (v.to_string(), l.to_string(), json!({"location": v})))
    .collect();
    let attachment_deletions = [("ask", "Ask every time"), ("always", "Always"), ("never", "Never")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"value": v})))
        .collect();
    let kept_cursors = [("last", "The last placed"), ("first", "The first placed")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"cursor": v})))
        .collect();
    let tab_modes = [("editing", "Editing view"), ("reading", "Reading view")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"mode": v})))
        .collect();
    let frames = [("pyrite", "Pyrite's title bar"), ("native", "The system's frame")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"style": v})))
        .collect();
    let bar_places = [("top", "Above the note"), ("bottom", "Under the note"), ("hidden", "Hidden")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"position": v})))
        .collect();
    let keymaps = [("default", "The editor's own keys"), ("vim", "Vim")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"keymap": v})))
        .collect();
    let text = |id: &str, label: &str, doc: &str, value: &str, command: &str, param: &str, placeholder: &str| json!({"id": id, "label": label, "doc": doc, "kind": "text", "value": value, "command": command, "param": param, "placeholder": placeholder});
    let mut languages = vec![("auto".to_string(), "Automatic (system)".to_string(), json!({"language": "auto"}))];
    languages.extend(
        pyrite_i18n::Lang::ALL
            .iter()
            .map(|l| (l.code().to_string(), l.name().to_string(), json!({"language": l.code()}))),
    );
    let mut description = json!({"sections": [
        {"id": "general", "label": "General", "settings": [
            choice("language", "Language", "The language of the menus, settings and messages. Automatic: the system's", &s.language_choice, "app.setLanguage", languages),
            {"id": "hints", "label": "Show shortcut hints", "doc": "The status bar shows the keys useful where you are: Pyrite teaches itself as you use it", "kind": "toggle", "value": a.hints, "command": "appearance.toggleHints", "param": "value"},
            {"id": "commandRows", "label": "Commands shown while typing", "doc": "How many commands the palette lists for what is typed, and the chat after a /", "kind": "number", "value": o.command_rows, "min": 1, "max": crate::options::MAX_COMMAND_ROWS, "command": "app.setCommandRows", "param": "rows"},
            {"id": "restoreTabs", "label": "Reopen tabs at startup", "doc": "Opening the vault brings back the notes and graphs that were open in tabs", "kind": "toggle", "value": o.restore_tabs, "command": "workspace.setRestoreTabs", "param": "value"},
            choice("defaultFileType", "Default file to open", "What the vault opens on, after the tabs that come back", o.startup().as_str(), "files.setDefaultFile", startup_files),
            text("defaultFile", "File to open", "Used when the choice above is a specific file", &o.default_file, "files.setDefaultFile", "path", "Home.md"),
            {"id": "slowStartupAlert", "label": "Slow startup alert", "doc": "When starting takes longer than 3 seconds, the status bar says how long", "kind": "toggle", "value": o.slow_startup_alert, "command": "app.setSlowStartupAlert", "param": "value"},
        ]},
        {"id": "editor", "label": "Editor", "settings": [
            choice("newTabMode", "Default view for new tabs", "How a new tab shows its note; each tab keeps its own view", o.new_tab_mode.as_str(), "editor.setDefaultMode", tab_modes),
            choice("view", "Default view", "How notes show when they open: Live Preview hides the Markdown syntax except where the caret is", mode, "workspace.setViewMode", views),
            {"id": "strictLineBreaks", "label": "Strict line breaks", "doc": "Off: each line break shows, as typed. On: Reading view and the exports join a paragraph's lines, as Markdown does: a blank line starts a paragraph, two spaces at a line's end break it", "kind": "toggle", "value": o.strict_line_breaks, "command": "editor.setStrictLineBreaks", "param": "value"},
            choice("formatBar", "Formatting bar", "The bar of Markdown buttons, in the note's frame", crate::cmd::appearance::format_bar_place(a), "appearance.setFormatBar", bar_places),
            choice("propertiesDisplay", "Properties in document", "How properties show on top of notes: with their fields, as YAML, or only in the side panel", o.properties_display.as_str(), "props.setDisplay", displays),
            {"id": "indentGuides", "label": "Show indentation guides", "doc": "Vertical lines mark the levels of indented lines", "kind": "toggle", "value": o.indent_guides, "command": "editor.setIndentGuides", "param": "value"},
            {"id": "backlinksInDocument", "label": "Backlinks in document", "doc": "The notes that link to a note are listed at its foot, under its text", "kind": "toggle", "value": o.backlinks_in_document, "command": "link.setBacklinksInDocument", "param": "value"},
            {"id": "foldHeadings", "label": "Fold headings", "doc": "A heading can hide the section under it", "kind": "toggle", "value": o.fold_headings, "command": "editor.setFolding", "param": "headings"},
            {"id": "foldLists", "label": "Fold lists", "doc": "A list item can hide the items nested under it", "kind": "toggle", "value": o.fold_lists, "command": "editor.setFolding", "param": "lists"},
            {"id": "convertHtml", "label": "Convert pasted HTML to Markdown", "doc": "Rich text pasted from the web or an office suite becomes Markdown", "kind": "toggle", "value": o.convert_html, "command": "editor.setConvertHtml", "param": "value"},
            {"id": "smartLists", "label": "Smart lists", "doc": "Enter continues a list and ends it on an empty item; numbered lists keep counting", "kind": "toggle", "value": o.smart_lists, "command": "editor.setSmartLists", "param": "value"},
            {"id": "focusNewTabs", "label": "Always focus new tabs", "doc": "A link opened in a new tab shows at once; off, the tab waits behind", "kind": "toggle", "value": o.focus_new_tabs, "command": "editor.setFocusNewTabs", "param": "value"},
            {"id": "autoPairBrackets", "label": "Auto-pair brackets", "doc": "Typing an opening bracket or quote writes its closing one", "kind": "toggle", "value": o.auto_pair_brackets, "command": "editor.setAutoPairBrackets", "param": "value"},
            {"id": "autoPairMarkdown", "label": "Auto-pair Markdown syntax", "doc": "Typing * _ ` ~ or = over a selection wraps it; ** and ` close themselves", "kind": "toggle", "value": o.auto_pair_markdown, "command": "editor.setAutoPairMarkdown", "param": "value"},
            {"id": "indentTabs", "label": "Indent using tabs", "doc": "Tab writes a tab character; off, it writes spaces", "kind": "toggle", "value": o.indent_tabs, "command": "editor.setIndentTabs", "param": "value"},
            choice("keptCursor", "Cursor kept", "Of several cursors, the one that stays when the others go: after an arrow, Escape or a command for one place", o.kept_cursor.as_str(), "editor.setKeptCursor", kept_cursors),
            {"id": "moveAllCursors", "label": "Caret keys move all cursors", "doc": "An arrow, Home or End without Shift moves every cursor; off, the others go and the one kept moves", "kind": "toggle", "value": o.move_all_cursors, "command": "editor.setMoveAllCursors", "param": "value"},
            {"id": "indentWidth", "label": "Indent width", "doc": "The number of spaces in a level of indent", "kind": "number", "value": o.indent_width, "min": 1, "max": crate::options::MAX_INDENT_WIDTH, "command": "editor.setIndentWidth", "param": "width"},
            {"id": "readableLength", "label": "Readable line length", "doc": "Notes keep a comfortable width instead of filling the pane", "kind": "toggle", "value": o.readable_length, "command": "editor.setReadableLength", "param": "value"},
            {"id": "wideTables", "label": "Wide tables", "doc": "A table wider than the readable line takes the room it needs, up to the pane's width", "kind": "toggle", "value": o.wide_tables, "command": "editor.setWideTables", "param": "value"},
            {"id": "lineNumbers", "label": "Show line numbers", "doc": "The editing views number the note's lines in a margin", "kind": "toggle", "value": o.line_numbers, "command": "editor.setLineNumbers", "param": "value"},
            {"id": "rtl", "label": "Right-to-left", "doc": "A note's properties go from the right. A line goes the way of its first letter (Arabic and Hebrew from the right), a line without one the way of the line before", "kind": "toggle", "value": o.rtl, "command": "editor.setRtl", "param": "value"},
            choice("keymap", "Keymap", "Vim: in normal mode the keys are commands (dw deletes a word), i types text, Escape comes back; the mode shows in the status bar", o.keymap.as_str(), "editor.setKeymap", keymaps),
        ]},
        {"id": "spell", "label": "Spell check", "settings": spell_settings(s)},
        {"id": "fullscreen", "label": "Full screen", "settings": [
            {"id": "focusDim", "label": "Focus Mode: dim other paragraphs", "doc": "Only the paragraph being written stays bright", "kind": "toggle", "value": o.focus_dim, "command": "focus.setDimParagraphs", "param": "value"},
            {"id": "focusDelete", "label": "Focus Mode: allow deleting", "doc": "Off: Backspace, Delete, Cut and Undo do nothing, to keep writing forward", "kind": "toggle", "value": o.focus_allow_delete, "command": "focus.setAllowDelete", "param": "value"},
            {"id": "focusTypewriter", "label": "Focus Mode: keep the line centred", "doc": "The line being written stays in the middle of the screen (typewriter scrolling)", "kind": "toggle", "value": o.focus_typewriter, "command": "focus.setTypewriter", "param": "value"},
        ]},
        {"id": "files", "label": "Files and links", "settings": [
            choice("newNoteLocation", "Default location for new notes", "Where New Note and links to missing notes create notes", o.new_note_location.as_str(), "files.setNewNoteLocation", locations),
            text("newNoteFolder", "Folder to create new notes in", "Used when the location above is a folder", &o.new_note_folder, "files.setNewNoteFolder", "folder", "Vault folder"),
            text("newNoteName", "Name of new notes", "New Note names its file so (then adds 1, 2… when taken)", &o.new_note_name(), "files.setNewNoteName", "name", "Untitled"),
            choice("attachmentLocation", "Default location for new attachments", "Where dropped, pasted or recorded files go", attachment_location.as_str(), "files.setAttachmentFolder", attachment_locations),
            choice("newLinkFormat", "New link format", "How a link written for you names its note", o.new_link_format.as_str(), "files.setNewLinkFormat", link_formats),
            {"id": "useWikilinks", "label": "Use [[Wikilinks]]", "doc": "Off: new links are written as Markdown links, which other tools read", "kind": "toggle", "value": o.use_wikilinks, "command": "files.setUseWikilinks", "param": "value"},
            choice("remotePictures", "Pictures from the internet", "Loading a picture from the internet tells its server your address and when you read the note. Ask first: a banner at the top of the note offers to show them", o.remote_pictures.as_str(), "embed.setRemotePictures", remote_choices),
            {"id": "uriCallbacks", "label": "Allow callbacks from pyrite:// links", "doc": "A link may name an address for Pyrite to open when it is done (x-success, x-error)", "kind": "toggle", "value": o.uri_callbacks, "command": "uri.setCallbacks", "param": "value"},
            {"id": "updateLinks", "label": "Automatically update internal links", "doc": "Renaming or moving a note rewrites the links to it; off, Pyrite asks each time", "kind": "toggle", "value": o.update_links, "command": "files.setUpdateLinks", "param": "value"},
            {"id": "confirmDelete", "label": "Confirm file deletion", "doc": "Deleting a file asks first", "kind": "toggle", "value": o.confirm_delete, "command": "files.setConfirmDelete", "param": "value"},
            choice("deleteAttachments", "Delete attachments with the note", "The pictures and files a deleted note embeds, unless another note names them", o.delete_attachments.as_str(), "files.setDeleteAttachments", attachment_deletions),
            choice("deletedLocation", "Deleted files", "Where a deleted file goes", crate::system_trash::reachable(o.deleted_location).as_str(), "files.setDeletedLocation", deleted_places),
            {"id": "autoReveal", "label": "Auto-reveal current file", "doc": "The file explorer opens the folders of the note you open and scrolls to it", "kind": "toggle", "value": o.auto_reveal, "command": "files.setAutoReveal", "param": "value"},
            {"id": "showAllTypes", "label": "Show all file types", "doc": "The file explorer lists every file; off, only notes, canvases, pictures and media", "kind": "toggle", "value": o.show_all_types, "command": "files.setShowAllTypes", "param": "value"},
            {"id": "excluded", "label": "Excluded files", "doc": "Kept out of search, the graph and unlinked mentions, listed last in suggestions. One a line: the start of a path (Archive/), or /a regular expression/", "kind": "lines", "value": o.excluded, "command": "files.setExcluded", "param": "paths"},
            text("configFolder", "Override config folder", "This device reads the vault's settings from this folder (its name starts with a dot) instead of .pyrite; empty: .pyrite", &config_folder, "files.setConfigFolder", "folder", ".pyrite"),
            {"id": "rebuildCache", "label": "Rebuild vault cache", "kind": "actions", "doc": "Read every note again from its file: links, tags, headings", "actions": [{"label": "Rebuild", "command": "vault.rebuildCache", "enabled": s.vault_root.is_some()}]},
        ]},
        {"id": "templates", "label": "Templates", "settings": [
            text("templatesFolder", "Template folder location", "Insert Template offers the notes of this folder", &o.templates_folder, "templates.setFolder", "folder", "Templates"),
            text("dateFormat", "Date format", "{{date}} in a template: YYYY year, MM month, DD day, dddd weekday, MMMM month name", &o.date_format, "templates.setDateFormat", "format", "YYYY-MM-DD"),
            text("timeFormat", "Time format", "{{time}} in a template: HH hours, mm minutes, ss seconds", &o.time_format, "templates.setTimeFormat", "format", "HH:mm"),
        ]},
        {"id": "dailyNotes", "label": "Daily notes", "settings": [
            text("dailyFormat", "Date format", "The daily note's name: YYYY year, MM month, DD day; a / makes folders (YYYY/MM/YYYY-MM-DD)", &o.daily_format, "tools.setDailyNote", "format", crate::options::DAILY_FORMAT),
            text("dailyFolder", "New file location", "The folder they go in; empty: the vault's root", &o.daily_folder, "tools.setDailyNote", "folder", "Journal"),
            text("dailyTemplate", "Template file location", "The note a new one starts from; empty: none", &o.daily_template, "tools.setDailyNote", "template", "Templates/Daily"),
        ]},
        {"id": "uniqueNotes", "label": "Unique note creator", "settings": [
            text("uniqueFormat", "Unique prefix format", "A unique note's name: YYYYMMDDHHmm to the minute, add ss for the second", &o.unique_format, "tools.setUniqueNote", "format", crate::options::UNIQUE_FORMAT),
            text("uniqueFolder", "New file location", "The folder they go in; empty: the vault's root", &o.unique_folder, "tools.setUniqueNote", "folder", "Inbox"),
            text("uniqueTemplate", "Template file location", "The note a new one starts from; empty: none", &o.unique_template, "tools.setUniqueNote", "template", "Templates/Unique"),
        ]},
        {"id": "switcher", "label": "Quick switcher", "settings": [
            {"id": "existingOnly", "label": "Show existing only", "doc": "Only the vault's files: not the names links give that no note has yet", "kind": "toggle", "value": o.switcher_existing_only, "command": "switcher.setExistingOnly", "param": "value"},
            {"id": "showAttachments", "label": "Show attachments", "doc": "Pictures, PDFs, sound and video besides the notes, canvases and bases", "kind": "toggle", "value": o.switcher_attachments, "command": "switcher.setShowAttachments", "param": "value"},
        ]},
        {"id": "canvas", "label": "Canvas", "settings": [
            choice("canvasLocation", "Default location for new canvas files", "Where Create new canvas puts it", o.canvas_location.as_str(), "canvas.setOptions", canvas_places),
            choice("canvasWheel", "Default wheel behavior", "What the mouse wheel does over a canvas; Ctrl with it does the other", o.canvas_wheel.as_str(), "canvas.setOptions", wheels),
            {"id": "snapGrid", "label": "Snap to grid", "doc": "A card moved or resized lines up with the grid", "kind": "toggle", "value": o.canvas_snap_grid, "command": "canvas.setSnap", "param": "grid"},
            {"id": "snapObjects", "label": "Snap to objects", "doc": "A card moved or resized lines up with the other cards' edges and centres", "kind": "toggle", "value": o.canvas_snap_objects, "command": "canvas.setSnap", "param": "objects"},
        ]},
        {"id": "pagePreview", "label": "Page preview", "settings": preview_rows},
        {"id": "composer", "label": "Note composer", "settings": [
            choice("mergeAt", "Text position when merging", "Where a merged note's text goes in the note it merges into", o.merge_at.as_str(), "composer.setOptions", merge_places),
            text("composerTemplate", "Template file location", "The note merged or extracted text is poured into: {{content}} the text, {{fromTitle}} and {{newTitle}} the notes' names, {{date}}", &o.composer_template, "composer.setOptions", "template", "Templates/Composed"),
            {"id": "confirmMerge", "label": "Confirm file merge", "doc": "Ask before a note merges into another", "kind": "toggle", "value": o.confirm_merge, "command": "composer.setOptions", "param": "confirmMerge"},
            choice("afterExtract", "Text after extraction", "What takes the place of the text extracted to a new note", o.extract_leaves.as_str(), "composer.setOptions", extract_leaves),
            {"id": "splitLevel", "label": "Heading level to split at", "doc": "Split Note by Headings makes a note of each heading of this level", "kind": "number", "value": o.split_level, "min": 1, "max": 6, "command": "composer.setOptions", "param": "splitLevel"},
        ]},
        {"id": "recovery", "label": "File recovery", "settings": [
            {"id": "snapshotMinutes", "label": "Snapshot interval", "doc": "Minutes between two snapshots of a note as it is saved (0: at every save); Open Local History lists them", "kind": "number", "value": o.snapshot_minutes, "min": 0, "max": crate::options::MAX_SNAPSHOT_MINUTES, "unit": "min", "command": "recovery.setInterval", "param": "minutes"},
            {"id": "snapshotDays", "label": "History length", "doc": "Days a snapshot is kept", "kind": "number", "value": o.snapshot_days, "min": 1, "max": crate::options::MAX_SNAPSHOT_DAYS, "unit": "days", "command": "recovery.setKeepDays", "param": "days"},
            {"id": "snapshots", "label": "Snapshots", "kind": "actions", "doc": "The open note's snapshots, to see or put back", "actions": [{"label": "View", "command": "recovery.list", "enabled": s.snapshots.is_some() && s.tab.path.is_some()}]},
            {"id": "clearHistory", "label": "Clear history", "kind": "actions", "doc": "Delete the snapshots of every note of the vault", "actions": [{"label": "Clear", "command": "recovery.clear", "confirm": "Click again to clear", "enabled": s.snapshots.is_some()}]},
        ]},
        {"id": "graph", "label": "Graph", "settings": [
            {"id": "localGraphDepth", "label": "Local graph depth", "doc": "How many links away from the open note the graph button reaches", "kind": "number", "value": o.local_graph_depth, "min": 1, "max": crate::graph_view::MAX_DEPTH, "command": "graph.setLocalDepth", "param": "depth"},
            choice("graphLayout", "Layout", "By their links, or by what they say: a map of the vault's subjects, worked out on this device", o.graph.layout.as_str(), "graph.setLayout", graph_layouts),
        ]},
        {"id": "appearance", "label": "Appearance", "settings": [
            choice("scheme", "Base color scheme", "Light, dark, or as the system is", a.scheme_mode.as_str(), "appearance.setScheme", schemes),
            choice("lightTheme", "Light theme", "The theme of the light scheme", &light_theme, "appearance.setTheme", light_themes),
            choice("darkTheme", "Dark theme", "The theme of the dark scheme", &dark_theme, "appearance.setTheme", dark_themes),
            choice("frame", "Window frame style", "The desktop window's frame: Pyrite's title bar holds the tabs; the system's frame adds its own above them", if a.native_frame { "native" } else { "pyrite" }, "appearance.setFrame", frames),
            {"id": "appIcon", "label": "Custom app icon", "kind": "actions",
             "doc": "The window's icon: Pyrite's, or a picture of the vault",
             "actions": [
                {"label": "Choose a Picture", "command": "appearance.setAppIcon", "enabled": s.vault_root.is_some()},
                {"label": "Pyrite's Icon", "command": "appearance.setAppIcon", "params": {"path": ""}, "enabled": a.app_icon.is_some()},
             ]},
            {"id": "translucent", "label": "Translucent window", "doc": "The bars and side panels let the desktop show through. Takes effect when Pyrite starts again, on a desktop that composites windows", "kind": "toggle", "value": a.translucent, "command": "appearance.setTranslucent", "param": "value"},
            {"id": "ribbon", "label": "Show ribbon", "doc": "The column of buttons down the left side of the window", "kind": "toggle", "value": a.ribbon, "command": "appearance.setRibbon", "param": "visible"},
            {"id": "inlineTitle", "label": "Show inline title", "doc": "The note's name on top of it, as its title; editing it renames the note", "kind": "toggle", "value": a.inline_title, "command": "appearance.toggleInlineTitle", "param": "value"},
            {"id": "accent", "label": "Accent color", "doc": "Links, tags, the caret and selections", "kind": "color", "value": a.settings.accent.map(|c| c.hex()), "command": "appearance.setAccentColor", "param": "color"},
            fonts(("interfaceFont", "Interface font", "The panels', bars' and menus' font: the first of the list the system has"), FontRole::Interface),
            fonts(("textFont", "Text font", "The note's font: the first of the list the system has (bundled: Liberation Sans, Libertinus Serif, Liberation Mono)"), FontRole::Text),
            fonts(("monospaceFont", "Monospace font", "The font of code: the first of the list the system has"), FontRole::Monospace),
            {"id": "fontSize", "label": "Font size", "doc": "The note's text size, in pixels", "kind": "number", "value": a.settings.font_size, "min": FONT_SIZES.start(), "max": FONT_SIZES.end(), "unit": "px", "reset": true, "command": "appearance.setFontSize", "param": "size"},
            {"id": "quickFontSize", "label": "Quick font size adjustment", "doc": "Ctrl+wheel, or two fingers pinched, over a note change its text's size", "kind": "toggle", "value": a.quick_font_size, "command": "appearance.toggleQuickFontSize", "param": "value"},
        ]},
    ]});
    // The assistant's connectors and models, where the window has one.
    if s.chat.available
        && let Some(sections) = description.pointer_mut("/sections").and_then(Value::as_array_mut)
    {
        sections.push(json!({"id": "assistant", "label": "Assistant", "settings": [
            {"id": crate::cmd::chat::CONNECTORS, "label": "Connectors", "doc": "The servers that run the models. The assistant reads your notes: what it reads goes to the server of the model it talks with", "kind": "connectors", "connectors": s.chat.connectors(), "command": "chat.setConnector"},
            {"id": crate::cmd::chat::MODELS, "label": "Models", "doc": "Those the chat's menu offers. A conversation begins with the default one", "kind": "models", "models": s.chat.models(), "connectors": s.chat.connectors(), "command": "chat.setModel"},
            {"id": "context", "label": "What the model holds", "doc": "Thousands of tokens the chat's model holds; past 80% of them, the beginning of a conversation is summed up for it. 0: as its server says", "kind": "number", "value": s.chat.context().unwrap_or(0) / 1_000, "min": 0, "max": 1_000, "command": "chat.setContext", "param": "thousands"},
        ]}));
        if let Some(settings) = sections.last_mut().and_then(|sec| sec.get_mut("settings")?.as_array_mut()) {
            settings.extend(crate::cmd::dream::setting(s));
            settings.extend(s.settings_dir().is_some().then(|| {
                json!({"id": "memory", "label": "Memory", "kind": "actions",
                       "doc": "What the assistant remembers in this vault: it proposes a line, you accept it or not, and it is told them with every message",
                       "actions": [{"label": "What the Assistant Remembers", "command": "chat.memory", "enabled": true}]})
            }));
        }
    }
    // The attachments' folder, under the choice that needs one: a subfolder's name, or a folder.
    let attachment_row = match attachment_location {
        AttachmentLocation::Subfolder => Some((
            "Subfolder name",
            "The folder made under the open note's folder",
            crate::options::ATTACHMENT_SUBFOLDER,
        )),
        AttachmentLocation::Folder => {
            Some(("Attachment folder path", "A folder of the vault", crate::options::ATTACHMENT_SUBFOLDER))
        }
        AttachmentLocation::Root | AttachmentLocation::Current => None,
    };
    if let Some((label, doc, placeholder)) = attachment_row
        && let Some(files) = description
            .pointer_mut("/sections")
            .and_then(Value::as_array_mut)
            .and_then(|s| s.iter_mut().find(|sec| sec["id"] == "files"))
        && let Some(settings) = files.get_mut("settings").and_then(Value::as_array_mut)
        && let Some(at) = settings.iter().position(|set| set["id"] == "attachmentLocation")
    {
        let mut row =
            text("attachmentFolder", label, doc, attachment_name, "files.setAttachmentFolder", "folder", placeholder);
        if let Some(o) = row.as_object_mut() {
            o.insert("params".into(), json!({"location": attachment_location.as_str()}));
        }
        settings.insert(at.saturating_add(1), row);
    }
    // The folder for new canvases, under the choice that needs one.
    if s.options.canvas_location == crate::options::NewNoteLocation::Folder
        && let Some(canvas) = description
            .pointer_mut("/sections")
            .and_then(Value::as_array_mut)
            .and_then(|s| s.iter_mut().find(|sec| sec["id"] == "canvas"))
        && let Some(settings) = canvas.get_mut("settings").and_then(Value::as_array_mut)
        && let Some(at) = settings.iter().position(|set| set["id"] == "canvasLocation")
    {
        let row = text(
            "canvasFolder",
            "Folder for new canvas files",
            "A folder of the vault",
            &s.options.canvas_folder,
            "canvas.setOptions",
            "folder",
            "Boards",
        );
        settings.insert(at.saturating_add(1), row);
    }
    if let Some(sections) = description.get_mut("sections").and_then(Value::as_array_mut) {
        // The web has no terminal.
        if crate::terminal::available(s).is_none() {
            sections.push(crate::cmd::terminal::section(s));
        }
        if crate::embeddings::refused(s).is_none() {
            sections.push(crate::cmd::embeddings::section(s));
        }
        sections.push(toolbars_section(s));
        sections.push(palette_section(s));
        sections.push(plugins_section(s));
        sections.push(crate::cmd::plugins::section(s));
        sections.push(snippets_section(s));
        sections.push(json!({"id": "hotkeys", "label": "Hotkeys", "settings": [
            {"id": "hotkeys", "label": "Hotkeys", "doc": "Click a command's keys to change them. Hotkeys are saved with the vault", "kind": "hotkeys"},
        ]}));
        // A core plugin turned off takes its settings with it (a section left empty goes too).
        for section in sections.iter_mut() {
            if let Some(settings) = section.get_mut("settings").and_then(Value::as_array_mut) {
                settings.retain(|set| !set["command"].as_str().is_some_and(|c| crate::plugins::turned_off(s, c)));
            }
        }
        sections.retain(|section| section["settings"].as_array().is_some_and(|set| !set.is_empty()));
    }
    description
}

/// A scheme's theme setting: its value, and the themes made for the scheme (the default, the
/// built-in ones, and the scheme's theme from a file, which is chosen again with its CSS only).
/// The Spell check section: the switch, a switch for each dictionary found, the download.
fn spell_settings(s: &Session) -> Vec<Value> {
    let found = crate::spell::found(&s.spell.folders);
    let used = s.spell.languages();
    let doc = if found.is_empty() {
        "No dictionary was found on this computer: download one, or set PYRITE_DICT_DIRS"
    } else {
        "Misspelled words get a wavy line while you write; a right click offers corrections"
    };
    let mut rows = vec![
        json!({"id": "spell", "label": "Spell check", "doc": doc, "kind": "toggle",
               "value": s.spell.is_enabled(), "command": "spell.toggle", "param": "value"}),
        json!({"id": "spellDownload", "label": "Dictionaries", "kind": "actions",
               "doc": "",
               "actions": [{"label": "Download Dictionary", "command": "spell.download", "enabled": s.spell.downloads().is_some()}]}),
    ];
    rows.extend(found.iter().map(|f| {
        json!({"id": format!("dictionary:{}", f.name), "label": f.name, "literal": true, "doc": "", "kind": "toggle",
               "value": used.contains(&f.name.as_str()), "command": "spell.toggleLanguage", "param": "value",
               "params": {"language": f.name}})
    }));
    rows
}

fn theme_choice(current: Option<&Sheet>, scheme: Scheme) -> (String, Vec<(String, String, Value)>) {
    let name = scheme.name();
    let mut options = vec![("default".to_string(), "Pyrite (default)".to_string(), json!({"scheme": name}))];
    options.extend(
        pyrite_style::BUILTIN_THEMES
            .iter()
            .filter(|t| t.scheme == scheme)
            .map(|t| (t.name.to_string(), t.label.to_string(), json!({"builtin": t.name, "scheme": name}))),
    );
    if let Some(t) = current.filter(|t| !t.builtin) {
        options.push((t.name.clone(), format!("{} (custom)", t.name), Value::Null));
    }
    (current.map_or_else(|| "default".to_string(), |t| t.name.clone()), options)
}

crate::params! {
    pub struct SearchSettings {
        /// Words of a setting's name or description.
        query: Option<String>,
    }
}

/// The settings of `description` whose name or description, as `shown` writes them (the
/// window: translated), holds `query`, case and accents aside: each with its section's index.
pub fn matching<'a>(description: &'a Value, query: &str, shown: impl Fn(&str) -> String) -> Vec<(usize, &'a Value)> {
    let wanted = crate::query::loose(query.trim());
    if wanted.is_empty() {
        return Vec::new();
    }
    let sections = description.get("sections").and_then(Value::as_array).into_iter().flatten();
    let text = |set: &Value, key: &str| set.get(key).and_then(Value::as_str).map(&shown).unwrap_or_default();
    sections
        .enumerate()
        .flat_map(|(i, sec)| {
            sec.get("settings").and_then(Value::as_array).into_iter().flatten().map(move |set| (i, set))
        })
        .filter(|(_, set)| {
            crate::query::loose(&text(set, "label")).contains(&wanted)
                || crate::query::loose(&text(set, "doc")).contains(&wanted)
        })
        .collect()
}

fn search_settings(s: &mut Session, v: SearchSettings) -> CmdResult {
    let description = describe(s);
    let query = v.query.unwrap_or_default();
    let sections = description.get("sections").and_then(Value::as_array).cloned().unwrap_or_default();
    let found: Vec<Value> = matching(&description, &query, str::to_string)
        .into_iter()
        .map(|(i, set)| {
            let section = sections.get(i).and_then(|sec| sec.get("label")).cloned().unwrap_or(Value::Null);
            json!({"section": section, "id": set.get("id"), "label": set.get("label"), "command": set.get("command")})
        })
        .collect();
    Ok(json!({"query": query, "settings": found}))
}

fn open_settings(s: &mut Session, _: NoParams) -> CmdResult {
    s.appearance.scan_snippets(&s.access, s.settings_dir().as_deref());
    Ok(describe(s))
}

/// An ordered list of commands (`kind: "commands"`): `value`, its command ids; `items`, each
/// with its label; `choices`, those that can be added. The window shows a row each, to move or
/// remove, and adds from the choices; each change runs `command` with the whole list. With
/// `single`, one command, chosen again: `command` runs with its id.
fn command_list<'a>(
    s: &Session,
    (id, label, doc): (&str, &str, &str),
    value: &[String],
    command: &str,
    choices: impl Iterator<Item = &'a crate::CommandSpec>,
) -> Value {
    let entry = |spec: &crate::CommandSpec| json!({"id": spec.id, "label": spec.label});
    let items: Vec<Value> = value.iter().filter_map(|id| s.registry().get(id)).map(entry).collect();
    // Not those listed already, nor those of a core plugin turned off.
    let choices: Vec<Value> = choices
        .filter(|spec| !value.iter().any(|v| v == spec.id) && !crate::plugins::turned_off(s, spec.id))
        .map(entry)
        .collect();
    json!({
        "id": id, "label": label, "doc": doc, "kind": "commands", "value": value,
        "items": items, "choices": choices, "command": command, "param": "items",
    })
}

/// The ribbon's buttons and the phone's toolbar, as ordered lists.
fn toolbars_section(s: &Session) -> Value {
    let a = &s.appearance;
    let reg = s.registry();
    let ribbon = command_list(
        s,
        ("ribbonButtons", "Ribbon", "The buttons down the left side of the window, top to bottom"),
        &a.ribbon_items,
        "appearance.setRibbon",
        crate::appearance::RIBBON.iter().filter_map(|id| reg.get(id)),
    );
    let toolbar = command_list(
        s,
        ("mobileToolbar", "Mobile toolbar", "On a phone, the buttons over the keyboard, left to right"),
        &a.toolbar_items,
        "appearance.setMobileToolbar",
        reg.all().iter().filter(|spec| crate::cmd::appearance::fits_toolbar(spec)),
    );
    let mut quick = command_list(
        s,
        ("quickAction", "Quick action", "On a phone, pulling the note down from its top runs this command"),
        std::slice::from_ref(&a.quick_action),
        "appearance.setQuickAction",
        reg.all().iter().filter(|spec| crate::cmd::appearance::fits_quick_action(spec)),
    );
    let access: &[String] =
        if a.ribbon_quick_access.is_empty() { &[] } else { std::slice::from_ref(&a.ribbon_quick_access) };
    let mut quick_access = command_list(
        s,
        ("quickAccess", "Quick access item", "On a phone, what a tap on ≡ runs; a long press opens the ribbon's menu"),
        access,
        "appearance.setRibbonQuickAccess",
        reg.all().iter().filter(|spec| crate::cmd::appearance::fits_quick_access(spec)),
    );
    // One command, chosen again rather than added to; the quick access item may be none (≡
    // opens the menu).
    for (set, none) in [(&mut quick, None), (&mut quick_access, Some("Open the menu"))] {
        if let Some(o) = set.as_object_mut() {
            o.insert("single".into(), json!(true));
            o.insert("param".into(), json!("command"));
            if let Some(none) = none {
                o.insert("none".into(), json!(none));
            }
        }
    }
    let floating = json!({
        "id": "floatingNavigation", "label": "Floating navigation",
        "doc": "On a phone, the navigation buttons float over the note; off, they sit in a bar at the bottom",
        "kind": "toggle", "value": a.floating_nav, "command": "appearance.toggleFloatingNavigation", "param": "value",
    });
    let full_screen = json!({
        "id": "fullScreenOnScroll", "label": "Full screen on scroll",
        "doc": "On a phone, the bars hide while the note scrolls down, and come back when it scrolls up",
        "kind": "toggle", "value": a.hide_bars_on_scroll, "command": "appearance.toggleFullScreenOnScroll", "param": "value",
    });
    json!({"id": "toolbars", "label": "Toolbars", "settings": [floating, full_screen, ribbon, quick_access, toolbar, quick]})
}

/// The commands pinned at the top of the palette.
fn palette_section(s: &Session) -> Value {
    let pinned = command_list(
        s,
        ("pinnedCommands", "Pinned commands", "Listed first in the command palette, before the recent ones"),
        &s.appearance.pinned_commands,
        "workspace.setPinnedCommands",
        s.registry().all().iter().filter(|spec| spec.palette),
    );
    json!({"id": "palette", "label": "Command palette", "settings": [pinned]})
}

/// The core plugins: a switch each.
fn plugins_section(s: &Session) -> Value {
    let switches: Vec<Value> = crate::plugins::CORE_PLUGINS
        .iter()
        .map(|p| {
            json!({
                "id": format!("plugin:{}", p.id), "label": p.name, "doc": p.doc, "kind": "toggle",
                "value": crate::plugins::is_on(s, p.id),
                "command": "plugins.setCorePlugin", "param": "on", "params": {"plugin": p.id},
            })
        })
        .collect();
    json!({"id": "corePlugins", "label": "Core plugins", "settings": switches})
}

/// The snippets section: what can be done with the folder, then a switch for each snippet.
/// A snippet's name is a file's, shown as it is.
fn snippets_section(s: &Session) -> Value {
    let vault = s.settings_dir().is_some();
    let folder = json!({
        "id": "snippetsFolder", "label": "CSS snippets", "kind": "actions",
        "doc": "The .css files of the vault's .pyrite/snippets folder: each adds to the theme when turned on",
        "actions": [
            {"label": "Reload CSS Snippets", "command": "appearance.reloadSnippets", "enabled": vault},
            {"label": "Open Snippets Folder", "command": "appearance.snippetsFolder", "enabled": vault},
        ],
    });
    let list = s.appearance.snippet_list();
    let switches = list.iter().map(|(name, on)| {
        json!({
            "id": format!("snippet:{name}"), "label": name, "literal": true, "doc": "", "kind": "toggle",
            "value": on, "command": "appearance.setSnippet", "param": "value", "params": {"name": name},
        })
    });
    let settings: Vec<Value> = std::iter::once(folder).chain(switches).collect();
    json!({"id": "snippets", "label": "CSS snippets", "settings": settings})
}
