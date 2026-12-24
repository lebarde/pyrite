//! What happens in a session, told to the modules that asked. An event is told once the command
//! that caused it is over, so a module never acts in the middle of another change; and what a
//! module does in answer isn't told back to it, so two of them can't answer each other for ever
//! ([`MAX_ROUNDS`]).

use std::sync::Arc;

use pyrite_extend::{Event, EventKind};

use super::host;
use crate::Session;

/// How many times modules may answer what other modules did in answer.
const MAX_ROUNDS: usize = 3;
/// Most events waiting to be told (a folder of a thousand notes deleted); the rest is dropped.
const MAX_WAITING: usize = 10_000;

/// What tells one state of the session from the next, for the events nobody announces.
pub(crate) struct Before {
    note: Option<std::path::PathBuf>,
    tab: u64,
}

impl Session {
    /// Whether a module listens for events of this kind.
    fn listens(&self, kind: EventKind) -> bool {
        self.plugins.on.iter().any(|l| l.contributes.events.contains(&kind))
    }

    /// Something happened to a note: told once the command is over.
    pub(crate) fn happened(&mut self, event: Event) {
        if self.listens(event.kind()) && self.plugins.happened.len() < MAX_WAITING {
            self.plugins.happened.push(event);
        }
    }

    /// Before the user's command: what is open. `None` when no module listens, which is what a
    /// session without modules pays.
    pub(crate) fn before_events(&self) -> Option<Before> {
        let listened = self.plugins.on.iter().any(|l| !l.contributes.events.is_empty());
        (listened && !self.plugins.telling).then(|| Before { note: self.tab.path.clone(), tab: self.tab.id })
    }

    /// After it: what it did, told. `changed`: it changed the open note's text.
    pub(crate) fn tell_events(&mut self, before: Option<&Before>, changed: bool) {
        if self.plugins.telling {
            return;
        }
        if let (Some(before), Some(note)) = (before, self.open_note()) {
            if self.tab.path != before.note {
                self.happened(Event::NoteOpened { note: note.to_string() });
            } else if changed && self.tab.id == before.tab {
                self.happened(Event::NoteChanged { note: note.to_string() });
            }
        }
        self.tell_waiting();
    }

    /// Tell what waits, and what that causes in turn.
    fn tell_waiting(&mut self) {
        if self.plugins.happened.is_empty() {
            return;
        }
        self.plugins.telling = true;
        // Whose doing each event is, not to tell it back.
        let mut round: Vec<(Event, Option<String>)> =
            std::mem::take(&mut self.plugins.happened).into_iter().map(|e| (e, None)).collect();
        for _ in 0..MAX_ROUNDS {
            let mut next = Vec::new();
            for (event, by) in round {
                for loaded in self.plugins.on.clone() {
                    let asked = loaded.contributes.events.contains(&event.kind());
                    if !asked || by.as_deref() == Some(&loaded.about.id) {
                        continue;
                    }
                    if let Err(e) = self.guarded(&loaded, |s| host::tell(s, &loaded, &event)) {
                        self.status = format!("{}: {e}", loaded.about.id);
                    }
                    let caused = std::mem::take(&mut self.plugins.happened);
                    next.extend(caused.into_iter().map(|e| (e, Some(loaded.about.id.clone()))));
                }
            }
            if next.is_empty() {
                break;
            }
            round = next;
        }
        self.plugins.happened.clear();
        self.plugins.telling = false;
    }

    /// Run a module's code outside a command, a panic turned into its error as `Session::run` does.
    fn guarded(
        &mut self,
        loaded: &Arc<super::Loaded>,
        f: impl FnOnce(&mut Session) -> Result<(), pyrite_extend::Refused>,
    ) -> Result<(), pyrite_extend::Refused> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)))
            .unwrap_or_else(|_| Err(pyrite_extend::Refused(format!("internal error in {}", loaded.about.id))))
    }
}
