//! What the modules read of the vault ([`pyrite_extend::Vault`]): every note's properties, links,
//! fields and tasks. The link index ([`crate::LinkGraph`]) doesn't keep the last two, and most
//! vaults never need them, so they are read only once a module asks for them.
//!
//! Reading is a [`Job`] that belongs to no session: the window runs it on a thread and goes on
//! drawing what it had, the command line runs it and waits. A note is read again only when its
//! file's stamp changed ([`crate::disk`]), so after a save the job reads one note, whatever the
//! vault's size (`a_saved_note_is_the_only_one_read_again`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use pyrite_extend::{Note, Vault};
use pyrite_model::VaultPath;

use crate::io::{self, FileStamp};
use crate::{FileAccess, Session};

type Notes = HashMap<VaultPath, (Option<FileStamp>, Arc<Note>)>;

/// The vault as the modules last saw it.
#[derive(Default)]
pub struct Index {
    notes: Arc<Notes>,
    vault: Arc<Vault>,
    /// Which vault it is of, and which version of its index.
    of: Option<(PathBuf, u64)>,
    /// A module asked for the vault since: the window reads it ([`Session::vault_job`]).
    asked: AtomicBool,
}

/// The reading of what changed in the vault.
pub struct Job {
    access: FileAccess,
    root: PathBuf,
    version: u64,
    wanted: Vec<(VaultPath, Option<FileStamp>)>,
    have: Arc<Notes>,
}

/// A vault read.
pub struct Ready {
    notes: Notes,
    vault: Vault,
    of: (PathBuf, u64),
    /// How many notes were read (the others hadn't changed).
    pub read: usize,
}

impl Index {
    /// The vault, as it was last read.
    pub(crate) fn vault(&self) -> Arc<Vault> {
        self.asked.store(true, Ordering::Relaxed);
        Arc::clone(&self.vault)
    }

    /// Whether a vault was read at all.
    pub(crate) fn is_ready(&self) -> bool {
        self.of.is_some()
    }

    /// Which version of the vault this is: what is drawn from it is drawn again when it moves.
    pub(crate) fn version(&self) -> u64 {
        self.of.as_ref().map_or(0, |(_, v)| v.saturating_add(1))
    }
}

/// What must be read for the modules to see the vault as it is; `None`: nothing.
fn job(s: &Session) -> Option<Job> {
    let root = s.vault_root.clone()?;
    let version = s.graph.version();
    let index = &s.plugins.index;
    let same_vault = index.of.as_ref().is_some_and(|(r, _)| *r == root);
    if same_vault && index.of.as_ref().is_some_and(|(_, v)| *v == version) {
        return None;
    }
    let wanted = s.graph.notes().map(|n| (n.clone(), s.disk.stamp_of(n))).collect();
    let have = if same_vault { Arc::clone(&index.notes) } else { Arc::default() };
    Some(Job { access: s.access.clone(), root, version, wanted, have })
}

impl Job {
    /// Whether reading it takes less than starting a thread and drawing twice.
    pub fn is_short(&self) -> bool {
        /// Under this many notes to go through.
        const FEW: usize = 500;
        self.wanted.len() < FEW
    }

    /// Read them.
    pub fn run(self) -> Ready {
        let Job { access, root, version, wanted, have } = self;
        let read = crate::parallel::map(&wanted, &|(path, stamp): &(VaultPath, Option<FileStamp>)| {
            if let Some((known, note)) = have.get(path)
                && known == stamp
                && stamp.is_some()
            {
                return (Arc::clone(note), false);
            }
            (Arc::new(read_note(&access, &root.join(path.as_str()), path, *stamp)), true)
        });
        let changed = read.iter().filter(|(_, new)| *new).count();
        let vault = Vault::new(read.iter().map(|(n, _)| Arc::clone(n)).collect());
        let notes = wanted.into_iter().zip(read).map(|((path, stamp), (note, _))| (path, (stamp, note))).collect();
        Ready { notes, vault, of: (root, version), read: changed }
    }
}

/// A note from its file; one that can't be read is still a note, with its name.
fn read_note(access: &FileAccess, file: &std::path::Path, path: &VaultPath, stamp: Option<FileStamp>) -> Note {
    let text = io::read_text(access, file, pyrite_model::MAX_DOC_BYTES).unwrap_or_default();
    let mut note = Note::of(path.as_str(), &text);
    note.modified = stamp.and_then(|st| st.modified).map(crate::bases::value::system_ms);
    note.created = io::file_birth(access, file).map(crate::bases::value::unix_ms).or(note.modified);
    note
}

impl Session {
    /// What must be read for the modules on the screen to see the vault as it is. `None`: no module
    /// asked, or nothing changed: what a window that stays asleep gets, at every frame.
    pub fn vault_job(&self) -> Option<Job> {
        if !self.plugins.index.asked.load(Ordering::Relaxed) {
            return None;
        }
        job(self)
    }

    /// Take the vault a [`Job`] read. One read for another vault is dropped.
    pub fn vault_read(&mut self, ready: Ready) {
        if self.vault_root.as_ref() == Some(&ready.of.0) {
            let index = &mut self.plugins.index;
            index.notes = Arc::new(ready.notes);
            index.vault = Arc::new(ready.vault);
            index.of = Some(ready.of);
        }
    }

    /// The vault as it is now, read here and now if it must be (a command, an agent).
    pub(crate) fn vault_now(&mut self) -> Arc<Vault> {
        if let Some(job) = job(self) {
            let ready = job.run();
            self.vault_read(ready);
        }
        if self.vault_root.is_none() {
            return Arc::default();
        }
        self.plugins.index.vault()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_saved_note_is_the_only_one_read_again() {
        let dir = std::env::temp_dir().join(format!("pyrite-index-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..20 {
            std::fs::write(dir.join(format!("N{i}.md")), format!("n:: {i}\n- [ ] task {i}\n")).unwrap();
        }
        let mut s = Session::new(pyrite_model::Document::new());
        s.run("vault.open", &json!({"path": dir})).unwrap();
        assert!(s.vault_job().is_none(), "no module asked for the vault");
        let first = job(&s).unwrap().run();
        assert_eq!(first.read, 20);
        s.vault_read(first);
        assert!(job(&s).is_none(), "nothing changed");
        s.run("file.open", &json!({"path": "N3.md"})).unwrap();
        s.run("text.insert", &json!({"text": "- [x] first\n"})).unwrap();
        s.run("file.save", &json!({})).unwrap();
        let again = job(&s).unwrap().run();
        assert_eq!(again.read, 1);
        s.vault_read(again);
        let v = s.vault_now();
        assert_eq!(v.note("N3.md").unwrap().read.items.len(), 2);
        assert_eq!(v.note("N4.md").unwrap().read.fields, [("n".to_string(), "4".to_string())]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
