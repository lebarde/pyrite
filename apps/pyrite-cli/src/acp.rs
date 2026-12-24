//! `pyrite-cli acp`: the assistant in an editor that speaks the Agent Client Protocol
//! ([`pyrite_assistant::acp`]). Here is what it needs of the machine: which vault, the person's
//! models, and the way to them.

use std::path::{Path, PathBuf};

use pyrite_assistant::acp::{Host, Wake};
use pyrite_engine::chat::{Key, Model};
use pyrite_engine::i18n::tr;
use pyrite_engine::model::Document;
use pyrite_engine::{FileAccess, Session, io, recent};
use pyrite_harness::Agent;
use pyrite_harness_rig::RigAgent;
use serde_json::json;

/// The vault an editor's assistant works in.
pub struct Desk {
    /// The one named on the command line, whatever the editor works on.
    pub vault: Option<PathBuf>,
}

impl Host for Desk {
    /// The vault named; else the one the editor's folder is in; else the last one opened in Pyrite:
    /// while coding, the notes are elsewhere.
    fn vault(&self, cwd: &Path) -> Result<PathBuf, String> {
        if let Some(vault) = &self.vault {
            let access = FileAccess::Unrestricted;
            let vault = access.check_read(vault).map_err(|e| e.to_string())?;
            return if io::is_folder(&access, &vault) {
                Ok(vault)
            } else {
                Err(format!("no folder {}", vault.display()))
            };
        }
        if let Ok(Some(vault)) = io::enclosing_vault(&FileAccess::Unrestricted, cwd) {
            return Ok(vault);
        }
        let list = io::cache_dir().map(|d| d.join(recent::FILE));
        let vaults = list.and_then(|file| recent::read(&file).ok()).unwrap_or_default();
        let there = |v: &PathBuf| io::exists(&FileAccess::Unrestricted, v);
        vaults.into_iter().find(there).ok_or_else(|| tr("Open a vault in Pyrite first").to_string())
    }

    fn open(&self, vault: &Path) -> Result<Session, String> {
        let mut s = Session::new(Document::new());
        s.remember_vaults();
        // The last vault opened stays the one the person opened in the window.
        s.recent_vaults = None;
        s.keep_snapshots();
        s.remember_chat();
        s.remember_embeddings();
        s.chat.available = true;
        s.run("vault.open", &json!({"path": vault.to_string_lossy()})).map_err(|e| e.to_string())?;
        Ok(s)
    }

    fn connect(&self, model: &Model, wake: Wake) -> Box<dyn Agent> {
        let server = &model.server;
        Box::new(RigAgent::open_ai(&server.address, server.key.as_ref().map(Key::reveal), &model.name, wake))
    }
}
