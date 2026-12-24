//! File and Vault commands. They never touch the file system themselves: `crate::io` does,
//! under the session's `FileAccess`. Programmatic calls never open a dialog: the UI asks for
//! a path and then runs the same command with it.

use crate::shows::{Dialog, List, Shows};
use std::path::{Path, PathBuf};

use pyrite_model::Document;
use serde_json::{Value, json};

use crate::options::DeletedLocation;
use crate::params::{FilePath, NoParams};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, io, params};

params! {
    pub struct New {
        /// In the vault (default: the "location for new notes" setting).
        folder: Option<String>,
        /// Default: the "name of new notes" setting ("Untitled").
        name: Option<String>,
        /// Drop an unsaved new note.
        discard: Option<bool>,
        /// Open it in a new tab (default: true, unless the active tab is empty: it takes the
        /// note).
        new_tab: Option<bool>,
    }
}

params! {
    pub struct Open {
        /// A note, a canvas or another file (in the vault when relative).
        path: FilePath,
        /// In a new tab.
        new_tab: Option<bool>,
        /// Drop an unsaved new note.
        discard: Option<bool>,
    }
}

params! {
    pub struct Save {
        /// Default: the document's file; the extension picks the format.
        path: Option<FilePath>,
    }
}

params! {
    pub struct SaveAs {
        /// The extension picks the format.
        path: FilePath,
    }
}

crate::choice! {
    pub enum Keep {
        /// write mine over it
        Mine = "mine",
        /// load the disk's
        Disk = "disk",
        /// keep both
        Both = "both",
    }
}

params! {
    pub struct Resolve {
        keep: Keep,
    }
}

params! {
    pub struct Rename {
        /// Its new path (in the vault when relative).
        to: FilePath,
        /// Default: the open note.
        from: Option<FilePath>,
        /// Rewrite the links to it. Default: the setting (off: they stay, answered as
        /// `linksLeft` for `vault.updateMovedLinks`).
        update_links: Option<bool>,
    }
}

params! {
    pub struct UpdateMoved {
        /// Rewrite them (the default), or forget them.
        update: Option<bool>,
    }
}

params! {
    pub struct Duplicate {
        /// A file of the vault; default: the open note.
        path: Option<FilePath>,
    }
}

params! {
    pub struct Delete {
        /// Default: the open note.
        path: Option<FilePath>,
        /// Several files or folders of the vault at once, instead of `path`.
        paths: Option<Vec<String>>,
        /// Deleted for good, whatever the setting. Outside a vault: required.
        permanent: Option<bool>,
    }
}

params! {
    pub struct Reveal {
        /// Default: the open note.
        path: Option<FilePath>,
        /// Show the file explorer in the left sidebar (default: true; the explorer's
        /// Auto-reveal passes false: it follows the note without taking over the sidebar).
        show: Option<bool>,
    }
}

params! {
    pub struct OptPath {
        /// Default: the open note.
        path: Option<FilePath>,
    }
}

crate::choice! {
    pub enum PageSize {
        A4 = "a4",
        Letter = "letter",
    }
}

params! {
    pub struct ExportPdf {
        /// Default: next to the note, with .pdf; relative: in the vault.
        path: Option<FilePath>,
        page_size: Option<PageSize> = "a4",
        /// Points.
        font_size: Option<f64> = 11,
        /// The note's name on top.
        title: Option<bool> = true,
        /// "n / N" at the foot of each page.
        page_numbers: Option<bool> = false,
        /// Serif (Libertinus: text in serif, headings in sans), or Liberation Sans throughout.
        typeface: Option<Typeface> = "serif",
        /// The page on its side.
        landscape: Option<bool> = false,
        /// Room around the text: default (some 2 cm), small (half), none.
        margins: Option<Margins> = "default",
    }
}

crate::choice! {
    pub enum Margins {
        Default = "default",
        Small = "small",
        None = "none",
    }
}

crate::choice! {
    pub enum Typeface {
        Serif = "serif",
        Sans = "sans",
    }
}

params! {
    pub struct Attachment {
        /// A file to copy into the vault's attachments folder.
        source: FilePath,
        /// Embed it at the caret, `![[name]]`.
        insert: Option<bool> = true,
    }
}

params! {
    pub struct Embed {
        /// What follows `![[`, or a Markdown image's address.
        target: String,
    }
}

params! {
    pub struct CompleteFolder {
        /// A folder path being typed: `~/Notes/Pro` (`~` is the home folder; a relative path is
        /// under the home folder).
        input: String,
    }
}

params! {
    pub struct Browse {
        /// Default: the vault, else the home folder.
        path: Option<FilePath>,
    }
}

params! {
    pub struct OpenVault {
        /// A folder.
        path: FilePath,
        /// Give up new notes with unsaved changes and no file (another vault's notes close).
        discard: Option<bool>,
        /// A temporary vault: Pyrite writes nothing in the folder but the notes edited (no
        /// `.pyrite/`, no `.trash/`); its settings, tabs and bookmarks live in memory, and it
        /// isn't added to the recent vaults.
        temporary: Option<bool>,
    }
}

params! {
    pub struct Folder {
        /// A folder.
        path: FilePath,
    }
}

params! {
    pub struct NewVault {
        /// The vault's name: its folder's.
        name: String,
        /// The folder it goes in (created when missing).
        parent: FilePath,
        /// Give up new notes with unsaved changes and no file (another vault's notes close).
        discard: Option<bool>,
    }
}

params! {
    pub struct Move {
        /// The file to move. Default: the open one.
        from: Option<FilePath>,
        /// Its new path.
        to: Option<FilePath>,
        /// Instead of `to`: into this folder of the vault, "" for its root.
        folder: Option<String>,
        /// Rewrite the links to it. Default: the setting (off: they stay, answered as
        /// `linksLeft` for `vault.updateMovedLinks`).
        update_links: Option<bool>,
    }
}

#[allow(clippy::too_many_lines, reason = "a list: one entry per command")]
pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("file.new", "New Note", "File", new)
            .shows(Shows::Title)
            .files()
            .note("with a vault: a new file, opened")
            .key("Mod+N")
            .loads(),
        CommandSpec::new("file.open", "Open", "File", open)
            .not_in_palette().files()
            .note("a note open in another tab: that tab becomes active")
            .key("Mod+Shift+O")
            .example(r#"{"path": "example.md"}"#)
            .loads(),
        CommandSpec::new("file.save", "Save", "File", save).files()
            .key("Mod+S")
            .example(r#"{"path": "example.md"}"#)
            .keeps_document(),
        CommandSpec::new("file.saveAs", "Save As", "File", save_as).files()
            .key("Mod+Shift+S")
            .example(r#"{"path": "example.txt"}"#)
            .keeps_document(),
        CommandSpec::new("file.resolveConflict", "Resolve Conflict with Disk", "File", resolve_conflict).files()
            .note("the open note changed outside Pyrite while edited here: write mine over it, load the disk's, or keep both — mine goes to \"<name> (conflict <date>).md\"")
            .example(r#"{"keep": "both"}"#)
            .when(|s| if s.disk.conflict.is_some() { None } else { Some("the note is not in conflict with its file") })
            .no_history(),
        CommandSpec::new("vault.refresh", "Check for Outside Changes", "File › Vault", vault_refresh)
            .note("reload the open notes changed by other programs, flag a conflict for an edited one, index the vault's changed notes again; the window runs it when it gets the focus back")
            .no_history(),
        CommandSpec::new("file.rename", "Rename File", "File › Operations", rename)
            .shows(Shows::Asks(&["to"], Dialog::Rename))
            .files()
            .key("F2")
            .note("the links to it follow when `updateLinks` or Settings › Files and links › Automatically update internal links says so; otherwise they stay and are answered as `linksLeft` (`links`, `notes`) for `vault.updateMovedLinks`")
            .example(r#"{"from": "old.md", "to": "renamed.md"}"#),
        CommandSpec::new("vault.updateMovedLinks", "Update Links to Moved Files", "File › Operations", update_moved_links)
            .files()
            .note("the links the last rename or move left (`linksLeft`, Automatically update internal links off) are rewritten to where the files went; `update: false` forgets them. The next rename or move forgets them too")
            .example(r#"{"update": true}"#)
            .when(|s| if crate::relink::any_left(&s.links_left) { None } else { Some("no rename or move left links to update") }),
        CommandSpec::new("file.duplicate", "Make a Copy", "File › Operations", duplicate).files()
            .note("beside it, named after it with a number (`Plan 1.md`), as Obsidian's; the open note's unsaved text goes along. Answers the copy's `path` in the vault")
            .example(r#"{"path": "Plan.md"}"#)
            .when(|s| if s.vault_root.is_some() { None } else { Some("no vault is open") })
            .keeps_document(),
        CommandSpec::new("file.delete", "Delete File", "File › Operations", delete).files()
            .note("a vault's file goes where Settings › Files and links › Deleted files says: its .trash folder, the system's trash, or nowhere. A note's attachments that no other note names follow Delete attachments with the note: with `ask`, they stay and are answered as `attachmentsLeft` (vault paths, for `paths`)")
            .example(r#"{"path": "old.md"}"#),
        CommandSpec::new("file.revealInNavigation", "Reveal in Navigation", "File › Operations", reveal_in_navigation)
            .example(r#"{"path": "example.md"}"#)
            .keeps_document(),
        CommandSpec::new(
            "file.showInSystemExplorer",
            "Show in System Explorer",
            "File › Operations",
            show_in_system_explorer,
        )
        .shows(Shows::System("folder"))
        .example(r#"{"path": "example.md"}"#)
        .keeps_document(),
        CommandSpec::new("file.share", "Share", "File › Operations", share)
            .shows(Shows::Share)
            .note("a note, as its text, to the system's share sheet (a phone's): another app gets its name (`title`) and its Markdown (`text`), the open note's as it stands, unsaved changes included. Over 400 KiB (what Android carries), it is cut at a line's end and `cut` says so")
            .example(r#"{"path": "example.md"}"#)
            .keeps_document(),
        CommandSpec::new("files.showTrash", "Show the Trash", "File › Vault", show_trash)
            .note("the folder deleted files go to, in the system's file manager: the vault's .trash folder or the system's trash, as Settings › Files and links says")
            .shows(Shows::System("folder"))
            .when(|s| if s.vault_root.is_some() { None } else { Some("no vault is open") })
            .keeps_document(),
        CommandSpec::new("file.exportPdf", "Export to PDF", "File › Export", export_pdf).files()
            .shows(Shows::Asks(
                &["path", "pageSize", "fontSize", "title", "pageNumbers", "typeface", "landscape", "margins"],
                Dialog::ExportPdf,
            ))
            .note("pictures embedded alone on a line are drawn; from the window without options, it asks for them first")
            .when(|s| if s.tab.path.is_some() || s.vault_root.is_some() { None } else { Some("save the note first (or run it with `path` from a vault)") })
            .keeps_document(),
        CommandSpec::new("file.copyUrl", "Copy Pyrite URL", "File › Copy Path", copy_url)
            .shows(Shows::Clipboard)
            .note(COPIED)
            .example(r#"{"path": "example.md"}"#)
            .keeps_document(),
        CommandSpec::new("file.copyPath", "Copy Path from Vault Folder", "File › Copy Path", copy_path)
            .shows(Shows::Clipboard)
            .note(COPIED)
            .example(r#"{"path": "example.md"}"#)
            .keeps_document(),
        CommandSpec::new("file.copySystemPath", "Copy Path from System Root", "File › Copy Path", copy_system_path)
            .shows(Shows::Clipboard)
            .note(COPIED)
            .example(r#"{"path": "example.md"}"#)
            .keeps_document(),
        CommandSpec::new("file.addAttachment", "Add Attachment", "File › Attachments", add_attachment).files()
            .example(r#"{"source": "picture.png"}"#)
            .when(|s| if s.vault_root.is_some() { None } else { Some("open a vault first") }),
        CommandSpec::new("link.resolveEmbed", "Resolve Embed", "Links › Embeds", resolve_embed)
            .not_in_palette()
            .note("the file it shows: an image, a note, another file, or nothing")
            .example(r#"{"target": "picture.png|300"}"#)
            .keeps_document(),
        CommandSpec::new("vault.tree", "Vault Files", "File › Vault", vault_tree).keeps_document(),
        CommandSpec::new("vault.folders", "Vault Folders", "File › Vault", vault_folders)
            .note("every folder of the vault, \"\" for its root first: where Move File can move a note")
            .keeps_document(),
        CommandSpec::new("vault.browse", "Browse Folders", "File › Vault", vault_browse)
            .shows(Shows::VaultPicker)
            .example(r#"{}"#)
            .keeps_document(),
        CommandSpec::new("vault.completeFolder", "Complete Folder Path", "File › Vault", complete_folder)
            .not_in_palette()
            .note("the folders that complete a typed path, each with the text Tab writes")
            .example(r#"{"input": "~/"}"#)
            .keeps_document(),
        CommandSpec::new("vault.open", "Open Vault", "File › Vault", vault_open)
            .not_in_palette().files()
            .example(r#"{"path": "my-vault"}"#),
        CommandSpec::new("vault.create", "Create New Vault", "File › Vault", vault_create)
            .not_in_palette().files()
            .note("a new folder `name` in the folder `parent`, made a vault and opened (Obsidian's Create new vault); a folder already there is an error")
            .example(r#"{"name": "My vault", "parent": "~/Documents"}"#),
        CommandSpec::new("vault.recent", "Recent Vaults", "File › Vault", vault_recent)
            .shows(Shows::VaultPicker)
            .when(keeps_recent)
            .keeps_document(),
        CommandSpec::new("vault.openLast", "Open Last Vault", "File › Vault", vault_open_last).files()
            .when(keeps_recent),
        CommandSpec::new("vault.forget", "Remove Vault from List", "File › Vault", vault_forget)
            .not_in_palette().files()
            .note("the folder stays: only the list of recent vaults changes")
            .when(keeps_recent)
            .example(r#"{"path": "my-vault"}"#)
            .keeps_document(),
        CommandSpec::new("vault.newFolder", "New Folder", "File › Vault", vault_new_folder).files()
            .example(r#"{"path": "subfolder"}"#),
        CommandSpec::new("vault.moveFile", "Move File", "File › Vault", vault_move_file).files()
            .note("without `to` or `folder`: moves nothing, answers the vault's `folders` (the window lets the user choose one)")
            .shows(Shows::Picks("folder", List::Folders))
            .example(r#"{"from": "note.md", "to": "archive/note.md"}"#),
    ]
}

/// The vault's files `keep` accepts (by path), as `{"files": [...]}`: what a command answers
/// without its file, so that the window lets the user choose one (`Shows::Picks` with
/// `List::Files`), the same list from the palette as from anywhere.
pub(crate) fn files_to_choose(s: &Session, keep: impl Fn(&str) -> bool) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let tree = io::scan_vault(&s.access, &root)?;
    let files: Vec<&str> = tree.notes().map(|p| p.as_str()).filter(|p| keep(p)).take(10_000).collect();
    Ok(json!({"files": files}))
}

/// Where a temporary vault's deleted files go, in the user's cache folder ([`Session::trash`]).
pub const TEMPORARY_TRASH: &str = "trash";

const COPIED: &str = "the text is answered and kept for `edit.paste`; the window also puts it on the system clipboard";

/// The file a copy-path command is about: `path`, else the open note.
fn copied_file(s: &Session, path: Option<&str>) -> Result<PathBuf, CmdError> {
    match path {
        Some(p) => Ok(resolve_path(s, p)),
        None => s.tab.path.clone().ok_or_else(|| CmdError::Params("`path` is required when no note is open".into())),
    }
}

/// Keep `text` on the session's clipboard and answer it.
fn copied(s: &mut Session, text: String) -> CmdResult {
    s.clipboard.clone_from(&text);
    Ok(json!({"text": text}))
}

/// `text` with everything but unreserved URL characters percent-encoded (RFC 3986).
pub fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The vault's name and a note's vault path, for a note of the open vault.
fn in_vault(s: &Session, path: Option<&str>) -> Result<(String, String), CmdError> {
    let file = copied_file(s, path)?;
    let root = s.vault_root.as_ref().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let rel = io::vault_relative(root, &file)
        .ok_or_else(|| CmdError::Params(format!("{} is not in the vault", file.display())))?;
    let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok((name, rel))
}

/// `pyrite://open?vault=…&file=…`: the note, for links from other apps (the vault's folder
/// name, the note's vault path without `.md`).
fn copy_url(s: &mut Session, v: OptPath) -> CmdResult {
    let (vault, rel) = in_vault(s, v.path.as_deref())?;
    let file = rel.strip_suffix(".md").unwrap_or(&rel);
    copied(s, format!("pyrite://open?vault={}&file={}", percent_encode(&vault), percent_encode(file)))
}

fn copy_path(s: &mut Session, v: OptPath) -> CmdResult {
    let (_, rel) = in_vault(s, v.path.as_deref())?;
    copied(s, rel)
}

fn copy_system_path(s: &mut Session, v: OptPath) -> CmdResult {
    let file = copied_file(s, v.path.as_deref())?;
    let canon = s.access.check_read(&file)?;
    copied(s, canon.display().to_string())
}

pub(crate) fn resolve_path(s: &Session, p: &str) -> PathBuf {
    let pb = PathBuf::from(p);
    if pb.is_absolute() {
        pb
    } else if let Some(root) = &s.vault_root {
        root.join(pb)
    } else {
        pb
    }
}

/// A new note. With a vault open, like Obsidian: a file `Untitled.md` (or `Untitled 1.md`…)
/// in the vault or `folder`, created and opened. Without one: an empty document in memory.
/// It opens in a new tab (owner's choice, 2026-11-03: Mod+N is Mod+T then Mod+N), unless the
/// active tab is empty or `newTab` is false; at the most tabs, in the active one.
fn new(s: &mut Session, v: New) -> CmdResult {
    let new_tab =
        (v.new_tab.unwrap_or(true) || s.opens_beside()) && !s.tab_is_empty() && s.tab_count() < crate::tabs::MAX_TABS;
    if let Some(root) = s.vault_root.clone() {
        let default = crate::cmd::links::new_note_folder(s);
        let folder = v.folder.as_deref().unwrap_or(&default).trim_matches('/');
        let dir =
            if folder.is_empty() { root.clone() } else { root.join(pyrite_model::VaultPath::new(folder)?.as_str()) };
        let name = crate::appearance::file_name(&v.name.clone().unwrap_or_else(|| s.options.new_note_name()));
        let name = name.strip_suffix(".md").unwrap_or(&name).to_string();
        let path = io::free_name(&dir, &name, "md");
        // Check first that the current note can be left, then create.
        if !new_tab && s.tab.dirty && s.tab.path.is_none() && v.discard != Some(true) {
            return Err(CmdError::Params(
                "the current note has unsaved changes and no file: save it first, or pass \"discard\": true".into(),
            ));
        }
        io::ensure_folder(&s.access, &dir)?;
        io::create_file(&s.access, &path)?;
        let opened =
            open(s, Open { path: FilePath(path.display().to_string()), new_tab: Some(new_tab), discard: v.discard })?;
        crate::vault::saved(s, &path);
        return Ok(
            json!({"created": crate::vault::note_path(s, &path).map(|n| n.as_str().to_string()), "opened": opened}),
        );
    }
    if new_tab {
        crate::cmd::workspace::leave(s)?;
        s.push_tab();
        s.loaded = true;
        return Ok(json!({"tab": s.active_tab()}));
    }
    if s.tab.dirty && s.tab.path.is_none() && v.discard != Some(true) {
        return Err(CmdError::Params(
            "the current note has unsaved changes and no file: save it first, or pass \"discard\": true".into(),
        ));
    }
    if s.tab.dirty
        && let Some(current) = s.tab.path.clone()
    {
        save(s, Save { path: Some(FilePath(current.display().to_string())) })?;
    }
    s.tab.dirty = false;
    s.loaded = true;
    s.tab.doc = Document::new();
    s.tab.sel = Selection::default();
    s.tab.path = None;
    Ok(json!({}))
}

/// Opening another note never loses work: a note with a file is saved first (like Obsidian,
/// which saves as you type); an unsaved new note is kept unless `discard` is given.
///
/// A note is open in one tab at most (two copies of a file would overwrite each other's
/// changes): opening a note that another tab shows makes that tab active. `newTab` opens it in
/// a new tab after the active one.
fn open(s: &mut Session, v: Open) -> CmdResult {
    crate::cmd::nav::recording(s, |s| open_here(s, v))
}

/// [`open`], without leaving a trace on the tab's road (`nav.back`, `nav.forward`).
pub(crate) fn open_here(s: &mut Session, v: Open) -> CmdResult {
    let raw = &*v.path;
    let path = resolve_path(s, raw);
    let new_tab = v.new_tab == Some(true) || s.opens_beside();
    if crate::cmd::canvas::is_canvas(&path) {
        return crate::cmd::canvas::open_path(s, &path, new_tab);
    }
    if crate::bases::is_base(&path) {
        return crate::cmd::bases::open_path(s, &path, new_tab, None);
    }
    if crate::media::kind_of(&path).is_some() {
        return crate::cmd::media::open_path(s, &path, new_tab, None);
    }
    let (doc, resolved) = io::open_path(&s.access, &path)?;
    match s.tab_with(&resolved) {
        Some(i) if i != s.active_tab() => {
            let saved = crate::cmd::workspace::leave(s)?;
            s.switch_tab(i);
            return Ok(
                json!({"blocks": s.tab.doc.blocks.len(), "title": s.tab.doc.title, "savedPrevious": saved, "tab": i}),
            );
        }
        Some(i) if new_tab => {
            return Ok(
                json!({"blocks": s.tab.doc.blocks.len(), "title": s.tab.doc.title, "savedPrevious": false, "tab": i}),
            );
        }
        _ => {}
    }
    if new_tab && s.tab_count() >= crate::tabs::MAX_TABS {
        return Err(CmdError::Failed(format!("at most {} tabs are open at once", crate::tabs::MAX_TABS)));
    }
    let mut saved = false;
    if s.tab.dirty && s.tab.path.as_ref() != Some(&resolved) {
        match s.tab.path.clone() {
            Some(current) => {
                save(s, Save { path: Some(FilePath(current.display().to_string())) })?;
                saved = true;
            }
            // The unsaved note stays in its tab.
            None if new_tab || v.discard == Some(true) => {}
            None => {
                return Err(CmdError::Params(
                    "the current note has unsaved changes and no file: save it first, or pass \"discard\": true".into(),
                ));
            }
        }
    }
    if new_tab {
        s.push_tab();
    }
    s.tab.doc = doc;
    s.tab.sel = Selection::default();
    crate::disk::seen(s, &resolved);
    s.tab.path = Some(resolved);
    s.tab.dirty = false;
    s.loaded = true;
    s.tab.canvas = None;
    s.tab.base = None;
    s.tab.media = None;
    Ok(
        json!({"blocks": s.tab.doc.blocks.len(), "title": s.tab.doc.title, "savedPrevious": saved, "tab": s.active_tab()}),
    )
}

fn save(s: &mut Session, v: Save) -> CmdResult {
    let path = match v.path.as_deref() {
        Some(p) => resolve_path(s, p),
        None => s.tab.path.clone().ok_or_else(|| CmdError::Params("`path` is required for a new document".into()))?,
    };
    let target = s.access.check_write(&path)?;
    crate::disk::check_write(s, &target)?;
    let markdown = io::format_of(&target).is_ok_and(|f| f == pyrite_formats::Format::Markdown);
    if markdown {
        crate::recovery::before_save(s, &target);
    }
    let (format, resolved) = io::save_path(&s.access, &path, &s.tab.doc)?;
    if !format.is_lossy() {
        crate::disk::seen(s, &resolved);
    }
    // A lossy format keeps the document "dirty" against its native file.
    if !format.is_lossy() {
        s.tab.path = Some(resolved.clone());
        s.tab.dirty = false;
    }
    if format == pyrite_formats::Format::Markdown {
        crate::vault::saved(s, &resolved);
        crate::recovery::saved(s, &resolved);
    }
    Ok(json!({"path": resolved, "lossy": format.is_lossy()}))
}

fn resolve_conflict(s: &mut Session, v: Resolve) -> CmdResult {
    crate::disk::resolve(s, v.keep.as_str())
}

fn vault_refresh(s: &mut Session, _: NoParams) -> CmdResult {
    crate::disk::refresh(s)
}

fn rename(s: &mut Session, v: Rename) -> CmdResult {
    let to_raw = &*v.to;
    let to = resolve_path(s, to_raw);
    let name = to.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if let Some(c) = crate::model::forbidden_name_char(name) {
        return Err(CmdError::Params(format!("a name can't contain {c:?} (nor any of / \\ : * ? \" < > |)")));
    }
    let from = match v.from.as_deref() {
        Some(f) => resolve_path(s, f),
        None => {
            s.tab.path.clone().ok_or_else(|| CmdError::Params("`from` is required when no document is open".into()))?
        }
    };

    let relink = plan_relink(s, &from, v.update_links);
    relocate(s, &from, &to, relink)
}

/// Move the file (or the folder) at `from` to `to`, and all that follows it: its place in the
/// index, its File Recovery history, the tabs that show it, and the links to it as `relink` plans
/// ([`plan_relink`], asked for before anything moves).
pub(crate) fn relocate(
    s: &mut Session,
    from: &std::path::Path,
    to: &std::path::Path,
    relink: Option<(crate::relink::Before, bool)>,
) -> CmdResult {
    let moved = io::rename_file(&s.access, from, to)?;
    crate::vault::moved(s, from, &moved);
    crate::recovery::moved(s, from, &moved);
    if s.tab.path.as_deref() == Some(from)
        && let Some(file_name) = moved.file_name().and_then(|n| n.to_str())
    {
        s.tab.doc.title = file_name.strip_suffix(".md").unwrap_or(file_name).to_string();
    }
    follow_move(s, from, &moved);
    let mut answer = json!({"from": from, "to": moved});
    finish_relink(s, from, relink, &moved, &mut answer);
    Ok(answer)
}

fn duplicate(s: &mut Session, v: Duplicate) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let source = match v.path.as_deref() {
        Some(p) => resolve_path(s, p),
        None => s.tab.path.clone().ok_or_else(|| CmdError::Params("`path` is required when no file is open".into()))?,
    };
    if s.tab.dirty && s.tab.path.as_deref() == Some(source.as_path()) {
        save(s, Save { path: None })?;
    }
    let name = source.file_name().and_then(|n| n.to_str()).ok_or_else(|| CmdError::Params("no file name".into()))?;
    let (stem, ext) = pyrite_model::split_extension(name);
    let dir = source.parent().ok_or_else(|| CmdError::Params("no folder".into()))?;
    let dest = io::free_name(dir, stem, ext);
    let rel = io::vault_relative(&root, &dest).ok_or_else(|| CmdError::Params("not a file of the vault".into()))?;
    let copied = io::copy_file(&s.access, &source, &dest)?;
    s.files_version = s.files_version.wrapping_add(1);
    crate::vault::added(s, &copied);
    Ok(json!({"path": rel}))
}

/// When the file at `path` (in the vault when relative) was last changed and made, in seconds
/// since 1970 (UTC), as a file's menu shows them.
pub fn dates(s: &Session, path: &str) -> Option<(i64, i64)> {
    let file = resolve_path(s, path);
    let modified = io::stamp(&s.access, &file)?.modified?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    let modified = i64::try_from(modified).ok()?;
    Some((modified, io::file_birth(&s.access, &file).unwrap_or(modified)))
}

fn delete(s: &mut Session, v: Delete) -> CmdResult {
    let permanent = v.permanent == Some(true);
    if let Some(paths) = v.paths {
        if v.path.is_some() {
            return Err(CmdError::Params("give `path` or `paths`, not both".into()));
        }
        let paths = paths.iter().map(|p| VaultPathText::clean(p)).collect::<Result<Vec<_>, _>>()?;
        let mut deleted = Vec::new();
        for p in crate::cmd::explorer::outermost(paths) {
            let target = resolve_path(s, &p);
            deleted.push(delete_one(s, &target, permanent)?);
        }
        s.explorer.selected.clear();
        return Ok(json!({"deleted": deleted}));
    }
    let target = match v.path.as_deref() {
        Some(p) => resolve_path(s, p),
        None => {
            s.tab.path.clone().ok_or_else(|| CmdError::Params("`path` is required when no document is open".into()))?
        }
    };
    use crate::options::AttachmentDeletion;
    let deletion = s.options.delete_attachments;
    let attachments = if deletion == AttachmentDeletion::Never { Vec::new() } else { own_attachments(s, &target) };
    let mut answer = delete_one(s, &target, permanent)?;
    // Asking is the window's: the note goes, its attachments are named for the question.
    if deletion == AttachmentDeletion::Ask {
        let root = s.vault_root.clone();
        let left: Vec<String> = attachments.iter().filter_map(|a| io::vault_relative(root.as_deref()?, a)).collect();
        if let (false, Some(o)) = (left.is_empty(), answer.as_object_mut()) {
            o.insert("attachmentsLeft".into(), json!(left));
        }
    } else if !attachments.is_empty() {
        let gone: Vec<Value> = attachments
            .iter()
            .filter_map(|a| delete_one(s, a, permanent).ok())
            .filter_map(|r| r.get("deleted").cloned())
            .collect();
        if let Some(o) = answer.as_object_mut() {
            o.insert("attachments".into(), json!(gone));
        }
    }
    Ok(answer)
}

/// The pictures and files the note at `note` embeds that no other note names (by file name:
/// in doubt, a file stays).
fn own_attachments(s: &Session, note: &Path) -> Vec<PathBuf> {
    use crate::attachments::Embedded;
    let Some(this) = crate::vault::note_path(s, note) else { return Vec::new() };
    let mut files: Vec<PathBuf> = s
        .graph
        .embeds_of(&this)
        .iter()
        .filter_map(|t| match crate::attachments::resolve_from(s, Some(note), t)? {
            Embedded::Image(p) | Embedded::File(p) => Some(p),
            Embedded::Note(..) => None,
        })
        .collect();
    files.sort();
    files.dedup();
    let file_name = |t: &str| {
        let (path, _, _) = crate::attachments::split_target(t);
        path.rsplit('/').next().unwrap_or_default().to_lowercase()
    };
    let named_elsewhere: std::collections::HashSet<String> = s
        .graph
        .notes()
        .filter(|n| **n != this)
        .flat_map(|n| {
            s.graph
                .embeds_of(n)
                .iter()
                .map(|t| file_name(t))
                .chain(s.graph.outgoing_links(n).iter().map(|l| file_name(&l.target)))
        })
        .collect();
    files.retain(|p| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_lowercase();
        !named_elsewhere.contains(&name)
    });
    files
}

/// A vault path as typed in a list (`/` around it trimmed), checked.
struct VaultPathText;

impl VaultPathText {
    fn clean(raw: &str) -> Result<String, CmdError> {
        Ok(pyrite_model::VaultPath::new(raw.trim().trim_matches('/'))?.as_str().to_string())
    }
}

/// Where a vault's deleted file goes.
pub(crate) enum Bin {
    /// A folder: the vault's `.trash`, or a temporary vault's in the user's cache folder.
    Folder(PathBuf),
    /// The system's trash, at this root.
    System(PathBuf),
    /// Nowhere: deleted for good.
    Gone,
}

/// Where `target` goes, by the setting (a temporary vault writes nothing in its folder: its
/// "vault" trash is in the user's cache folder); `None` outside a vault.
pub(crate) fn bin(s: &Session, target: &Path, permanent: bool) -> Result<Option<Bin>, CmdError> {
    let Some(root) = s.vault_root.as_ref().filter(|root| io::vault_relative(root, target).is_some()) else {
        return Ok(None);
    };
    if permanent {
        return Ok(Some(Bin::Gone));
    }
    Ok(Some(match crate::system_trash::reachable(s.options.deleted_location) {
        DeletedLocation::Permanent => Bin::Gone,
        DeletedLocation::System => match &s.system_trash {
            Some(t) => Bin::System(t.clone()),
            None => {
                return Err(CmdError::Disabled(
                    "this session can't reach the system's trash: choose the vault's .trash folder in Settings › Files and links".into(),
                ));
            }
        },
        DeletedLocation::Vault if s.vault_temporary => match &s.trash {
            Some(t) => Bin::Folder(t.clone()),
            None => {
                return Err(CmdError::Params(
                    "this session keeps no trash for a temporary vault: the file would be deleted for good: pass \"permanent\": true".into(),
                ));
            }
        },
        DeletedLocation::Vault => Bin::Folder(root.join(".trash")),
    }))
}

/// Delete one file or folder: to the trash the setting names, or for good.
pub(crate) fn delete_one(s: &mut Session, target: &Path, permanent: bool) -> CmdResult {
    s.access.check_write(target)?;
    let place = bin(s, target, permanent)?;
    // The index forgets it while its path still resolves; a folder's notes are read again after.
    let folder = io::is_folder(&s.access, target);
    if place.is_some() {
        crate::vault::removed(s, target);
    }
    let trashed = match place {
        Some(Bin::Folder(trash)) => {
            let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("deleted");
            let (stem, ext) = pyrite_model::split_extension(name);
            io::ensure_folder(&s.access, &trash)?;
            let to = io::free_name(&trash, stem, ext);
            Some(io::move_path(&s.access, target, &to)?)
        }
        Some(Bin::System(trash)) => Some(crate::system_trash::put(&s.access, &trash, target)?),
        Some(Bin::Gone) => {
            io::delete_path(&s.access, target)?;
            None
        }
        None if permanent => {
            io::delete_path(&s.access, target)?;
            None
        }
        None => {
            return Err(CmdError::Params(
                "outside a vault a file is deleted for good: pass \"permanent\": true".into(),
            ));
        }
    };
    if folder && s.vault_root.is_some() {
        crate::vault::reindex(s);
    }
    // The tabs showing the deleted note (or a note in the deleted folder) close.
    s.tabs_removed(target);
    if s.tab.path.as_ref().is_some_and(|p| p.starts_with(target))
        || s.tab.canvas.as_ref().is_some_and(|c| c.path.starts_with(target))
        || s.tab.base.as_ref().is_some_and(|b| b.path.starts_with(target))
        || s.tab.media.as_ref().is_some_and(|m| m.path.starts_with(target))
    {
        s.drop_active_tab();
        s.tabs_removed(target);
    }
    Ok(json!({"deleted": target, "trash": trashed}))
}

fn reveal_in_navigation(s: &mut Session, v: Reveal) -> CmdResult {
    let target = match v.path.as_deref() {
        Some(p) => resolve_path(s, p),
        None => {
            s.tab.path.clone().ok_or_else(|| CmdError::Params("`path` is required when no document is open".into()))?
        }
    };
    let canon = s.access.check_read(&target)?;
    // The explorer unfolds the folders holding it, and scrolls to it.
    let rel = s.vault_root.as_ref().and_then(|r| io::vault_relative(r, &canon));
    if let Some(rel) = &rel {
        crate::cmd::explorer::reveal(s, rel);
        if v.show != Some(false) {
            s.workspace.left_view = crate::LeftView::Files;
            s.workspace.left_sidebar = true;
        }
    }
    Ok(json!({"revealed": canon, "path": rel}))
}

/// The folder deleted files go to, for the system's file manager.
fn show_trash(s: &mut Session, _: NoParams) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let folder = match bin(s, &root.join(".trash"), false)? {
        Some(Bin::Folder(f)) => f,
        // The files themselves; `info/` beside them says where they were.
        Some(Bin::System(t)) => t.join("files"),
        Some(Bin::Gone) | None => {
            return Err(CmdError::Disabled(
                "deleted files are deleted for good (Settings › Files and links › Deleted files)".into(),
            ));
        }
    };
    if !io::exists(&s.access, &folder) {
        return Err(CmdError::Disabled("the trash is empty".into()));
    }
    Ok(json!({"folder": folder}))
}

/// A note's name and Markdown, for another app (`file.share`): the open note's as it stands.
fn share(s: &mut Session, v: OptPath) -> CmdResult {
    use pyrite_formats::{Format, MAX_INPUT_BYTES};
    let file = copied_file(s, v.path.as_deref())?;
    let canon = s.access.check_read(&file)?;
    if io::format_of(&canon).ok() != Some(Format::Markdown) {
        return Err(CmdError::Params("only a note is shared, as its text".into()));
    }
    let open = s.tab.path.as_deref().and_then(|p| s.access.check_read(p).ok()).is_some_and(|p| p == canon);
    let text = if open {
        String::from_utf8_lossy(&pyrite_formats::write(Format::Markdown, &s.tab.doc)?).into_owned()
    } else {
        io::read_text(&s.access, &canon, MAX_INPUT_BYTES)?
    };
    let title = canon.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let shared = cut_at_line(&text, crate::desktop::SHARE_MAX);
    Ok(json!({"title": title, "text": shared, "cut": shared.len() < text.len()}))
}

/// `text` cut to at most `max` bytes, at the end of a line when there is one.
pub(crate) fn cut_at_line(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let head = text.get(..end).unwrap_or_default();
    head.rfind('\n').and_then(|i| text.get(..=i)).unwrap_or(head)
}

fn show_in_system_explorer(s: &mut Session, v: OptPath) -> CmdResult {
    let target = match v.path.as_deref() {
        Some(p) => resolve_path(s, p),
        None => {
            s.tab.path.clone().ok_or_else(|| CmdError::Params("`path` is required when no document is open".into()))?
        }
    };
    let canon = s.access.check_read(&target)?;
    let parent = canon.parent().unwrap_or(&canon);
    Ok(json!({"path": canon, "folder": parent}))
}

fn vault_open(s: &mut Session, v: OpenVault) -> CmdResult {
    let raw = &*v.path;
    let path = PathBuf::from(raw);
    let tree = io::scan_vault(&s.access, &path)?;
    let resolved = s.access.check_read(&path)?;
    if s.vault_root.as_ref().is_some_and(|r| *r != resolved) {
        leave_vault(s, v.discard == Some(true))?;
    }
    if s.vault_root.as_ref() != Some(&resolved) {
        s.explorer = crate::cmd::explorer::Explorer::default();
        crate::vault_map::forget(s);
    }
    s.vault_root = Some(resolved.clone());
    let temporary = v.temporary == Some(true);
    s.vault_temporary = temporary;
    // This device's settings folder for the vault, when it chose another than `.pyrite`.
    s.config_folder = s
        .config_folders_file
        .as_deref()
        .and_then(|f| crate::recent::read_config_folders(f).remove(&resolved))
        .filter(|_| !temporary);
    let index = crate::vault::reindex(s);
    let settings = load_settings(s);
    // Best effort: a list that can't be saved never keeps the vault from opening. A temporary
    // vault isn't listed (opened again from the list, it would be an ordinary vault).
    let remembered =
        if temporary { None } else { s.recent_vaults.as_deref().map(|f| crate::recent::record(f, &resolved).is_ok()) };
    // The tabs left open in this vault come back, in a window that shows nothing yet.
    // Read even when they don't come back: the file may be written only once read.
    let mut tabs = Value::Null;
    if s.keep_tabs {
        let fresh = s.tab_count() == 1 && s.tab_is_empty() && !s.tab.dirty;
        s.saved_tabs = None;
        if let Ok(saved) = crate::tabs::saved::read(s)
            && s.options.restore_tabs
            && fresh
        {
            tabs = crate::tabs::saved::restore(s, &saved);
            // Notes opened, not edited: no undo step, not modified.
            s.loaded = true;
        }
    }
    let opened = if s.keep_tabs { open_at_startup(s) } else { Value::Null };
    Ok(
        json!({"vault": resolved, "defaultFile": opened, "temporary": temporary, "tree": tree, "index": index, "appearance": settings.get("appearance"), "options": settings.get("options"), "remembered": remembered, "tabs": tabs}),
    )
}

/// A new vault: its folder, and its settings folder in it (so it is a vault, as the picker
/// says), then opened.
fn vault_create(s: &mut Session, v: NewVault) -> CmdResult {
    let name = v.name.trim();
    if name.is_empty() {
        return Err(CmdError::Params("a vault needs a name".into()));
    }
    if name.starts_with('.') {
        return Err(CmdError::Params("a vault's name can't start with a dot".into()));
    }
    if let Some(c) = crate::model::forbidden_name_char(name) {
        return Err(CmdError::Params(format!("a name can't contain {c:?} (nor any of / \\ : * ? \" < > |)")));
    }
    let parent = match v.parent.strip_prefix('~') {
        Some(rest) => io::home()
            .ok_or_else(|| CmdError::Params("no home folder: give `parent` as an absolute path".into()))?
            .join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(&*v.parent),
    };
    if !parent.is_absolute() {
        return Err(CmdError::Params("`parent` must be an absolute path".into()));
    }
    let dir = parent.join(name);
    if io::exists(&s.access, &dir) {
        return Err(CmdError::Params(format!("{} is already there", dir.display())));
    }
    // The open vault's notes ready to close first: no folder made for a vault that won't open.
    if s.vault_root.is_some() {
        crate::cmd::workspace::ready_to_close_all(s, v.discard == Some(true))?;
    }
    // One level at a time: the access is checked on each (a missing folder can't be resolved).
    if !io::exists(&s.access, &parent) {
        io::create_folder(&s.access, &parent)?;
    }
    let root = io::create_folder(&s.access, &dir)?;
    io::create_folder(&s.access, &root.join(crate::appearance::SETTINGS_DIR))?;
    let mut answer =
        vault_open(s, OpenVault { path: FilePath(root.display().to_string()), discard: v.discard, temporary: None })?;
    if let Some(o) = answer.as_object_mut() {
        o.insert("created".into(), json!(root));
    }
    Ok(answer)
}

/// What Default file to open names, after the tabs that came back, in a tab of its own (best
/// effort: the note may be gone): the note opened, or null.
fn open_at_startup(s: &mut Session) -> Value {
    use crate::options::StartupFile;
    let new_tab = !s.tab_is_empty();
    let answer = match s.options.startup() {
        StartupFile::Last => return Value::Null,
        StartupFile::NewNote => s.run("file.new", &json!({"newTab": new_tab})),
        StartupFile::File => s.run("file.open", &json!({"path": s.options.default_file, "newTab": new_tab})),
        StartupFile::Daily => s.run("tools.openDailyNote", &json!({"newTab": new_tab})),
    };
    if answer.is_err() {
        return Value::Null;
    }
    // Opened, not edited: no undo step, not modified.
    s.loaded = true;
    let root = s.vault_root.clone();
    let path = s.tab.path.clone();
    json!(root.zip(path).and_then(|(root, p)| io::vault_relative(&root, &p)))
}

/// Read the vault's settings from its settings folder: the appearance (themes, snippets), the
/// options, the property types. A temporary vault has none: it starts from the defaults.
pub(crate) fn load_settings(s: &mut Session) -> Value {
    let (appearance, options, options_report) = match s.settings_dir() {
        Some(dir) => {
            let appearance = s.appearance.load(&s.access, &dir);
            let (options, report) = crate::options::Options::load(&s.access, &dir);
            (appearance, options, report)
        }
        None => (json!({"loaded": false}), crate::options::Options::default(), json!({"loaded": false})),
    };
    s.options = options;
    if let Some(root) = s.vault_root.clone() {
        s.property_types = crate::properties::load(&s.access, &root, s.settings_dir().as_deref());
    }
    s.appearance.scan_snippets(&s.access, s.settings_dir().as_deref());
    s.load_plugins();
    s.files_version = s.files_version.wrapping_add(1);
    json!({"appearance": appearance, "options": options_report})
}

/// Another vault opens: the open one's notes close, so that none seems to belong to the new
/// one. Its edited notes are saved first and its tabs stay saved in it (they come back when it
/// opens again); a new note with no file stops the switch unless `discard` gives it up.
fn leave_vault(s: &mut Session, discard: bool) -> Result<(), CmdError> {
    crate::cmd::workspace::ready_to_close_all(s, discard)?;
    if s.keep_tabs {
        crate::tabs::saved::save(s);
    }
    s.close_all_tabs();
    s.saved_tabs = None;
    s.tabs_file = crate::tabs::saved::TabsFile::Unread;
    s.unopened_tabs.clear();
    Ok(())
}

fn keeps_recent(s: &Session) -> Option<&'static str> {
    if s.recent_vaults.is_none() { Some("this session keeps no list of recent vaults") } else { None }
}

fn recent_file(s: &Session) -> Result<PathBuf, CmdError> {
    s.recent_vaults.clone().ok_or_else(|| CmdError::Disabled("this session keeps no list of recent vaults".into()))
}

/// The vaults opened lately, most recent first (the vault picker lists them).
fn vault_recent(s: &mut Session, _: NoParams) -> CmdResult {
    let vaults = crate::recent::read(&recent_file(s)?)?;
    let open = s.vault_root.clone();
    Ok(json!({"vaults": vaults.iter().map(|v| json!({
        "path": v,
        "name": v.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        "exists": io::exists(&s.access, v),
        "open": open.as_ref() == Some(v),
    })).collect::<Vec<_>>()}))
}

/// Open the most recent vault whose folder still exists (what the app and the CLI do at launch).
fn vault_open_last(s: &mut Session, _: NoParams) -> CmdResult {
    let vaults = crate::recent::read(&recent_file(s)?)?;
    let Some(last) = vaults.iter().find(|v| io::exists(&s.access, v)) else {
        return Err(CmdError::Disabled("no recent vault still exists".into()));
    };
    vault_open(s, OpenVault { path: FilePath(last.display().to_string()), discard: None, temporary: None })
}

fn vault_forget(s: &mut Session, v: Folder) -> CmdResult {
    let file = recent_file(s)?;
    let raw = PathBuf::from(&*v.path);
    // The list holds resolved paths: compare with the folder's, when it still exists.
    let path = s.access.check_read(&raw).unwrap_or(raw);
    Ok(json!({"forgotten": crate::recent::forget(&file, &path)?}))
}

/// The folders in a folder, for a vault picker (programmatic calls never open a dialog: the
/// window shows these and runs `vault.open` with the choice).
fn vault_browse(s: &mut Session, v: Browse) -> CmdResult {
    let dir = match v.path.as_deref() {
        Some(p) => PathBuf::from(p),
        None => s.vault_root.clone().or_else(io::home).ok_or_else(|| CmdError::Params("give `path`".into()))?,
    };
    let folders = io::list_folders(&s.access, &dir)?;
    let canon = s.access.check_read(&dir)?;
    Ok(json!({
        "path": canon,
        "parent": canon.parent(),
        "isVault": io::is_vault(&canon),
        "folders": folders.iter().map(|(n, p)| json!({"name": n, "path": p, "isVault": io::is_vault(p)})).collect::<Vec<_>>(),
    }))
}

/// The most folders [`complete_folder`] lists.
const MAX_COMPLETIONS: usize = 200;

/// Complete a folder path as it is typed (the vault picker's field): the folder the typed
/// text names up to its last separator, and its subfolders whose name holds what follows,
/// those that start with it first (case ignored). Each match carries the text Tab writes
/// (the input, the name, a separator: the next level is then listed) and its full path.
fn complete_folder(s: &mut Session, v: CompleteFolder) -> CmdResult {
    let input = v.input.as_str();
    let sep = |c: char| c == '/' || (cfg!(windows) && c == '\\');
    let (head, prefix) = match input.rfind(sep) {
        Some(i) => (input.get(..=i).unwrap_or(""), input.get(i + 1..).unwrap_or("")),
        None if input == "~" => ("~/", ""),
        None => ("", input),
    };
    let home = io::home();
    let dir = match head.strip_prefix('~') {
        Some(rest) => home.clone().map(|h| h.join(rest.trim_start_matches(sep))),
        None if head.is_empty() => home.clone(),
        None if Path::new(head).is_absolute() => Some(PathBuf::from(head)),
        None => home.clone().map(|h| h.join(head)),
    }
    .ok_or_else(|| CmdError::Params("no home folder to start from: type an absolute path".into()))?;
    let head = if input == "~" { "~/" } else { head };
    let wanted = prefix.to_lowercase();
    let mut matches: Vec<(bool, String, PathBuf)> = io::list_folders(&s.access, &dir)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(name, path)| {
            let low = name.to_lowercase();
            let starts = low.starts_with(&wanted);
            (starts || low.contains(&wanted)).then_some((!starts, name, path))
        })
        .collect();
    // Those that start with the typed text first, each group in name order (stable sort).
    matches.sort_by_key(|(later, ..)| *later);
    let total = matches.len();
    let list: Vec<Value> = matches
        .into_iter()
        .take(MAX_COMPLETIONS)
        .map(|(_, name, path)| {
            let complete = format!("{head}{name}{}", std::path::MAIN_SEPARATOR);
            json!({"name": name, "complete": complete, "path": path, "isVault": io::is_vault(&path)})
        })
        .collect();
    Ok(json!({
        "dir": dir,
        "dirExists": io::is_folder(&s.access, &dir),
        "prefix": prefix,
        "matches": list,
        "more": total.saturating_sub(MAX_COMPLETIONS),
    }))
}

/// The vault's folders and notes, for a file explorer.
fn vault_tree(s: &mut Session, _: NoParams) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    Ok(json!({"vault": root, "tree": tree(s)?}))
}

/// `vault.tree`'s tree, as it is: the file explorer's, read again after every change of the
/// files. (Through JSON, a vault of 20,000 notes took 23 ms, of which 5 to read the disk.)
///
/// # Errors
/// Without a vault, or when its folder can't be read.
pub fn tree(s: &Session) -> Result<Option<pyrite_model::VaultItem>, CmdError> {
    let root = s.vault_root.as_ref().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let tree = io::scan_vault_sorted(&s.access, root, s.options.file_sort)?;
    Ok(if s.options.show_all_types { Some(tree) } else { crate::cmd::explorer::known_only(tree) })
}

fn vault_folders(s: &mut Session, _: NoParams) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let tree = io::scan_vault(&s.access, &root)?;
    let below = tree.folders().map(|f| f.as_str().to_string());
    let folders: Vec<String> = std::iter::once(String::new()).chain(below).collect();
    Ok(json!({"folders": folders}))
}

fn vault_new_folder(s: &mut Session, v: Folder) -> CmdResult {
    let raw = &*v.path;
    let path = resolve_path(s, raw);
    let created = io::create_folder(&s.access, &path)?;
    Ok(json!({"folder": created}))
}

fn vault_move_file(s: &mut Session, v: Move) -> CmdResult {
    let from = match v.from.as_deref() {
        Some(raw) => resolve_path(s, raw),
        None => s.tab.path.clone().ok_or_else(|| CmdError::Disabled("no file is open: give `from`".into()))?,
    };
    // Where to? The folders to choose from: the same list wherever the move was asked from
    // (the palette, a file's menu, an agent).
    if v.to.is_none() && v.folder.is_none() {
        let mut answer = vault_folders(s, NoParams {})?;
        if let Some(o) = answer.as_object_mut() {
            o.insert("from".into(), json!(from));
        }
        return Ok(answer);
    }
    let to = match (v.to.as_deref(), v.folder.as_deref()) {
        (Some(to), _) => resolve_path(s, to),
        (None, Some(folder)) => {
            let root = s.vault_root.clone().ok_or_else(|| CmdError::Params("`folder` needs an open vault".into()))?;
            let folder = folder.trim().trim_matches('/');
            let dir = if folder.is_empty() { root } else { root.join(pyrite_model::VaultPath::new(folder)?.as_str()) };
            let name = from.file_name().ok_or_else(|| CmdError::Params("`from` has no file name".into()))?;
            dir.join(name)
        }
        (None, None) => return Err(CmdError::Params("`to` or `folder` is required".into())),
    };
    if to == from {
        return Err(CmdError::Params("the file is already there".into()));
    }

    let relink = plan_relink(s, &from, v.update_links);
    relocate(s, &from, &to, relink)
}

fn update_moved_links(s: &mut Session, v: UpdateMoved) -> CmdResult {
    if !crate::relink::any_left(&s.links_left) {
        return Err(CmdError::Failed("no rename or move left links to update".into()));
    }
    Ok(crate::relink::update_left(s, v.update != Some(false)))
}

/// What a rename or move of `from` will do with the links to it, found before it moves (the
/// index still knows the old paths): rewrite them (`true`) or leave them for the user to decide
/// (`false`). `updateLinks` decides, else the "Always update internal links" setting, whose off
/// asks, as in Obsidian. `None`: nothing links to it, or `updateLinks` is false.
fn plan_relink(s: &mut Session, from: &std::path::Path, update: Option<bool>) -> Option<(crate::relink::Before, bool)> {
    if update == Some(false) {
        return None;
    }
    let plan = crate::relink::before(s, from)?;
    Some((plan, update.unwrap_or(s.options.update_links)))
}

/// Once the file is at `to`: rewrite the links (`linksUpdated`), or keep the plan and answer
/// what it would rewrite (`linksLeft`: the window asks; `vault.updateMovedLinks` does it). A
/// move with nothing to decide forgets the plans of the moves before it.
fn finish_relink(
    s: &mut Session,
    from: &std::path::Path,
    plan: Option<(crate::relink::Before, bool)>,
    to: &std::path::Path,
    answer: &mut Value,
) {
    let (key, value) = match plan {
        Some((plan, true)) => {
            s.links_left.clear();
            ("linksUpdated", crate::relink::after(s, plan, to))
        }
        Some((plan, false)) => ("linksLeft", crate::relink::leave(s, from, Some(plan), to)),
        None => {
            // Noted all the same: moved with others, it carries their plans along.
            crate::relink::leave(s, from, None, to);
            ("linksUpdated", Value::Null)
        }
    };
    if let Some(o) = answer.as_object_mut() {
        o.insert(key.into(), value);
    }
}

/// The open notes follow a file or folder that moved: the active one and the other tabs'.
fn follow_move(s: &mut Session, from: &std::path::Path, to: &std::path::Path) {
    if let Some(p) = s.tab.path.as_deref().and_then(|p| crate::tabs::moved_path(p, from, to)) {
        s.tab.path = Some(p);
    }
    s.tabs_moved(from, to);
}

/// Copy a file into the attachments folder (a free name: `name 1.png`…) and embed it.
fn add_attachment(s: &mut Session, v: Attachment) -> CmdResult {
    let source = PathBuf::from(&*v.source);
    let dir = crate::attachments::folder(s).ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| CmdError::Params("`source` has no file name".into()))?;
    let (stem, ext) = pyrite_model::split_extension(name);
    io::ensure_folder(&s.access, &dir)?;
    let dest = io::free_name(&dir, &crate::appearance::file_name(stem), ext);
    if io::vault_relative(&root, &dest).is_none() {
        return Err(CmdError::Params("the attachments folder must be inside the vault".into()));
    }
    let copied = io::copy_file(&s.access, &source, &dest)?;
    s.files_version = s.files_version.wrapping_add(1);
    embed_file(s, &copied, v.insert != Some(false))
}

/// Embed `file`, a file of the vault, at the caret of the open note (when `insert`), by the
/// shortest link that finds it: its name, else its path in the vault. Answers its `path` in the
/// vault and the `embed`.
pub(crate) fn embed_file(s: &mut Session, file: &std::path::Path, insert: bool) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let file_name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let rel = io::vault_relative(&root, file).unwrap_or_else(|| file_name.clone());
    let link = match crate::attachments::resolve(s, &file_name) {
        Some(
            crate::attachments::Embedded::Image(p)
            | crate::attachments::Embedded::File(p)
            | crate::attachments::Embedded::Note(p, _),
        ) if p == file => file_name,
        _ => rel.clone(),
    };
    let embed = format!("![[{link}]]");
    if insert {
        crate::cmd::text::delete_selection(s)?;
        let end = s.tab.doc.insert_text(s.tab.sel.focus, &embed)?;
        s.tab.sel = Selection::caret(end);
    }
    Ok(json!({"path": rel, "embed": embed}))
}

fn resolve_embed(s: &mut Session, v: Embed) -> CmdResult {
    use crate::attachments::Embedded;
    let target = &*v.target;
    let (_, heading, width) = crate::attachments::split_target(target);
    let rel = |p: &std::path::Path| s.vault_root.as_ref().and_then(|r| io::vault_relative(r, p));
    Ok(match crate::attachments::resolve(s, target) {
        Some(Embedded::Image(p)) => json!({"kind": "image", "path": rel(&p), "width": width}),
        Some(Embedded::Note(p, _)) => json!({"kind": "note", "path": rel(&p), "heading": heading}),
        Some(Embedded::File(p)) => json!({"kind": "file", "path": rel(&p)}),
        None => json!({"kind": "missing"}),
    })
}

/// Lay the note out on pages and write a PDF (`crate::pdf`).
fn export_pdf(s: &mut Session, v: ExportPdf) -> CmdResult {
    let (w, h) = match v.page_size.unwrap_or(PageSize::A4) {
        PageSize::A4 => crate::pdf::A4,
        PageSize::Letter => crate::pdf::LETTER,
    };
    let page = if v.landscape == Some(true) { (h, w) } else { (w, h) };
    let margin = match v.margins.unwrap_or(Margins::Default) {
        Margins::Default => crate::pdf::MARGIN,
        Margins::Small => crate::pdf::MARGIN / 2.0,
        Margins::None => 0.0,
    };
    let name = s
        .tab
        .path
        .as_ref()
        .and_then(|p| p.file_stem())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| if s.tab.doc.title.is_empty() { "Untitled".into() } else { s.tab.doc.title.clone() });
    let dest = match v.path.as_deref() {
        Some(p) if !p.trim().is_empty() => resolve_path(s, p),
        Some(_) => return Err(CmdError::Params("`path` is empty".into())),
        None => match &s.tab.path {
            Some(p) => p.with_extension("pdf"),
            None => s
                .vault_root
                .clone()
                .map(|r| r.join(format!("{}.pdf", crate::appearance::file_name(&name))))
                .ok_or_else(|| CmdError::Params("give `path`".into()))?,
        },
    };
    let opts = crate::pdf::Options {
        page,
        title: (v.title != Some(false)).then_some(name),
        font_size: v.font_size.filter(|f| f.is_finite()).map_or(11.0, |f| f as f32),
        // The theme's colours (code tokens, callouts), in its light scheme: paper is white.
        palette: crate::pdf::Palette::of(&s.appearance),
        pictures: crate::pdf::load_pictures(s, &s.tab.doc),
        page_numbers: v.page_numbers == Some(true),
        margin,
        strict_line_breaks: s.options.strict_line_breaks,
        serif: v.typeface != Some(Typeface::Sans),
    };
    let (bytes, pages) = crate::pdf::export(&s.tab.doc, &opts)?;
    let written = io::write_bytes(&s.access, &dest, &bytes)?;
    s.files_version = s.files_version.wrapping_add(1);
    Ok(json!({"path": written, "pages": pages, "bytes": bytes.len()}))
}

fn save_as(s: &mut Session, v: SaveAs) -> CmdResult {
    save(s, Save { path: Some(v.path) })
}
