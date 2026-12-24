//! Shortcut hints: the few keys worth knowing where the user is, shown in the status bar so
//! that Pyrite teaches itself as it is used (owner's request, 2026-11-03, after Zellij's
//! bar). The context is read from the session: the active tab's view (note, graph, canvas,
//! an empty tab), the view mode, the selection, what the caret is on (a link, a task). The
//! keys are the registry's shortcuts, so a hint never names a key that does something else;
//! a few keys the window handles itself in a view (Escape over the graph) are named as such.
//!
//! The window shows [`hints`] when Settings › General › Show shortcut hints is on
//! (`appearance.toggleHints`); agents read them with `workspace.hints`.

use serde::Serialize;

use crate::Session;
use crate::cmd::graph::CycleView;
use crate::graph_view::settings::GraphLayout;
use crate::render::Mode;

/// One hint: the keys to press, what they do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hint {
    /// Portable form: `Mod+P`, `Escape` (`Mod` is Ctrl, ⌘ on macOS).
    pub keys: String,
    /// What they do, in a few words.
    pub label: &'static str,
    /// The command the keys run, when they run one.
    pub command: Option<&'static str>,
}

/// The most hints shown at once: a status bar has room for a few.
pub const MAX_HINTS: usize = 6;

/// A field of the window's that has the keyboard, rather than the note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// The palette's, among the commands (`chat`: Tab goes to the chat).
    #[allow(missing_docs)]
    Commands { chat: bool },
    /// A list's: one of its rows is chosen.
    List,
    /// A command's parameters'.
    Form,
    /// The chat's.
    Chat,
}

/// Where the user is, as far as the hints are concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Context {
    /// The palette's field, a list's, a form's.
    #[allow(missing_docs)]
    Commands { chat: bool },
    /// A list to choose from.
    List,
    /// A command's parameters.
    Form,
    /// The chat's field.
    Chat,
    /// No vault is open.
    NoVault,
    /// A new tab, nothing open in it.
    EmptyTab,
    /// The graph view (the whole vault's, or the active note's).
    #[allow(missing_docs)]
    Graph { local: bool },
    /// A board.
    Canvas,
    /// A note in Reading view.
    Reading,
    /// A note being edited in Live Preview, the caret in a table.
    InTable,
    /// A note being edited, the caret on a link.
    OnLink,
    /// A note being edited, text selected.
    Selection,
    /// A note being edited, the caret on a task.
    OnTask,
    /// A note being edited.
    Editing,
}

/// What the user is doing now.
pub fn context(s: &Session) -> Context {
    match s.typing_in {
        Some(Field::Commands { chat }) => return Context::Commands { chat },
        Some(Field::List) => return Context::List,
        Some(Field::Form) => return Context::Form,
        Some(Field::Chat) => return Context::Chat,
        None => {}
    }
    let tab = &s.tab;
    if let Some(g) = &tab.graph_view {
        return Context::Graph { local: g.local };
    }
    if tab.canvas.is_some() {
        return Context::Canvas;
    }
    if s.tab_is_empty() {
        return if s.vault_root.is_some() { Context::EmptyTab } else { Context::NoVault };
    }
    if s.appearance.mode == Mode::Reading {
        return Context::Reading;
    }
    if !tab.sel.is_collapsed() {
        return Context::Selection;
    }
    let in_table = s.registry().get("table.nextCell").is_some_and(|c| (c.enabled)(s).is_none());
    if in_table && s.appearance.mode == Mode::LivePreview {
        return Context::InTable;
    }
    if crate::cmd::links::link_at(s, tab.sel.focus).is_some() {
        return Context::OnLink;
    }
    let kind = tab.doc.block(tab.sel.focus.block).map(|b| b.kind);
    if matches!(kind, Some(pyrite_model::BlockKind::ListTask { .. })) {
        return Context::OnTask;
    }
    Context::Editing
}

/// A key and what it does here: a command, whose shortcut is the key, or a key the window
/// handles itself (`Err`).
type Wanted = (Result<&'static str, &'static str>, &'static str);

/// The hints for where the user is, most useful first, at most [`MAX_HINTS`].
pub fn hints(s: &Session) -> Vec<Hint> {
    let reg = s.registry();
    let mut shown: Vec<Hint> = wanted(s)
        .into_iter()
        .filter_map(|(key, label)| match key {
            Ok(id) => {
                let spec = reg.get(id).filter(|c| !s.shortcut(c).is_empty())?;
                Some(Hint { keys: s.shortcut(spec).to_string(), label, command: Some(spec.id) })
            }
            Err(keys) => Some(Hint { keys: keys.to_string(), label, command: None }),
        })
        .take(MAX_HINTS)
        .collect();
    // Without a note, both directions of the graph cycle lead to the same view.
    shown.dedup_by_key(|hint| hint.label);
    shown
}

/// How `M` lays the graph out: the other way than now.
fn other_layout(s: &Session) -> &'static str {
    match s.options.graph.layout {
        GraphLayout::Links => "By subject",
        GraphLayout::Subjects => "By links",
    }
}

/// Every hint of a context, whether its command has a shortcut or not.
fn wanted(s: &Session) -> Vec<Wanted> {
    let (next_view, previous_view) = (cycle_label(s, true), cycle_label(s, false));
    let wanted: &[Wanted] = match context(s) {
        Context::Commands { chat: true } => &[(Err("Enter"), "Run"), (Err("Tab"), "Chat"), (Err("Escape"), "Close")],
        Context::Commands { chat: false } => &[(Err("Enter"), "Run"), (Err("Escape"), "Close")],
        Context::List => &[(Err("Enter"), "Choose"), (Err("Escape"), "Close")],
        Context::Form => &[(Err("Enter"), "Run"), (Err("Tab"), "Next field"), (Err("Escape"), "Cancel")],
        Context::Chat => &[
            (Err("Enter"), "Send"),
            (Err("Shift+Enter"), "New line"),
            (Err("Tab"), "Commands"),
            (Err("Up"), "Last message"),
            (Err("Escape"), "Back to the note"),
        ],
        Context::NoVault => &[
            (Ok("workspace.commandPalette"), "Commands"),
            (Ok("workspace.openSettings"), "Settings"),
            (Ok("workspace.toggleFullscreen"), "Full screen"),
        ],
        Context::EmptyTab => &[
            (Ok("file.new"), "New note"),
            (Ok("nav.quickSwitcher"), "Go to file"),
            (Ok("workspace.closeTab"), "Close tab"),
            (Ok("graph.openGlobal"), "Graph view"),
            (Ok("workspace.commandPalette"), "Commands"),
        ],
        Context::Graph { .. } => &[
            (Ok("graph.cycleNext"), next_view),
            (Ok("graph.cyclePrevious"), previous_view),
            (Err("M"), other_layout(s)),
            (Ok("graph.zoomIn"), "Zoom in"),
            (Ok("graph.zoomOut"), "Zoom out"),
            (Ok("graph.zoomToFit"), "Fit"),
            (Err("Space"), "Time-lapse"),
        ],
        Context::Canvas => &[
            (Err("Double-click"), "New card"),
            (Err("Delete"), "Delete selected"),
            (Ok("edit.undo"), "Undo"),
            (Ok("workspace.commandPalette"), "Commands"),
        ],
        Context::Reading => &[
            (Ok("workspace.togglePreviewMode"), "Edit"),
            (Ok("find.find"), "Find"),
            (Ok("nav.quickSwitcher"), "Go to file"),
            (Ok("graph.openGlobal"), "Graph view"),
            (Ok("workspace.commandPalette"), "Commands"),
        ],
        Context::InTable => &[
            (Err("Tab"), "Next cell"),
            (Err("Shift+Tab"), "Previous cell"),
            (Err("Enter"), "Next row"),
            (Ok("table.insertRowBelow"), "New row"),
            (Ok("table.insertColumnRight"), "New column"),
            (Ok("workspace.commandPalette"), "Commands"),
        ],
        Context::OnLink => &[
            (Ok("link.followLink"), "Follow link"),
            (Ok("link.openInSplit"), "Open beside"),
            (Ok("graph.openGlobal"), "Graph view"),
            (Ok("workspace.commandPalette"), "Commands"),
        ],
        Context::Selection => &[
            (Ok("format.bold"), "Bold"),
            (Ok("format.italic"), "Italic"),
            (Ok("link.insertWikilink"), "Link"),
            (Ok("edit.copy"), "Copy"),
            (Ok("edit.cut"), "Cut"),
            (Ok("workspace.commandPalette"), "Commands"),
        ],
        Context::OnTask => &[
            (Ok("format.toggleTask"), "Tick"),
            (Ok("text.enter"), "Next task"),
            (Ok("workspace.commandPalette"), "Commands"),
        ],
        Context::Editing => &[
            (Ok("workspace.commandPalette"), "Commands"),
            (Ok("nav.quickSwitcher"), "Go to file"),
            (Ok("graph.openGlobal"), "Graph view"),
            (Ok("workspace.togglePreviewMode"), "Reading view"),
            (Ok("link.insertWikilink"), "Link"),
            (Ok("file.new"), "New note"),
        ],
    };
    wanted.to_vec()
}

/// What `Mod+G` (`forward`) or `Mod+Shift+G` shows next, for the status bar.
fn cycle_label(s: &Session, forward: bool) -> &'static str {
    match crate::cmd::graph::cycle_target(s, forward) {
        CycleView::Note => "Back to the note",
        CycleView::VaultGraph => "Whole vault",
        CycleView::NoteGraph => "This note",
    }
}
