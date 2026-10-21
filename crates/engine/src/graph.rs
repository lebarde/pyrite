//! Link graph and backlink indexing for vault notes.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use pyrite_formats::{extract_tags, extract_wikilinks};
use pyrite_model::{VaultPath, WikiLink};

/// The vault's notes and how wikilinks resolve to them, plus the links and tags of each note.
///
/// Resolution follows Obsidian: an exact path (without `.md`), else the shortest path among
/// notes with that name. Both are hash lookups. `incoming` is recomputed whenever the set of
/// notes changes (a new note can make a dangling link resolve), and per note on re-index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkGraph {
    /// Outgoing wikilinks from each note.
    pub outgoing: BTreeMap<VaultPath, Vec<WikiLink>>,
    /// Incoming backlinks to each note (resolved target -> source notes).
    pub incoming: BTreeMap<VaultPath, BTreeSet<VaultPath>>,
    /// Tag index: tag -> notes containing it.
    pub tags: BTreeMap<String, BTreeSet<VaultPath>>,
    /// Every note of the vault.
    notes: BTreeSet<VaultPath>,
    /// Path without `.md` -> note.
    by_path: HashMap<String, VaultPath>,
    /// Note name -> its notes, shortest path first.
    by_name: HashMap<String, Vec<VaultPath>>,
    /// Bumped by every change (a view drawn from the graph knows when to rebuild).
    version: u64,
}

impl LinkGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Changes with every note indexed or removed.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Take over from `before` (a vault indexed again): the version keeps counting up.
    pub(crate) fn succeed(&mut self, before: &LinkGraph) {
        self.version = before.version.wrapping_add(self.version).wrapping_add(1);
    }

    /// Every note the graph knows.
    pub fn notes(&self) -> impl Iterator<Item = &VaultPath> {
        self.notes.iter()
    }

    /// The note a link target names, if any.
    pub fn resolve(&self, target: &str) -> Option<&VaultPath> {
        let t = target.trim();
        let t = t.strip_suffix(".md").unwrap_or(t);
        self.by_path.get(t).or_else(|| self.by_name.get(t).and_then(|v| v.first()))
    }

    fn add_note(&mut self, path: &VaultPath) -> bool {
        if !self.notes.insert(path.clone()) {
            return false;
        }
        let key = path.as_str().strip_suffix(".md").unwrap_or(path.as_str()).to_string();
        self.by_path.insert(key, path.clone());
        let list = self.by_name.entry(path.note_name().to_string()).or_default();
        list.push(path.clone());
        list.sort_by(|a, b| a.as_str().len().cmp(&b.as_str().len()).then_with(|| a.cmp(b)));
        true
    }

    /// Recompute every backlink from the outgoing links.
    fn rebuild_incoming(&mut self) {
        let mut incoming: BTreeMap<VaultPath, BTreeSet<VaultPath>> = BTreeMap::new();
        for (source, links) in &self.outgoing {
            for link in links {
                if let Some(target) = self.resolve(&link.target) {
                    incoming.entry(target.clone()).or_default().insert(source.clone());
                }
            }
        }
        self.incoming = incoming;
    }

    /// Index or re-index a note's text (it becomes a note of the vault if it wasn't).
    pub fn index_note(&mut self, path: &VaultPath, text: &str) {
        self.version = self.version.wrapping_add(1);
        let is_new = self.add_note(path);
        for sources in self.incoming.values_mut() {
            sources.remove(path);
        }
        for notes in self.tags.values_mut() {
            notes.remove(path);
        }
        let links = extract_wikilinks(text);
        for tag in extract_tags(text) {
            self.tags.entry(tag).or_default().insert(path.clone());
        }
        self.outgoing.insert(path.clone(), links);
        if is_new {
            // Links elsewhere that named this note now resolve.
            self.rebuild_incoming();
        } else {
            let resolved: Vec<VaultPath> = self
                .outgoing
                .get(path)
                .into_iter()
                .flatten()
                .filter_map(|l| self.resolve(&l.target).cloned())
                .collect();
            for target in resolved {
                self.incoming.entry(target).or_default().insert(path.clone());
            }
        }
    }

    /// Remove a note from the graph (deleted, or moved away).
    pub fn remove_note(&mut self, path: &VaultPath) {
        if !self.notes.remove(path) {
            return;
        }
        self.version = self.version.wrapping_add(1);
        self.outgoing.remove(path);
        let key = path.as_str().strip_suffix(".md").unwrap_or(path.as_str());
        self.by_path.remove(key);
        if let Some(list) = self.by_name.get_mut(path.note_name()) {
            list.retain(|p| p != path);
        }
        for notes in self.tags.values_mut() {
            notes.remove(path);
        }
        self.tags.retain(|_, n| !n.is_empty());
        self.rebuild_incoming();
    }

    /// Get incoming backlinks for a note.
    pub fn backlinks(&self, target: &VaultPath) -> Vec<VaultPath> {
        self.incoming.get(target).map(|s| s.iter().cloned().collect()).unwrap_or_default()
    }

    /// Get outgoing wikilinks from a note.
    pub fn outgoing_links(&self, source: &VaultPath) -> &[WikiLink] {
        self.outgoing.get(source).map(Vec::as_slice).unwrap_or_default()
    }

    /// Get all notes carrying a given tag.
    pub fn notes_with_tag(&self, tag: &str) -> Vec<VaultPath> {
        self.tags.get(tag).map(|s| s.iter().cloned().collect()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_indexing_and_backlinks() {
        let mut g = LinkGraph::new();
        let note_a = VaultPath::new("note_a.md").unwrap();
        let note_b = VaultPath::new("sub/note_b.md").unwrap();
        let note_c = VaultPath::new("note_c.md").unwrap();
        // note_a links to note_b and note_c, before note_c exists: the link resolves later.
        g.index_note(&note_a, "Linking to [[note_b]] and [[note_c]] #work");
        // note_b links to note_c
        g.index_note(&note_b, "Also linking to [[note_c]] #work #project");
        g.index_note(&note_c, "");
        assert_eq!(g.resolve("sub/note_b").map(VaultPath::as_str), Some("sub/note_b.md"));
        assert_eq!(g.resolve("note_b.md").map(VaultPath::as_str), Some("sub/note_b.md"));

        // note_c should have backlinks from note_a and note_b
        let b_c = g.backlinks(&note_c);
        assert_eq!(b_c.len(), 2);
        assert!(b_c.contains(&note_a));
        assert!(b_c.contains(&note_b));

        // note_b should have backlink from note_a
        let b_b = g.backlinks(&note_b);
        assert_eq!(b_b, vec![note_a.clone()]);

        // Tags
        assert_eq!(g.notes_with_tag("work").len(), 2);
        assert_eq!(g.notes_with_tag("project"), vec![note_b.clone()]);

        // Remove note_a
        g.remove_note(&note_a);
        assert_eq!(g.backlinks(&note_c), vec![note_b.clone()]);
        assert_eq!(g.notes_with_tag("work"), vec![note_b.clone()]);

        // Re-indexing a note replaces its links.
        g.index_note(&note_b, "no links now");
        assert!(g.backlinks(&note_c).is_empty());
    }
}
