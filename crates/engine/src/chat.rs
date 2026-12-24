//! The assistant's chat, as the engine knows it: a mailbox, and which models there are. The
//! commands (`chat.*`) put in the mailbox what the person asked; the window's assistant takes it
//! at the next frame and answers. Without an assistant (the command line, the web), the commands
//! are disabled.
//!
//! A **connector** is a server that runs models, at an address that speaks OpenAI's format, with
//! a key if it wants one. A **model** is named with its connector: `Ollama/gemma4:12b`. The
//! settings and the chat's menu both show [`Chat::connectors`] and [`Chat::models`].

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

    /// Where the vault's conversations are kept: its settings folder's `assistant/` (none for a
    /// temporary vault).
    fn conversations_dir(&self) -> Option<PathBuf> {
        self.settings_dir().map(|d| d.join(CONVERSATIONS))
    }

    /// The vault's kept conversations, the last begun first.
    pub fn conversations(&self) -> Vec<Kept> {
        let Some(dir) = self.conversations_dir() else { return Vec::new() };
        let files = io::list_files(&self.access, &dir, MAX_CONVERSATIONS).unwrap_or_default();
        let mut kept: Vec<Kept> = files
            .iter()
            .filter_map(|(name, _)| name.strip_suffix(".jsonl").filter(|id| right_id(id)))
            .filter_map(|id| {
                let text = io::read_text(&self.access, &dir.join(format!("{id}.jsonl")), MAX_CONVERSATION).ok()?;
                let head: Head = serde_json::from_str(text.lines().next()?).ok()?;
                Some(Kept { id: id.to_string(), title: head.title, began: head.began })
            })
            .collect();
        kept.sort_by(|a, b| b.id.cmp(&a.id));
        kept
    }

    /// A kept conversation's lines, after its head: what the window wrote, one each.
    pub fn read_conversation(&self, id: &str) -> Result<Vec<String>, CmdError> {
        let file = self.conversation_file(id)?;
        let text = io::read_text(&self.access, &file, MAX_CONVERSATION)?;
        Ok(text.lines().skip(1).map(String::from).collect())
    }

    /// Keep a conversation: its title (what the person first said) and its lines, each one
    /// line of JSON. A conversation too long to keep is kept no further.
    pub fn keep_conversation(&self, id: &str, title: &str, lines: &[String]) -> Result<(), CmdError> {
        let file = self.conversation_file(id)?;
        let began = id.replace('_', " ");
        let head = serde_json::to_string(&Head { title: one_line(title), began })
            .map_err(|e| CmdError::Failed(e.to_string()))?;
        let mut text = head;
        for line in lines {
            if line.contains('\n') {
                return Err(CmdError::Failed("a record of the conversation isn't one line".into()));
            }
            text.push('\n');
            text.push_str(line);
        }
        if text.len() > MAX_CONVERSATION {
            return Err(CmdError::Failed("the conversation is too long to keep".into()));
        }
        if let Some(dir) = file.parent() {
            io::ensure_folder(&self.access, dir)?;
        }
        io::write_text(&self.access, &file, &text)?;
        Ok(())
    }

    fn conversation_file(&self, id: &str) -> Result<PathBuf, CmdError> {
        if !right_id(id) {
            return Err(CmdError::Params(format!("`{id}` isn't a conversation's id")));
        }
        let dir = self.conversations_dir().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
        Ok(dir.join(format!("{id}.jsonl")))
    }
}

/// The folder of the conversations, in the vault's settings folder.
pub const CONVERSATIONS: &str = "assistant";
/// Conversations listed, at most.
const MAX_CONVERSATIONS: usize = 1_000;
/// Bytes of one conversation kept.
const MAX_CONVERSATION: usize = 16 * 1024 * 1024;
/// Characters of a conversation's title.
const MAX_TITLE: usize = 120;

/// A kept conversation, as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Kept {
    /// When it began, as its file is named: `2026-12-21_10-30-12`.
    pub id: String,
    /// What the person said first.
    pub title: String,
    /// When it began, for a person to read.
    pub began: String,
}

/// A conversation file's first line.
#[derive(Serialize, Deserialize)]
struct Head {
    title: String,
    began: String,
}

/// A new conversation's id: when it begins, to the second.
pub fn new_conversation_id() -> String {
    let t = crate::clock::now();
    format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

/// An id names a file of the folder and nothing else.
fn right_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '_')
}

fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(MAX_TITLE) {
        Some((end, _)) => format!("{}…", line.get(..end).unwrap_or_default()),
        None => line,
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
    fn current(&self) -> Option<&String> {
        let only = || if let [only] = self.setup.models.as_slice() { Some(only) } else { None };
        let there = |model: &&String| self.setup.models.contains(*model);
        let chosen = self.chosen.as_ref().filter(there);
        chosen.or_else(|| self.setup.default.as_ref().filter(there)).or_else(only)
    }

    /// The model the chat talks with, and how to reach it.
    pub fn model(&self) -> Option<Model> {
        let (connector, name) = split(self.current()?)?;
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
