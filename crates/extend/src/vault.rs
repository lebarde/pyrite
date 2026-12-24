//! The vault as a module sees it: its notes with what they hold, and how a link finds one. Made by
//! the core, shared, never changed: a query runs on it while the notes go on being edited.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};

use pyrite_model::PropValue;

use crate::Read;

/// A link written in a note.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Link {
    /// The note it names, as written (with its `#heading`).
    pub target: String,
    /// The text it shows instead of the name.
    pub display: Option<String>,
}

/// A note and what it holds.
#[derive(Clone, Debug, Default)]
pub struct Note {
    /// Its path in the vault.
    pub path: Arc<str>,
    /// In bytes.
    pub size: u64,
    /// When it changed last, on the wall clock, in milliseconds.
    pub modified: Option<i64>,
    /// When it was made, the same way.
    pub created: Option<i64>,
    /// Its properties.
    pub properties: BTreeMap<String, PropValue>,
    /// Its tags, without their `#`, each once.
    pub tags: Vec<String>,
    /// Its links, embeds too.
    pub links: Vec<Link>,
    /// Its fields and its list items.
    pub read: Read,
}

impl Note {
    /// The note at `path` whose text is `text`.
    pub fn of(path: &str, text: &str) -> Note {
        let properties = pyrite_formats::text_properties(text);
        // What is in code is no tag and no link: a query names both.
        let prose = without_code(text);
        let mut tags = pyrite_formats::extract_tags(&prose);
        tags.extend(property_tags(&properties));
        tags.sort();
        tags.dedup();
        let links = pyrite_formats::wikilink_spans(&prose).into_iter().map(|(_, l)| Link {
            target: match &l.heading {
                Some(h) => format!("{}#{h}", l.target),
                None => l.target,
            },
            display: l.alias,
        });
        let markdown = pyrite_formats::markdown_link_spans(&prose).into_iter();
        let links = links.chain(markdown.map(|l| Link { target: l.path, display: None })).collect();
        Note {
            path: path.into(),
            properties,
            tags,
            links,
            read: crate::read_text(text),
            size: text.len() as u64,
            ..Note::default()
        }
    }

    /// Its file's name, without `.md`.
    pub fn name(&self) -> &str {
        let name = self.path.rsplit('/').next().unwrap_or(&self.path);
        name.strip_suffix(".md").unwrap_or(name)
    }

    /// Its folder, empty at the vault's root.
    pub fn folder(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |(folder, _)| folder)
    }
}

/// A text without its code: the fenced blocks, and what is between backticks in a line.
fn without_code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut fence = None;
    for line in text.lines() {
        match fence {
            Some(open) => {
                if pyrite_model::line::fence_closes(line, open) {
                    fence = None;
                }
            }
            None => {
                fence = pyrite_model::line::fence_open(line);
                if fence.is_none() {
                    let mut at = 0usize;
                    for code in crate::read::code_spans(line) {
                        out.push_str(line.get(at..code.start).unwrap_or(""));
                        at = code.end;
                    }
                    out.push_str(line.get(at..).unwrap_or(""));
                }
            }
        }
        out.push('\n');
    }
    out
}

/// The tags a note's properties give it: `tags: a, b` and `tags: a b` both list two.
pub fn property_tags(properties: &BTreeMap<String, PropValue>) -> Vec<String> {
    let mut out = Vec::new();
    for value in ["tags", "tag"].into_iter().filter_map(|k| properties.get(k)) {
        let items = value.items();
        let words = items.iter().flat_map(|t| t.split_whitespace());
        out.extend(words.map(|t| t.strip_prefix('#').unwrap_or(t).to_string()).filter(|t| !t.is_empty()));
    }
    out
}

/// The vault's notes.
#[derive(Debug, Default)]
pub struct Vault {
    notes: Vec<Arc<Note>>,
    /// Made when first asked for: most of what modules draw needs neither.
    names: OnceLock<Names>,
    incoming: OnceLock<HashMap<Arc<str>, Vec<Arc<str>>>>,
}

/// How a path or a name finds a note.
#[derive(Debug, Default)]
struct Names {
    /// By its path without `.md`, in small letters.
    paths: HashMap<String, usize>,
    /// By its name in small letters: the shortest path first.
    names: HashMap<String, usize>,
}

impl Vault {
    /// The vault of these notes.
    pub fn new(mut notes: Vec<Arc<Note>>) -> Vault {
        notes.sort_by(|a, b| a.path.cmp(&b.path));
        Vault { notes, ..Vault::default() }
    }

    /// Its notes, by their paths.
    pub fn notes(&self) -> &[Arc<Note>] {
        &self.notes
    }

    /// The note at `path`.
    pub fn note(&self, path: &str) -> Option<&Arc<Note>> {
        let i = self.notes.binary_search_by(|n| (*n.path).cmp(path)).ok()?;
        self.notes.get(i)
    }

    fn names(&self) -> &Names {
        self.names.get_or_init(|| {
            let mut found = Names::default();
            for (i, n) in self.notes.iter().enumerate() {
                found.paths.insert(n.path.strip_suffix(".md").unwrap_or(&n.path).to_lowercase(), i);
                let best = found.names.entry(n.name().to_lowercase()).or_insert(i);
                if self.notes.get(*best).is_some_and(|b| n.path.len() < b.path.len()) {
                    *best = i;
                }
            }
            found
        })
    }

    /// The note a link names, written in the note `from`: a path, a path from its folder (`../a`),
    /// else the shortest path with that name; what follows `#` aside.
    pub fn resolve(&self, target: &str, from: &str) -> Option<&Arc<Note>> {
        let target = target.split('#').next().unwrap_or("").trim();
        if target.is_empty() {
            return self.note(from);
        }
        let folder = from.rsplit_once('/').map_or("", |(f, _)| f);
        let key = target.strip_suffix(".md").unwrap_or(target).to_lowercase();
        let names = self.names();
        let relative = target.starts_with("./") || target.starts_with("../");
        let found = if relative {
            names.paths.get(&joined(folder, &key))
        } else {
            let key = key.trim_start_matches('/');
            names.paths.get(key).or_else(|| names.names.get(key))
        };
        self.notes.get(*found?)
    }

    /// The paths of the notes that link to `path`.
    pub fn linking_to(&self, path: &str) -> &[Arc<str>] {
        let incoming = self.incoming.get_or_init(|| {
            let mut found: HashMap<Arc<str>, Vec<Arc<str>>> = HashMap::new();
            for n in &self.notes {
                for l in &n.links {
                    if let Some(to) = self.resolve(&l.target, &n.path).filter(|to| to.path != n.path) {
                        let sources = found.entry(Arc::clone(&to.path)).or_default();
                        // A note's links are met in a row.
                        if sources.last() != Some(&n.path) {
                            sources.push(Arc::clone(&n.path));
                        }
                    }
                }
            }
            found
        });
        incoming.get(path).map(Vec::as_slice).unwrap_or_default()
    }
}

/// `path` from `folder`, its `.` and `..` followed.
fn joined(folder: &str, path: &str) -> String {
    let folder = folder.to_lowercase();
    let mut parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            p => parts.push(p),
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault(notes: &[(&str, &str)]) -> Vault {
        Vault::new(notes.iter().map(|(p, t)| Arc::new(Note::of(p, t))).collect())
    }

    #[test]
    fn a_link_finds_its_note_as_in_the_rest_of_pyrite() {
        let v = vault(&[
            ("A.md", "[[b]] [[deep/C#Part|c]] [x](deep/C.md)"),
            ("deep/B.md", "[[A]]"),
            ("deep/C.md", "[[./B]]"),
            ("deep/er/B.md", ""),
        ]);
        let at = |t: &str, from: &str| v.resolve(t, from).map(|n| n.path.to_string());
        assert_eq!(at("B", "A.md").as_deref(), Some("deep/B.md"), "the shortest path");
        assert_eq!(at("deep/er/B", "A.md").as_deref(), Some("deep/er/B.md"));
        assert_eq!(at("../A", "deep/B.md").as_deref(), Some("A.md"));
        assert_eq!(at("#Part", "deep/C.md").as_deref(), Some("deep/C.md"), "the note itself");
        assert_eq!(at("Nowhere", "A.md"), None);
        assert_eq!(v.linking_to("deep/B.md").iter().map(|p| &**p).collect::<Vec<_>>(), ["A.md", "deep/C.md"]);
        assert_eq!(v.linking_to("deep/C.md").len(), 1, "two links from a note count once");
    }

    #[test]
    fn a_note_holds_its_tags_its_name_and_its_folder() {
        let n = Note::of(
            "a/My note.md",
            "---\ntags: [x, \"#y\"]\n---\nsome #z and #x\n`#code [[B]]`\n```dataview\nLIST FROM #q\n```\n",
        );
        assert_eq!(n.tags, ["x", "y", "z"]);
        assert!(n.links.is_empty(), "what a query names isn't linked");
        assert_eq!((n.name(), n.folder()), ("My note", "a"));
    }
}
