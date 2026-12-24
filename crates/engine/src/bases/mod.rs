//! Bases: a `.base` file shows the vault's files as a database's rows, filtered, computed from
//! their properties, sorted, grouped and summed up; editing a cell edits the note's
//! frontmatter. This module reads the format ([`base`], on [`pyrite_formats::yaml`]), the
//! expression language ([`expr`], [`eval`], [`value`]), runs a view on the vault ([`files`],
//! [`run`](mod@run)), and keeps a base open in a tab ([`BaseView`]): its file, the view shown, the
//! search, the selected cells, and the undo steps. The commands are in `cmd::bases`.
//!
//! Bases came with Obsidian 1.9, after Pyrite's target (1.8.10): built at the owner's request
//! (2026-11-10), from Obsidian's published documentation.

pub mod base;
pub mod eval;
pub mod expr;
pub mod files;
pub mod run;
pub mod value;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pyrite_model::PropValue;

pub use base::{Base, Filter, Layout, Prop, SortBy, View};
pub use run::{Results, run};

use crate::{CmdError, FileAccess, Session, io};

/// Most undo steps kept.
pub const MAX_UNDO: usize = 100;

/// A cell, by its row (counted through the groups, in the order shown) and column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellPos {
    /// From 0.
    pub row: usize,
    /// From 0.
    pub col: usize,
}

/// A change the undo steps take back: the base's text, and the notes a cell edit rewrote.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    /// The base's text before, then after; `None` when only notes changed.
    pub base: Option<(String, String)>,
    /// Each file: its text before, then after.
    pub files: Vec<(PathBuf, String, String)>,
}

/// A base open in a tab.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BaseView {
    /// Its file.
    pub path: PathBuf,
    /// What the file says.
    pub base: Base,
    /// Why the file can't be read (it shows the error; nothing is written over it).
    pub error: Option<String>,
    /// The view shown.
    pub view: usize,
    /// Only the rows holding this text.
    pub search: String,
    /// The selected cells: from `anchor` to `cursor`.
    pub cursor: Option<CellPos>,
    /// Where the selection began.
    pub anchor: Option<CellPos>,
    /// The groups folded, by label.
    pub collapsed: BTreeSet<String>,
    /// The steps to take back. A base has its own: undoing in it must not touch the note of another tab.
    pub undo: Vec<Step>,
    /// The steps taken back.
    pub redo: Vec<Step>,
    /// Bumped by every change (a window runs the view again).
    pub version: u64,
}

/// Whether `p` is a `.base` file.
pub fn is_base(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("base"))
}

impl BaseView {
    /// Read a base. A file that can't be read opens all the same, with its error: the person sees why.
    pub fn open(access: &FileAccess, path: &Path) -> Result<BaseView, CmdError> {
        let canon = access.check_read(path)?;
        let text = io::read_text(access, &canon, base::MAX_BYTES)?;
        let (base, error) = match Base::parse(&text) {
            Ok(b) => (b, None),
            Err(e) => (Base::default(), Some(e)),
        };
        Ok(BaseView { path: canon, base, error, ..BaseView::default() })
    }

    /// Change the base: written at once, one undo step. A failed change leaves it as it was.
    pub fn change<T>(
        &mut self,
        access: &FileAccess,
        f: impl FnOnce(&mut Base) -> Result<T, CmdError>,
    ) -> Result<T, CmdError> {
        if let Some(e) = &self.error {
            return Err(CmdError::Failed(format!("this base can't be read, so it isn't changed: {e}")));
        }
        let before = self.base.clone();
        let out = match f(&mut self.base) {
            Ok(v) => v,
            Err(e) => {
                self.base = before;
                return Err(e);
            }
        };
        let (old, new) = (before.to_text(), self.base.to_text());
        if old != new {
            if let Err(e) = io::write_text(access, &self.path, &new) {
                self.base = before;
                return Err(e);
            }
            self.record(Step { base: Some((old, new)), files: Vec::new() });
        }
        self.view = self.view.min(self.base.views.len().saturating_sub(1));
        Ok(out)
    }

    /// Keep a step to take back. The oldest goes when there are too many.
    pub fn record(&mut self, step: Step) {
        self.undo.push(step);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.bump();
    }

    /// Something changed: whoever shows the base must run its view again.
    pub fn bump(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    /// The view shown.
    pub fn current(&self) -> Option<&View> {
        self.base.views.get(self.view)
    }
}

/// The vault path of a file (`None` outside the vault).
pub fn vault_path(s: &Session, p: &Path) -> Option<Arc<str>> {
    let root = s.vault_root.as_ref()?;
    io::vault_relative(root, p).map(Arc::from)
}

/// Write a property into a note's file (`text` "": the property is emptied; `None`: removed),
/// keeping the rest of the file byte for byte; index it again and show it in its tab. Its text
/// before and after, for the undo steps.
pub fn write_property(
    s: &mut Session,
    file: &Path,
    key: &str,
    value: Option<PropValue>,
) -> Result<(String, String), CmdError> {
    let before = io::read_text(&s.access, file, pyrite_model::MAX_DOC_BYTES)?;
    let (mut doc, resolved) = io::open_path(&s.access, file)?;
    match value {
        Some(v) => {
            doc.frontmatter.insert(key.to_string(), v);
        }
        None => {
            doc.frontmatter.remove(key);
        }
    }
    crate::disk::check_write(s, &resolved)?;
    io::save_path(&s.access, &resolved, &doc)?;
    let after = io::read_text(&s.access, &resolved, pyrite_model::MAX_DOC_BYTES)?;
    reindexed(s, &resolved, &after);
    Ok((before, after))
}

/// A note's file was rewritten: the index and its tab follow.
pub fn reindexed(s: &mut Session, file: &Path, text: &str) {
    if let Some(note) = crate::vault::note_path(s, file) {
        s.graph.index_note(&note, text);
        crate::disk::indexed(s, &note, file);
    }
    crate::relink::reload(s, file);
}

/// Undo (`back`) or redo a step of the active tab's base; whether there was one.
pub fn step(s: &mut Session, back: bool) -> Result<bool, CmdError> {
    let Some(view) = s.tab.base.as_mut() else { return Err(CmdError::Disabled("no base is open".into())) };
    let popped = if back { view.undo.pop() } else { view.redo.pop() };
    let Some(step) = popped else { return Ok(false) };
    let pick = |pair: &(String, String)| {
        if back { (pair.1.clone(), pair.0.clone()) } else { (pair.0.clone(), pair.1.clone()) }
    };
    // Every note first checked: a note changed since by someone else isn't written over.
    for (file, before, after) in &step.files {
        let (expected, _) = pick(&(before.clone(), after.clone()));
        let now = io::read_text(&s.access, file, pyrite_model::MAX_DOC_BYTES).unwrap_or_default();
        if now != expected {
            if let Some(v) = s.tab.base.as_mut() {
                if back { v.undo.push(step.clone()) } else { v.redo.push(step.clone()) }
            }
            return Err(CmdError::Conflict(format!("{} changed since: it isn't written over", file.display())));
        }
    }
    for (file, before, after) in &step.files {
        let (_, target) = pick(&(before.clone(), after.clone()));
        io::write_text(&s.access, file, &target)?;
        reindexed(s, file, &target);
    }
    let access = s.access.clone();
    let Some(view) = s.tab.base.as_mut() else { return Ok(true) };
    if let Some(pair) = &step.base {
        let (_, target) = pick(pair);
        io::write_text(&access, &view.path, &target)?;
        view.base = Base::parse(&target).unwrap_or_default();
        view.view = view.view.min(view.base.views.len().saturating_sub(1));
    }
    if back {
        view.redo.push(step)
    } else {
        view.undo.push(step)
    }
    view.bump();
    Ok(true)
}

/// The text of a cell's new value as a note's property: a list where the property is one (its
/// type, or the value it replaces), else one value.
pub fn prop_value(s: &Session, key: &str, text: &str, old: Option<&PropValue>) -> PropValue {
    let kind = s.property_type(key);
    let list = kind.map_or(matches!(old, Some(PropValue::List(_))), crate::properties::PropType::is_list);
    if list {
        let items = PropValue::from(text).items();
        let items = if kind == Some(crate::properties::PropType::Tags) {
            items.into_iter().map(|t| t.trim_start_matches('#').to_string()).collect()
        } else {
            items
        };
        PropValue::List(items)
    } else {
        PropValue::Text(text.trim().to_string())
    }
}
