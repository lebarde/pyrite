//! The conversations with the assistant kept in a vault: a file each in its settings folder's
//! `assistant/`, so that they follow the vault from one device to the next. The first line is its
//! title; the others are the window's, a record each, which the engine doesn't read: it knows
//! nothing of the assistant. A dream is one of them, known by its id's ending ([`is_dream`]).

use std::path::PathBuf;

use pyrite_model::VaultPath;
use serde::{Deserialize, Serialize};

use crate::{CmdError, Session, io};

/// The folder of the conversations, in the vault's settings folder.
pub const CONVERSATIONS: &str = "assistant";
/// Conversations listed, at most: the last begun. And the files looked at to find them.
const MAX_CONVERSATIONS: usize = 1_000;
const MAX_FILES: usize = 100_000;
/// Bytes of a conversation's first line.
const MAX_HEAD: usize = 4 * 1024;
/// The ending of a dream's id. A Pyrite that knows no dream leaves such files alone.
const DREAM: &str = "_dream";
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
    /// When something was last said in it: Unix time, if the disk knows.
    pub updated: Option<i64>,
}

/// Whether this conversation is a dream: begun by itself, or as if, about what changed in the
/// vault, to propose changes.
pub fn is_dream(id: &str) -> bool {
    id.ends_with(DREAM)
}

/// A conversation file's first line.
#[derive(Serialize, Deserialize)]
struct Head {
    title: String,
    began: String,
}

/// An id names a file of the folder and nothing else.
fn right_id(id: &str) -> bool {
    let id = id.strip_suffix(DREAM).unwrap_or(id);
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '_')
}

fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(MAX_TITLE) {
        Some((end, _)) => format!("{}…", line.get(..end).unwrap_or_default()),
        None => line,
    }
}

/// The id of a conversation that would have begun `days` ago.
pub fn id_days_ago(days: i64) -> String {
    let now = i64::try_from(crate::clock::seconds()).unwrap_or(0);
    id_at(now.saturating_sub(days.saturating_mul(86_400)))
}

/// The id of a conversation that begins at `secs` (Unix time), on the local clock.
fn id_at(secs: i64) -> String {
    let t = crate::clock::local(secs);
    format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

/// The hour a day of dreams begins at: what was written past midnight is still of the day before.
const DAY_BEGINS: i64 = 3;

/// The id of a conversation that would have begun when this day of dreams did, and the seconds to the next one.
pub fn day_of_dreams() -> (String, u64) {
    let now = i64::try_from(crate::clock::seconds()).unwrap_or(0);
    let t = crate::clock::local(now);
    let clock = i64::from(t.hour) * 3_600 + i64::from(t.minute) * 60 + i64::from(t.second);
    let since = (clock - DAY_BEGINS * 3_600).rem_euclid(86_400);
    (id_at(now.saturating_sub(since)), u64::try_from(86_400 - since).unwrap_or(0))
}

impl Session {
    /// Where the vault's conversations are kept: its settings folder's `assistant/` (none for a
    /// temporary vault).
    fn conversations_dir(&self) -> Option<PathBuf> {
        self.settings_dir().map(|d| d.join(CONVERSATIONS))
    }

    /// The vault's kept conversations, the last begun first.
    pub fn conversations(&self) -> Vec<Kept> {
        let kept = |id: String| {
            let file = self.conversation_file(&id).ok()?;
            let text = io::read_head(&self.access, &file, MAX_HEAD).ok()?;
            let head: Head = serde_json::from_str(text.lines().next()?).ok()?;
            let modified = io::stamp(&self.access, &file).and_then(|s| s.modified);
            let since = modified.and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok());
            let updated = since.and_then(|d| i64::try_from(d.as_secs()).ok());
            Some(Kept { id, title: head.title, began: head.began, updated })
        };
        self.conversation_ids().into_iter().filter_map(kept).collect()
    }

    /// The ids of the conversations kept, dreams included, the last begun first.
    fn conversation_ids(&self) -> Vec<String> {
        let Some(dir) = self.conversations_dir() else { return Vec::new() };
        let files = io::list_files(&self.access, &dir, MAX_FILES).unwrap_or_default();
        let id = |name: &str| name.strip_suffix(".jsonl").filter(|id| right_id(id)).map(String::from);
        let mut ids: Vec<String> = files.iter().filter_map(|(name, _)| id(name)).collect();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        ids.truncate(MAX_CONVERSATIONS);
        ids
    }

    /// The ids of the dreams kept, the last begun first: no file is opened.
    pub fn dreams(&self) -> Vec<String> {
        self.conversation_ids().into_iter().filter(|id| is_dream(id)).collect()
    }

    /// A new conversation's id, a dream's or not: when it begins, to the second, or the next one
    /// free that `taken` doesn't have.
    pub fn new_conversation_id(&self, dream: bool, taken: impl Fn(&str) -> bool) -> String {
        let ending = if dream { DREAM } else { "" };
        let now = i64::try_from(crate::clock::seconds()).unwrap_or(0);
        let mut ids = (0..MAX_SAME_SECOND).map(|n| format!("{}{ending}", id_at(now.saturating_add(n))));
        let there = |id: &str| self.conversation_file(id).is_ok_and(|file| io::exists(&self.access, &file));
        ids.find(|id| !there(id) && !taken(id)).unwrap_or_else(|| format!("{}{ending}", id_at(now)))
    }

    /// The vault's notes written since the conversation `id` began, the last written first, with
    /// when. As the index saw them: nothing is read.
    pub fn notes_changed_since(&self, id: &str) -> Vec<(VaultPath, String)> {
        let written = self.disk.notes_written().map(|(note, secs)| (id_at(secs), note));
        let mut changed: Vec<(String, &VaultPath)> = written.filter(|(at, _)| at.as_str() > id).collect();
        changed.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        changed.into_iter().map(|(at, note)| (note.clone(), at.replace('_', " "))).collect()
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
        let began = id.strip_suffix(DREAM).unwrap_or(id).replace('_', " ");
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
            let id = s.new_conversation_id(false, |_| false);
            s.keep_conversation(&id, &format!("the {n}th"), &["{}".to_string()]).unwrap();
            assert_eq!(s.conversations().len(), n);
        }
        let taken = s.new_conversation_id(false, |_| false);
        assert_ne!(s.new_conversation_id(false, |id| id == taken), taken, "nor one open elsewhere");
        let dream = s.new_conversation_id(true, |_| false);
        assert!(super::is_dream(&dream) && !super::is_dream(&taken));
        s.keep_conversation(&dream, "/dream", &[]).unwrap();
        assert!(s.conversations().iter().any(|k| k.id == dream && !k.began.contains("dream") && k.updated.is_some()));
        for id in ["_dream", "../x_dream", "x_dream"] {
            assert!(s.keep_conversation(id, "", &[]).is_err(), "{id}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_notes_changed_since_a_conversation() {
        let dir = std::env::temp_dir().join(format!("pyrite-changed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (note, days) in [("Old.md", 10), ("New.md", 1), ("Now.md", 0)] {
            std::fs::write(dir.join(note), "x").unwrap();
            let when = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
            std::fs::File::options().write(true).open(dir.join(note)).unwrap().set_modified(when).unwrap();
        }
        let mut s = Session::new(Document::new());
        s.access = FileAccess::Unrestricted;
        s.run("vault.open", &serde_json::json!({"path": dir})).unwrap();
        let since = |s: &Session, days| {
            let changed = s.notes_changed_since(&super::id_days_ago(days));
            changed.into_iter().map(|(n, _)| n.as_str().to_string()).collect::<Vec<_>>()
        };
        assert_eq!(since(&s, 7), ["Now.md", "New.md"], "the last written first");
        s.run("note.edit", &serde_json::json!({"path": "Old.md", "old": "x", "new": "y"})).unwrap();
        assert_eq!(since(&s, 7).len(), 3);
        assert!(since(&s, -1).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
