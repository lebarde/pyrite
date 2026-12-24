//! The file explorer's commands: folders folded and unfolded, several files selected and moved
//! at once (what dragging does), the note shown in its folder; and the settings of Files and
//! links that are about files (excluded files, deleted files, the settings folder).
//!
//! The explorer's state lives in the session ([`Explorer`]), so that an agent sees and drives
//! what the window shows.

use crate::shows::Shows;
use std::collections::BTreeSet;

use pyrite_model::{VaultItem, VaultPath};
use serde_json::{Value, json};

use crate::options::DeletedLocation;
use crate::params::{FilePath, NoParams, Toggle};
use crate::{CmdError, CmdResult, CommandSpec, Session, io, params};

/// What the file explorer shows of the vault, beyond its files.
#[derive(Clone, Debug, Default)]
pub struct Explorer {
    /// The folded folders, by vault path.
    pub collapsed: BTreeSet<String>,
    /// The selected files and folders, by vault path.
    pub selected: BTreeSet<String>,
    /// A row to scroll to (Reveal in Navigation); the window takes it.
    pub revealed: Option<String>,
}

crate::choice! {
    pub enum SelectMode {
        /// these alone
        Set = "set",
        /// these too
        Add = "add",
        /// each in or out
        Toggle = "toggle",
        /// none
        Clear = "clear",
    }
}

params! {
    pub struct SetAttachmentDeletion {
        value: crate::options::AttachmentDeletion,
    }
}

params! {
    pub struct Select {
        /// Files or folders of the vault.
        paths: Option<Vec<String>>,
        mode: Option<SelectMode> = "set",
    }
}

params! {
    pub struct MoveMany {
        /// Files or folders of the vault (default: the selection).
        paths: Option<Vec<String>>,
        /// Into this folder of the vault, "" for its root.
        folder: String,
        /// Rewrite the links to them. Default: the setting (off: they stay, answered as
        /// `linksLeft` for `vault.updateMovedLinks`).
        update_links: Option<bool>,
    }
}

params! {
    pub struct ToggleFolder {
        /// A folder of the vault.
        path: String,
        /// Default: the other way.
        open: Option<bool>,
    }
}

params! {
    pub struct SetDeleted {
        location: DeletedLocation,
    }
}

params! {
    pub struct SetExcluded {
        /// Each a path's start (`Archive/`) or a `/regular expression/`; [] for none.
        paths: Vec<String>,
    }
}

params! {
    pub struct ConfigFolder {
        /// A folder name starting with a dot, at the vault's root; "" for `.pyrite`.
        folder: String,
    }
}

params! {
    pub struct DefaultFile {
        /// A note of the vault (`open` becomes `file`), "" for none; default: the notes to
        /// choose from.
        path: Option<String>,
        /// What the vault opens on; `file` without `path`: the notes to choose from.
        open: Option<crate::options::StartupFile>,
    }
}

params! {
    pub struct Outside {
        /// A file of the computer, by its full path (a relative one is the vault's); without
        /// it, the window asks with the system's file dialog.
        path: Option<FilePath>,
    }
}

params! {
    pub struct PathOnly {
        /// A file (in the vault when relative); default: the open note.
        path: Option<FilePath>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("files.expandAll", "Expand All", "File › Explorer", expand_all).keeps_document(),
        CommandSpec::new("files.collapseAll", "Collapse All", "File › Explorer", collapse_all).keeps_document(),
        CommandSpec::new("files.toggleFolder", "Fold or Unfold Folder", "File › Explorer", toggle_folder)
            .not_in_palette()
            .example(r#"{"path": "Projects"}"#)
            .keeps_document(),
        CommandSpec::new("files.select", "Select Several Files", "File › Explorer", select)
            .note("the selection Move and Delete act on; the explorer selects with Mod+click and Shift+click")
            .example(r#"{"paths": ["a.md", "b.md"], "mode": "add"}"#)
            .keeps_document(),
        CommandSpec::new("files.moveDragged", "Move Files into Folder", "File › Explorer", move_dragged)
            .not_in_palette()
            .note("what dragging rows onto a folder does; links follow as for Move File")
            .example(r#"{"paths": ["a.md", "Old"], "folder": "Archive"}"#),
        CommandSpec::new("file.openToRight", "Open to the Right", "File › Explorer", open_to_right)
            .files()
            .example(r#"{"path": "example.md"}"#)
            .loads(),
        CommandSpec::new("file.openInDefaultApp", "Open in Default App", "File › Explorer", open_in_default_app)
            .shows(Shows::System("path"))
            .note("the window opens the file with the system's program for its type")
            .example(r#"{"path": "picture.png"}"#)
            .keeps_document(),
        CommandSpec::new("files.setAutoReveal", "Auto-reveal the Active File", "Settings › Files and links", |s, v: Toggle| {
            toggled(s, v, "autoReveal", |o| &mut o.auto_reveal)
        })
        .example(r#"{"value": true}"#)
        .keeps_document(),
        CommandSpec::new("files.setConfirmDelete", "Confirm File Deletion", "Settings › Files and links", |s, v: Toggle| {
            toggled(s, v, "confirmDelete", |o| &mut o.confirm_delete)
        })
        .example(r#"{"value": false}"#)
        .keeps_document(),
        CommandSpec::new("files.setDeleteAttachments", "Delete Attachments with the Note", "Settings › Files and links", set_delete_attachments)
        .note("what deleting a note does with the pictures and files it embeds that no other note names: `ask` (the note goes and Delete File answers them as `attachmentsLeft`: the window asks whether they go too), `always` or `never`")
        .example(r#"{"value": "always"}"#)
        .keeps_document(),
        CommandSpec::new("file.openOutside", "Open a File from Outside the Vault", "File", open_outside)
            .shows(Shows::Asks(&["path"], crate::shows::Dialog::OpenFile))
            .note("a note, a canvas, a picture or a PDF anywhere on the computer, in a tab (a new one unless the tab shown is empty); it stays where it is, out of the vault's index: no link leads to it, its own links lead into the vault; answers `outside`")
            .example(r#"{"path": "example.md"}"#)
            .files()
            .loads(),
        CommandSpec::new("files.setDefaultFile", "Default File to Open", "Settings › Files and links", set_default_file)
            .shows(Shows::Picks("path", crate::shows::List::Files))
            .note("what the vault opens on in the window: `last` (the tabs left open, with Reopen tabs at startup), `new` (a new note), `file` (the note at `path`) or `daily` (today's daily note); after the tabs that come back, in a tab of its own")
            .example(r#"{"open": "daily"}"#)
            .keeps_document(),
        CommandSpec::new("files.setShowAllTypes", "Show All File Types", "Settings › Files and links", set_show_all)
            .example(r#"{"value": false}"#)
            .keeps_document(),
        CommandSpec::new("files.setDeletedLocation", "Deleted Files", "Settings › Files and links", set_deleted)
            .example(r#"{"location": "system"}"#)
            .keeps_document(),
        CommandSpec::new("files.setExcluded", "Excluded Files", "Settings › Files and links", set_excluded)
            .not_in_palette()
            .note("left out of search, the graph and unlinked mentions, listed last by the Quick Switcher and link suggestions")
            .example(r#"{"paths": ["Archive/", "/\\.excalidraw/"]}"#)
            .keeps_document(),
        CommandSpec::new("files.setConfigFolder", "Override Config Folder", "Settings › Files and links", set_config_folder)
            .note("this device's choice: kept in the user's cache folder, not in the vault; the settings are read again from the new folder")
            .example(r#"{"folder": ".pyrite-laptop"}"#)
            .when(|s| if s.vault_root.is_some() && !s.vault_temporary { None } else { Some("open a vault first (a temporary vault has no settings folder)") })
            .keeps_document(),
        CommandSpec::new("vault.rebuildCache", "Rebuild Vault Cache", "Settings › Files and links", rebuild_cache)
            .files()
            .note("every note read again from its file: links, tags, headings, the search's index")
            .when(|s| if s.vault_root.is_some() { None } else { Some("open a vault first") })
            .keeps_document(),
    ]
}

fn root(s: &Session) -> Result<std::path::PathBuf, CmdError> {
    s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))
}

/// A vault path as typed (`/` around it trimmed), checked.
fn vault_path(raw: &str) -> Result<String, CmdError> {
    Ok(VaultPath::new(raw.trim().trim_matches('/'))?.as_str().to_string())
}

/// Every folder of the vault, by path (the root left out).
fn folders(s: &Session) -> Result<Vec<String>, CmdError> {
    let tree = io::scan_vault(&s.access, &root(s)?)?;
    let mut out: Vec<String> = tree.folders().map(|f| f.as_str().to_string()).collect();
    out.sort();
    Ok(out)
}

fn expand_all(s: &mut Session, _: NoParams) -> CmdResult {
    let unfolded = s.explorer.collapsed.len();
    s.explorer.collapsed.clear();
    Ok(json!({"unfolded": unfolded}))
}

fn collapse_all(s: &mut Session, _: NoParams) -> CmdResult {
    let all = folders(s)?;
    s.explorer.collapsed.extend(all);
    Ok(json!({"folded": s.explorer.collapsed.len()}))
}

fn toggle_folder(s: &mut Session, v: ToggleFolder) -> CmdResult {
    let path = vault_path(&v.path)?;
    if !io::is_folder(&s.access, &root(s)?.join(&path)) {
        return Err(CmdError::Params(format!("no folder `{path}` in the vault")));
    }
    let open = v.open.unwrap_or_else(|| s.explorer.collapsed.contains(&path));
    if open {
        s.explorer.collapsed.remove(&path);
    } else {
        s.explorer.collapsed.insert(path.clone());
    }
    Ok(json!({"path": path, "open": open}))
}

/// The folders holding `path` unfold, and the explorer scrolls to it.
pub(crate) fn reveal(s: &mut Session, path: &str) {
    let mut at = path;
    while let Some((parent, _)) = at.rsplit_once('/') {
        s.explorer.collapsed.remove(parent);
        at = parent;
    }
    s.explorer.revealed = Some(path.to_string());
}

fn select(s: &mut Session, v: Select) -> CmdResult {
    let root = root(s)?;
    let mut paths = Vec::new();
    for raw in v.paths.unwrap_or_default() {
        let p = vault_path(&raw)?;
        if !io::exists(&s.access, &root.join(&p)) {
            return Err(CmdError::Params(format!("no file or folder `{p}` in the vault")));
        }
        paths.push(p);
    }
    let sel = &mut s.explorer.selected;
    match v.mode.unwrap_or(SelectMode::Set) {
        SelectMode::Set => *sel = paths.into_iter().collect(),
        SelectMode::Add => sel.extend(paths),
        SelectMode::Toggle => {
            for p in paths {
                if !sel.remove(&p) {
                    sel.insert(p);
                }
            }
        }
        SelectMode::Clear => sel.clear(),
    }
    Ok(json!({"selected": s.explorer.selected}))
}

/// `paths` without those inside another of them (moving or deleting a folder takes what it
/// holds).
pub(crate) fn outermost(mut paths: Vec<String>) -> Vec<String> {
    paths.sort();
    paths.dedup();
    let mut out: Vec<String> = Vec::new();
    for p in paths {
        let inside = out.iter().any(|o| p.strip_prefix(o.as_str()).is_some_and(|rest| rest.starts_with('/')));
        if !inside {
            out.push(p);
        }
    }
    out
}

/// Move several files and folders into one folder, each as Move File does (its links follow).
/// A file already there is left; a folder can't go inside itself. What fails is said, the rest
/// moves.
fn move_dragged(s: &mut Session, v: MoveMany) -> CmdResult {
    let root = root(s)?;
    let folder = v.folder.trim().trim_matches('/');
    let folder = if folder.is_empty() { String::new() } else { vault_path(folder)? };
    if !folder.is_empty() && !io::is_folder(&s.access, &root.join(&folder)) {
        return Err(CmdError::Params(format!("no folder `{folder}` in the vault")));
    }
    let wanted = match v.paths {
        Some(p) => p.iter().map(|p| vault_path(p)).collect::<Result<Vec<_>, _>>()?,
        None => s.explorer.selected.iter().cloned().collect(),
    };
    if wanted.is_empty() {
        return Err(CmdError::Params("nothing to move: give `paths` or select files first".into()));
    }
    let (mut moved, mut failed, mut links) = (Vec::new(), Vec::new(), 0u64);
    // Each move forgets the moves before it: they are gathered here for one question.
    let mut left = Vec::new();
    let count = |r: &Value| r.get("linksUpdated").and_then(|l| l.get("links")).and_then(Value::as_u64).unwrap_or(0);
    for path in outermost(wanted) {
        let parent = pyrite_model::split_folder(&path).0;
        if parent == folder {
            continue;
        }
        if folder == path || folder.strip_prefix(path.as_str()).is_some_and(|r| r.starts_with('/')) {
            failed.push(json!({"path": path, "error": "a folder can't go inside itself"}));
            continue;
        }
        let params = json!({"from": path, "folder": folder, "updateLinks": v.update_links});
        match s.run("vault.moveFile", &params) {
            Ok(r) => {
                links = links.saturating_add(count(&r));
                left.append(&mut s.links_left);
                let to = r
                    .get("to")
                    .and_then(Value::as_str)
                    .and_then(|t| io::vault_relative(&root, std::path::Path::new(t)));
                moved.push(json!({"from": path, "to": to}));
            }
            Err(e) => failed.push(json!({"path": path, "error": e.to_string()})),
        }
    }
    if moved.is_empty() && !failed.is_empty() {
        let first = failed.first().and_then(|f| f.get("error")).and_then(Value::as_str).unwrap_or("");
        return Err(CmdError::Failed(format!("nothing moved: {first}")));
    }
    s.explorer.selected.clear();
    s.links_left = if crate::relink::any_left(&left) { left } else { Vec::new() };
    let mut answer = json!({"moved": moved, "failed": failed, "linksUpdated": links});
    if let (true, Some(o)) = (crate::relink::any_left(&s.links_left), answer.as_object_mut()) {
        o.insert("linksLeft".into(), crate::relink::left_counts(&s.links_left));
    }
    Ok(answer)
}

/// A path as the file commands read it: in the vault when relative.
fn file_of(s: &Session, path: Option<&str>) -> Result<std::path::PathBuf, CmdError> {
    match path {
        Some(p) if std::path::Path::new(p).is_absolute() => Ok(p.into()),
        Some(p) => Ok(s.vault_root.as_ref().map_or_else(|| p.into(), |r| r.join(p))),
        None => s.tab.path.clone().ok_or_else(|| CmdError::Params("`path` is required when no note is open".into())),
    }
}

/// A new pane at the right, the file in it.
fn open_to_right(s: &mut Session, v: PathOnly) -> CmdResult {
    let file = file_of(s, v.path.as_deref())?;
    let canon = s.access.check_read(&file)?;
    s.run("workspace.splitVertical", &json!({}))?;
    let pane_tab = s.tab_id();
    let opened = s.run("file.open", &json!({"path": canon}));
    // The note was open already (its tab came forward), or it failed: the new pane goes.
    if (s.tab_id() != pane_tab || opened.is_err())
        && let Some(i) = s.tab_index(pane_tab)
    {
        let _ = s.run("workspace.closeTab", &json!({"index": i}));
    }
    let mut r = opened?;
    if let Some(o) = r.as_object_mut() {
        o.insert("split".into(), json!(s.panes().pane_count() > 1));
    }
    Ok(r)
}

/// The engine names the file; the window asks the system to open it.
fn open_in_default_app(s: &mut Session, v: PathOnly) -> CmdResult {
    let file = file_of(s, v.path.as_deref())?;
    let canon = s.access.check_read(&file)?;
    if !io::exists(&s.access, &canon) {
        return Err(CmdError::Params(format!("no file {}", file.display())));
    }
    Ok(json!({"path": canon}))
}

fn open_outside(s: &mut Session, v: Outside) -> CmdResult {
    let path = v.path.ok_or_else(|| CmdError::Params("give `path`, the file's full path".into()))?;
    let file = super::file::resolve_path(s, &path);
    let new_tab = !s.tab_is_empty();
    let mut answer = s.run("file.open", &json!({"path": file.display().to_string(), "newTab": new_tab}))?;
    let inside = s.vault_root.as_deref().is_some_and(|root| io::vault_relative(root, &file).is_some());
    if let Some(o) = answer.as_object_mut() {
        o.insert("outside".into(), json!(!inside));
    }
    Ok(answer)
}

/// The choice of what the vault opens on, and the note for `file`.
fn set_default_file(s: &mut Session, v: DefaultFile) -> CmdResult {
    use crate::options::StartupFile;
    let open = match (v.path, v.open) {
        (Some(raw), open) if raw.trim().is_empty() => {
            s.options.default_file = String::new();
            // No note left to open: back to the tabs.
            open.filter(|o| *o != StartupFile::File).unwrap_or(StartupFile::Last)
        }
        (Some(raw), _) => {
            s.options.default_file = vault_path(&raw)?;
            StartupFile::File
        }
        (None, None | Some(StartupFile::File)) => return super::file::files_to_choose(s, |p| p.ends_with(".md")),
        (None, Some(open)) => open,
    };
    s.options.default_file_type = Some(open);
    let file = s.options.default_file.clone();
    done(s, json!({ "open": open.as_str(), "defaultFile": file }))
}

fn toggled(s: &mut Session, v: Toggle, name: &str, field: fn(&mut crate::options::Options) -> &mut bool) -> CmdResult {
    let option = field(&mut s.options);
    *option = v.value.unwrap_or(!*option);
    let value = *option;
    done(s, json!({ name: value }))
}

fn done(s: &Session, mut v: Value) -> CmdResult {
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    if let Some(o) = v.as_object_mut() {
        o.insert("settings".into(), report);
    }
    Ok(v)
}

fn set_delete_attachments(s: &mut Session, v: SetAttachmentDeletion) -> CmdResult {
    s.options.delete_attachments = v.value;
    done(s, json!({"deleteAttachments": v.value.as_str()}))
}

fn set_show_all(s: &mut Session, v: Toggle) -> CmdResult {
    s.options.show_all_types = v.value.unwrap_or(!s.options.show_all_types);
    // The explorer reads the tree again.
    s.files_version = s.files_version.wrapping_add(1);
    done(s, json!({"showAllTypes": s.options.show_all_types}))
}

fn set_deleted(s: &mut Session, v: SetDeleted) -> CmdResult {
    if v.location == DeletedLocation::System && !crate::system_trash::supported() {
        return Err(CmdError::Disabled(
            "Pyrite can't reach this system's trash yet: choose the vault's .trash folder".into(),
        ));
    }
    s.options.deleted_location = v.location;
    done(s, json!({"location": v.location}))
}

fn set_excluded(s: &mut Session, v: SetExcluded) -> CmdResult {
    s.options.excluded = crate::excluded::clean(&v.paths)?;
    s.files_version = s.files_version.wrapping_add(1);
    done(s, json!({"excluded": s.options.excluded}))
}

/// A settings folder's name: one name at the vault's root, starting with a dot (the file
/// explorer, search and the index skip such folders, as they skip `.pyrite`).
pub fn config_folder_name(raw: &str) -> Result<String, CmdError> {
    let name = raw.trim();
    if name.len() > crate::options::MAX_SETTING {
        return Err(CmdError::Params(format!("`folder` is at most {} bytes", crate::options::MAX_SETTING)));
    }
    let rest = name.strip_prefix('.').unwrap_or("");
    if rest.is_empty() || rest.starts_with('.') {
        return Err(CmdError::Params("the settings folder's name starts with a dot: .pyrite-laptop".into()));
    }
    if let Some(c) = pyrite_model::forbidden_name_char(name) {
        return Err(CmdError::Params(format!("a folder's name can't contain {c:?}")));
    }
    Ok(name.to_string())
}

/// This device reads the vault's settings from another folder: the choice is kept for the
/// device, and the settings are read again from there (a new folder starts from the defaults;
/// nothing is copied, as in Obsidian).
fn set_config_folder(s: &mut Session, v: ConfigFolder) -> CmdResult {
    let vault = root(s)?;
    let folder = if v.folder.trim().is_empty() || v.folder.trim() == crate::appearance::SETTINGS_DIR {
        None
    } else {
        Some(config_folder_name(&v.folder)?)
    };
    let remembered = match &s.config_folders_file {
        Some(f) => crate::recent::write_config_folder(f, &vault, folder.as_deref()).map(|()| true)?,
        None => false,
    };
    s.config_folder = folder;
    let report = crate::cmd::file::load_settings(s);
    let shown = s.config_folder.clone().unwrap_or_else(|| crate::appearance::SETTINGS_DIR.to_string());
    Ok(json!({"folder": shown, "remembered": remembered, "settings": report}))
}

/// Read every note of the vault again from its file.
fn rebuild_cache(s: &mut Session, _: NoParams) -> CmdResult {
    let index = crate::vault::reindex(s);
    s.files_version = s.files_version.wrapping_add(1);
    Ok(json!({"index": index}))
}

/// Whether the explorer lists a file whose name is `name` when only the types Pyrite knows are
/// shown: notes, canvases, bases, the formats it opens, pictures and the media a canvas holds.
pub fn known_type(name: &str) -> bool {
    let ext = pyrite_model::split_extension(name).1.to_ascii_lowercase();
    if ext.is_empty() {
        return false;
    }
    ext == "canvas"
        || ext == "base"
        || crate::attachments::MEDIA.contains(&ext.as_str())
        || pyrite_formats::Format::from_extension(&ext).is_ok()
}

/// The tree without the files [`known_type`] leaves out (folders stay, even emptied).
pub fn known_only(item: VaultItem) -> Option<VaultItem> {
    match item {
        VaultItem::Folder { path, name, children } => {
            Some(VaultItem::Folder { path, name, children: children.into_iter().filter_map(known_only).collect() })
        }
        VaultItem::Note { ref name, .. } => known_type(name).then_some(item),
    }
}
