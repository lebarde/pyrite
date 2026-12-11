//! The assistant's chat, as the engine knows it: a mailbox. The commands (`chat.*`) put in it
//! what the person asked, the window's assistant takes it at the next frame and answers; which
//! model, and how it is reached, are the window's business. Without an assistant (the command
//! line, the web), the commands are disabled.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{CmdError, FileAccess, Session, io};

/// The file of the model chosen, in the user's cache folder.
pub const FILE: &str = "assistant.json";
const MAX_FILE_BYTES: usize = 16 * 1024;

/// A language model, and the server that runs it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Model {
    /// Where it speaks OpenAI's format: `http://127.0.0.1:11434/v1`.
    pub address: String,
    pub model: String,
}

/// What the person asked of the assistant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Send(String),
    Stop,
    New,
}

#[derive(Clone, Debug, Default)]
pub struct Chat {
    /// The window has an assistant (it says so).
    pub available: bool,
    /// It is answering.
    pub busy: bool,
    /// The model it talks with, once chosen.
    pub model: Option<Model>,
    /// Where that choice is kept, when the session's binary asks ([`Session::remember_chat`]).
    file: Option<PathBuf>,
    pub(crate) requests: Vec<Request>,
}

impl Session {
    /// Keep the model chosen for the chat: the user's, not a vault's.
    pub fn remember_chat(&mut self) {
        self.chat.file = io::cache_dir().map(|d| d.join(FILE));
        let saved = self.chat.file.as_deref().map(|f| io::read_json(&FileAccess::Unrestricted, f, MAX_FILE_BYTES));
        // An unreadable file: no choice, and the file is set aside when one is saved.
        self.chat.model = saved.and_then(Result::ok).flatten();
    }

    /// What the window's assistant must do, oldest first; taken.
    pub fn take_chat_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.chat.requests)
    }
}

impl Chat {
    pub(crate) fn choose(&mut self, model: Model) -> Result<(), CmdError> {
        if let Some(file) = &self.file {
            io::write_json::<Model>(&FileAccess::Unrestricted, file, MAX_FILE_BYTES, &model)?;
        }
        self.model = Some(model);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_chosen_is_kept() {
        let dir = std::env::temp_dir().join(format!("pyrite-chat-{}", std::process::id()));
        let file = dir.join(FILE);
        let mut chat = Chat { file: Some(file.clone()), ..Chat::default() };
        let model = Model { address: "http://127.0.0.1:1/v1".into(), model: "m".into() };
        chat.choose(model.clone()).unwrap();
        let saved = io::read_json::<Model>(&FileAccess::Unrestricted, &file, MAX_FILE_BYTES).unwrap();
        assert_eq!(saved, Some(model));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
