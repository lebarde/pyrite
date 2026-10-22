//! File and Vault commands. They never touch the file system themselves: `crate::io` does,
//! under the session's `FileAccess`. Programmatic calls never open a dialog: the UI asks for
//! a path and then runs the same command with it.

use std::path::PathBuf;

use pyrite_model::Document;
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, io, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("file.new", "New Note", "File", new).files()
            .key("Mod+N")
            .params(r#"{"folder"?: string (in the vault; default: the "location for new notes" setting), "name"?: string (default "Untitled"), "discard"?: bool (drop an unsaved new note)} (with a vault: a new file, opened)"#)
            .loads(),
        CommandSpec::new("file.open", "Open", "File", open).files()
            .key("Mod+Shift+O")
            .params(r#"{"path": string, "newTab"?: bool, "discard"?: bool (drop an unsaved new note)} (a note open in another tab: that tab becomes active)"#)
            .example(r#"{"path": "example.md"}"#)
            .loads(),
        CommandSpec::new("file.save", "Save", "File", save).files()
            .key("Mod+S")
            .params(r#"{"path"?: string (default: the document's file)}"#)
            .example(r#"{"path": "example.md"}"#)
            .pure(),
        CommandSpec::new("file.saveAs", "Save As", "File", save).files()
            .key("Mod+Shift+S")
            .params(r#"{"path": string}"#)
            .example(r#"{"path": "example.txt"}"#)
            .pure(),
        CommandSpec::new("file.resolveConflict", "Resolve Conflict with Disk", "File", resolve_conflict).files()
            .params(r#"{"keep": "mine" | "disk" | "both"} (the open note changed outside Pyrite while edited here: write mine over it, load the disk's, or keep both — mine goes to "<name> (conflict <date>).md")"#)
            .example(r#"{"keep": "both"}"#)
            .when(|s| if s.disk.conflict.is_some() { None } else { Some("the note is not in conflict with its file") })
            .no_history(),
        CommandSpec::new("vault.refresh", "Check for Outside Changes", "File › Vault", vault_refresh)
            .params(r#"{} (reload the open notes changed by other programs, flag a conflict for an edited one, index the vault's changed notes again; the window runs it when it gets the focus back)"#)
            .no_history(),
        CommandSpec::new("file.rename", "Rename File", "File › Operations", rename).files()
            .key("F2")
            .params(r#"{"to": string, "from"?: string, "updateLinks"?: bool (default: the setting, on)}"#)
            .example(r#"{"from": "old.md", "to": "renamed.md"}"#),
        CommandSpec::new("file.delete", "Delete File", "File › Operations", delete).files()
            .params(r#"{"path"?: string, "permanent"?: bool (outside a vault: required)} (a vault's file goes to its .trash folder)"#)
            .example(r#"{"path": "old.md"}"#),
        CommandSpec::new("file.revealInNavigation", "Reveal in Navigation", "File › Operations", reveal_in_navigation).files()
            .params(r#"{"path"?: string}"#)
            .example(r#"{"path": "example.md"}"#)
            .pure(),
        CommandSpec::new(
            "file.showInSystemExplorer",
            "Show in System Explorer",
            "File › Operations",
            show_in_system_explorer,
        ).files()
        .params(r#"{"path"?: string}"#)
        .example(r#"{"path": "example.md"}"#)
        .pure(),
        CommandSpec::new("file.exportPdf", "Export to PDF", "File › Export", export_pdf).files()
            .params(r#"{"path"?: string (default: next to the note, with .pdf; relative: in the vault), "pageSize"?: "a4" | "letter", "fontSize"?: n (points, default 11), "title"?: bool (default true: the note's name on top), "pageNumbers"?: bool (default false: "n / N" at the foot of each page)} (pictures embedded alone on a line are drawn)"#)
            .when(|s| if s.tab.path.is_some() || s.vault_root.is_some() { None } else { Some("save the note first (or run it with `path` from a vault)") })
            .pure(),
        CommandSpec::new("file.copyUrl", "Copy Pyrite URL", "File › Copy Path", copy_url).files()
            .params(COPY_PARAMS)
            .example(r#"{"path": "example.md"}"#)
            .pure(),
        CommandSpec::new("file.copyPath", "Copy Path from Vault Folder", "File › Copy Path", copy_path).files()
            .params(COPY_PARAMS)
            .example(r#"{"path": "example.md"}"#)
            .pure(),
        CommandSpec::new("file.copySystemPath", "Copy Path from System Root", "File › Copy Path", copy_system_path).files()
            .params(COPY_PARAMS)
            .example(r#"{"path": "example.md"}"#)
            .pure(),
        CommandSpec::new("file.addAttachment", "Add Attachment", "File › Attachments", add_attachment).files()
            .params(r#"{"source": string (a file to copy into the vault's attachments folder), "insert"?: bool (default true: embed it at the caret, `![[name]]`)}"#)
            .when(|s| if s.vault_root.is_some() { None } else { Some("open a vault first") }),
        CommandSpec::new("link.resolveEmbed", "Resolve Embed", "Links › Embeds", resolve_embed)
            .params(r#"{"target": string (what follows `![[`, or a Markdown image's address)} (the file it shows: an image, a note, another file, or nothing)"#)
            .example(r#"{"target": "picture.png|300"}"#)
            .pure(),
        CommandSpec::new("vault.tree", "Vault Files", "File › Vault", vault_tree).files().pure(),
        CommandSpec::new("vault.folders", "Vault Folders", "File › Vault", vault_folders).files()
            .params(r#"{} (every folder of the vault, "" for its root first: where Move File can move a note)"#)
            .pure(),
        CommandSpec::new("vault.browse", "Browse Folders", "File › Vault", vault_browse).files()
            .params(r#"{"path"?: string (default: the vault, else the home folder)}"#)
            .example(r#"{}"#)
            .pure(),
        CommandSpec::new("vault.open", "Open Vault", "File › Vault", vault_open).files()
            .params(r#"{"path": string}"#)
            .example(r#"{"path": "my-vault"}"#),
        CommandSpec::new("vault.recent", "Recent Vaults", "File › Vault", vault_recent).files()
            .when(keeps_recent)
            .pure(),
        CommandSpec::new("vault.openLast", "Open Last Vault", "File › Vault", vault_open_last).files()
            .when(keeps_recent),
        CommandSpec::new("vault.forget", "Remove Vault from List", "File › Vault", vault_forget).files()
            .when(keeps_recent)
            .params(r#"{"path": string} (the folder stays: only the list of recent vaults changes)"#)
            .example(r#"{"path": "my-vault"}"#)
            .pure(),
        CommandSpec::new("vault.newFolder", "New Folder", "File › Vault", vault_new_folder).files()
            .params(r#"{"path": string}"#)
            .example(r#"{"path": "subfolder"}"#),
        CommandSpec::new("vault.moveFile", "Move File", "File › Vault", vault_move_file).files()
            .params(r#"{"from": string, "to"?: string (its new path), "folder"?: string (instead of `to`: into this folder of the vault, "" for its root), "updateLinks"?: bool (default: the setting, on)}"#)
            .example(r#"{"from": "note.md", "to": "archive/note.md"}"#),
    ]
}

const COPY_PARAMS: &str = r#"{"path"?: string (default: the open note)} (the text is answered and kept for `edit.paste`; the window also puts it on the system clipboard)"#;

/// The file a copy-path command is about: `path`, else the open note.
fn copied_file(s: &Session, v: &Value) -> Result<PathBuf, CmdError> {
    match p::str(v, "path") {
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
fn in_vault(s: &Session, v: &Value) -> Result<(String, String), CmdError> {
    let file = copied_file(s, v)?;
    let root = s.vault_root.as_ref().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let rel = io::vault_relative(root, &file)
        .ok_or_else(|| CmdError::Params(format!("{} is not in the vault", file.display())))?;
    let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok((name, rel))
}

/// `pyrite://open?vault=…&file=…`: the note, for links from other apps (the vault's folder
/// name, the note's vault path without `.md`).
fn copy_url(s: &mut Session, v: &Value) -> CmdResult {
    let (vault, rel) = in_vault(s, v)?;
    let file = rel.strip_suffix(".md").unwrap_or(&rel);
    copied(s, format!("pyrite://open?vault={}&file={}", percent_encode(&vault), percent_encode(file)))
}

fn copy_path(s: &mut Session, v: &Value) -> CmdResult {
    let (_, rel) = in_vault(s, v)?;
    copied(s, rel)
}

fn copy_system_path(s: &mut Session, v: &Value) -> CmdResult {
    let file = copied_file(s, v)?;
    let canon = s.access.check_read(&file)?;
    copied(s, canon.display().to_string())
}

fn resolve_path(s: &Session, p: &str) -> PathBuf {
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
fn new(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(root) = s.vault_root.clone() {
        let default = crate::cmd::links::new_note_folder(s);
        let folder = p::str(v, "folder").unwrap_or(&default).trim_matches('/');
        let dir =
            if folder.is_empty() { root.clone() } else { root.join(pyrite_model::VaultPath::new(folder)?.as_str()) };
        let name = crate::appearance::file_name(p::str(v, "name").unwrap_or("Untitled"));
        let name = name.strip_suffix(".md").unwrap_or(&name).to_string();
        let path = io::free_name(&dir, &name, "md");
        // Check first that the current note can be left, then create.
        if s.tab.dirty && s.tab.path.is_none() && p::bool(v, "discard") != Some(true) {
            return Err(CmdError::Params(
                "the current note has unsaved changes and no file: save it first, or pass \"discard\": true".into(),
            ));
        }
        io::ensure_folder(&s.access, &dir)?;
        io::create_file(&s.access, &path)?;
        let opened = open(s, &json!({"path": path, "discard": p::bool(v, "discard")}))?;
        crate::vault::saved(s, &path);
        return Ok(
            json!({"created": crate::vault::note_path(s, &path).map(|n| n.as_str().to_string()), "opened": opened}),
        );
    }
    if s.tab.dirty && s.tab.path.is_none() && p::bool(v, "discard") != Some(true) {
        return Err(CmdError::Params(
            "the current note has unsaved changes and no file: save it first, or pass \"discard\": true".into(),
        ));
    }
    if s.tab.dirty
        && let Some(current) = s.tab.path.clone()
    {
        save(s, &json!({"path": current}))?;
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
fn open(s: &mut Session, v: &Value) -> CmdResult {
    let raw = p::req_str(v, "path")?;
    let path = resolve_path(s, raw);
    let new_tab = p::bool(v, "newTab") == Some(true);
    if crate::cmd::canvas::is_canvas(&path) {
        return crate::cmd::canvas::open_path(s, &path, new_tab);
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
                save(s, &json!({"path": current}))?;
                saved = true;
            }
            // The unsaved note stays in its tab.
            None if new_tab || p::bool(v, "discard") == Some(true) => {}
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
    Ok(
        json!({"blocks": s.tab.doc.blocks.len(), "title": s.tab.doc.title, "savedPrevious": saved, "tab": s.active_tab()}),
    )
}

fn save(s: &mut Session, v: &Value) -> CmdResult {
    let path = match p::str(v, "path") {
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

fn resolve_conflict(s: &mut Session, v: &Value) -> CmdResult {
    crate::disk::resolve(s, p::req_str(v, "keep")?)
}

fn vault_refresh(s: &mut Session, _: &Value) -> CmdResult {
    crate::disk::refresh(s)
}

fn rename(s: &mut Session, v: &Value) -> CmdResult {
    let to_raw = p::req_str(v, "to")?;
    let to = resolve_path(s, to_raw);
    let name = to.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if let Some(c) = crate::model::forbidden_name_char(name) {
        return Err(CmdError::Params(format!("a name can't contain {c:?} (nor any of / \\ : * ? \" < > |)")));
    }
    let from = match p::str(v, "from") {
        Some(f) => resolve_path(s, f),
        None => {
            s.tab.path.clone().ok_or_else(|| CmdError::Params("`from` is required when no document is open".into()))?
        }
    };

    let relink = update_links(s, v).then(|| crate::relink::before(s, &from)).flatten();
    let new_path = io::rename_file(&s.access, &from, &to)?;
    crate::vault::moved(s, &from, &new_path);
    crate::recovery::moved(s, &from, &new_path);
    if s.tab.path.as_ref() == Some(&from)
        && let Some(file_name) = new_path.file_name().and_then(|n| n.to_str())
    {
        s.tab.doc.title = file_name.strip_suffix(".md").unwrap_or(file_name).to_string();
    }
    follow_move(s, &from, &new_path);
    let links = relink.map(|b| crate::relink::after(s, b, &new_path));
    Ok(json!({"from": from, "to": new_path, "linksUpdated": links}))
}

fn delete(s: &mut Session, v: &Value) -> CmdResult {
    let target = match p::str(v, "path") {
        Some(p) => resolve_path(s, p),
        None => {
            s.tab.path.clone().ok_or_else(|| CmdError::Params("`path` is required when no document is open".into()))?
        }
    };

    s.access.check_write(&target)?;
    // In a vault, a deleted file goes to `<vault>/.trash/` (recoverable, like Obsidian's
    // option); elsewhere it is removed only when asked for explicitly.
    let in_vault = s.vault_root.as_ref().and_then(|root| io::vault_relative(root, &target).map(|_| root.clone()));
    let trashed = match in_vault {
        Some(root) => {
            let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("deleted");
            let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
            let trash = root.join(".trash");
            io::ensure_folder(&s.access, &trash)?;
            let to = io::free_name(&trash, stem, ext);
            crate::vault::removed(s, &target);
            Some(io::rename_file(&s.access, &target, &to)?)
        }
        None if p::bool(v, "permanent") == Some(true) => {
            io::delete_file(&s.access, &target)?;
            None
        }
        None => {
            return Err(CmdError::Params(
                "outside a vault a file is deleted for good: pass \"permanent\": true".into(),
            ));
        }
    };
    // The tabs showing the deleted note (or a note in the deleted folder) close.
    s.tabs_removed(&target);
    if s.tab.path.as_ref().is_some_and(|p| p.starts_with(&target))
        || s.tab.canvas.as_ref().is_some_and(|c| c.path.starts_with(&target))
    {
        s.drop_active_tab();
        s.tabs_removed(&target);
    }
    Ok(json!({"deleted": target, "trash": trashed}))
}

fn reveal_in_navigation(s: &mut Session, v: &Value) -> CmdResult {
    let target = match p::str(v, "path") {
        Some(p) => resolve_path(s, p),
        None => {
            s.tab.path.clone().ok_or_else(|| CmdError::Params("`path` is required when no document is open".into()))?
        }
    };
    let canon = s.access.check_read(&target)?;
    Ok(json!({"revealed": canon}))
}

fn show_in_system_explorer(s: &mut Session, v: &Value) -> CmdResult {
    let target = match p::str(v, "path") {
        Some(p) => resolve_path(s, p),
        None => {
            s.tab.path.clone().ok_or_else(|| CmdError::Params("`path` is required when no document is open".into()))?
        }
    };
    let canon = s.access.check_read(&target)?;
    let parent = canon.parent().unwrap_or(&canon);
    Ok(json!({"path": canon, "folder": parent}))
}

fn vault_open(s: &mut Session, v: &Value) -> CmdResult {
    let raw = p::req_str(v, "path")?;
    let path = PathBuf::from(raw);
    let tree = io::scan_vault(&s.access, &path)?;
    let resolved = s.access.check_read(&path)?;
    s.vault_root = Some(resolved.clone());
    let index = crate::vault::reindex(s);
    // The vault's appearance (`.pyrite/appearance.json`, themes, snippets) applies.
    let appearance = s.appearance.load(&s.access, &resolved);
    let (options, options_report) = crate::options::Options::load(&s.access, &resolved);
    s.options = options;
    // Best effort: a list that can't be saved never keeps the vault from opening.
    let remembered = s.recent_vaults.as_deref().map(|f| crate::recent::record(f, &resolved).is_ok());
    // The tabs left open in this vault come back, in a window that shows nothing yet.
    let mut tabs = Value::Null;
    if s.keep_tabs && s.options.restore_tabs && s.tab_count() == 1 && s.tab_is_empty() && !s.tab.dirty {
        s.saved_tabs = None;
        if let Ok(saved) = crate::tabs::saved::read(s) {
            tabs = crate::tabs::saved::restore(s, &saved);
            // Notes opened, not edited: no undo step, not modified.
            s.loaded = true;
        }
    }
    Ok(
        json!({"vault": resolved, "tree": tree, "index": index, "appearance": appearance, "options": options_report, "remembered": remembered, "tabs": tabs}),
    )
}

fn keeps_recent(s: &Session) -> Option<&'static str> {
    if s.recent_vaults.is_none() { Some("this session keeps no list of recent vaults") } else { None }
}

fn recent_file(s: &Session) -> Result<PathBuf, CmdError> {
    s.recent_vaults.clone().ok_or_else(|| CmdError::Disabled("this session keeps no list of recent vaults".into()))
}

/// The vaults opened lately, most recent first (the vault picker lists them).
fn vault_recent(s: &mut Session, _: &Value) -> CmdResult {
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
fn vault_open_last(s: &mut Session, _: &Value) -> CmdResult {
    let vaults = crate::recent::read(&recent_file(s)?)?;
    let Some(last) = vaults.iter().find(|v| io::exists(&s.access, v)) else {
        return Err(CmdError::Disabled("no recent vault still exists".into()));
    };
    vault_open(s, &json!({"path": last}))
}

fn vault_forget(s: &mut Session, v: &Value) -> CmdResult {
    let file = recent_file(s)?;
    let raw = PathBuf::from(p::req_str(v, "path")?);
    // The list holds resolved paths: compare with the folder's, when it still exists.
    let path = s.access.check_read(&raw).unwrap_or(raw);
    Ok(json!({"forgotten": crate::recent::forget(&file, &path)?}))
}

/// The folders in a folder, for a vault picker (programmatic calls never open a dialog: the
/// window shows these and runs `vault.open` with the choice).
fn vault_browse(s: &mut Session, v: &Value) -> CmdResult {
    let dir = match p::str(v, "path") {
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

/// The vault's folders and notes, for a file explorer.
fn vault_tree(s: &mut Session, _: &Value) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let tree = io::scan_vault(&s.access, &root)?;
    Ok(json!({"vault": root, "tree": tree}))
}

fn vault_folders(s: &mut Session, _: &Value) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let tree = io::scan_vault(&s.access, &root)?;
    let mut folders = vec![String::new()];
    fn walk(item: &pyrite_model::VaultItem, out: &mut Vec<String>, top: bool) {
        if let pyrite_model::VaultItem::Folder { path, children, .. } = item {
            if !top {
                out.push(path.as_str().to_string());
            }
            for c in children {
                walk(c, out, false);
            }
        }
    }
    walk(&tree, &mut folders, true);
    Ok(json!({"folders": folders}))
}

fn vault_new_folder(s: &mut Session, v: &Value) -> CmdResult {
    let raw = p::req_str(v, "path")?;
    let path = resolve_path(s, raw);
    let created = io::create_folder(&s.access, &path)?;
    Ok(json!({"folder": created}))
}

fn vault_move_file(s: &mut Session, v: &Value) -> CmdResult {
    let from_raw = p::req_str(v, "from")?;
    let from = resolve_path(s, from_raw);
    let to = match (p::str(v, "to"), p::str(v, "folder")) {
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

    let relink = update_links(s, v).then(|| crate::relink::before(s, &from)).flatten();
    let moved = io::rename_file(&s.access, &from, &to)?;
    crate::vault::moved(s, &from, &moved);
    crate::recovery::moved(s, &from, &moved);
    follow_move(s, &from, &moved);
    let links = relink.map(|b| crate::relink::after(s, b, &moved));
    Ok(json!({"from": from, "to": moved, "linksUpdated": links}))
}

/// Whether a rename or move rewrites the links to what moved: `updateLinks`, else the
/// "Automatically update internal links" setting.
fn update_links(s: &Session, v: &Value) -> bool {
    p::bool(v, "updateLinks").unwrap_or(s.options.update_links)
}

/// The open notes follow a file or folder that moved: the active one and the other tabs'.
fn follow_move(s: &mut Session, from: &std::path::Path, to: &std::path::Path) {
    if let Some(p) = s.tab.path.as_deref().and_then(|p| crate::tabs::moved_path(p, from, to)) {
        s.tab.path = Some(p);
    }
    s.tabs_moved(from, to);
}

/// Copy a file into the attachments folder (a free name: `name 1.png`…) and embed it.
fn add_attachment(s: &mut Session, v: &Value) -> CmdResult {
    let source = PathBuf::from(p::req_str(v, "source")?);
    let dir = crate::attachments::folder(s).ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| CmdError::Params("`source` has no file name".into()))?;
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    io::ensure_folder(&s.access, &dir)?;
    let dest = io::free_name(&dir, &crate::appearance::file_name(stem), ext);
    if io::vault_relative(&root, &dest).is_none() {
        return Err(CmdError::Params("the attachments folder must be inside the vault".into()));
    }
    let copied = io::copy_file(&s.access, &source, &dest)?;
    s.files_version = s.files_version.wrapping_add(1);
    let file_name = copied.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // The shortest link that finds it: its name, else its path in the vault.
    let rel = io::vault_relative(&root, &copied).unwrap_or_else(|| file_name.clone());
    let link = match crate::attachments::resolve(s, &file_name) {
        Some(
            crate::attachments::Embedded::Image(p)
            | crate::attachments::Embedded::File(p)
            | crate::attachments::Embedded::Note(p, _),
        ) if p == copied => file_name,
        _ => rel.clone(),
    };
    let embed = format!("![[{link}]]");
    if p::bool(v, "insert") != Some(false) {
        crate::cmd::text::delete_selection(s)?;
        let end = s.tab.doc.insert_text(s.tab.sel.focus, &embed)?;
        s.tab.sel = Selection::caret(end);
    }
    Ok(json!({"path": rel, "embed": embed}))
}

fn resolve_embed(s: &mut Session, v: &Value) -> CmdResult {
    use crate::attachments::Embedded;
    let target = p::req_str(v, "target")?;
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
fn export_pdf(s: &mut Session, v: &Value) -> CmdResult {
    let page = match p::str(v, "pageSize").unwrap_or("a4") {
        "a4" => crate::pdf::A4,
        "letter" => crate::pdf::LETTER,
        _ => return Err(CmdError::Params("`pageSize` is \"a4\" or \"letter\"".into())),
    };
    let name = s
        .tab
        .path
        .as_ref()
        .and_then(|p| p.file_stem())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| if s.tab.doc.title.is_empty() { "Untitled".into() } else { s.tab.doc.title.clone() });
    let dest = match p::str(v, "path") {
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
        title: (p::bool(v, "title") != Some(false)).then_some(name),
        font_size: p::f64(v, "fontSize").map_or(11.0, |f| f as f32),
        // The theme's colours (code tokens, callouts), in its light scheme: paper is white.
        palette: crate::pdf::Palette::of(&s.appearance),
        pictures: crate::pdf::load_pictures(s, &s.tab.doc),
        page_numbers: p::bool(v, "pageNumbers") == Some(true),
    };
    let (bytes, pages) = crate::pdf::export(&s.tab.doc, &opts)?;
    let written = io::write_bytes(&s.access, &dest, &bytes)?;
    s.files_version = s.files_version.wrapping_add(1);
    Ok(json!({"path": written, "pages": pages, "bytes": bytes.len()}))
}
