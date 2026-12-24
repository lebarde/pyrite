//! Excluded files (Obsidian's "Excluded files"): the notes a vault keeps out of the way. Search,
//! the graph and unlinked mentions leave them out; the Quick Switcher and link suggestions list
//! them last. The file explorer still shows them: they stay the user's files.
//!
//! An entry is the start of a vault path (`Archive/`, `Archive` also hides `Archive.md` and
//! `Archived/`), as Obsidian reads it, or a `/regular expression/` matched anywhere in the path.

use regex::Regex;

use crate::CmdError;
use crate::options::{MAX_EXCLUDED, MAX_SETTING};

/// The entries of [`crate::options::Options::excluded`], read once for many paths.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    starts: Vec<String>,
    patterns: Vec<Regex>,
}

/// One entry, as the user wrote it: a path's start, or a pattern.
enum Entry {
    Start(String),
    Pattern(Regex),
}

/// The longest compiled pattern accepted, in bytes (the `regex` crate's own limit is 10 MB).
const MAX_PATTERN_SIZE: usize = 1 << 20;

fn entry(raw: &str) -> Result<Entry, CmdError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(CmdError::Params("an excluded entry is empty".into()));
    }
    if raw.len() > MAX_SETTING {
        return Err(CmdError::Params(format!("an excluded entry is at most {MAX_SETTING} bytes")));
    }
    match raw.strip_prefix('/').and_then(|r| r.strip_suffix('/')).filter(|p| !p.is_empty()) {
        Some(pattern) => regex::RegexBuilder::new(pattern)
            .size_limit(MAX_PATTERN_SIZE)
            .build()
            .map(Entry::Pattern)
            .map_err(|e| CmdError::Params(format!("`{raw}` is not a regular expression: {e}"))),
        None => Ok(Entry::Start(raw.trim_start_matches('/').to_string())),
    }
}

/// Whether `raw` is an entry Pyrite can read.
pub fn check(raw: &str) -> Result<(), CmdError> {
    entry(raw).map(|_| ())
}

/// The entries the user typed, trimmed, without blanks or repeats; an error names the first
/// that can't be read.
pub fn clean(entries: &[String]) -> Result<Vec<String>, CmdError> {
    let mut out: Vec<String> = Vec::new();
    for e in entries.iter().map(|e| e.trim()).filter(|e| !e.is_empty()) {
        check(e)?;
        if !out.iter().any(|o| o == e) {
            out.push(e.to_string());
        }
    }
    if out.len() > MAX_EXCLUDED {
        return Err(CmdError::Params(format!("at most {MAX_EXCLUDED} excluded entries")));
    }
    Ok(out)
}

impl Filter {
    /// The filter of these entries (an entry that can't be read is left out).
    pub fn new(entries: &[String]) -> Filter {
        let mut f = Filter::default();
        for e in entries {
            match entry(e) {
                Ok(Entry::Start(s)) => f.starts.push(s),
                Ok(Entry::Pattern(r)) => f.patterns.push(r),
                Err(_) => {}
            }
        }
        f
    }

    /// The session's filter.
    pub fn of(s: &crate::Session) -> Filter {
        Filter::new(&s.options.excluded)
    }

    /// Whether nothing is excluded.
    pub fn is_empty(&self) -> bool {
        self.starts.is_empty() && self.patterns.is_empty()
    }

    /// Whether the vault path `path` is excluded.
    pub fn hides(&self, path: &str) -> bool {
        self.starts.iter().any(|s| path.starts_with(s.as_str())) || self.patterns.iter().any(|r| r.is_match(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_start_or_a_pattern() {
        let f = Filter::new(&["Archive".into(), "/\\.excalidraw/".into(), "/[/".into()]);
        assert!(f.hides("Archive/old.md") && f.hides("Archive.md") && f.hides("Archived/x.md"));
        assert!(f.hides("Drawings/plan.excalidraw.md"));
        assert!(!f.hides("Notes/Archive.md"));
        // The broken pattern is left out, not applied to everything.
        assert!(!f.hides("Notes/a.md"));
        assert!(clean(&["/[/".into()]).is_err());
        assert_eq!(clean(&[" a/ ".into(), "".into(), "a/".into()]).unwrap(), vec!["a/".to_string()]);
    }
}
