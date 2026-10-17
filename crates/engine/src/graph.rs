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

use std::collections::{BTreeMap, BTreeSet};

use pyrite_formats::{extract_tags, extract_wikilinks, resolve_wikilink};
use pyrite_model::{VaultPath, WikiLink};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkGraph {
    /// Outgoing wikilinks from each note.
    pub outgoing: BTreeMap<VaultPath, Vec<WikiLink>>,
    /// Incoming backlinks to each note (resolved target -> source notes).
    pub incoming: BTreeMap<VaultPath, BTreeSet<VaultPath>>,
    /// Tag index: tag -> notes containing it.
    pub tags: BTreeMap<String, BTreeSet<VaultPath>>,
}

impl LinkGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Index or re-index a note's text content.
    pub fn index_note(&mut self, path: &VaultPath, text: &str, all_notes: &[VaultPath]) {
        // Clear previous outgoing links from this note
        self.outgoing.remove(path);
        for sources in self.incoming.values_mut() {
            sources.remove(path);
        }
        for notes in self.tags.values_mut() {
            notes.remove(path);
        }

        let links = extract_wikilinks(text);
        for link in &links {
            if let Some(target_path) = resolve_wikilink(&link.target, all_notes) {
                self.incoming.entry(target_path.clone()).or_default().insert(path.clone());
            }
        }
        self.outgoing.insert(path.clone(), links);

        let tags = extract_tags(text);
        for tag in tags {
            self.tags.entry(tag).or_default().insert(path.clone());
        }
    }

    /// Remove a note from the graph (e.g. on deletion).
    pub fn remove_note(&mut self, path: &VaultPath) {
        self.outgoing.remove(path);
        for sources in self.incoming.values_mut() {
            sources.remove(path);
        }
        self.incoming.remove(path);
        for notes in self.tags.values_mut() {
            notes.remove(path);
        }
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
        let all = vec![note_a.clone(), note_b.clone(), note_c.clone()];

        // note_a links to note_b and note_c
        g.index_note(&note_a, "Linking to [[note_b]] and [[note_c]] #work", &all);
        // note_b links to note_c
        g.index_note(&note_b, "Also linking to [[note_c]] #work #project", &all);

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
    }
}
