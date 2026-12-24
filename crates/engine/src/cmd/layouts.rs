//! Layouts (Obsidian's Workspaces core plugin): the open tabs, their panes and the side panels,
//! kept under a name in the vault's settings folder (`workspaces.json`) and brought back in
//! one go. The tabs' own saving (`workspace.json`, reopened at startup) is another thing: that
//! one follows the window, these stay as they were saved.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::session::{LeftView, RightView};
use crate::shows::{List, Shows};
use crate::tabs::saved::SavedTabs;
use crate::{CmdError, CmdResult, CommandSpec, Session, io, params};

const FILE: &str = "workspaces.json";
const MAX_BYTES: usize = 4 * 1024 * 1024;
/// More layouts than anyone names by hand.
const MAX_LAYOUTS: usize = 200;
const MAX_NAME_CHARS: usize = 100;

/// One saved layout.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Layout {
    /// The tabs, and which is active.
    pub tabs: SavedTabs,
    /// Whether the left panel is open.
    pub left_sidebar: bool,
    /// Whether the right one is.
    pub right_sidebar: bool,
    /// What the left panel shows.
    pub left_view: LeftView,
    /// What the right one shows.
    pub right_view: RightView,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Layouts {
    layouts: BTreeMap<String, Layout>,
}

params! {
    pub struct Save {
        /// Its name; a layout of that name is replaced.
        name: String,
    }
}

params! {
    pub struct Named {
        /// A saved layout's name; default: the names to choose from.
        name: Option<String>,
        /// Load even though a new note with unsaved changes and no file would close.
        discard: Option<bool>,
    }
}

fn need_settings(s: &Session) -> Option<&'static str> {
    if s.vault_root.is_none() {
        Some("no vault is open")
    } else if s.settings_dir().is_none() {
        Some("a temporary vault keeps no settings")
    } else {
        None
    }
}

fn has_layouts(s: &Session) -> Option<&'static str> {
    need_settings(s)
        .or_else(|| if read(s).is_ok_and(|l| !l.layouts.is_empty()) { None } else { Some("no layout was saved") })
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    let area = "View › Layouts";
    vec![
        CommandSpec::new("workspaces.save", "Save Layout", area, save)
            .note("the tabs, their panes and the side panels, under a name; the same name replaces it")
            .example(r#"{"name": "Writing"}"#)
            .when(need_settings)
            .keeps_document(),
        CommandSpec::new("workspaces.load", "Load Layout", area, load)
            .shows(Shows::Picks("name", List::Layouts))
            .note("the open tabs close (the open note saved first) and the layout's open; its notes that are gone are skipped")
            .example(r#"{"name": "Writing"}"#)
            .when(has_layouts)
            .loads(),
        CommandSpec::new("workspaces.delete", "Delete Layout", area, delete)
            .shows(Shows::Picks("name", List::Layouts))
            .example(r#"{"name": "Writing"}"#)
            .when(has_layouts)
            .keeps_document(),
    ]
}

fn file(s: &Session) -> Result<std::path::PathBuf, CmdError> {
    let reason = need_settings(s).unwrap_or("no settings folder");
    s.settings_dir().map(|d| d.join(FILE)).ok_or_else(|| CmdError::Disabled(reason.into()))
}

fn read(s: &Session) -> Result<Layouts, CmdError> {
    let mut all: Layouts = io::read_json(&s.access, &file(s)?, MAX_BYTES)?.unwrap_or_default();
    all.layouts.retain(|name, _| checked(name).is_ok());
    while all.layouts.len() > MAX_LAYOUTS {
        all.layouts.pop_last();
    }
    Ok(all)
}

fn write(s: &Session, all: &Layouts) -> Result<(), CmdError> {
    io::write_json::<Layouts>(&s.access, &file(s)?, MAX_BYTES, all).map(|_| ())
}

fn checked(name: &str) -> Result<String, CmdError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CmdError::Params("a layout needs a name".into()));
    }
    if name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(CmdError::Params(format!("a layout's name is one line of at most {MAX_NAME_CHARS} characters")));
    }
    Ok(name.to_string())
}

fn names(all: &Layouts) -> CmdResult {
    Ok(json!({"layouts": all.layouts.keys().collect::<Vec<_>>()}))
}

fn save(s: &mut Session, v: Save) -> CmdResult {
    let name = checked(&v.name)?;
    let mut all = read(s)?;
    if !all.layouts.contains_key(&name) && all.layouts.len() >= MAX_LAYOUTS {
        return Err(CmdError::Params(format!("at most {MAX_LAYOUTS} layouts: delete one first")));
    }
    let w = &s.workspace;
    let layout = Layout {
        tabs: crate::tabs::saved::current(s, true),
        left_sidebar: w.left_sidebar,
        right_sidebar: w.right_sidebar,
        left_view: w.left_view,
        right_view: w.right_view,
    };
    let tabs = layout.tabs.tabs.len();
    let replaced = all.layouts.insert(name.clone(), layout).is_some();
    write(s, &all)?;
    Ok(json!({"saved": name, "tabs": tabs, "replaced": replaced}))
}

fn load(s: &mut Session, v: Named) -> CmdResult {
    let all = read(s)?;
    let Some(raw) = v.name else { return names(&all) };
    let name = checked(&raw)?;
    let layout = all.layouts.get(&name).ok_or_else(|| CmdError::Params(format!("no layout “{name}”")))?;
    super::workspace::ready_to_close_all(s, v.discard == Some(true))?;
    s.close_all_tabs();
    let restored = crate::tabs::saved::restore(s, &layout.tabs);
    let w = &mut s.workspace;
    w.left_sidebar = layout.left_sidebar;
    w.right_sidebar = layout.right_sidebar;
    w.left_view = layout.left_view;
    w.right_view = layout.right_view;
    // Notes opened, not edited.
    s.loaded = true;
    Ok(json!({"loaded": name, "restored": restored}))
}

fn delete(s: &mut Session, v: Named) -> CmdResult {
    let mut all = read(s)?;
    let Some(raw) = v.name else { return names(&all) };
    let name = checked(&raw)?;
    if all.layouts.remove(&name).is_none() {
        return Err(CmdError::Params(format!("no layout “{name}”")));
    }
    write(s, &all)?;
    names(&all)
}
