//! Back and forward through what a tab has shown. Each tab keeps its own road: opening another
//! note or board in the tab adds the place left to it, with where the caret was.

use crate::shows::Shows;
use std::path::PathBuf;

use serde_json::json;

use crate::cmd::file::{Open, open_here};
use crate::params::{FilePath, NoParams};
use crate::{CmdResult, CommandSpec, Selection, Session};

/// Places a tab remembers each way.
const MAX_VISITS: usize = 100;

#[derive(Clone, Debug)]
struct Visit {
    path: PathBuf,
    sel: Selection,
}

/// A tab's road: where it was, and where it was before going back.
#[derive(Clone, Debug, Default)]
pub struct Visits {
    back: Vec<Visit>,
    forward: Vec<Visit>,
}

impl Visits {
    fn road(&mut self, back: bool) -> &mut Vec<Visit> {
        if back { &mut self.back } else { &mut self.forward }
    }

    fn remember(road: &mut Vec<Visit>, visit: Visit) {
        road.push(visit);
        if road.len() > MAX_VISITS {
            road.remove(0);
        }
    }

    /// The places that were under `from` are now under `to`.
    pub(crate) fn moved(&mut self, from: &std::path::Path, to: &std::path::Path) {
        for visit in self.back.iter_mut().chain(&mut self.forward) {
            if let Some(new) = crate::tabs::moved_path(&visit.path, from, to) {
                visit.path = new;
            }
        }
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("nav.back", "Navigate Back", "Links › Navigation", |s, _: NoParams| step(s, true))
            .shows(Shows::Reveal)
            .key("Mod+Alt+Left")
            // Besides Obsidian's key, as in a web browser (the owner's request, 2026-12-21).
            .also_keys(&["Alt+Left"])
            .note("the place this tab showed before, the caret where it was")
            .when(|s| if s.tab.visits.back.is_empty() { Some("no note to go back to") } else { None }),
        CommandSpec::new("nav.forward", "Navigate Forward", "Links › Navigation", |s, _: NoParams| step(s, false))
            .shows(Shows::Reveal)
            .key("Mod+Alt+Right")
            .also_keys(&["Alt+Right"])
            .note("the place left by going back")
            .when(|s| if s.tab.visits.forward.is_empty() { Some("no note to go forward to") } else { None }),
    ]
}

/// What the tab shows that it can come back to: a board, else a note with a file.
fn here(s: &Session) -> Option<Visit> {
    let path = s
        .tab
        .canvas
        .as_ref()
        .map(|c| c.path.clone())
        .or_else(|| s.tab.base.as_ref().map(|b| b.path.clone()))
        .or_else(|| s.tab.media.as_ref().map(|m| m.path.clone()))
        .or_else(|| s.tab.path.clone())?;
    Some(Visit { path, sel: s.tab.sel })
}

/// Run `open`, which may show something else; if it did in this tab, the place left goes on
/// the road back and the way forward is gone.
pub(crate) fn recording(s: &mut Session, open: impl FnOnce(&mut Session) -> CmdResult) -> CmdResult {
    let (tab, left) = (s.tab.id, here(s));
    let answer = open(s)?;
    let shown = here(s).map(|v| v.path);
    if let Some(left) = left.filter(|l| s.tab.id == tab && shown.as_ref() != Some(&l.path)) {
        Visits::remember(&mut s.tab.visits.back, left);
        s.tab.visits.forward.clear();
    }
    Ok(answer)
}

/// Go one place along a road. A place whose file is gone is passed over.
fn step(s: &mut Session, back: bool) -> CmdResult {
    let (tab, left) = (s.tab.id, here(s));
    while let Some(visit) = s.tab.visits.road(back).pop() {
        if !crate::io::exists(&s.access, &visit.path) {
            continue;
        }
        let path = FilePath(visit.path.display().to_string());
        open_here(s, Open { path, new_tab: None, discard: None })?;
        s.tab.graph_view = None;
        if s.tab.id == tab {
            s.tab.sel = visit.sel;
            s.clamp_selection();
            if let Some(left) = left {
                Visits::remember(s.tab.visits.road(!back), left);
            }
        }
        return Ok(json!({"path": visit.path}));
    }
    Err(crate::CmdError::Disabled("the notes visited are gone".into()))
}
