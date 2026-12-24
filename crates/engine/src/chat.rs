//! The assistant's chat, as the engine knows it: a mailbox, and which models there are. The
//! commands (`chat.*`) put in the mailbox what the person asked; the window's assistant takes it
//! at the next frame and answers. Without an assistant (the command line, the web), the commands
//! are disabled.
//!
//! A **connector** is a server that runs models, at an address that speaks OpenAI's format, with
//! a key if it wants one. A **model** is named with its connector: `Ollama/gemma4:12b`. The
//! settings and the chat's menu both show [`Chat::connectors`] and [`Chat::models`].
//!
//! The conversations kept in a vault are in [`crate::conversations`].

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{CmdError, FileAccess, Session, io};

/// The connectors and the models, in the user's settings folder: never in a vault, which may be
/// shared.
const FILE: &str = "assistant.json";
/// The connectors' keys, in a file that only the user can read.
const KEYS: &str = "model-keys.json";
const MAX_FILE_BYTES: usize = 256 * 1024;

/// An API key. It shows in no log, no answer and no message.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Key(String);

impl Key {
    pub(crate) fn new(key: &str) -> Key {
        Key(key.to_string())
    }

    /// The key itself, for the server it opens.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(…)")
    }
}

/// How to reach a connector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    /// Where it answers, as an OpenAI server does (`http://127.0.0.1:4000/v1`).
    pub address: String,
    /// The key it asks for, if any.
    pub key: Option<Key>,
}

/// A model, and how to reach it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    /// Who runs it.
    pub server: Server,
    /// Its name there.
    pub name: String,
}

/// A connector, as the settings show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorRow {
    /// The name the person gave it.
    pub name: String,
    /// Its address.
    pub address: String,
    /// It has a key (which is never shown).
    pub key: bool,
}

/// A model, as the settings and the chat's menu show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRow {
    /// `connector/name`, as the commands want it.
    pub model: String,
    /// Its connector.
    pub connector: String,
    /// Its name there.
    pub name: String,
    /// The chat talks with it.
    pub current: bool,
    /// A conversation begins with it.
    pub default: bool,
}

crate::choice! {
    /// What the assistant may do without asking (`Shift+Tab` in the chat goes round them).
    pub enum ChatMode default Ask {
        /// it reads the notes, and changes nothing
        Plan = "plan",
        /// it asks before each change
        Ask = "ask",
        /// it makes the changes that can be put back, and asks before the others
        Auto = "auto",
    }
}

impl ChatMode {
    /// The next, round the three.
    pub fn next(self) -> ChatMode {
        match self {
            ChatMode::Plan => ChatMode::Ask,
            ChatMode::Ask => ChatMode::Auto,
            ChatMode::Auto => ChatMode::Plan,
        }
    }
}

crate::choice! {
    /// The person's answer to a question of the assistant's.
    pub enum Answer default Allow {
        /// this once
        Allow = "allow",
        /// this tool, until the conversation ends
        Always = "always",
        /// no: the model is told not to look for another way
        Refuse = "refuse",
    }
}

/// A change the assistant waits to make, as the window tells it: agents see it too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Question {
    /// The call's, for `chat.answer`.
    pub id: String,
    /// What it wants to use.
    pub tool: String,
    /// The note it would change, if it names one.
    pub path: Option<String>,
    /// What it would do, as its tool says it before it runs.
    pub shown: serde_json::Value,
}

/// A change a dream proposed, which waits for the person's yes or no.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Proposal {
    /// The dream's conversation, for `chat.decide`.
    pub dream: String,
    /// The call's, for `chat.decide`.
    pub id: String,
    /// What it would use.
    pub tool: String,
    /// What it would give it: the note's path, the passages…
    pub parameters: serde_json::Value,
    /// What it would do, as its tool says it.
    pub shown: serde_json::Value,
    /// Why it can't be done any more, if so.
    pub outdated: Option<String>,
}

/// What the file holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Setup {
    connectors: Vec<Connector>,
    /// `connector/name`.
    models: Vec<String>,
    default: Option<String>,
    /// The mode conversations are in: the person's last choice.
    mode: ChatMode,
    /// How many tokens a model holds, where the person said: its server may not, or be wrong.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    contexts: BTreeMap<String, u64>,
    /// The vaults the assistant dreams about by itself, each with the model (`connector/name`) the person agreed
    /// to: another chosen later for the chat, elsewhere maybe, isn't sent these notes unseen.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    dreams: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Connector {
    name: String,
    address: String,
}

/// What the person asked of the assistant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Say this; `typed`: the command typed for it, which is what the conversation shows.
    #[allow(missing_docs)]
    Send { text: String, typed: Option<String> },
    /// Stop answering.
    Stop,
    /// Begin a new conversation.
    New,
    /// The answer to the question of this call, or to the first one.
    Answer(Option<String>, Answer),
    /// Put back what this call changed.
    PutBack(String),
    /// Go on with this kept conversation ([`Session::conversations`]).
    Resume(String),
    /// Sum the conversation up for the model, minding this above all.
    SumUp(String),
    /// Make a note of the conversation, of this name.
    MakeNote(Option<String>),
    /// Look back on what changed and propose changes, minding this above all.
    Dream(String),
    /// Accept or refuse a change proposed.
    #[allow(missing_docs)] // As `chat.decide`'s parameters.
    Decide { dream: String, id: String, accept: bool, why: Option<String> },
}

/// What the engine knows of the chat. The conversation itself is the window's (`pyrite_harness` holds it):
/// here is only what the commands need, and what they ask.
#[derive(Clone, Debug, Default)]
pub struct Chat {
    /// The window has an assistant (it says so).
    pub available: bool,
    /// It is answering.
    pub busy: bool,
    /// The vault's instructions are given to the assistant (the window says so).
    pub instructed: bool,
    /// Something was said in the conversation (the window says so).
    pub begun: bool,
    /// The changes the assistant waits to make (the window says so), oldest first.
    pub questions: Vec<Question>,
    /// The calls whose change may be put back now (the window says so).
    pub put_back: Vec<String>,
    /// The changes proposed that wait for the person (the window says so), the last dream's first.
    pub proposals: Vec<Proposal>,
    /// How many things it remembers in this vault (the window says so).
    pub remembers: usize,
    /// Tokens the conversation takes, more or less (the window says so).
    pub held: u64,
    /// Tokens the model can hold, if anybody knows (the window says so).
    pub room: Option<u64>,
    setup: Setup,
    keys: BTreeMap<String, Key>,
    /// The model chosen for this conversation, rather than the default one.
    chosen: Option<String>,
    /// Where they are kept, when the session's binary asks ([`Session::remember_chat`]).
    folder: Option<PathBuf>,
    pub(crate) requests: Vec<Request>,
}

impl Session {
    /// Keep the connectors, their keys and the models: the user's, not a vault's.
    pub fn remember_chat(&mut self) {
        if let Some(folder) = io::profile_dir() {
            self.chat.keep_in(folder);
        }
    }

    /// What the window's assistant must do, oldest first; taken.
    pub fn take_chat_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.chat.requests)
    }
}

/// The connector of `connector/name`, and the name.
fn split(model: &str) -> Option<(&str, &str)> {
    model.split_once('/')
}

impl Chat {
    fn keep_in(&mut self, folder: PathBuf) {
        // An unreadable file: nothing there, and it is set aside when one is saved.
        self.setup = read(folder.join(FILE)).unwrap_or_default();
        self.keys = read(folder.join(KEYS)).unwrap_or_default();
        self.folder = Some(folder);
    }

    /// The connectors, in the order they were added.
    pub fn connectors(&self) -> Vec<ConnectorRow> {
        let row = |c: &Connector| ConnectorRow {
            name: c.name.clone(),
            address: c.address.clone(),
            key: self.keys.contains_key(&c.name),
        };
        self.setup.connectors.iter().map(row).collect()
    }

    /// The models to choose from, by connector.
    pub fn models(&self) -> Vec<ModelRow> {
        let current = self.current();
        let of = |connector: &Connector| {
            let named = |model: &String| {
                let (at, name) = split(model).filter(|(at, _)| *at == connector.name)?;
                Some(ModelRow {
                    connector: at.to_string(),
                    name: name.to_string(),
                    current: current == Some(model),
                    default: self.setup.default.as_ref() == Some(model),
                    model: model.clone(),
                })
            };
            self.setup.models.iter().filter_map(named).collect::<Vec<_>>()
        };
        self.setup.connectors.iter().flat_map(of).collect()
    }

    /// The model the chat talks with: the one chosen, else the default one, else the only one.
    /// Not the first of several: the notes it reads go to its server.
    pub(crate) fn current(&self) -> Option<&String> {
        let only = || if let [only] = self.setup.models.as_slice() { Some(only) } else { None };
        let there = |model: &&String| self.setup.models.contains(*model);
        let chosen = self.chosen.as_ref().filter(there);
        chosen.or_else(|| self.setup.default.as_ref().filter(there)).or_else(only)
    }

    /// The model the chat talks with, and how to reach it.
    pub fn model(&self) -> Option<Model> {
        self.reach(self.current()?)
    }

    /// How to reach `model` (`connector/name`), if it is one of the chat's.
    pub fn reach(&self, model: &str) -> Option<Model> {
        let there = self.setup.models.iter().any(|m| m == model);
        let (connector, name) = split(model).filter(|_| there)?;
        Some(Model { server: self.server(connector)?, name: name.to_string() })
    }

    /// How to reach a connector.
    pub fn server(&self, connector: &str) -> Option<Server> {
        let found = self.setup.connectors.iter().find(|c| c.name == connector)?;
        Some(Server { address: found.address.clone(), key: self.keys.get(connector).cloned() })
    }

    /// Add a connector, or change its address or its key (an empty one: none). Another address
    /// forgets the key: it was for the server that was there.
    pub(crate) fn set_connector(&mut self, name: &str, address: &str, key: Option<Key>) -> Result<(), CmdError> {
        let mut setup = self.setup.clone();
        let mut keys = self.keys.clone();
        match setup.connectors.iter_mut().find(|c| c.name == name) {
            Some(there) if there.address == address => {}
            Some(there) => {
                there.address = address.to_string();
                keys.remove(name);
            }
            None => {
                setup.connectors.push(Connector { name: name.to_string(), address: address.to_string() });
                keys.remove(name);
            }
        }
        match key {
            Some(key) if key.reveal().is_empty() => drop(keys.remove(name)),
            Some(key) => drop(keys.insert(name.to_string(), key)),
            None => {}
        }
        self.save(setup, keys)
    }

    /// Remove a connector, its key and its models.
    pub(crate) fn remove_connector(&mut self, name: &str) -> Result<(), CmdError> {
        let mut setup = self.setup.clone();
        let mut keys = self.keys.clone();
        keys.remove(name);
        setup.connectors.retain(|c| c.name != name);
        setup.models.retain(|m| split(m).is_some_and(|(at, _)| at != name));
        self.save(setup, keys)
    }

    pub(crate) fn add_model(&mut self, model: &str) -> Result<(), CmdError> {
        let mut setup = self.setup.clone();
        if !setup.models.iter().any(|m| m == model) {
            setup.models.push(model.to_string());
        }
        self.save(setup, self.keys.clone())
    }

    pub(crate) fn remove_model(&mut self, model: &str) -> Result<(), CmdError> {
        let mut setup = self.setup.clone();
        setup.models.retain(|m| m != model);
        self.save(setup, self.keys.clone())
    }

    /// Talk with this model until the next conversation.
    pub(crate) fn choose(&mut self, model: &str) {
        self.chosen = Some(model.to_string());
    }

    /// The model conversations begin with, or none. One under way keeps its own.
    pub(crate) fn set_default(&mut self, model: Option<&str>) -> Result<(), CmdError> {
        let chosen = if self.begun { self.current().cloned() } else { self.chosen.clone() };
        let setup = Setup { default: model.map(String::from), ..self.setup.clone() };
        self.save(setup, self.keys.clone())?;
        self.chosen = chosen;
        Ok(())
    }

    /// How many tokens the model the chat talks with holds, if the person said.
    pub fn context(&self) -> Option<u64> {
        self.context_of(self.current()?)
    }

    /// The same, for `model` (`connector/name`).
    pub fn context_of(&self, model: &str) -> Option<u64> {
        self.setup.contexts.get(model).copied()
    }

    /// Say it; `None`: as its server says.
    pub(crate) fn set_context(&mut self, model: &str, tokens: Option<u64>) -> Result<(), CmdError> {
        let mut setup = self.setup.clone();
        match tokens {
            Some(tokens) => drop(setup.contexts.insert(model.to_string(), tokens)),
            None => drop(setup.contexts.remove(model)),
        }
        self.save(setup, self.keys.clone())
    }

    /// The model that dreams by itself about the vault at `root`, if the person asked for it.
    pub fn dreams_about(&self, root: &std::path::Path) -> Option<&str> {
        self.setup.dreams.get(&*root.to_string_lossy()).map(String::as_str)
    }

    /// Have `model` dream by itself about the vault at `root`, or nobody.
    pub(crate) fn set_dreaming(&mut self, root: &std::path::Path, model: Option<&str>) -> Result<(), CmdError> {
        let mut setup = self.setup.clone();
        let root = root.to_string_lossy().into_owned();
        match model {
            Some(model) => drop(setup.dreams.insert(root, model.to_string())),
            None => drop(setup.dreams.remove(&root)),
        }
        self.save(setup, self.keys.clone())
    }

    /// The mode conversations are in.
    pub fn mode(&self) -> ChatMode {
        self.setup.mode
    }

    pub(crate) fn set_mode(&mut self, mode: ChatMode) -> Result<(), CmdError> {
        let setup = Setup { mode, ..self.setup.clone() };
        self.save(setup, self.keys.clone())
    }

    /// A new conversation: with the default model.
    pub(crate) fn begin_again(&mut self) {
        // Without a default one, the same as before: the person need not choose again.
        if self.setup.default.is_some() {
            self.chosen = None;
        }
    }

    /// Write what changed, then take it. The keys first: if only they are written, a key is
    /// missing or too many, but never sent to another server.
    fn save(&mut self, mut setup: Setup, keys: BTreeMap<String, Key>) -> Result<(), CmdError> {
        setup.default = setup.default.filter(|d| setup.models.contains(d));
        let models = &setup.models;
        setup.contexts.retain(|model, _| models.contains(model));
        setup.dreams.retain(|_, model| models.contains(model));
        if let Some(folder) = &self.folder {
            if keys != self.keys {
                io::write_secret(&folder.join(KEYS), &keys)?;
            }
            if setup != self.setup {
                let file = folder.join(FILE);
                io::write_json::<Setup>(&FileAccess::Unrestricted, &file, MAX_FILE_BYTES, &setup)?;
            }
        }
        self.setup = setup;
        self.keys = keys;
        Ok(())
    }
}

fn read<T: serde::de::DeserializeOwned>(file: PathBuf) -> Option<T> {
    io::read_json(&FileAccess::Unrestricted, &file, MAX_FILE_BYTES).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "http://127.0.0.1:11434/v1";

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pyrite-chat-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn kept(dir: &std::path::Path) -> Chat {
        let mut chat = Chat::default();
        chat.keep_in(dir.to_path_buf());
        chat
    }

    fn name(chat: &Chat) -> Option<String> {
        chat.model().map(|m| m.name)
    }

    #[test]
    fn connectors_models_and_keys_are_kept() {
        let dir = folder("kept");
        let mut chat = kept(&dir);
        chat.set_connector("Home", HOME, None).unwrap();
        chat.set_connector("Cloud", "https://example.com/v1", Some(Key::new("sk-1"))).unwrap();
        chat.add_model("Cloud/org/big").unwrap();
        chat.add_model("Home/small").unwrap();
        chat.set_default(Some("Home/small")).unwrap();

        let again = kept(&dir);
        assert_eq!((again.connectors(), again.models().len()), (chat.connectors(), 2));
        assert_eq!(again.models()[0].name, "small", "by connector");
        let cloud = again.server("Cloud").unwrap();
        assert_eq!(cloud.key.as_ref().map(Key::reveal), Some("sk-1"));
        assert_eq!(name(&again).as_deref(), Some("small"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn keys_are_the_users_alone_and_show_nowhere() {
        use std::os::unix::fs::PermissionsExt;
        let dir = folder("secret");
        let mut chat = kept(&dir);
        chat.set_connector("Cloud", "https://example.com/v1", Some(Key::new("sk-secret"))).unwrap();
        let mode = std::fs::metadata(dir.join(KEYS)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let shown = format!("{chat:?} {:?} {}", chat.server("Cloud"), serde_json::json!(chat.connectors()));
        let config = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(!shown.contains("sk-secret") && !config.contains("sk-secret"), "{shown} {config}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Who moves a connector to their own server doesn't get the key.
    #[test]
    fn a_key_goes_to_no_other_address() {
        let mut chat = Chat::default();
        let key = |chat: &Chat| chat.server("Cloud").and_then(|s| s.key);
        chat.set_connector("Cloud", "https://example.com/v1", Some(Key::new("sk-1"))).unwrap();
        chat.set_connector("Cloud", "https://example.com/v1", None).unwrap();
        assert!(key(&chat).is_some(), "nothing changed");
        chat.set_connector("Cloud", "https://elsewhere.com/v1", None).unwrap();
        assert_eq!(key(&chat), None);
        chat.set_connector("Cloud", "https://elsewhere.com/v1", Some(Key::new("sk-2"))).unwrap();
        chat.remove_connector("Cloud").unwrap();
        chat.set_connector("Cloud", "https://third.com/v1", None).unwrap();
        assert_eq!(key(&chat), None, "nor does one of the same name");
    }

    #[test]
    fn the_model_is_the_one_chosen_else_the_default_else_the_only_one() {
        let mut chat = Chat::default();
        chat.set_connector("Home", HOME, None).unwrap();
        chat.add_model("Home/a").unwrap();
        assert_eq!(name(&chat).as_deref(), Some("a"), "the only one");
        chat.add_model("Home/b").unwrap();
        assert_eq!(name(&chat), None, "which of them isn't said");
        chat.choose("Home/b");
        chat.begin_again();
        assert_eq!(name(&chat).as_deref(), Some("b"), "no default to go back to");
        chat.set_default(Some("Home/a")).unwrap();
        assert_eq!(name(&chat).as_deref(), Some("b"), "the one chosen comes first");
        chat.begin_again();
        assert_eq!(name(&chat).as_deref(), Some("a"));
        chat.begun = true;
        chat.set_default(Some("Home/b")).unwrap();
        assert_eq!(name(&chat).as_deref(), Some("a"), "the conversation under way keeps its model");
        chat.begin_again();
        chat.begun = false;
        assert_eq!(name(&chat).as_deref(), Some("b"));
        chat.set_default(Some("Home/a")).unwrap();
        assert_eq!(name(&chat).as_deref(), Some("a"), "nothing said yet: the next one begins here");
        chat.remove_model("Home/a").unwrap();
        assert_eq!(chat.models().iter().filter(|m| m.default).count(), 0);
        assert_eq!(name(&chat).as_deref(), Some("b"));
        chat.remove_connector("Home").unwrap();
        assert_eq!((name(&chat), chat.models().len()), (None, 0));
    }
}
