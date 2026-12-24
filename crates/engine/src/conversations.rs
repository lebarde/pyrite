//! The conversations with the assistant kept in a vault: a file each in its settings folder's
//! `assistant/`, so that they follow the vault from one device to the next. The first line is its
//! title; the others are the window's, a record each, which the engine doesn't read: it knows
//! nothing of the assistant.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{CmdError, Session, io};

/// The folder of the conversations, in the vault's settings folder.
pub const CONVERSATIONS: &str = "assistant";
/// Conversations listed, at most.
const MAX_CONVERSATIONS: usize = 1_000;
/// Bytes of one conversation kept.
const MAX_CONVERSATION: usize = 16 * 1024 * 1024;
/// Ids tried for a new conversation, a second apart.
const MAX_SAME_SECOND: i64 = 1_000;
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

/// The id of a conversation that begins at `secs` (Unix time), on the local clock.
fn id_at(secs: i64) -> String {
    let t = crate::clock::local(secs);
    format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

impl Session {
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

    /// A new conversation's id: when it begins, to the second, or the next one free.
    pub fn new_conversation_id(&self) -> String {
        let now = i64::try_from(crate::clock::seconds()).unwrap_or(0);
        let mut ids = (0..MAX_SAME_SECOND).map(|n| id_at(now.saturating_add(n)));
        let free = |id: &String| self.conversation_file(id).map_or(true, |file| !io::exists(&self.access, &file));
        ids.find(free).unwrap_or_else(|| id_at(now))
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

#[cfg(test)]
mod tests {
    use crate::model::Document;
    use crate::{FileAccess, Session};

    /// Two begun in the same second are two files.
    #[test]
    fn each_conversation_has_its_own_id() {
        let dir = std::env::temp_dir().join(format!("pyrite-conversations-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Session::new(Document::new());
        s.access = FileAccess::Unrestricted;
        s.run("vault.open", &serde_json::json!({"path": dir})).unwrap();
        for n in 1..=3 {
            let id = s.new_conversation_id();
            s.keep_conversation(&id, &format!("the {n}th"), &["{}".to_string()]).unwrap();
            assert_eq!(s.conversations().len(), n);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
