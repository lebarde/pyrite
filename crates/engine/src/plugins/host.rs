//! The door between a module and Pyrite ([`Host`]). Whatever comes through it is a command, checked
//! as anyone's would be, and held to what the module's own command said it changes: one that said
//! *nothing* can't edit a note behind the user's back, since no undo step was made for it.

use std::sync::Arc;

use pyrite_extend::{Changes, Host, Refused, Sight};
use serde_json::{Map, Value, json};

use super::loaded::Loaded;
use crate::{CmdError, CmdResult, Session};

/// Most of what a module keeps in memory, in bytes of JSON.
const MAX_KEPT: usize = 1024 * 1024;

/// A module at work in a session.
struct Doing<'a> {
    s: &'a mut Session,
    loaded: &'a Arc<Loaded>,
    may: Changes,
}

/// Run a module's command.
pub(super) fn run(s: &mut Session, loaded: &Arc<Loaded>, name: &str, params: &Value, may: Changes) -> CmdResult {
    let mut host = Doing { s, loaded, may };
    loaded.module.run(name, params, &mut host).map_err(|e| CmdError::Failed(e.0))
}

/// Tell a module of an event. What it does then is its own doing: each command it calls is an undo
/// step of its own.
pub(super) fn tell(s: &mut Session, loaded: &Arc<Loaded>, event: &pyrite_extend::Event) -> Result<(), Refused> {
    let mut host = Doing { s, loaded, may: Changes::Files };
    loaded.module.on(event, &mut host)
}

impl Session {
    /// What a module sees now, for the note `note`.
    pub(crate) fn sight(&self, loaded: &Loaded, note: Option<Arc<str>>, vault: Arc<pyrite_extend::Vault>) -> Sight {
        let o = &self.options;
        Sight {
            vault,
            note,
            now: crate::bases::value::now_ms(),
            settings: Arc::new(self.settings_of(loaded)),
            kept: self.plugins.kept.get(&loaded.about.id).cloned().unwrap_or_default(),
            daily: Arc::new(pyrite_extend::Daily { folder: o.daily_folder.clone(), format: o.daily_format.clone() }),
            sheets: if loaded.contributes.styles { self.appearance.sheets_shared() } else { Arc::default() },
        }
    }

    /// The open note's path in the vault.
    pub fn open_note(&self) -> Option<Arc<str>> {
        let path = self.tab.path.as_deref()?;
        crate::vault::note_path(self, path).map(|n| Arc::from(n.as_str()))
    }
}

impl Host for Doing<'_> {
    fn sight(&mut self) -> Sight {
        self.s.sight(self.loaded, self.s.open_note(), Arc::default())
    }

    fn vault(&mut self) -> Arc<pyrite_extend::Vault> {
        self.s.vault_now()
    }

    fn find(&mut self, link: &str) -> Option<String> {
        self.s.graph.resolve(link).map(|p| p.as_str().to_string())
    }

    fn settings(&mut self) -> Map<String, Value> {
        self.s.settings_of(self.loaded)
    }

    fn read(&mut self, note: &str) -> Result<String, Refused> {
        use crate::cmd::notes::{note as named, text_of};
        named(self.s, note).and_then(|n| text_of(self.s, &n)).map_err(refused)
    }

    fn call(&mut self, command: &str, params: Value) -> Result<Value, Refused> {
        let registry = self.s.registry_shared();
        let Some(spec) = registry.get(command) else { return Err(Refused(format!("no command `{command}`"))) };
        let harmless = !spec.mutates && !spec.touches_files;
        let allowed = match self.may {
            Changes::Nothing => harmless,
            Changes::Opens => harmless || spec.loads,
            Changes::Note | Changes::Files => true,
        };
        if !allowed {
            return Err(Refused(format!(
                "`{command}` changes a note, and the command of `{}` that calls it says it changes none",
                self.loaded.about.id
            )));
        }
        let done = self.s.run(command, &params).map_err(refused)?;
        if spec.loads && self.may == Changes::Opens {
            // The outer command is what the user ran: it is the one that loaded a note.
            self.s.loaded = true;
        }
        Ok(done)
    }

    fn set(&mut self, setting: &str, value: Value) -> Result<(), Refused> {
        self.s.set_plugin_setting(&self.loaded.about.id, setting, value).map(drop).map_err(refused)
    }

    fn keep(&mut self, name: &str, value: Value) -> Result<(), Refused> {
        let kept = self.s.plugins.kept.entry(self.loaded.about.id.clone()).or_default();
        let mut next: Map<String, Value> = kept.as_ref().clone();
        next.insert(name.to_string(), value);
        if json!(next).to_string().len() > MAX_KEPT {
            return Err(Refused::new("too much to keep in memory"));
        }
        *kept = Arc::new(next);
        self.s.plugins.version = self.s.plugins.version.wrapping_add(1);
        Ok(())
    }

    fn say(&mut self, text: &str) {
        self.s.status = text.chars().take(500).collect();
    }
}

fn refused(e: CmdError) -> Refused {
    Refused(e.to_string())
}
