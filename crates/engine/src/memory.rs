//! What the assistant remembers of the person and of the vault, from one conversation to the next: a note of the
//! vault's settings folder, `assistant/memory.md`, one fact a line.
//!
//! **Who writes it.** The person, as any note; and the assistant, one line at a time, each after their yes
//! (its tool `remember`, asked in every mode). A note it wrote by itself and then went by would let a page
//! clipped into the vault speak to it for ever: so nothing gets there unseen.
//!
//! What is told of it goes with every message, hence its bounds.

use std::path::PathBuf;

use pyrite_i18n::tr;

use crate::{CmdError, Session, io};

/// The note, in the vault's settings folder.
const FILE: &str = "assistant/memory.md";
const MAX_BYTES: usize = 256 * 1024;
/// Characters of one fact: a sentence, read at a glance before the yes.
pub const MAX_FACT: usize = 300;
/// Facts told to the assistant, at most: the last ones.
const MAX_FACTS: usize = 100;

/// The fact a line of the note is, if it is one: a list's item.
fn fact_of(line: &str) -> Option<&str> {
    let line = line.trim();
    let fact = ["- ", "* ", "+ "].iter().find_map(|mark| line.strip_prefix(mark))?.trim();
    (!fact.is_empty()).then_some(fact)
}

/// A fact as it is kept: one line, not a list's item by itself, not too long.
fn right_fact(fact: &str) -> Result<String, CmdError> {
    let line = fact.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = line.trim_start_matches(['-', '*', '+', ' ']).to_string();
    if line.is_empty() || line.chars().count() > MAX_FACT {
        return Err(CmdError::Params(format!("a fact is a sentence of 1 to {MAX_FACT} characters")));
    }
    Ok(line)
}

impl Session {
    /// Where the open vault's note is; `None`: a vault that keeps nothing.
    pub fn memory_file(&self) -> Option<PathBuf> {
        self.settings_dir().map(|d| d.join(FILE))
    }

    fn memory_text(&self) -> Result<String, CmdError> {
        let file = self.memory_file().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
        if io::exists(&self.access, &file) { io::read_text(&self.access, &file, MAX_BYTES) } else { Ok(String::new()) }
    }

    /// What the assistant remembers in this vault, the last facts when there are many.
    pub fn remembered(&self) -> Vec<String> {
        let text = self.memory_text().unwrap_or_default();
        let facts: Vec<String> = text.lines().filter_map(fact_of).map(String::from).collect();
        let first = facts.len().saturating_sub(MAX_FACTS);
        facts.into_iter().skip(first).collect()
    }

    /// Whether this can be remembered, in place of `instead` if it is given: the two as they are kept.
    pub fn plan_remember(&self, fact: &str, instead: Option<&str>) -> Result<(String, Option<String>), CmdError> {
        let fact = right_fact(fact)?;
        let instead = instead.filter(|i| !i.trim().is_empty()).map(right_fact).transpose()?;
        let text = self.memory_text()?;
        let has = |fact: &str| text.lines().filter_map(fact_of).any(|f| f == fact);
        if has(&fact) {
            return Err(CmdError::Params("this is remembered already".into()));
        }
        match instead {
            Some(old) if !has(&old) => Err(CmdError::Params(format!("this isn't remembered: {old}"))),
            instead => Ok((fact, instead)),
        }
    }

    /// Remember this, in place of `instead` if it is given.
    pub(crate) fn remember(&mut self, fact: &str, instead: Option<&str>) -> Result<(), CmdError> {
        let (fact, instead) = self.plan_remember(fact, instead)?;
        self.rewrite_memory(instead.as_deref(), Some(&fact))
    }

    /// Forget this.
    pub(crate) fn forget(&mut self, fact: &str) -> Result<(), CmdError> {
        let fact = right_fact(fact)?;
        if !self.memory_text()?.lines().filter_map(fact_of).any(|f| f == fact) {
            return Err(CmdError::Params(format!("this isn't remembered: {fact}")));
        }
        self.rewrite_memory(Some(&fact), None)
    }

    /// The note, made with what it is for when there is none.
    pub(crate) fn make_memory(&mut self) -> Result<PathBuf, CmdError> {
        let file = self.memory_file().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
        if !io::exists(&self.access, &file) {
            self.rewrite_memory(None, None)?;
        }
        Ok(file)
    }

    /// The note with the line `old` become `new`: gone without a `new`, `new` at the end without an `old`. The rest
    /// is the person's, and stays to the byte.
    fn rewrite_memory(&mut self, old: Option<&str>, new: Option<&str>) -> Result<(), CmdError> {
        let file = self.memory_file().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
        let mut text = self.memory_text()?;
        if text.trim().is_empty() {
            text = format!(
                "{}\n\n",
                tr(
                    "What the assistant remembers in this vault, a line for each thing. You accepted those it wrote: change them, remove them, add yours."
                )
            );
        }
        let mut out = String::with_capacity(text.len() + MAX_FACT);
        let mut left = old;
        for line in text.split_inclusive('\n') {
            if left.is_some() && fact_of(line) == left {
                left = None;
                new.into_iter().for_each(|n| out.push_str(&format!("- {n}\n")));
            } else {
                out.push_str(line);
            }
        }
        if let (None, Some(new)) = (old, new) {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&format!("- {new}\n"));
        }
        io::write_text(&self.access, &file, &out).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::Session;
    use crate::model::Document;

    #[test]
    fn facts_are_kept_a_line_each_and_the_persons_lines_stay() {
        let dir = std::env::temp_dir().join(format!("pyrite-memory-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Session::new(Document::new());
        assert!(s.run("chat.remember", &json!({"fact": "x"})).is_err(), "no vault");
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        assert!(s.remembered().is_empty());
        s.run("chat.remember", &json!({"fact": "  - Marta is\n the pianist "})).unwrap();
        assert_eq!(s.remembered(), ["Marta is the pianist"]);
        for bad in ["", " - ", "Marta is the pianist", &"x".repeat(301)] {
            assert!(s.run("chat.remember", &json!({"fact": bad})).is_err(), "{bad}");
        }
        // The person's own lines, however they wrote them.
        let file = s.memory_file().unwrap();
        let mine = std::fs::read_to_string(&file).unwrap() + "\nMy words\n\n* No lists in articles";
        std::fs::write(&file, &mine).unwrap();
        assert_eq!(s.remembered(), ["Marta is the pianist", "No lists in articles"]);
        s.run("chat.remember", &json!({"fact": "Marta is the singer", "instead": "Marta is the pianist"})).unwrap();
        assert!(s.run("chat.remember", &json!({"fact": "New", "instead": "Never said"})).is_err());
        let now = std::fs::read_to_string(&file).unwrap();
        assert_eq!(now, mine.replace("pianist", "singer"));
        s.run("chat.remember", &json!({"fact": "The hall is in Rennes"})).unwrap();
        s.run("chat.forget", &json!({"fact": "No lists in articles"})).unwrap();
        assert!(s.run("chat.forget", &json!({"fact": "No lists in articles"})).is_err(), "once");
        assert_eq!(s.remembered(), ["Marta is the singer", "The hall is in Rennes"]);
        assert!(std::fs::read_to_string(&file).unwrap().contains("\nMy words\n"));
        // Opened as any note.
        s.chat.available = true;
        s.run("chat.memory", &json!({})).unwrap();
        assert!(s.tab.doc.plain_text().contains("Marta is the singer"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
