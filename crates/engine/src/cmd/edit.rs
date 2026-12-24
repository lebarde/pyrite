//! Undo, Redo, Repeat, and the clipboard. Undo and Redo manage the stacks themselves
//! (`no_history`). The clipboard is the session's (`Session::clipboard`): the window copies it
//! to and from the system clipboard; agents and the CLI use it as is.

use crate::shows::Shows;
use std::sync::Arc;

use pyrite_model::Pos;
use serde_json::json;

use crate::cursors::Mark;
use crate::params::NoParams;
use crate::session::Snapshot;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, params};

params! {
    pub struct Paste {
        /// What to paste (default: the session's clipboard).
        text: Option<String>,
        /// The same as HTML, when the clipboard has it: pasted as Markdown (a setting).
        html: Option<String>,
    }
}

params! {
    pub struct SelectionToApp {
        /// The app's name, among `apps` (none: the names).
        app: Option<String>,
    }
}

params! {
    pub struct MoveTo {
        /// Where the text goes.
        to: Pos,
        /// Copy it there, leaving it where it is.
        copy: Option<bool>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("edit.undo", "Undo", "Quick Access", undo)
            .key("Mod+Z")
            .no_history()
            .when(|s| if s.can_undo() { crate::cmd::text::deletes(s) } else { Some("nothing to undo") }),
        CommandSpec::new("edit.redo", "Redo", "Quick Access", redo)
            .key("Mod+Y")
            .no_history()
            .when(|s| if s.can_redo() { None } else { Some("nothing to redo") }),
        CommandSpec::new("edit.copy", "Copy", "Edit › Clipboard", copy)
            .note("the selected Markdown; the window puts it on the clipboard as its text and as HTML (`html`, as Reading view shows it), which a mail or a word processor pastes formatted. Pasted into Pyrite, the Markdown")
            .shows(Shows::Clipboard)
            .key("Mod+C")
            .keeps_document(),
        CommandSpec::new("edit.cut", "Cut", "Edit › Clipboard", cut)
            .shows(Shows::Clipboard)
            .key("Mod+X")
            .when(crate::cmd::text::deletes),
        CommandSpec::new("edit.shareSelection", "Share Selection", "Edit › Clipboard", share_selection)
            .shows(Shows::Share)
            .note("the selected text, to the system's share sheet (a phone's): another app gets the note's name (`title`) and the text (`text`), cut as Share cuts a note")
            .keeps_document()
            .when(|s| if s.tab.sel.is_collapsed() { Some("nothing is selected") } else { None }),
        CommandSpec::new("edit.selectionToApp", "Send Selection to an App", "Edit › Clipboard", selection_to_app)
            .shows(Shows::Picks("app", crate::shows::List::TextApps))
            .note("the selected text, to an app that acts on it, by its name among `apps` (a phone's: Translate, and the others installed, as its text bar offers them); what the app gives back replaces the selection. Without `app`, the names")
            .example(r#"{"app": "Translate"}"#)
            .keeps_document()
            .when(|s| {
                if s.text_apps.is_empty() {
                    Some("no app here acts on a text")
                } else if s.tab.sel.is_collapsed() {
                    Some("nothing is selected")
                } else {
                    None
                }
            }),
        CommandSpec::new("edit.paste", "Paste", "Edit › Clipboard", paste)
            .at_each_cursor()
            .key("Mod+V")
            .example(r#"{"text": "pasted"}"#),
        CommandSpec::new("edit.pastePlain", "Paste Without Formatting", "Edit › Clipboard", paste_plain)
            .at_each_cursor()
            .key("Mod+Shift+V")
            .note("the text alone, whatever formatting the clipboard has")
            .example(r#"{"text": "pasted"}"#),
        CommandSpec::new("edit.moveSelection", "Move Selection", "Edit › Selection", move_selection)
            .not_in_palette()
            .note("what a drag of the selection does; the text stays selected at its new place")
            .example(r#"{"to": {"block": 0, "off": 0}, "copy": true}"#)
            .when(crate::cmd::text::deletes),
        CommandSpec::new("edit.repeat", "Repeat", "Quick Access", repeat)
            .key("F4")
            .when(|s| if s.last_command.is_some() { None } else { Some("nothing to repeat") }),
    ]
}

/// Undo one step (also a keymap's `u`).
pub(crate) fn undo(s: &mut Session, _: NoParams) -> CmdResult {
    let snap = s.tab.history.pop().ok_or_else(|| CmdError::Disabled("nothing to undo".into()))?;
    let label = snap.label;
    let now = swap(s, snap);
    s.tab.redo.push(Arc::new(now));
    Ok(json!({"undone": label}))
}

/// Redo one step (also a keymap's `<C-r>`).
pub(crate) fn redo(s: &mut Session, _: NoParams) -> CmdResult {
    let snap = s.tab.redo.pop().ok_or_else(|| CmdError::Disabled("nothing to redo".into()))?;
    let label = snap.label;
    let now = swap(s, snap);
    s.tab.history.push(Arc::new(now));
    Ok(json!({"redone": label}))
}

/// Put a snapshot's text and selection back, and answer what they replaced, as a snapshot
/// of the same step. The notes move, they are not copied. A note with a file keeps its
/// title: it is the file's name (renamed since, maybe), not part of the text.
fn swap(s: &mut Session, snap: Arc<Snapshot>) -> Snapshot {
    let snap = Arc::unwrap_or_clone(snap);
    let mut doc = Arc::unwrap_or_clone(snap.doc);
    if s.tab.path.is_some() {
        doc.title = std::mem::take(&mut s.tab.doc.title);
    }
    let old = std::mem::replace(&mut s.tab.doc, doc);
    let sel = std::mem::replace(&mut s.tab.sel, snap.sel);
    let others = std::mem::replace(&mut s.tab.others, snap.others);
    Snapshot { label: snap.label, doc: Arc::new(old), sel, others }
}

fn repeat(s: &mut Session, _: NoParams) -> CmdResult {
    let (id, params) = s.last_command.clone().ok_or_else(|| CmdError::Disabled("nothing to repeat".into()))?;
    s.run(&id, &params)
}

/// The selected text goes to the clipboard (nothing selected: nothing changes).
fn copy(s: &mut Session, _: NoParams) -> CmdResult {
    let text = s.selected_text();
    if !text.is_empty() {
        s.clipboard = text.clone();
    }
    let html = copied_html(s, &text);
    Ok(json!({"text": text, "html": html}))
}

/// The selection as HTML too, for the clipboard (`html_copy`): a webmail pastes it formatted.
/// Code is copied as its text alone.
fn copied_html(s: &Session, text: &str) -> Option<String> {
    let (a, _) = s.tab.sel.ordered();
    let in_code = s.tab.doc.block(a.block).is_some_and(|b| b.kind == pyrite_model::BlockKind::CodeBlock);
    if in_code {
        return None;
    }
    crate::html_copy::to_html(text, s.options.strict_line_breaks)
}

/// The selected text, for the share sheet (`Shows::Share`), as `file.share` hands a note.
fn share_selection(s: &mut Session, _: NoParams) -> CmdResult {
    let text = s.selected_text();
    if text.is_empty() {
        return Err(CmdError::Disabled("nothing is selected".into()));
    }
    let title = s.tab.path.as_deref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().into_owned());
    let shared = crate::cmd::file::cut_at_line(&text, crate::desktop::SHARE_MAX);
    Ok(json!({"title": title.unwrap_or_default(), "text": shared, "cut": shared.len() < text.len()}))
}

/// Hand the selection to one of the apps that act on a text (`Session::text_action`), or name
/// them.
fn selection_to_app(s: &mut Session, v: SelectionToApp) -> CmdResult {
    let Some(name) = v.app else { return Ok(json!({"apps": s.text_apps})) };
    let app = s
        .text_apps
        .iter()
        .position(|a| *a == name)
        .ok_or_else(|| CmdError::Params(format!("no app named {name:?} acts on a text here")))?;
    let text = s.selected_text();
    if text.is_empty() {
        return Err(CmdError::Disabled("nothing is selected".into()));
    }
    let editable = s.appearance.mode != crate::render::Mode::Reading;
    s.text_action = Some(crate::session::TextAction { app, text, editable });
    Ok(json!({"app": name}))
}

fn cut(s: &mut Session, _: NoParams) -> CmdResult {
    let text = s.selected_text();
    if text.is_empty() {
        return Err(CmdError::Disabled("nothing is selected".into()));
    }
    s.clipboard = text.clone();
    let html = copied_html(s, &text);
    let (a, b) = s.tab.sel.ordered();
    let at = s.tab.doc.delete_range(a, b)?;
    s.tab.sel = Selection::caret(at);
    Ok(json!({"text": text, "html": html}))
}

/// Insert `text` (or the clipboard) over the selection, like typing it.
fn paste(s: &mut Session, a: Paste) -> CmdResult {
    // Pyrite's own HTML: its Markdown is beside it.
    let html = a.html.as_deref().filter(|h| !crate::html_copy::is_ours(h));
    let converted = html.filter(|_| converts_html(s)).map(crate::html_paste::to_markdown);
    let text = converted.filter(|m| !m.is_empty()).or(a.text).unwrap_or_else(|| s.clipboard.clone());
    let text = link_over_selection(s, &text).unwrap_or(text);
    paste_text(s, text)
}

fn paste_text(s: &mut Session, text: String) -> CmdResult {
    if text.is_empty() {
        return Err(CmdError::Disabled("the clipboard is empty".into()));
    }
    crate::cmd::text::delete_selection(s)?;
    let end = s.tab.doc.insert_text(s.tab.sel.focus, &text)?;
    s.tab.sel = Selection::caret(end);
    Ok(json!({"caret": end}))
}

/// In a code block, what is pasted is code; a huge clipboard stays the text it also holds.
fn converts_html(s: &Session) -> bool {
    let in_code = s.tab.doc.block(s.tab.sel.focus.block).is_some_and(|b| b.kind == pyrite_model::BlockKind::CodeBlock);
    s.options.convert_html && !in_code
}

/// The text alone: a URL over a selection stays a URL.
fn paste_plain(s: &mut Session, a: Paste) -> CmdResult {
    let text = a.text.unwrap_or_else(|| s.clipboard.clone());
    paste_text(s, text)
}

/// The schemes a pasted URL is recognised by.
const URL_SCHEMES: &[&str] = &["http://", "https://", "mailto:"];

/// A URL pasted over text selected on one line makes that text a link to it, `[text](url)`, as
/// Obsidian does since 1.11; not in code, and not over a URL.
fn link_over_selection(s: &Session, pasted: &str) -> Option<String> {
    let url = pasted.trim();
    let is_url = |t: &str| URL_SCHEMES.iter().any(|p| t.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)));
    let (a, b) = s.tab.sel.ordered();
    let in_code = s.tab.doc.block(a.block).is_some_and(|l| l.kind == pyrite_model::BlockKind::CodeBlock);
    let selected = s.selected_text();
    let fits = is_url(url) && !url.contains(char::is_whitespace) && a.block == b.block && !in_code;
    if !fits || selected.trim().is_empty() || is_url(selected.trim()) {
        return None;
    }
    // What would end the link's text or its address early is escaped.
    let label = selected.replace('[', "\\[").replace(']', "\\]");
    let address = url.replace('(', "%28").replace(')', "%29");
    Some(format!("[{label}]({address})"))
}

/// Move the selected text to `to`, or copy it there. Into the selection itself, nothing moves.
fn move_selection(s: &mut Session, v: MoveTo) -> CmdResult {
    s.tab.doc.check(v.to)?;
    let (a, b) = s.tab.sel.ordered();
    let text = s.selected_text();
    let copy = v.copy == Some(true);
    if text.is_empty() {
        return Err(CmdError::Disabled("nothing is selected".into()));
    }
    let mut to = v.to;
    if !(a <= to && to <= b && !copy) {
        if !copy {
            let after = (to > b).then(|| Mark::of(&s.tab.doc, to));
            s.tab.doc.delete_range(a, b)?;
            to = after.map_or(to, |m| m.at(&s.tab.doc));
        }
        let end = s.tab.doc.insert_text(to, &text)?;
        s.tab.sel = Selection { anchor: to, focus: end };
    }
    Ok(json!({"selection": s.tab.sel}))
}
