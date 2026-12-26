//! Vectors of the notes, by a small language model ([`pyrite_embed`]): what the map of subjects is drawn from when
//! the person chose one, instead of the notes' words ([`crate::vault_map`]), and what a search by meaning goes by
//! ([`search`]).
//!
//! **Where a model may be**, each named by its id:
//!
//! | | Id | Where it runs |
//! |---|---|---|
//! | one Pyrite offers ([`offered`]), downloaded when asked | `granite-embedding-97m-multilingual-r2` | in Pyrite |
//! | any other of Hugging Face's of a kind it can run, downloaded when asked | its name there | in Pyrite |
//! | a folder of the computer | the folder's name | in Pyrite |
//! | a server of the chat's connectors ([`crate::chat`]) | `Ollama/nomic-embed-text` | there: **it gets the text of every note** |
//!
//! **Whose choice, and for what.** The person's, kept in their settings folder and never in a vault: a vault that comes
//! from elsewhere can't have its notes sent anywhere. A model that runs here serves every vault. A server's
//! serves the vault it was chosen for and no other, after a yes that says what it gets (`acceptSending`): notes
//! of another vault, opened tomorrow, don't follow (`a_server_is_for_one_vault`).
//!
//! **The network** is reached in `fetch.rs` alone, for two things: a download the person asked for
//! (`acceptNetwork`), and that server.

mod fetch;
mod here;
pub mod offered;
mod read;
pub mod search;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

pub use fetch::{PRIVACY_STATEMENT, download};
pub(crate) use read::ready;
pub use read::{Done, Work, take, work};

use crate::chat::Server;
use crate::{CmdError, FileAccess, Session, io};

/// The folder of the models downloaded, in the user's cache folder.
const DIR: &str = "embedding-models";
/// The person's choices, in their settings folder.
const FILE: &str = "embeddings.json";
const MAX_FILE_BYTES: usize = 256 * 1024;
/// Most folders kept in the list.
const MAX_FOLDERS: usize = 100;
/// After how many minutes without work a model leaves the memory, until the person says otherwise: it holds hundreds of
/// megabytes, and comes back in half a second.
const REST_MINUTES: u64 = 2;
/// The most minutes they can say. 0: it stays until Pyrite closes.
pub const MAX_REST_MINUTES: u64 = 60;

/// What the file holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Setup {
    /// The model that runs here, for every vault; none: the notes' words.
    model: Option<String>,
    /// The servers' models (`connector/name`), by the vault each was chosen for.
    servers: BTreeMap<String, String>,
    /// Folders of models that aren't ours.
    folders: Vec<PathBuf>,
    /// After how many minutes without work a model leaves the memory; none said: [`REST_MINUTES`].
    rest_minutes: Option<u64>,
}

/// What the session knows of the models.
#[derive(Clone, Default)]
pub struct Embeddings {
    setup: Setup,
    /// Where downloaded models go, in a session that keeps them.
    home: Option<PathBuf>,
    /// Where the choices are kept.
    file: Option<PathBuf>,
    /// The model last used, still in memory, and when it was.
    loaded: Option<(String, Arc<here::Engine>, SystemTime)>,
    /// What went wrong last; none after something went right.
    pub problem: Option<String>,
    /// What the notes were last read for, well or not: the same again needs nothing.
    read_for: Option<read::Key>,
    /// A question of the map's that waits for its vector.
    pub(crate) asked: Option<String>,
    /// A search that waits for its vector.
    pub(crate) sought: Option<String>,
    /// What the last search by meaning found.
    pub(crate) found: Option<search::Found>,
    /// What a window is to do beside itself, whose thread it would hold (`embeddings.download`,
    /// `embeddings.addFolder`).
    pub errand: Option<Errand>,
    /// The errand being done: the model, the bytes done and those to do, 0 when it isn't known (the window says so).
    pub doing: Option<(String, u64, u64)>,
    /// How many notes were read, of how many, while a window's thread reads them (the window says so).
    pub reading: Option<(usize, usize)>,
}

/// A model, and how to have it work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// It runs here, from this folder.
    Here(PathBuf),
    /// A server runs it, under this name.
    There(Server, String),
}

/// A model as the settings show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Row {
    /// Its id, as the commands want it.
    pub model: String,
    /// `offered`, `added` (downloaded by its name, or a folder) or `server`.
    pub kind: &'static str,
    /// Its files are here (a server's: always).
    pub here: bool,
    /// It is the one in use in this vault.
    pub current: bool,
    /// Its folder, or its server's address.
    pub place: String,
}

/// Why no model can be used in this session, if so.
pub fn refused(s: &Session) -> Option<&'static str> {
    if cfg!(target_arch = "wasm32") {
        return Some("a web page can't hold a language model");
    }
    s.embeddings.file.is_none().then_some("this session keeps no settings")
}

/// The id of a model that is in this folder.
fn name_of(folder: &Path) -> String {
    folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The files a model can't do without are in this folder.
fn is_model(folder: &Path) -> bool {
    here::NEEDED.iter().all(|f| io::exists(&FileAccess::Unrestricted, &folder.join(f)))
}

impl Session {
    /// Use the user's models and keep their choices (the apps and the command line do).
    pub fn remember_embeddings(&mut self) {
        if let (Some(settings), Some(cache)) = (io::profile_dir(), io::cache_dir()) {
            self.embeddings.keep_in(&settings, &cache);
        }
    }

    /// The model the open vault's notes are read with: a server's chosen for this vault, else the one that runs
    /// here. `None`: their words.
    pub fn embedding_model(&self) -> Option<&str> {
        let own = self.vault_root.as_ref().filter(|_| !self.vault_temporary);
        let there = own.and_then(|root| self.embeddings.setup.servers.get(&*root.to_string_lossy()));
        there.or(self.embeddings.setup.model.as_ref()).map(String::as_str)
    }

    /// How to have the vault's model work; `None` when it has none, or when its files or its server are gone.
    pub(crate) fn embedding_source(&self) -> Option<(String, Source)> {
        let id = self.embedding_model().filter(|_| refused(self).is_none())?;
        let source = match id.split_once('/') {
            Some((connector, name)) => Source::There(self.chat.server(connector)?, name.to_string()),
            None => Source::Here(self.embeddings.folder(id)?),
        };
        Some((id.to_string(), source))
    }

    /// Every model there is to choose from: those offered, those added, the server's in use.
    pub fn embedding_models(&self) -> Vec<Row> {
        let own = &self.embeddings;
        let current = self.embedding_model();
        let row = |kind, model: &str, folder: Option<PathBuf>| Row {
            model: model.to_string(),
            kind,
            here: folder.is_some(),
            current: current == Some(model),
            place: folder.map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
        };
        let mut rows: Vec<Row> = offered::ALL.iter().map(|m| row("offered", m.id, own.folder(m.id))).collect();
        for folder in own.downloaded().iter().chain(&own.setup.folders) {
            let id = name_of(folder);
            if !rows.iter().any(|r| r.model == id) {
                rows.push(row("added", &id, own.folder(&id)));
            }
        }
        if let Some((id, (connector, _))) = current.and_then(|id| Some((id, id.split_once('/')?))) {
            let address = self.chat.server(connector).map(|s| s.address);
            let (here, place) = (address.is_some(), address.unwrap_or_default());
            rows.push(Row { model: id.to_string(), kind: "server", here, current: true, place });
        }
        rows
    }
}

impl Embeddings {
    /// Keep the choices in the folder `settings`, the models in `cache`.
    pub fn keep_in(&mut self, settings: &Path, cache: &Path) {
        let file = settings.join(FILE);
        // An unreadable file: the notes' words, and it is set aside when a choice is made.
        let setup = io::read_json(&FileAccess::Unrestricted, &file, MAX_FILE_BYTES);
        self.setup = setup.ok().flatten().unwrap_or_default();
        self.file = Some(file);
        self.home = Some(cache.join(DIR));
    }

    /// The models downloaded: every folder of ours that holds one.
    fn downloaded(&self) -> Vec<PathBuf> {
        let list = self.home.as_ref().and_then(|h| io::list_folders(&FileAccess::Unrestricted, h).ok());
        list.into_iter().flatten().map(|(_, path)| path).filter(|p| is_model(p)).collect()
    }

    /// Where the model `id` is, if its files are there.
    fn folder(&self, id: &str) -> Option<PathBuf> {
        let ours = self.home.as_ref().filter(|_| is_id(id)).map(|h| h.join(id));
        let added = self.setup.folders.iter().find(|f| name_of(f) == id).cloned();
        ours.into_iter().chain(added).find(|f| is_model(f))
    }

    /// Where downloaded models go.
    pub fn home(&self) -> Option<&Path> {
        self.home.as_deref()
    }

    fn write(&mut self, setup: Setup) -> Result<(), CmdError> {
        let file = self.file.as_ref().ok_or_else(|| CmdError::Disabled("this session keeps no settings".into()))?;
        io::write_json::<Setup>(&FileAccess::Unrestricted, file, MAX_FILE_BYTES, &setup)?;
        self.setup = setup;
        Ok(())
    }

    /// Another choice of model.
    fn save(&mut self, setup: Setup) -> Result<(), CmdError> {
        self.write(setup)?;
        self.begin_again();
        Ok(())
    }

    /// What failed is tried again, and what was read is looked at anew.
    pub(crate) fn begin_again(&mut self) {
        (self.problem, self.read_for, self.found) = (None, None, None);
    }

    /// After how many minutes without work a model leaves the memory; 0: when Pyrite closes.
    pub fn rest_minutes(&self) -> u64 {
        // (A file changed by hand says what it likes.)
        self.setup.rest_minutes.unwrap_or(REST_MINUTES).min(MAX_REST_MINUTES)
    }

    /// Say after how many.
    pub(crate) fn set_rest_minutes(&mut self, minutes: u64) -> Result<(), CmdError> {
        if minutes > MAX_REST_MINUTES {
            return Err(CmdError::Params(format!("`minutes` is 0 to {MAX_REST_MINUTES}")));
        }
        self.write(Setup { rest_minutes: Some(minutes), ..self.setup.clone() })
    }

    /// Let go of a model that did nothing for as long as the person said; else in how long to look again, if one is in
    /// memory and may leave it.
    pub fn let_rest(&mut self) -> Option<Duration> {
        let (.., used) = self.loaded.as_ref()?;
        let rest = Duration::from_secs(self.rest_minutes().saturating_mul(60));
        if rest.is_zero() {
            return None;
        }
        // It is at work, for longer than that in a big vault: it rests from its end on.
        if self.reading.is_some() {
            return Some(rest);
        }
        // (A clock set back: it rests from now on.)
        let since = crate::clock::system_now().duration_since(*used).unwrap_or_default();
        let left = rest.checked_sub(since).filter(|left| !left.is_zero());
        if left.is_none() {
            self.let_go();
        }
        left
    }

    /// The model in memory leaves it, and the system gets the memory back.
    fn let_go(&mut self) {
        if let Some((_, engine, _)) = self.loaded.take() {
            here::let_go(engine);
        }
    }

    /// Whether a search waits for the model.
    pub fn is_sought(&self) -> bool {
        self.sought.is_some()
    }

    /// Whether a model is in memory.
    pub fn is_loaded(&self) -> bool {
        self.loaded.is_some()
    }
}

/// A name that is a folder's, and only that: it is joined to ours.
fn is_id(id: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    (1..=200).contains(&id.len()) && !id.starts_with('.') && id.chars().all(fits)
}

/// Read the open vault's notes with this model from now on (`None`: by their words): one that runs here, in every
/// vault; a server's, in this one.
pub(crate) fn choose(s: &mut Session, id: Option<&str>) -> Result<(), CmdError> {
    let mut setup = s.embeddings.setup.clone();
    let before = s.embedding_model().map(String::from);
    let root = s.vault_root.as_ref().map(|r| r.to_string_lossy().into_owned());
    match id {
        Some(id) if id.contains('/') => {
            let root = root.filter(|_| !s.vault_temporary);
            let root = root.ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
            let connector = id.split('/').next().unwrap_or_default();
            if s.chat.server(connector).is_none() {
                return Err(CmdError::Params(format!("no connector `{connector}` (chat.setConnector adds one)")));
            }
            setup.servers.insert(root, id.to_string());
        }
        other => {
            if let Some(id) = other.filter(|id| s.embeddings.folder(id).is_none()) {
                return Err(CmdError::Params(format!("no model `{id}` is here (embeddings.download, addFolder)")));
            }
            root.map(|r| setup.servers.remove(&r));
            setup.model = other.map(String::from);
        }
    }
    s.embeddings.save(setup)?;
    if s.embedding_model() != before.as_deref() {
        s.embeddings.let_go();
    }
    Ok(())
}

/// Something long to do for the models, on any thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Errand {
    /// Download this one, by its id or its name on Hugging Face.
    Download(String),
    /// See whether the model of this folder works.
    Try(PathBuf),
}

impl Errand {
    /// The model it is about.
    pub fn model(&self) -> String {
        match self {
            Errand::Download(model) => model.clone(),
            Errand::Try(folder) => name_of(folder),
        }
    }

    /// Do it, for the models kept in `home`: the id to use then. `go` is told the bytes done and to do, and stops a
    /// download by `false`.
    pub fn run(&self, home: &Path, go: &dyn Fn(u64, u64) -> bool) -> Result<String, CmdError> {
        match self {
            Errand::Download(model) => download(model, home, go),
            Errand::Try(folder) => here::try_out(folder).map(|()| name_of(folder)).map_err(CmdError::Failed),
        }
    }
}

/// An errand is done: use its model, or say what went wrong.
pub fn settle(s: &mut Session, errand: Errand, result: Result<String, CmdError>) -> Result<(), CmdError> {
    s.embeddings.doing = None;
    let done = result.and_then(|id| {
        if let Errand::Try(folder) = errand {
            let mut setup = s.embeddings.setup.clone();
            setup.folders.push(folder);
            s.embeddings.save(setup)?;
        }
        choose(s, Some(&id))
    });
    if let Err(e) = &done {
        s.embeddings.problem = Some(e.to_string());
    }
    done
}

/// Whether a model can be downloaded: a name that is one, and that no model here has.
pub(crate) fn check_name(s: &Session, model: &str) -> Result<(), CmdError> {
    let home = s.embeddings.home().ok_or_else(|| CmdError::Disabled("this session keeps no models".into()))?;
    fetch::free(model, home).map(|_| ())
}

/// Whether the model of a folder can be added: a model's files, under a name that is free.
pub(crate) fn check_folder(s: &Session, folder: &Path) -> Result<(), CmdError> {
    let id = name_of(folder);
    if !is_model(folder) {
        let files = here::NEEDED.join(", ");
        return Err(CmdError::Params(format!("{} doesn't hold a model: it needs {files}", folder.display())));
    }
    let own = &s.embeddings;
    let taken = own.folder(&id).is_some() || own.setup.folders.len() >= MAX_FOLDERS;
    if taken || id.contains('/') {
        return Err(CmdError::Params(format!("there is a model `{id}` already: give the folder another name")));
    }
    Ok(())
}

/// Take a model away: its files, if Pyrite downloaded them; a folder of the person's is only forgotten.
pub(crate) fn remove(s: &mut Session, id: &str) -> Result<(), CmdError> {
    let mut setup = s.embeddings.setup.clone();
    let ours = s.embeddings.home.as_ref().filter(|_| is_id(id)).map(|h| h.join(id));
    let ours = ours.filter(|f| io::exists(&FileAccess::Unrestricted, f));
    let known = setup.folders.len();
    setup.folders.retain(|f| name_of(f) != id);
    if ours.is_none() && setup.folders.len() == known {
        return Err(CmdError::Params(format!("no model `{id}` is here")));
    }
    if let Some(folder) = ours {
        io::delete_path(&FileAccess::Unrestricted, &folder)?;
    }
    if setup.model.as_deref() == Some(id) {
        setup.model = None;
    }
    s.embeddings.let_go();
    s.embeddings.save(setup)
}

/// Another vault opens: what was read, asked and wrong was this one's.
pub(crate) fn forget(s: &mut Session) {
    s.embeddings.begin_again();
    (s.embeddings.asked, s.embeddings.sought, s.embeddings.reading) = (None, None, None);
}

#[cfg(test)]
mod tests;
