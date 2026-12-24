//! The workspace: tabs and panes, the tabs a vault keeps, switching vaults, full screen and
//! Focus Mode, the window's buttons and Help.

use super::*;

/// Tabs: `newTab` opens a note after the active tab; each tab keeps its note, caret and undo
/// history; switching saves the note left (Obsidian saves as you type).
#[test]
fn tabs_keep_their_note_selection_and_history() {
    let (dir, mut s) = temp_vault("tabs");
    std::fs::write(dir.join("A.md"), "alpha").unwrap();
    std::fs::write(dir.join("B.md"), "beta").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(tab_titles(&s), ["New tab"]);
    assert!(s.tab_is_empty());
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    let r = s.run("file.open", &json!({"path": "B.md", "newTab": true})).unwrap();
    assert_eq!(r["tab"], json!(1));
    assert_eq!(tab_titles(&s), ["A", "B"]);
    // A was saved when it was left.
    assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "alpha!");
    assert!(!s.can_undo(), "B has its own, empty history");
    s.run("workspace.prevTab", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "alpha!");
    assert_eq!(s.tab.sel.focus, pyrite_model::Pos::new(0, 6));
    assert!(s.can_undo() && !s.tab.dirty);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "alpha");
    // Next wraps around; Go to Tab by index or the last one.
    s.run("workspace.nextTab", &json!({})).unwrap();
    assert_eq!(s.active_tab(), 1);
    s.run("workspace.nextTab", &json!({})).unwrap();
    assert_eq!(s.active_tab(), 0);
    s.run("workspace.goToTab", &json!({"last": true})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "beta");
    assert!(s.run("workspace.goToTab", &json!({"index": 2})).is_err());
    // A note open in another tab: opening it activates that tab, no second copy.
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    assert_eq!((s.active_tab(), s.tab_count()), (0, 2));
    s.run("file.open", &json!({"path": "A.md", "newTab": true})).unwrap();
    assert_eq!(s.tab_count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Closing a tab saves its note and activates the tab on its right (else its left); the last
/// tab becomes a new, empty one. Reopen Closed Tab brings the note back in a new tab.
#[test]
fn closing_tabs_saves_and_can_be_undone() {
    let (dir, mut s) = temp_vault("closetabs");
    for n in ["A", "B", "C"] {
        std::fs::write(dir.join(format!("{n}.md")), n).unwrap();
    }
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "B.md", "newTab": true})).unwrap();
    s.run("file.open", &json!({"path": "C.md", "newTab": true})).unwrap();
    s.run("workspace.goToTab", &json!({"index": 1})).unwrap();
    s.run("text.insert", &json!({"text": "b"})).unwrap();
    s.run("workspace.closeTab", &json!({})).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("B.md")).unwrap(), "bB");
    assert_eq!(tab_titles(&s), ["A", "C"]);
    assert_eq!(s.tab.doc.plain_text(), "C");
    s.run("workspace.closeTab", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "A", "no tab on the right: the left one");
    // A tab other than the active one, by index.
    s.run("workspace.newTab", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["A", "New tab"]);
    s.run("workspace.closeTab", &json!({"index": 0})).unwrap();
    assert_eq!((tab_titles(&s), s.active_tab()), (vec!["New tab".to_string()], 0));
    s.run("workspace.closeTab", &json!({})).unwrap();
    assert!(s.tab_is_empty() && s.tab_count() == 1);
    // Reopen: the most recently closed first (A, then C).
    s.run("workspace.reopenClosedTab", &json!({})).unwrap();
    s.run("workspace.reopenClosedTab", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["New tab", "A", "C"]);
    s.run("workspace.closeOtherTabs", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["C"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A new note without a file is never lost by tabs: it waits, unsaved, in its tab, and closing
/// it needs `discard`.
#[test]
fn an_unsaved_new_note_survives_tab_changes() {
    let (dir, mut s) = temp_vault("unsavedtab");
    std::fs::write(dir.join("A.md"), "a").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("text.insert", &json!({"text": "draft"})).unwrap();
    s.run("file.open", &json!({"path": "A.md", "newTab": true})).unwrap();
    assert!(s.run("workspace.closeTab", &json!({"index": 0})).is_err());
    assert!(s.run("workspace.closeOtherTabs", &json!({})).is_err());
    s.run("workspace.goToTab", &json!({"index": 0})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "draft");
    assert!(s.tab.dirty && s.can_undo());
    assert!(s.run("workspace.closeTab", &json!({})).is_err());
    s.run("workspace.closeTab", &json!({"discard": true})).unwrap();
    assert_eq!(tab_titles(&s), ["A"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Renaming or moving a note renames its tab; deleting it closes its tab.
#[test]
fn tabs_follow_renamed_and_deleted_notes() {
    let (dir, mut s) = temp_vault("tabfiles");
    std::fs::write(dir.join("notes/A.md"), "a").unwrap();
    std::fs::write(dir.join("B.md"), "b").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "notes/A.md"})).unwrap();
    s.run("file.open", &json!({"path": "B.md", "newTab": true})).unwrap();
    s.run("file.rename", &json!({"from": "notes", "to": "archive"})).unwrap();
    s.run("file.rename", &json!({"from": "B.md", "to": "Beta.md"})).unwrap();
    assert_eq!(tab_titles(&s), ["A", "Beta"]);
    assert!(s.tabs()[0].path.as_deref().is_some_and(|p| p.ends_with("archive/A.md")));
    s.run("workspace.prevTab", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "a");
    // Deleting the active note closes its tab; deleting another tab's note closes that one.
    s.run("file.delete", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["Beta"]);
    assert!(!s.tab.dirty && s.tab.path.as_deref().is_some_and(|p| p.ends_with("Beta.md")));
    s.run("workspace.newTab", &json!({})).unwrap();
    s.run("file.delete", &json!({"path": "Beta.md"})).unwrap();
    assert_eq!(tab_titles(&s), ["New tab"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Mod+click on a link (`newTab`) opens its note in a new tab, created if it doesn't exist.
#[test]
fn a_link_opens_in_a_new_tab() {
    let (dir, mut s) = temp_vault("linktab");
    s.run("text.insert", &json!({"text": "[[Next]]"})).unwrap();
    s.run("file.save", &json!({"path": "Start.md"})).unwrap();
    let r = s.run("link.followLink", &json!({"at": {"block": 0, "off": 3}, "newTab": true})).unwrap();
    assert_eq!(r["created"], json!("Next.md"));
    assert_eq!(tab_titles(&s), ["Start", "Next"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Close Other Tabs from a tab's menu keeps that tab, whichever is active.
#[test]
fn close_other_tabs_keeps_the_tab_asked_for() {
    let (dir, mut s) = temp_vault("closeothers");
    for n in ["A", "B", "C"] {
        std::fs::write(dir.join(format!("{n}.md")), n).unwrap();
    }
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "B.md", "newTab": true})).unwrap();
    s.run("file.open", &json!({"path": "C.md", "newTab": true})).unwrap();
    s.run("workspace.closeOtherTabs", &json!({"index": 1})).unwrap();
    assert_eq!(tab_titles(&s), ["B"]);
    assert_eq!(s.tab.doc.plain_text(), "B");
    assert!(s.run("workspace.closeOtherTabs", &json!({"index": 3})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « Opening: default tabs »: a session that keeps its tabs (the desktop
/// app) saves them in `.pyrite/workspace.json` and reopens them with the vault, the active
/// one active; the "Reopen tabs at startup" setting turns it off.
#[test]
fn the_tabs_come_back_when_the_vault_opens_again() {
    let (dir, mut s) = temp_vault("restoretabs");
    std::fs::write(dir.join("A.md"), "alpha").unwrap();
    std::fs::write(dir.join("notes/B.md"), "beta").unwrap();
    s.remember_workspace();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "notes/B.md", "newTab": true})).unwrap();
    s.run("graph.openGlobal", &json!({"newTab": true})).unwrap();
    s.run("workspace.goToTab", &json!({"index": 1})).unwrap();
    assert!(dir.join(".pyrite/workspace.json").exists());
    let reopen = || {
        let mut t = Session::new(Document::new());
        t.remember_workspace();
        t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        t
    };
    let t = reopen();
    assert_eq!(tab_titles(&t), ["A", "B", "Graph view"]);
    assert_eq!(t.active_tab(), 1);
    assert!(!t.tab.dirty && !t.can_undo(), "reopened notes are not edits");
    assert_eq!(t.tab.doc.plain_text(), "beta");
    // Each note's caret comes back when the window saved them on closing.
    s.run("workspace.goToTab", &json!({"index": 0})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("workspace.goToTab", &json!({"index": 1})).unwrap();
    s.run("select.text", &json!({"text": "et"})).unwrap();
    s.save_workspace();
    let mut t = reopen();
    assert_eq!(t.active_tab(), 1);
    assert_eq!(t.selected_text(), "et");
    t.run("workspace.goToTab", &json!({"index": 0})).unwrap();
    assert_eq!(t.tab.sel, crate::Selection::caret(t.tab.doc.end()));
    // A note that is gone is skipped.
    std::fs::remove_file(dir.join("A.md")).unwrap();
    assert_eq!(tab_titles(&reopen()), ["B", "Graph view"]);
    // An agent's session never reopens them by itself; asked for, they come back.
    let mut agent = Session::new(Document::new());
    agent.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(agent.tab_is_empty());
    agent.run("workspace.restoreTabs", &json!({})).unwrap();
    assert_eq!(tab_titles(&agent), ["B", "Graph view"]);
    // Off: the vault opens on an empty tab.
    s.run("workspace.setRestoreTabs", &json!({"value": false})).unwrap();
    assert!(reopen().tab_is_empty());
    // Obsidian's Default file to open: that note opens, unedited.
    let r = s.run("files.setDefaultFile", &json!({})).unwrap();
    assert_eq!(r["files"], json!(["notes/B.md"]));
    let r = s.run("files.setDefaultFile", &json!({"open": "file"})).unwrap();
    assert_eq!(r["files"], json!(["notes/B.md"]), "a specific file: which one?");
    std::fs::write(dir.join("C.md"), "gamma").unwrap();
    s.run("files.setDefaultFile", &json!({"path": "/C.md"})).unwrap();
    assert_eq!(s.options.startup(), crate::options::StartupFile::File);
    let t = reopen();
    assert_eq!(tab_titles(&t), ["C"]);
    assert!(!t.tab.dirty && !t.can_undo());
    // After the tabs that come back, in a tab of its own (the last window's: C, then B).
    s.run("files.setDefaultFile", &json!({"path": "notes/B.md"})).unwrap();
    s.run("workspace.setRestoreTabs", &json!({"value": true})).unwrap();
    let t = reopen();
    assert_eq!((tab_titles(&t), t.active_tab()), (vec!["C".to_string(), "B".to_string()], 1));
    // Last opened files: the tabs alone (those the last window left).
    s.run("files.setDefaultFile", &json!({"open": "last"})).unwrap();
    assert_eq!(tab_titles(&reopen()), ["C", "B"]);
    // A new note; today's daily note.
    s.run("workspace.setRestoreTabs", &json!({"value": false})).unwrap();
    s.run("files.setDefaultFile", &json!({"open": "new"})).unwrap();
    assert_eq!(tab_titles(&reopen()), ["Untitled"]);
    assert!(dir.join("Untitled.md").exists());
    s.run("files.setDefaultFile", &json!({"open": "daily"})).unwrap();
    let t = reopen();
    let today = crate::clock::now();
    let daily = format!("{}-{:02}-{:02}", today.year, today.month, today.day);
    assert_eq!(tab_titles(&t), [daily]);
    // A note that is gone, or none, leaves the empty tab.
    s.run("files.setDefaultFile", &json!({"path": "Gone.md"})).unwrap();
    assert!(reopen().tab_is_empty());
    s.run("files.setDefaultFile", &json!({"path": ""})).unwrap();
    assert_eq!(s.options.startup(), crate::options::StartupFile::Last);
    assert!(reopen().tab_is_empty());
    assert!(s.run("files.setDefaultFile", &json!({"path": "../out.md"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « Full screen mode »: F11 toggles full screen, never Focus Mode; Mod+F11 and its
/// Shift variants toggle Focus Mode, as Settings › Full screen says (dim the other paragraphs,
/// deleting allowed or not, the line kept centred). Defaults: normal paragraphs, deleting
/// allowed, not centred.
#[test]
fn full_screen_and_focus_mode_without_deleting() {
    let (dir, mut s) = temp_vault("focus");
    std::fs::write(dir.join("A.md"), "one two").unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let key = |s: &Session, k: &str| s.by_shortcut(k).map(|c| c.id);
    assert_eq!(key(&s, "F11"), Some("workspace.toggleFullscreen"));
    for k in ["Mod+F11", "Shift+F11", "Mod+Shift+F11"] {
        assert_eq!(key(&s, k), Some("workspace.toggleFocusMode"), "{k}");
    }
    let o = &s.options;
    assert!(!o.focus_dim && o.focus_allow_delete && !o.focus_typewriter);
    s.run("workspace.toggleFullscreen", &json!({})).unwrap();
    assert!(s.workspace.fullscreen && !s.focus_mode(), "F11 alone is never Focus Mode");
    s.run("workspace.toggleFullscreen", &json!({})).unwrap();
    assert!(!s.workspace.fullscreen);
    s.run("workspace.toggleFocusMode", &json!({})).unwrap();
    assert!(s.workspace.fullscreen && s.focus_mode(), "Focus Mode takes the screen");
    // F11 from Focus Mode leaves both, and F11 again doesn't bring Focus Mode back.
    s.run("workspace.toggleFullscreen", &json!({})).unwrap();
    assert!(!s.workspace.fullscreen && !s.focus_mode());
    s.run("workspace.toggleFullscreen", &json!({})).unwrap();
    assert!(s.workspace.fullscreen && !s.focus_mode());
    // From plain full screen it goes to Focus Mode; leaving it leaves full screen.
    s.run("workspace.toggleFocusMode", &json!({})).unwrap();
    assert!(s.focus_mode());
    s.run("workspace.toggleFocusMode", &json!({})).unwrap();
    assert!(!s.workspace.fullscreen && !s.focus_mode());
    s.run("workspace.toggleFocusMode", &json!({})).unwrap();
    // Deleting allowed: Backspace deletes.
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.backspace", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "one tw");
    // Off: what is written stays.
    s.run("focus.setAllowDelete", &json!({"value": false})).unwrap();
    for id in ["text.backspace", "text.delete", "text.deleteWordBackward", "edit.undo"] {
        assert!(matches!(s.run(id, &json!({})), Err(crate::CmdError::Disabled(_))), "{id}");
    }
    s.run("select.text", &json!({"text": "one"})).unwrap();
    assert!(s.run("edit.cut", &json!({})).is_err());
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "one! tw", "typing over a selection adds after it");
    s.run("select.text", &json!({"text": "tw"})).unwrap();
    s.run("edit.paste", &json!({"text": "o"})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "one! two");
    // Leaving full screen gives deleting back; the settings are the vault's.
    s.run("workspace.toggleFullscreen", &json!({"value": false})).unwrap();
    s.run("text.backspace", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "one! tw");
    s.run("focus.setDimParagraphs", &json!({"value": true})).unwrap();
    s.run("focus.setTypewriter", &json!({"value": true})).unwrap();
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let o = &t.options;
    assert!(o.focus_dim && !o.focus_allow_delete && o.focus_typewriter);
    assert!(!t.workspace.fullscreen, "full screen itself is not saved");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Panes (R1b): each pane has its own tabs; splitting adds a pane with a new tab beside (or
/// under) the focused one, as many as wanted (16 at most); the active tab is the focused
/// pane's; a new tab opens in the focused pane; Next Tab cycles in the pane; a pane whose last
/// tab closes goes; Close Split puts every tab in one pane.
#[test]
fn panes_split_and_follow_the_active_tab() {
    use crate::panes::PaneNode;
    let (dir, mut s) = temp_vault("split");
    for n in ["A", "B", "C", "D"] {
        std::fs::write(dir.join(format!("{n}.md")), n).unwrap();
    }
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let a = s.tab_id();
    assert!(s.run("workspace.focusOtherPane", &json!({})).is_err(), "one pane");
    s.run("workspace.splitVertical", &json!({})).unwrap();
    assert!(matches!(&s.panes().root, PaneNode::Split { vertical: true, children, .. } if children.len() == 2));
    assert!(s.tab_is_empty() && s.tab_id() != a);
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    let b = s.tab_id();
    // The other pane shows A, parked.
    assert_eq!(s.parked_view(a).map(|v| (v.0.plain_text(), v.2)), Some(("A".into(), None)));
    s.run("workspace.focusOtherPane", &json!({})).unwrap();
    assert_eq!(s.tab_id(), a);
    // A new tab opens in the focused pane, after its tab.
    s.run("file.open", &json!({"path": "C.md", "newTab": true})).unwrap();
    let c = s.tab_id();
    let panes = s.panes().panes();
    assert_eq!(panes.iter().map(|p| p.tabs.clone()).collect::<Vec<_>>(), vec![vec![a, c], vec![b]]);
    let titles: Vec<String> = s.tabs().into_iter().map(|t| t.title).collect();
    assert_eq!(titles, ["A", "C", "B"], "pane after pane");
    // Next Tab stays in the pane.
    s.run("workspace.nextTab", &json!({})).unwrap();
    assert_eq!(s.tab_id(), a);
    s.run("workspace.nextTab", &json!({})).unwrap();
    assert_eq!(s.tab_id(), c);
    // A third pane, under the first: a tree.
    s.run("workspace.splitHorizontal", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "D.md"})).unwrap();
    let d = s.tab_id();
    assert_eq!(s.panes().pane_count(), 3);
    let r = s.run("workspace.tabs", &json!({})).unwrap();
    assert_eq!(r["panes"]["root"]["kind"], json!("split"));
    assert_eq!(r["panes"]["root"]["children"][0]["kind"], json!("split"), "{r}");
    // Going to a tab of another pane focuses that pane.
    let at_b = s.tab_index(b).unwrap();
    s.run("workspace.goToTab", &json!({"index": at_b})).unwrap();
    assert_eq!(s.panes().focused().map(|p| p.shown), Some(b));
    // Closing a pane's last tab closes the pane; the pane before it gets the focus.
    s.run("workspace.closeTab", &json!({})).unwrap();
    assert_eq!(s.panes().pane_count(), 2);
    assert_eq!(s.tab_id(), d);
    s.run("workspace.unsplit", &json!({})).unwrap();
    assert_eq!(s.panes().pane_count(), 1);
    assert_eq!(s.panes().order(), vec![a, c, d]);
    assert_eq!(s.tab_id(), d, "the active tab stays");
    // Close other tabs: one tab, one pane.
    s.run("workspace.splitVertical", &json!({})).unwrap();
    s.run("workspace.closeOtherTabs", &json!({})).unwrap();
    assert_eq!((s.panes().pane_count(), s.tab_count()), (1, 1));
    for _ in 0..20 {
        let _ = s.run("workspace.splitVertical", &json!({}));
    }
    assert_eq!(s.panes().pane_count(), crate::panes::MAX_PANES);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug « Merged top bar »: the window's own buttons are commands; each leaves its
/// request for the window. Help lists the main commands with their shortcuts.
#[test]
fn window_buttons_and_help_are_commands() {
    let mut s = Session::new(Document::new());
    assert_eq!(s.window_request, None);
    for (id, r) in [
        ("window.minimize", crate::window::Request::Minimize),
        ("window.toggleMaximize", crate::window::Request::ToggleMaximize),
        ("window.close", crate::window::Request::Close),
    ] {
        s.run(id, &json!({})).unwrap();
        assert_eq!(s.window_request.take(), Some(r));
    }
    let help = s.run("workspace.openHelp", &json!({})).unwrap();
    let palette = help["commands"].as_array().unwrap().iter().find(|c| c["id"] == "workspace.commandPalette").unwrap();
    assert_eq!(palette["shortcut"], json!("Mod+P"));
    assert!(help["commands"].as_array().unwrap().iter().any(|c| c["id"] == "tools.openDailyNote"));
    let mut on = |id: &str| s.run(id, &json!({})).unwrap()["workspace"].clone();
    assert_eq!(on("workspace.toggleLeftSidebar")["leftSidebar"], json!(false));
    assert_eq!(on("workspace.toggleLeftSidebar")["leftSidebar"], json!(true));
    assert_eq!(on("workspace.toggleRightSidebar")["rightSidebar"], json!(false));
}

/// Bug "changer de coffre" (2026-10-23): switching vaults showed the old vault's note, as if it
/// belonged to the new one. Now the old vault's notes are saved and its tabs closed (kept in its
/// own `.pyrite/workspace.json`); the new vault's tabs come back, else an empty tab. Going back
/// brings the old tabs back.
#[test]
fn switching_vaults_closes_the_old_vaults_tabs() {
    let (one, mut s) = temp_vault("switch-one");
    let (two, _) = temp_vault("switch-two");
    std::fs::write(one.join("A.md"), "alpha").unwrap();
    std::fs::write(one.join("notes/B.md"), "beta").unwrap();
    std::fs::write(two.join("C.md"), "gamma").unwrap();
    s.remember_workspace();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "notes/B.md", "newTab": true})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    s.run("vault.open", &json!({"path": two.to_str().unwrap()})).unwrap();
    // The edit was saved; nothing of the old vault is shown.
    assert_eq!(std::fs::read_to_string(one.join("notes/B.md")).unwrap(), "beta!");
    assert_eq!(s.tab_count(), 1);
    assert!(s.tab_is_empty() && s.tab.path.is_none(), "{:?}", s.tab.path);
    assert!(!s.has_closed_tab(), "Reopen Closed Tab can't bring a note of the old vault");
    s.run("file.open", &json!({"path": "C.md"})).unwrap();
    // Back in the first vault: its tabs come back; and the second's when going there again.
    s.run("vault.open", &json!({"path": one.to_str().unwrap()})).unwrap();
    assert_eq!(tab_titles(&s), ["A", "B"]);
    assert_eq!(s.tab.doc.plain_text(), "beta!");
    s.run("vault.open", &json!({"path": two.to_str().unwrap()})).unwrap();
    assert_eq!(tab_titles(&s), ["C"]);
    // Opening the open vault again changes nothing.
    s.run("vault.open", &json!({"path": two.to_str().unwrap()})).unwrap();
    assert_eq!(tab_titles(&s), ["C"]);
    let _ = std::fs::remove_dir_all(&one);
    let _ = std::fs::remove_dir_all(&two);
}

/// A new note with no file is never lost by a vault switch: the switch is refused, unless
/// `discard` gives it up.
#[test]
fn switching_vaults_keeps_an_unsaved_note_without_a_file() {
    let (one, mut s) = temp_vault("switch-unsaved-one");
    let (two, _) = temp_vault("switch-unsaved-two");
    s.tab.path = None;
    s.run("text.insert", &json!({"text": "draft"})).unwrap();
    assert!(s.tab.dirty && s.tab.path.is_none());
    let err = s.run("vault.open", &json!({"path": two.to_str().unwrap()})).unwrap_err().to_string();
    assert!(err.contains("discard"), "{err}");
    assert_eq!(s.vault_root.as_deref(), Some(crate::fsys::canonicalize(&one).unwrap().as_path()));
    assert_eq!(s.tab.doc.plain_text(), "draft");
    s.run("vault.open", &json!({"path": two.to_str().unwrap(), "discard": true})).unwrap();
    assert!(s.tab_is_empty());
    let _ = std::fs::remove_dir_all(&one);
    let _ = std::fs::remove_dir_all(&two);
}

/// New Note (Mod+N) opens the note in a new tab, as Mod+T then Mod+N did (owner's request,
/// 2026-11-03); an empty tab takes it; `newTab: false` keeps the active tab.
#[test]
fn a_new_note_opens_in_a_new_tab() {
    let (dir, mut s) = temp_vault("newnote-tab");
    std::fs::write(dir.join("A.md"), "alpha").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.new", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["Untitled"], "the empty tab took it");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.new", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["A", "Untitled 1"]);
    assert_eq!(s.active_tab(), 1);
    s.run("file.new", &json!({"newTab": false})).unwrap();
    assert_eq!(tab_titles(&s), ["A", "Untitled 2"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Shortcut hints (owner's request, 2026-11-03): the keys useful where the user is, each the
/// shortcut of its command; the graph toggles between the vault and the note.
#[test]
fn shortcut_hints_follow_the_context() {
    let (dir, mut s) = temp_vault("hints");
    std::fs::write(dir.join("A.md"), "alpha [[B]]\n- [ ] task").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    let ctx = |s: &mut Session| s.run("workspace.hints", &json!({})).unwrap();
    let keys = |r: &serde_json::Value| -> Vec<String> {
        r["hints"].as_array().unwrap().iter().map(|h| h["keys"].as_str().unwrap().to_string()).collect()
    };
    let r = ctx(&mut s);
    assert_eq!(r["context"], json!("emptyTab"));
    assert!(keys(&r).contains(&"Mod+N".to_string()));
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let r = ctx(&mut s);
    assert_eq!(r["context"], json!("editing"));
    assert_eq!(keys(&r).first().map(String::as_str), Some("Mod+P"), "the palette first");
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 8}, "focus": {"block": 0, "off": 8}})).unwrap();
    let r = ctx(&mut s);
    assert_eq!(r["context"], json!("onLink"));
    assert!(keys(&r).contains(&"Mod+Enter".to_string()));
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 5}})).unwrap();
    assert!(keys(&ctx(&mut s)).contains(&"Mod+B".to_string()));
    s.run("select.set", &json!({"anchor": {"block": 1, "off": 7}, "focus": {"block": 1, "off": 7}})).unwrap();
    assert_eq!(ctx(&mut s)["context"], json!("onTask"));
    // Every hint naming a command gives its shortcut.
    for h in ctx(&mut s)["hints"].as_array().unwrap() {
        if let Some(id) = h["command"].as_str() {
            assert_eq!(s.registry().get(id).unwrap().shortcut, h["keys"].as_str().unwrap());
        }
    }
    s.run("graph.openGlobal", &json!({})).unwrap();
    assert_eq!(ctx(&mut s)["context"], json!({"graph": {"local": false}}));
    s.run("graph.toggleScope", &json!({})).unwrap();
    assert!(s.tab.graph_view.as_ref().is_some_and(|g| g.local), "this note's graph");
    s.run("graph.toggleScope", &json!({})).unwrap();
    assert!(s.tab.graph_view.as_ref().is_some_and(|g| !g.local), "the vault's again");
    s.run("graph.close", &json!({})).unwrap();
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    assert_eq!(keys(&ctx(&mut s)).first().map(String::as_str), Some("Mod+E"));
    // The setting: saved in the vault.
    s.run("appearance.toggleHints", &json!({"value": false})).unwrap();
    let mut t = Session::new(pyrite_model::Document::new());
    t.access = crate::FileAccess::Unrestricted;
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(!t.appearance.hints);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the tab shows, for the graph cycle's tests.
fn graph_shown(s: &Session) -> &'static str {
    match &s.tab.graph_view {
        None => "note",
        Some(view) if view.local => "local",
        Some(_) => "vault",
    }
}

/// bugs: one key walks the three views, Shift the other way, each view one key from the others.
#[test]
fn the_graph_cycle_walks_the_three_views_both_ways() {
    let (dir, mut s) = temp_vault("graph-cycle");
    std::fs::write(dir.join("A.md"), "alpha").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    assert_eq!(s.registry().get("graph.cycleNext").unwrap().shortcut, "Mod+G");
    assert_eq!(s.registry().get("graph.cyclePrevious").unwrap().shortcut, "Mod+Shift+G");
    for expected in ["vault", "local", "note", "vault"] {
        s.run("graph.cycleNext", &json!({})).unwrap();
        assert_eq!(graph_shown(&s), expected);
    }
    for expected in ["note", "local", "vault", "note"] {
        s.run("graph.cyclePrevious", &json!({})).unwrap();
        assert_eq!(graph_shown(&s), expected);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Without a note there is no local graph: the cycle is the view and the vault's graph, and the
/// status bar doesn't say the same thing twice.
#[test]
fn without_a_note_the_graph_cycle_has_two_views() {
    let (dir, mut s) = temp_vault("graph-cycle-empty");
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    for command in ["graph.cycleNext", "graph.cyclePrevious"] {
        s.run(command, &json!({})).unwrap();
        assert_eq!(graph_shown(&s), "vault", "{command}");
        let hints = s.run("workspace.hints", &json!({})).unwrap();
        let backs = hints["hints"].as_array().unwrap().iter().filter(|h| h["label"] == "Back to the note").count();
        assert_eq!(backs, 1, "{hints}");
        s.run(command, &json!({})).unwrap();
        assert_eq!(graph_shown(&s), "note", "{command}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A graph lies over the tab's note: from a pinned tab the cycle stays there and comes back, and
/// the filters follow it from one graph to the other.
#[test]
fn the_graph_cycle_stays_in_a_pinned_tab_and_keeps_the_filters() {
    let (dir, mut s) = temp_vault("graph-cycle-pinned");
    std::fs::write(dir.join("A.md"), "alpha").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.tab.pinned = true;
    let tabs = s.tab_count();
    s.run("graph.cycleNext", &json!({})).unwrap();
    s.run("graph.openLocal", &json!({"tags": true, "search": "alp"})).unwrap();
    s.run("graph.cyclePrevious", &json!({})).unwrap();
    let view = s.tab.graph_view.as_ref().unwrap();
    assert!(!view.local && view.query.tags && view.query.search == "alp", "{view:?}");
    s.run("graph.cycleNext", &json!({})).unwrap();
    let view = s.tab.graph_view.as_ref().unwrap();
    assert!(view.local && view.query.tags && view.query.search == "alp", "{view:?}");
    s.run("graph.cycleNext", &json!({})).unwrap();
    assert_eq!(graph_shown(&s), "note");
    assert_eq!(s.tab_count(), tabs, "the cycle stays in the tab");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A command's key can change: the key then runs it, the former one stops, the hints follow,
/// and it comes back with the vault.
#[test]
fn a_hotkey_changes_runs_and_comes_back_with_the_vault() {
    let (dir, mut s) = temp_vault("hotkeys");
    assert_eq!(s.by_shortcut("Mod+B").map(|c| c.id), Some("format.bold"));

    let r = s.run("hotkeys.set", &json!({"command": "format.bold", "key": "alt+shift+mod+k"})).unwrap();
    assert_eq!(r["key"], json!("Mod+Alt+Shift+K"));
    assert_eq!(r["settings"]["saved"], json!(true));
    assert_eq!(s.by_shortcut("Mod+Alt+Shift+K").map(|c| c.id), Some("format.bold"));
    assert!(s.by_shortcut("Mod+B").is_none());

    let spec = s.registry().get("format.bold").unwrap().clone();
    assert_eq!(s.shortcut(&spec), "Mod+Alt+Shift+K");
    let listed = s.run("hotkeys.list", &json!({})).unwrap();
    let row = listed["hotkeys"].as_array().unwrap().iter().find(|h| h["id"] == "format.bold").unwrap();
    assert_eq!((row["default"].clone(), row["custom"].clone()), (json!("Mod+B"), json!(true)));

    let mut t = Session::new(Document::new());
    t.access = crate::FileAccess::Unrestricted;
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(t.by_shortcut("Mod+Alt+Shift+K").map(|c| c.id), Some("format.bold"));

    // Back to the default: nothing differs any more.
    s.run("hotkeys.reset", &json!({"command": "format.bold"})).unwrap();
    assert_eq!(s.by_shortcut("Mod+B").map(|c| c.id), Some("format.bold"));
    assert!(s.options.hotkeys.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A key has one command: taking it is asked for, and the other command keeps its second key
/// if it has one. Going back asks too.
#[test]
fn a_hotkey_used_elsewhere_is_taken_only_when_asked() {
    let mut s = session("x");
    let bold = |key: &str, replace: bool| json!({"command": "format.bold", "key": key, "replace": replace});
    assert!(s.run("hotkeys.set", &bold("Mod+I", false)).is_err());
    assert_eq!(s.by_shortcut("Mod+B").map(|c| c.id), Some("format.bold"));

    s.run("hotkeys.set", &bold("Mod+I", true)).unwrap();
    assert_eq!(s.by_shortcut("Mod+I").map(|c| c.id), Some("format.bold"));
    assert_eq!(s.options.hotkeys.get("format.italic").map(String::as_str), Some(""));
    // Italic's own key is now bold's: resetting italic asks, as any key does.
    assert!(s.run("hotkeys.reset", &json!({"command": "format.italic"})).is_err());
    s.run("hotkeys.reset", &json!({"command": "format.italic", "replace": true})).unwrap();
    assert_eq!(s.by_shortcut("Mod+I").map(|c| c.id), Some("format.italic"));

    // The palette has two keys: it keeps the second when the first goes.
    s.run("hotkeys.set", &json!({"command": "format.bold", "key": "Mod+P", "replace": true})).unwrap();
    assert_eq!(s.by_shortcut("Mod+Shift+P").map(|c| c.id), Some("workspace.commandPalette"));
}

/// A command can have several keys (Obsidian 1.15's several hotkeys): one added runs it beside
/// its own; a key added to another command leaves the first; its own key taken off, an added
/// one takes its place; at most four are added.
#[test]
fn a_command_has_several_keys() {
    let mut s = session("x");
    let add = |s: &mut Session, command: &str, key: &str, replace: bool| {
        s.run("hotkeys.add", &json!({"command": command, "key": key, "replace": replace}))
    };
    let r = add(&mut s, "format.bold", "Mod+Alt+B", false).unwrap();
    assert_eq!((r["key"].clone(), r["more"].clone()), (json!("Mod+B"), json!(["Mod+Alt+B"])));
    assert_eq!(s.by_shortcut("Mod+Alt+B").map(|c| c.id), Some("format.bold"));
    assert_eq!(s.by_shortcut("Mod+B").map(|c| c.id), Some("format.bold"));
    assert!(add(&mut s, "format.italic", "Mod+Alt+B", false).is_err(), "bold has it");
    add(&mut s, "format.italic", "Mod+Alt+B", true).unwrap();
    assert_eq!(s.by_shortcut("Mod+Alt+B").map(|c| c.id), Some("format.italic"));
    assert!(s.added_keys("format.bold").is_empty());
    assert_eq!(s.by_shortcut("Mod+B").map(|c| c.id), Some("format.bold"), "bold keeps its own");
    assert!(add(&mut s, "format.bold", "K", false).is_err(), "not a key");

    // Its own key off: the one added takes its place.
    s.run("hotkeys.set", &json!({"command": "format.italic", "key": ""})).unwrap();
    let italic = s.registry().get("format.italic").unwrap().clone();
    assert_eq!(s.shortcut(&italic), "Mod+Alt+B");
    assert!(s.added_keys("format.italic").is_empty());

    for key in ["F6", "F8", "F9", "Mod+Alt+Shift+Y"] {
        add(&mut s, "format.bold", key, true).unwrap();
    }
    assert!(add(&mut s, "format.bold", "Mod+Alt+Shift+U", true).is_err(), "four at most");
    s.run("hotkeys.add", &json!({"command": "format.bold", "key": "F8", "remove": true})).unwrap();
    assert_eq!(s.added_keys("format.bold"), ["F6", "F9", "Mod+Alt+Shift+Y"]);
    assert!(s.by_shortcut("F8").is_none_or(|c| c.id != "format.bold"));
    assert!(s.run("hotkeys.add", &json!({"command": "format.bold", "key": "F8", "remove": true})).is_err());
}

/// Typing and the window keep their keys.
#[test]
fn some_keys_and_commands_are_not_given() {
    let mut s = session("x");
    let set = |s: &mut Session, command: &str, key: &str| {
        s.run("hotkeys.set", &json!({"command": command, "key": key, "replace": true}))
    };
    for key in ["K", "Shift+K", "Enter", "Left", "Mod+1", "Mod+Tab", "Mod+C", "Mod+Left", "Mod+Shift+Left", "Mod+", "é"]
    {
        assert!(set(&mut s, "format.bold", key).is_err(), "{key}");
    }
    assert!(set(&mut s, "format.bold", "F6").is_ok());
    assert!(set(&mut s, "edit.copy", "Mod+Alt+C").is_err());
    assert!(set(&mut s, "caret.left", "Mod+Alt+L").is_err());
    assert!(set(&mut s, "no.such", "Mod+Alt+L").is_err());
    assert!(!s.hotkeys().iter().any(|h| h.spec_id == "caret.left" || h.spec_id == "edit.paste"));
}

fn note_tabs(names: &[&str]) -> (std::path::PathBuf, Session) {
    let (dir, mut s) = temp_vault(&format!("tabs-{}", names.join("-")));
    for n in names {
        std::fs::write(dir.join(format!("{n}.md")), format!("[[{n}]] text\n")).unwrap();
    }
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    for (i, n) in names.iter().enumerate() {
        s.run("file.open", &json!({"path": format!("{n}.md"), "newTab": i > 0})).unwrap();
    }
    (dir, s)
}

fn pane_titles(s: &Session) -> Vec<Vec<String>> {
    let tabs = s.tabs();
    let title = |id: &u64| tabs.iter().find(|t| t.id == *id).map(|t| t.title.clone()).unwrap_or_default();
    s.panes().panes().iter().map(|p| p.tabs.iter().map(title).collect()).collect()
}

/// A pinned tab stays: Close refuses it, Close Others leaves it, and what opens from it opens
/// in a new tab.
#[test]
fn a_pinned_tab_stays_open_and_keeps_its_note() {
    let (_dir, mut s) = note_tabs(&["PinA", "PinB", "PinC"]);
    s.run("workspace.togglePin", &json!({"index": 0})).unwrap();
    assert!(s.tabs()[0].pinned, "another tab than the active one");
    assert_eq!(s.tab.path.as_ref().unwrap().file_stem().unwrap(), "PinC", "the active tab stayed");
    assert!(s.run("workspace.closeTab", &json!({"index": 0})).is_err());
    s.run("workspace.closeOtherTabs", &json!({})).unwrap();
    assert_eq!(pane_titles(&s), [["PinA", "PinC"]]);

    s.run("workspace.goToTab", &json!({"index": 0})).unwrap();
    assert!(s.run("workspace.closeTab", &json!({})).is_err());
    s.run("link.followLink", &json!({"target": "PinB"})).unwrap();
    assert_eq!(pane_titles(&s), [["PinA", "PinB", "PinC"]], "the pinned note stays in its tab");

    s.run("workspace.togglePin", &json!({"index": 0})).unwrap();
    assert!(s.run("workspace.closeTab", &json!({"index": 0})).is_ok());
}

/// Tabs change places, go into another pane or make a new one on a side of it; the panes follow
/// the active tab, and refused moves change nothing.
#[test]
fn tabs_are_moved_between_panes() {
    let (_dir, mut s) = note_tabs(&["MoveA", "MoveB", "MoveC"]);
    let first = s.panes().focus;
    s.run("workspace.moveTab", &json!({"index": 2, "pane": first, "at": 0})).unwrap();
    assert_eq!(pane_titles(&s), [["MoveC", "MoveA", "MoveB"]]);

    // MoveA isn't the active tab: it becomes it, and the note left was saved on the way.
    s.run("workspace.moveTab", &json!({"index": 1, "pane": first, "side": "right"})).unwrap();
    assert_eq!(pane_titles(&s), [vec!["MoveC", "MoveB"], vec!["MoveA"]]);
    assert_eq!(s.tab.path.as_ref().unwrap().file_stem().unwrap(), "MoveA");
    let second = s.panes().focus;
    assert_ne!(second, first);

    s.run("workspace.moveTab", &json!({"index": 1, "pane": second, "at": 0})).unwrap();
    assert_eq!(pane_titles(&s), [vec!["MoveC"], vec!["MoveB", "MoveA"]]);
    assert!(s.run("workspace.moveTab", &json!({"index": 0, "pane": first, "side": "up"})).is_err());
    assert_eq!(s.tab.path.as_ref().unwrap().file_stem().unwrap(), "MoveB", "refused: nothing moved");
    assert!(s.run("workspace.moveTab", &json!({"pane": 999})).is_err());
    assert!(s.run("workspace.moveTab", &json!({"index": 99, "pane": first})).is_err());

    s.run("workspace.moveTab", &json!({"index": 0, "pane": second})).unwrap();
    assert_eq!(pane_titles(&s), [["MoveB", "MoveA", "MoveC"]], "the pane left empty closed");
}

/// The panes, their sizes, the stacks and the pins come back with the vault; notes that are gone
/// leave their pane out.
#[test]
fn panes_come_back_with_the_vault() {
    let (dir, mut s) = note_tabs(&["KeepA", "KeepB", "KeepC"]);
    s.remember_workspace();
    let first = s.panes().focus;
    s.run("workspace.moveTab", &json!({"index": 2, "pane": first, "side": "right"})).unwrap();
    s.run("workspace.moveTab", &json!({"index": 1, "pane": first, "side": "down"})).unwrap();
    s.run("workspace.togglePin", &json!({"index": 0})).unwrap();
    s.run("workspace.goToTab", &json!({"index": 0})).unwrap();
    s.run("workspace.toggleStacked", &json!({})).unwrap();
    s.run("workspace.resizeSplit", &json!({"split": [], "sizes": [3, 1]})).unwrap();
    s.run("workspace.goToTab", &json!({"index": 2})).unwrap();
    let before = serde_json::to_value(s.panes()).unwrap();
    let shape = pane_titles(&s);
    crate::tabs::saved::save(&mut s);

    let reopen = |dir: &std::path::Path| {
        let mut again = Session::new(Document::new());
        again.access = crate::FileAccess::Unrestricted;
        again.remember_workspace();
        again.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        again
    };
    let again = reopen(&dir);
    assert_eq!(pane_titles(&again), shape);
    let after = serde_json::to_value(again.panes()).unwrap();
    assert_eq!(after["root"]["sizes"], before["root"]["sizes"]);
    assert_eq!(after["root"]["kind"], "split");
    assert_eq!(
        again.tab.path.as_ref().unwrap().file_stem().unwrap(),
        s.tab.path.as_ref().unwrap().file_stem().unwrap()
    );
    assert!(again.tabs()[0].pinned);
    assert!(again.panes().panes().iter().any(|p| p.stacked));

    std::fs::remove_file(dir.join("KeepC.md")).unwrap();
    let less = reopen(&dir);
    assert_eq!(pane_titles(&less).concat().len(), 2);
    assert_eq!(less.panes().pane_of(less.tab_id()).map(|p| p.shown), Some(less.tab_id()));
}

/// A file from before panes were kept opens its tabs in one pane.
#[test]
fn a_workspace_without_panes_opens_in_one() {
    let (dir, mut s) = note_tabs(&["OldA", "OldB"]);
    std::fs::create_dir_all(dir.join(".pyrite")).unwrap();
    let file = r#"{"tabs": [{"path": "OldA.md"}, {"path": "OldB.md"}], "active": 1}"#;
    std::fs::write(dir.join(".pyrite/workspace.json"), file).unwrap();
    s.remember_workspace();
    let mut again = Session::new(Document::new());
    again.access = crate::FileAccess::Unrestricted;
    again.remember_workspace();
    again.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(pane_titles(&again), [["OldA", "OldB"]]);
}

/// A view's keys are the registry's: Escape keeps one cursor first, then leaves Focus Mode,
/// then closes the graph; Mod+1 to Mod+9 go to a tab; the graph's + - 0 zoom only over it.
#[test]
fn the_keys_of_a_view_follow_where_they_are_pressed() {
    let (_dir, mut s) = temp_vault("view-keys");
    let key = |s: &Session, k: &str| s.bound_key(k);
    assert_eq!(key(&s, "Escape"), None);
    assert_eq!(key(&s, "-"), None, "the editor types a minus");
    assert_eq!(key(&s, "Mod+1"), Some(("workspace.goToTab", json!({"index": 0}))));
    assert_eq!(key(&s, "Mod+9"), Some(("workspace.goToTab", json!({"last": true}))));
    s.run("text.insert", &json!({"text": "two words"})).unwrap();
    s.run("workspace.toggleFocusMode", &json!({"value": true})).unwrap();
    assert_eq!(key(&s, "Escape"), Some(("workspace.toggleFocusMode", json!({"value": false}))));
    s.run("select.addCursor", &json!({"at": {"block": 0, "off": 1}})).unwrap();
    assert_eq!(key(&s, "Escape"), Some(("select.clearCursors", json!({}))));
    s.run("select.clearCursors", &json!({})).unwrap();
    s.run("workspace.toggleFocusMode", &json!({"value": false})).unwrap();
    s.run("graph.openGlobal", &json!({})).unwrap();
    assert_eq!(key(&s, "Escape"), Some(("graph.close", json!({}))));
    assert_eq!(key(&s, "="), Some(("graph.zoomIn", json!({}))));
    assert_eq!(key(&s, "0"), Some(("graph.zoomToFit", json!({}))));
    // Told where the command is shown, when they run it as it is.
    let close = s.registry().get("graph.close").unwrap();
    assert_eq!(s.key_shown(close), "Escape");
    assert_eq!(s.key_shown(s.registry().get("workspace.goToTab").unwrap()), "");
    // They are the view's: the user can't give them to a command.
    assert_eq!(s.key_problem("format.bold", "Mod+3"), Some(crate::hotkeys::KeyProblem::Reserved));
}

/// Each key a view gives a command runs it with parameters it takes.
#[test]
fn a_views_keys_carry_parameters_their_command_takes() {
    let reg = crate::cmd::registry();
    for spec in reg.all() {
        for b in spec.bindings {
            let params: serde_json::Value = serde_json::from_str(b.params).unwrap();
            assert!((spec.check)(&params).is_ok(), "{} {}: {}", spec.id, b.key, b.params);
        }
    }
}

/// Focus a neighbouring pane (1.15.1: Focus on Tab Group to the Left, Right, Above, Below): the
/// pane on that side becomes the focused one; none there, nothing moves.
#[test]
fn the_pane_on_a_side_takes_the_focus() {
    let (dir, mut s) = temp_vault("neighbour");
    for n in ["A", "B", "C"] {
        std::fs::write(dir.join(format!("{n}.md")), n).unwrap();
    }
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let a = s.tab_id();
    assert!(s.run("workspace.focusGroup", &json!({"side": "right"})).is_err(), "one pane");
    s.run("workspace.splitVertical", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "B.md"})).unwrap();
    let b = s.tab_id();
    s.run("workspace.splitHorizontal", &json!({})).unwrap();
    s.run("file.open", &json!({"path": "C.md"})).unwrap();
    let c = s.tab_id();
    // A | (B over C), C focused.
    s.run("workspace.focusGroup", &json!({"side": "up"})).unwrap();
    assert_eq!(s.tab_id(), b);
    s.run("workspace.focusGroup", &json!({"side": "left"})).unwrap();
    assert_eq!(s.tab_id(), a);
    assert!(s.run("workspace.focusGroup", &json!({"side": "left"})).is_err(), "the window's edge");
    assert_eq!(s.tab_id(), a);
    s.run("workspace.focusGroup", &json!({"side": "right"})).unwrap();
    assert_eq!(s.tab_id(), b);
    s.run("workspace.focusGroup", &json!({"side": "down"})).unwrap();
    assert_eq!(s.tab_id(), c);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The window's zoom goes by levels, 50 % to 300 %, and is kept with the vault's appearance; the
/// window can stay on top; the debug information names the version, never a note.
#[test]
fn the_window_zooms_stays_on_top_and_describes_itself() {
    let (dir, mut s) = temp_vault("zoom");
    std::fs::write(dir.join("Secret plans.md"), "x").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(s.run("app.zoomIn", &json!({})).unwrap()["zoom"], json!(1.1));
    s.run("app.zoomIn", &json!({})).unwrap();
    assert_eq!(s.appearance.zoom, 1.25);
    for _ in 0..20 {
        s.run("app.zoomOut", &json!({})).unwrap();
    }
    assert_eq!(s.appearance.zoom, 0.5, "the smallest level stays");
    s.run("app.zoomIn", &json!({})).unwrap();
    let mut t = Session::new(Document::new());
    t.access = crate::FileAccess::Unrestricted;
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(t.appearance.zoom, 0.67, "kept with the vault");
    t.run("app.zoomReset", &json!({})).unwrap();
    assert_eq!(t.appearance.zoom, 1.0);

    assert!(!t.workspace.on_top);
    t.run("window.toggleAlwaysOnTop", &json!({})).unwrap();
    assert!(t.workspace.on_top);
    t.run("window.toggleAlwaysOnTop", &json!({"value": false})).unwrap();
    assert!(!t.workspace.on_top);

    let r = t.run("app.debugInfo", &json!({})).unwrap();
    let text = r["text"].as_str().unwrap();
    assert!(text.contains(env!("CARGO_PKG_VERSION")) && text.contains("notes: 1"), "{text}");
    assert!(!text.contains("Secret"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Layouts (Obsidian's Workspaces): the tabs, their panes and the side panels saved under a
/// name come back in one go, the tabs open then closed first; a note gone is skipped; deleted,
/// a layout is no longer offered; a temporary vault keeps none.
#[test]
fn a_layout_is_saved_loaded_and_deleted() {
    let (dir, mut s) = temp_vault("layouts");
    std::fs::write(dir.join("A.md"), "alpha").unwrap();
    std::fs::write(dir.join("notes/B.md"), "beta").unwrap();
    std::fs::write(dir.join("C.md"), "gamma").unwrap();
    assert!(s.run("workspaces.load", &json!({})).is_err(), "none saved yet");
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "notes/B.md", "newTab": true})).unwrap();
    s.run("workspace.showBookmarks", &json!({})).unwrap();
    let r = s.run("workspaces.save", &json!({"name": " Writing "})).unwrap();
    assert_eq!((r["saved"].clone(), r["tabs"].clone()), (json!("Writing"), json!(2)));
    assert!(s.run("workspaces.save", &json!({"name": "  "})).is_err());
    // Another arrangement, then the layout back.
    s.run("file.open", &json!({"path": "C.md", "newTab": true})).unwrap();
    s.run("workspace.closeOtherTabs", &json!({"index": 2})).unwrap();
    s.run("workspace.showFiles", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "edited "})).unwrap();
    assert_eq!(s.run("workspaces.load", &json!({})).unwrap()["layouts"], json!(["Writing"]));
    s.run("workspaces.load", &json!({"name": "Writing"})).unwrap();
    assert_eq!(tab_titles(&s), ["A", "B"]);
    assert_eq!(s.active_tab(), 1);
    assert_eq!(s.workspace.left_view, crate::LeftView::Bookmarks);
    assert!(!s.tab.dirty && !s.can_undo());
    assert!(std::fs::read_to_string(dir.join("C.md")).unwrap().starts_with("edited "), "saved before closing");
    // A note gone is skipped.
    std::fs::remove_file(dir.join("A.md")).unwrap();
    s.run("workspaces.load", &json!({"name": "Writing"})).unwrap();
    assert_eq!(tab_titles(&s), ["B"]);
    assert!(s.run("workspaces.load", &json!({"name": "Nope"})).is_err());
    assert_eq!(s.run("workspaces.delete", &json!({"name": "Writing"})).unwrap()["layouts"], json!([]));
    assert!(s.run("workspaces.delete", &json!({"name": "Writing"})).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Search the Settings: the settings whose name or description hold the words, case and
/// accents aside, each with its section.
#[test]
fn the_settings_are_searched() {
    let mut s = Session::new(Document::new());
    let r = s.run("workspace.searchSettings", &json!({"query": "MERGING"})).unwrap();
    assert_eq!(
        r["settings"],
        json!([{"section": "Note composer", "id": "mergeAt", "label": "Text position when merging", "command": "composer.setOptions"}])
    );
    let r = s.run("workspace.searchSettings", &json!({"query": "tabs at startup"})).unwrap();
    assert_eq!(r["settings"][0]["id"], json!("restoreTabs"));
    assert_eq!(s.run("workspace.searchSettings", &json!({})).unwrap()["settings"], json!([]));
    // As the window shows them: translated, accents aside.
    let description = crate::cmd::settings::describe(&s);
    let french = |t: &str| if t == "Reopen tabs at startup" { "Rouvrir à l'écran".into() } else { t.to_string() };
    let found = crate::cmd::settings::matching(&description, "ECRAN", french);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].1["id"], json!("restoreTabs"));
}

/// Help's other commands: the release notes read from the changelog; the vault read again
/// from the disk, its tabs as they were, what changed behind Pyrite's back showing.
#[test]
fn the_release_notes_show_and_the_vault_reloads() {
    let r = Session::new(Document::new()).run("app.releaseNotes", &json!({"count": 2})).unwrap();
    let notes = r["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0]["date"].as_str().unwrap().len(), 10);
    assert!(!notes[0]["text"].as_str().unwrap().contains("**"));

    assert!(Session::new(Document::new()).run("app.reload", &json!({})).is_err(), "no vault");
    let (dir, mut s) = temp_vault("reload");
    std::fs::write(dir.join("A.md"), "alpha").unwrap();
    std::fs::write(dir.join("B.md"), "beta").unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "B.md", "newTab": true})).unwrap();
    s.run("text.insert", &json!({"text": "mine "})).unwrap();
    std::fs::write(dir.join("A.md"), "alpha, changed elsewhere").unwrap();
    std::fs::write(dir.join("C.md"), "new").unwrap();
    s.run("app.reload", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["A", "B"]);
    assert_eq!(std::fs::read_to_string(dir.join("B.md")).unwrap(), "mine beta", "saved first");
    assert!(!s.tab.dirty);
    assert!(s.graph.notes().count() >= 3, "the new note is indexed");
    s.run("workspace.nextTab", &json!({})).unwrap();
    assert_eq!(s.tab.doc.plain_text(), "alpha, changed elsewhere");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The trash shown in the file manager: the folder deleted files go to, as the setting says.
#[test]
fn the_trash_is_shown() {
    let (dir, mut s) = temp_vault("show-trash");
    std::fs::write(dir.join("Gone.md"), "bye").unwrap();
    s.run("files.setDeletedLocation", &json!({"location": "vault"})).unwrap();
    assert!(s.run("files.showTrash", &json!({})).is_err(), "nothing deleted yet");
    s.run("file.delete", &json!({"path": "Gone.md"})).unwrap();
    let r = s.run("files.showTrash", &json!({})).unwrap();
    assert!(r["folder"].as_str().unwrap().ends_with(".trash"), "{r}");
    s.run("files.setDeletedLocation", &json!({"location": "permanent"})).unwrap();
    assert!(s.run("files.showTrash", &json!({})).is_err(), "deleted for good");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The footnotes view lists the note's footnotes as Reading view numbers them; the context
/// menu opens at the caret only where a note's text shows.
#[test]
fn the_footnotes_are_listed_and_the_menu_opens_at_the_caret() {
    let mut s = session("Second[^b] then first[^a].\n\n[^a]: Alpha note.\n[^b]: Beta note.\n[^c]: Unused.");
    let r = s.run("workspace.showFootnotes", &json!({})).unwrap();
    assert!(s.workspace.right_sidebar && s.workspace.right_view == crate::RightView::Footnotes);
    let notes = r["footnotes"].as_array().unwrap();
    let shown: Vec<_> = notes.iter().map(|n| (n["number"].clone(), n["text"].clone(), n["line"].clone())).collect();
    assert_eq!(shown, [(json!(1), json!("Beta note."), json!(3)), (json!(2), json!("Alpha note."), json!(2))]);
    assert!(s.run("editor.contextMenu", &json!({})).is_ok());
    s.run("graph.open", &json!({})).unwrap();
    assert!(s.run("editor.contextMenu", &json!({})).is_err(), "the graph has no caret");
}

/// Obsidian's Settings › Core plugins: a plugin turned off takes its commands (they can't run,
/// and say why) and its settings with it; kept with the vault; on again, all comes back.
#[test]
fn a_core_plugin_turned_off_takes_its_commands() {
    let (dir, mut s) = temp_vault("core-plugins");
    let r = s.run("plugins.setCorePlugin", &json!({})).unwrap();
    assert!(r["plugins"].as_array().unwrap().contains(&json!("daily-notes")));
    // (The modules come after them, on or not.)
    let core = crate::plugins::CORE_PLUGINS.len();
    assert!(r["on"].as_array().unwrap().iter().take(core).all(|on| on == &json!(true)));
    assert_eq!(s.run("plugins.setCorePlugin", &json!({"plugin": "daily-notes"})).unwrap()["on"], json!(false));
    let e = s.run("tools.openDailyNote", &json!({})).unwrap_err().to_string();
    assert!(e.contains(crate::plugins::OFF), "{e}");
    s.run("plugins.setCorePlugin", &json!({"plugin": "graph", "on": false})).unwrap();
    assert!(s.run("graph.openGlobal", &json!({})).is_err());
    let desc = s.run("workspace.openSettings", &json!({})).unwrap().to_string();
    assert!(!desc.contains("tools.setDailyNote"), "its settings went with it");
    assert!(s.run("plugins.setCorePlugin", &json!({"plugin": "nope"})).is_err());
    // Kept with the vault.
    let mut t = Session::new(Document::new());
    t.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(t.run("tools.openDailyNote", &json!({})).is_err());
    t.run("plugins.setCorePlugin", &json!({"plugin": "daily-notes", "on": true})).unwrap();
    t.run("tools.openDailyNote", &json!({})).unwrap();
    assert!(t.run("graph.openGlobal", &json!({})).is_err(), "the other stays off");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Obsidian's Default view for new tabs, and each tab's own view: a tab keeps Reading view or
/// Source mode while another is shown; a new one opens in the editing view, or in Reading
/// view when the setting says so.
#[test]
fn each_tab_keeps_its_view_and_new_ones_take_the_default() {
    use crate::render::Mode;
    let mut s = Session::new(Document::new());
    s.run("workspace.setViewMode", &json!({"mode": "reading"})).unwrap();
    s.run("workspace.newTab", &json!({})).unwrap();
    assert_eq!(s.appearance.mode, Mode::LivePreview, "a new tab: the editing view");
    s.run("workspace.setViewMode", &json!({"mode": "source"})).unwrap();
    s.run("workspace.prevTab", &json!({})).unwrap();
    assert_eq!(s.appearance.mode, Mode::Reading, "the first tab kept its view");
    s.run("workspace.nextTab", &json!({})).unwrap();
    assert_eq!(s.appearance.mode, Mode::Source);
    s.run("workspace.newTab", &json!({})).unwrap();
    assert_eq!(s.appearance.mode, Mode::Source, "the editing view the window has");
    s.run("editor.setDefaultMode", &json!({"mode": "reading"})).unwrap();
    s.run("workspace.newTab", &json!({})).unwrap();
    assert_eq!(s.appearance.mode, Mode::Reading);
    s.run("workspace.splitVertical", &json!({})).unwrap();
    assert_eq!(s.appearance.mode, Mode::Reading, "a split's new tab too");
    assert!(s.run("editor.setDefaultMode", &json!({"mode": "nope"})).is_err());
}

/// Obsidian's windows of their own: a tab moved to a new window, a note opened in one; going
/// from window to window by the tabs; the last tab of a window closed, the window goes; a
/// window closed, its tabs come back to the main one. Every tab stays listed.
#[test]
fn tabs_go_to_windows_of_their_own_and_come_back() {
    let (dir, mut s) = temp_vault("windows");
    for n in ["A", "B", "C"] {
        std::fs::write(dir.join(format!("{n}.md")), n).unwrap();
    }
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    s.run("file.open", &json!({"path": "B.md", "newTab": true})).unwrap();
    assert!(s.run("workspace.closeWindow", &json!({})).is_err(), "no other window");
    let w = s.run("workspace.moveToWindow", &json!({})).unwrap()["window"].as_u64().unwrap();
    assert_ne!(w, crate::windows::MAIN);
    assert_eq!(s.active_window(), w);
    assert_eq!(tab_titles(&s), ["A", "B"], "every tab stays listed");
    assert_eq!(s.window_panes(crate::windows::MAIN).unwrap().order().len(), 1);
    // A note opened in another window: three windows.
    let r = s.run("workspace.openInWindow", &json!({"path": "C.md"})).unwrap();
    let w2 = r["window"].as_u64().unwrap();
    assert_eq!(s.other_windows(), [w, w2]);
    assert_eq!(s.tab.doc.title, "C");
    // Going to a tab of the main window makes it the active window; edits go to that tab.
    s.run("workspace.goToTab", &json!({"index": 0})).unwrap();
    assert_eq!((s.active_window(), s.tab.doc.title.as_str()), (crate::windows::MAIN, "A"));
    s.run("workspace.goToTab", &json!({"index": 1})).unwrap();
    assert_eq!((s.active_window(), s.tab.doc.title.as_str()), (w, "B"));
    // A new tab opens in the active window.
    s.run("workspace.newTab", &json!({})).unwrap();
    assert_eq!(s.window_panes(w).unwrap().order().len(), 2);
    // Its last tab closed, a window goes; the main window takes the focus.
    s.run("workspace.goToTab", &json!({"index": 3})).unwrap();
    assert_eq!(s.active_window(), w2);
    s.run("workspace.closeTab", &json!({})).unwrap();
    assert_eq!(s.other_windows(), [w]);
    assert_eq!(s.active_window(), crate::windows::MAIN);
    // A window closed: its tabs come back to the main one, nothing lost.
    s.run("workspace.closeWindow", &json!({"window": w})).unwrap();
    assert!(s.other_windows().is_empty());
    assert_eq!(s.tab_count(), 3);
    assert_eq!(s.window_panes(crate::windows::MAIN).unwrap().order().len(), 3);
    assert!(s.run("workspace.closeWindow", &json!({"window": 0})).is_err());
    // The main window's only tab moved: it gets a new, empty one.
    s.run("workspace.closeOtherTabs", &json!({})).unwrap();
    s.run("workspace.moveToWindow", &json!({})).unwrap();
    assert_eq!(s.tab_count(), 2);
    let r = s.run("workspace.windows", &json!({})).unwrap();
    assert_eq!(r["windows"].as_array().map(Vec::len), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Found on a phone (2026-12-15): a vault opened before Android gave the access to all files
/// showed no tab, its saved tabs refused; once the access came, the next save wrote that empty
/// window over them, and a sync took the loss to the computer. A file the session couldn't
/// read is now left as it is, and reloading the vault, as the app does when the access comes,
/// brings its tabs back.
#[cfg(unix)]
#[test]
fn saved_tabs_the_session_couldnt_read_are_never_written_over() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, _) = temp_vault("unread-tabs");
    std::fs::write(dir.join("A.md"), "alpha").unwrap();
    std::fs::write(dir.join("B.md"), "beta").unwrap();
    std::fs::create_dir_all(dir.join(".pyrite")).unwrap();
    let file = dir.join(".pyrite/workspace.json");
    let saved = r#"{"tabs": [{"path": "A.md"}], "active": 0}"#;
    std::fs::write(&file, saved).unwrap();
    let mode = |m| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    if std::fs::read(&file).is_ok() {
        // Run as root: nothing is refused.
        mode(0o644);
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    s.remember_workspace();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert!(s.tab_is_empty());
    // The access comes: the empty window is not saved over the tabs it never read.
    mode(0o644);
    s.run("workspace.newTab", &json!({})).unwrap();
    s.save_workspace();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), saved);
    // Reloaded, the vault's tabs come back, and they are saved from then on.
    s.run("app.reload", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["A"]);
    s.run("file.open", &json!({"path": "B.md", "newTab": true})).unwrap();
    assert!(std::fs::read_to_string(&file).unwrap().contains("B.md"));

    let _ = std::fs::remove_dir_all(&dir);
}

/// Found on the phone too (2026-12-15), after the fix above: the saved tabs could be read (the
/// app had written them), but their notes, written by another app, were refused until the
/// access to all files came; the tabs were dropped and the file saved without them. A tab
/// whose note is there but won't open stays saved, and comes back with the reload; one whose
/// note is gone is let go, as before. The note's error doesn't stay in the status bar.
#[cfg(unix)]
#[test]
fn a_saved_tab_whose_note_is_refused_stays_saved_until_it_opens() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, _) = temp_vault("refused-notes");
    let note = dir.join("A.md");
    std::fs::write(&note, "alpha").unwrap();
    std::fs::write(dir.join("B.md"), "beta").unwrap();
    std::fs::create_dir_all(dir.join(".pyrite")).unwrap();
    let file = dir.join(".pyrite/workspace.json");
    std::fs::write(&file, r#"{"tabs": [{"path": "A.md"}, {"path": "Gone.md"}, {"path": "B.md"}], "active": 0}"#)
        .unwrap();
    let mode = |m| std::fs::set_permissions(&note, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    if std::fs::read(&note).is_ok() {
        // Run as root: nothing is refused.
        mode(0o644);
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    s.remember_workspace();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    assert_eq!(tab_titles(&s), ["B"]);
    assert!(s.status.is_empty(), "{}", s.status);
    s.save_workspace();
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.contains("A.md") && saved.contains("B.md"), "{saved}");
    assert!(!saved.contains("Gone.md"), "{saved}");
    // The access comes: reloaded, the refused note opens in its tab.
    mode(0o644);
    s.run("app.reload", &json!({})).unwrap();
    assert_eq!(tab_titles(&s), ["B", "A"]);
    s.save_workspace();
    let saved = std::fs::read_to_string(&file).unwrap();
    assert_eq!(saved.matches("A.md").count(), 1, "{saved}");
    let _ = std::fs::remove_dir_all(&dir);
}
