//! The index of the vault's links: which note links to which, and with them the tags, the
//! properties and the headings that the panels, the bases and the suggestions ask of the whole
//! vault.
//!
//! **Why an index.** A note's backlinks are written in the *other* notes: without an index, showing
//! them would read the whole vault. It is only ever kept in memory and made again when a vault opens
//! ([`crate::vault::reindex`]): the notes stay the one truth, and there is no file to repair.
//!
//! **Why reading is apart from indexing.** What a text holds ([`read_note`]) depends on that text
//! alone, so notes are read on every core at once. Which note a link names depends on every other
//! note, so that part ([`LinkGraph::index_read`]) runs on one, in the vault's order: the index is
//! the same on any computer.
//!
//! **What holds.** Whatever changed, one note at a time, the index is the one a new reading of the
//! vault would give (`incremental_backlinks_match_a_full_rebuild`).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use pyrite_formats::{extract_tags, markdown_link_spans, text_properties};
use pyrite_model::{VaultPath, WikiLink};

/// The vault's notes and how wikilinks resolve to them, plus the links and tags of each note.
///
/// Resolution follows Obsidian: an exact path (without `.md`), else the shortest path among
/// notes with that name. Both are hash lookups. Every change is local: indexing a note touches
/// its own links and tags, and a note that appears or goes away re-resolves only the links that
/// name it (`by_key`). Indexing a vault of N notes is linear in its links.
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
    /// Link key (a target as written, trimmed, without `.md`) -> the notes that link to it.
    by_key: HashMap<String, BTreeSet<VaultPath>>,
    /// Each note's resolved targets (what it adds to `incoming`).
    targets: HashMap<VaultPath, BTreeSet<VaultPath>>,
    /// Each note's tags (what it adds to `tags`).
    note_tags: HashMap<VaultPath, BTreeSet<String>>,
    /// Each note's property names (what it adds to `properties`).
    note_properties: HashMap<VaultPath, Vec<String>>,
    /// Property name -> the notes that have it.
    pub properties: BTreeMap<String, usize>,
    /// Each note's headings, outside code and frontmatter (`[[##…`).
    headings: HashMap<VaultPath, Vec<String>>,
    /// Each note's properties with their values (what a base reads).
    values: HashMap<VaultPath, BTreeMap<String, pyrite_model::PropValue>>,
    /// The targets each note embeds (`![[…]]`, `![…](…)`), as written.
    embeds: HashMap<VaultPath, Vec<String>>,
    /// Bumped by every change (a view drawn from the graph knows when to rebuild).
    version: u64,
}

/// What a note's text gives the index, read from the text alone: the costly part of indexing,
/// which needs no index (so a vault's notes are read in parallel). The links' targets are as
/// written: the index resolves `./` and `../` from the note's folder.
#[derive(Debug, Default)]
pub struct NoteText {
    headings: Vec<String>,
    wikilinks: Vec<WikiLink>,
    markdown_links: Vec<pyrite_formats::MarkdownLink>,
    /// The note's properties, with their values.
    values: BTreeMap<String, pyrite_model::PropValue>,
    /// What it embeds (`![[…]]`, `![…](…)`): the targets as written.
    embeds: Vec<String>,
    /// Its tags, those of its `tags` property included.
    tags: BTreeSet<String>,
}

/// A note's tags, without their `#`: those written in its text, and those of its properties.
pub(crate) fn tags_in(text: &str, properties: &BTreeMap<String, pyrite_model::PropValue>) -> BTreeSet<String> {
    let mut tags: BTreeSet<String> = extract_tags(text).into_iter().collect();
    // `tags: a, b` and `tags: a b` both list two tags, in Obsidian too.
    for value in ["tags", "tag"].into_iter().filter_map(|k| properties.get(k)) {
        let items = value.items();
        let words = items.iter().flat_map(|t| t.split_whitespace());
        tags.extend(words.map(|t| t.strip_prefix('#').unwrap_or(t).to_string()).filter(|t| !t.is_empty()));
    }
    tags
}

/// Read a note's text for the index ([`LinkGraph::index_read`]).
pub fn read_note(text: &str) -> NoteText {
    let properties = text_properties(text);
    let tags = tags_in(text, &properties);
    let wikilinks = pyrite_formats::wikilink_spans(text);
    let markdown_links = markdown_link_spans(text);
    let embeds = wikilinks
        .iter()
        .filter(|(r, _)| is_embed(text, r.start, "[["))
        .map(|(_, l)| l.target.clone())
        .chain(markdown_links.iter().filter(|l| is_embed(text, l.range.start, "](")).map(|l| l.path.clone()))
        .collect();
    NoteText {
        headings: pyrite_model::line::heading_titles(text),
        wikilinks: wikilinks.into_iter().map(|(_, l)| l).collect(),
        markdown_links,
        values: properties,
        embeds,
        tags,
    }
}

/// Whether the link whose target starts at `at` is an embed: `![[…` for a wikilink (`open`
/// `[[`), `![…](…` for a Markdown link (`open` `](`).
fn is_embed(text: &str, at: usize, open: &str) -> bool {
    let Some(before) = text.get(..at) else { return false };
    let Some(i) = before.rfind(open) else { return false };
    let head = before.get(..i).unwrap_or("");
    if open == "[[" {
        return head.ends_with('!');
    }
    // A Markdown link: the `[` that opens its text, on the same line.
    let line = head.rsplit('\n').next().unwrap_or(head);
    line.rfind('[').is_some_and(|j| line.get(..j).is_some_and(|h| h.ends_with('!')))
}

/// The key a link target is resolved by.
fn link_key(target: &str) -> &str {
    let t = target.trim();
    t.strip_suffix(".md").unwrap_or(t)
}

/// `a/./b/../c` → `a/c` (a `..` above the root is dropped).
pub fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// The keys under which links can name `path`: its path without `.md`, and its name.
fn keys_of(path: &VaultPath) -> [String; 2] {
    let key = path.as_str().strip_suffix(".md").unwrap_or(path.as_str()).to_string();
    [key, path.note_name().to_string()]
}

impl LinkGraph {
    /// A graph that knows no note.
    pub fn new() -> Self {
        Self::default()
    }

    /// A graph that knows these notes, none indexed yet. Indexing a whole vault this way never
    /// re-resolves links: every note a link can name is known before the first is indexed.
    pub fn with_notes<'a>(notes: impl IntoIterator<Item = &'a VaultPath>) -> Self {
        let mut g = Self::new();
        for path in notes {
            g.add_note(path);
        }
        g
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

    /// How many notes the graph knows.
    pub fn note_count(&self) -> usize {
        self.notes.len()
    }

    /// The notes whose properties include `name`, in no particular order.
    pub fn notes_with_property(&self, name: &str) -> Vec<VaultPath> {
        self.note_properties
            .iter()
            .filter(|(_, names)| names.iter().any(|n| n == name))
            .map(|(p, _)| p.clone())
            .collect()
    }

    /// The targets links give that no note has, as written (without `.md`), sorted: the notes
    /// a click on them would create, and the other files an embed names that aren't there.
    pub fn unresolved(&self) -> Vec<&str> {
        let mut out: Vec<&str> =
            self.by_key.keys().map(String::as_str).filter(|k| !k.is_empty() && self.resolve(k).is_none()).collect();
        out.sort_unstable();
        out
    }

    /// The note a link target names, if any.
    pub fn resolve(&self, target: &str) -> Option<&VaultPath> {
        let t = link_key(target);
        self.by_path.get(t).or_else(|| self.by_name.get(t).and_then(|v| v.first()))
    }

    /// The vault path a Markdown link written `link` in `source` names, and whether it was read
    /// relative to `source`'s folder. Like Obsidian: `/x` is from the vault's root; `./x` and
    /// `../x` from the note's folder; any other path from the note's folder when a note is
    /// there, else as written (from the root, or a name).
    pub fn markdown_target(&self, source: &VaultPath, link: &str) -> (String, bool) {
        if let Some(abs) = link.strip_prefix('/') {
            return (normalize(abs), false);
        }
        let dir = source.folder();
        let joined = normalize(&if dir.is_empty() { link.to_string() } else { format!("{dir}/{link}") });
        let explicit = link.starts_with("./") || link.starts_with("../");
        if dir.is_empty() || explicit || self.by_path.contains_key(link_key(&joined)) {
            // At the root, only `./` says it is relative (a `..` there leads out of the vault).
            (joined, link.starts_with("./") || !dir.is_empty())
        } else {
            (normalize(link), false)
        }
    }

    /// What a wikilink written `target` in `source` names: `./x` and `../x` are read from
    /// `source`'s folder, anything else stays as written.
    pub fn wiki_target(&self, source: &VaultPath, target: &str) -> String {
        if target.starts_with("./") || target.starts_with("../") {
            self.markdown_target(source, target).0
        } else {
            target.to_string()
        }
    }

    fn add_note(&mut self, path: &VaultPath) -> bool {
        if !self.notes.insert(path.clone()) {
            return false;
        }
        let [key, name] = keys_of(path);
        self.by_path.insert(key, path.clone());
        let list = self.by_name.entry(name).or_default();
        list.push(path.clone());
        list.sort_by(|a, b| a.as_str().len().cmp(&b.as_str().len()).then_with(|| a.cmp(b)));
        true
    }

    /// Withdraw what `path`'s links and tags added to the indexes.
    fn clear_links(&mut self, path: &VaultPath) {
        for link in self.outgoing.remove(path).unwrap_or_default() {
            let key = link_key(&link.target);
            if let Some(sources) = self.by_key.get_mut(key) {
                sources.remove(path);
                if sources.is_empty() {
                    self.by_key.remove(key);
                }
            }
        }
        for target in self.targets.remove(path).unwrap_or_default() {
            if let Some(sources) = self.incoming.get_mut(&target) {
                sources.remove(path);
                if sources.is_empty() {
                    self.incoming.remove(&target);
                }
            }
        }
        for name in self.note_properties.remove(path).unwrap_or_default() {
            if let Some(count) = self.properties.get_mut(&name) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    self.properties.remove(&name);
                }
            }
        }
        for tag in self.note_tags.remove(path).unwrap_or_default() {
            if let Some(notes) = self.tags.get_mut(&tag) {
                notes.remove(path);
                if notes.is_empty() {
                    self.tags.remove(&tag);
                }
            }
        }
    }

    /// Resolve `source`'s links again and put its backlinks in `incoming`.
    fn resolve_links(&mut self, source: &VaultPath) {
        let new: BTreeSet<VaultPath> =
            self.outgoing.get(source).into_iter().flatten().filter_map(|l| self.resolve(&l.target).cloned()).collect();
        let old = self.targets.remove(source).unwrap_or_default();
        for gone in old.difference(&new) {
            if let Some(sources) = self.incoming.get_mut(gone) {
                sources.remove(source);
                if sources.is_empty() {
                    self.incoming.remove(gone);
                }
            }
        }
        for target in &new {
            self.incoming.entry(target.clone()).or_default().insert(source.clone());
        }
        if !new.is_empty() {
            self.targets.insert(source.clone(), new);
        }
    }

    /// Replace a known note's links and tags with those of `text`.
    fn set_read(&mut self, path: &VaultPath, read: NoteText) {
        self.clear_links(path);
        self.headings.insert(path.clone(), read.headings);
        let mut links = read.wikilinks;
        for link in &mut links {
            link.target = self.wiki_target(path, &link.target);
        }
        // `[text](path.md)` links count like wikilinks, their target the path they lead to.
        links.extend(read.markdown_links.into_iter().map(|l| WikiLink {
            target: self.markdown_target(path, &l.path).0,
            heading: l.heading,
            alias: None,
        }));
        for link in &links {
            self.by_key.entry(link_key(&link.target).to_string()).or_default().insert(path.clone());
        }
        for name in read.values.keys() {
            let count = self.properties.entry(name.clone()).or_default();
            *count = count.saturating_add(1);
        }
        if read.values.is_empty() {
            self.values.remove(path);
        } else {
            self.note_properties.insert(path.clone(), read.values.keys().cloned().collect());
            self.values.insert(path.clone(), read.values);
        }
        if read.embeds.is_empty() {
            self.embeds.remove(path);
        } else {
            self.embeds.insert(path.clone(), read.embeds);
        }
        for tag in &read.tags {
            self.tags.entry(tag.clone()).or_default().insert(path.clone());
        }
        if !read.tags.is_empty() {
            self.note_tags.insert(path.clone(), read.tags);
        }
        self.outgoing.insert(path.clone(), links);
        self.resolve_links(path);
    }

    /// The set of notes changed by `path`: resolve again the links that could name it.
    fn notes_changed(&mut self, path: &VaultPath) {
        let mut sources = BTreeSet::new();
        for key in keys_of(path) {
            if let Some(s) = self.by_key.get(&key) {
                sources.extend(s.iter().cloned());
            }
        }
        for source in sources {
            self.resolve_links(&source);
        }
    }

    /// Index or re-index a note's text (it becomes a note of the vault if it wasn't).
    pub fn index_note(&mut self, path: &VaultPath, text: &str) {
        self.index_read(path, read_note(text));
    }

    /// [`LinkGraph::index_note`] with the note already read ([`read_note`], which needs no
    /// index: a vault's notes are read on every core, then indexed one by one).
    pub fn index_read(&mut self, path: &VaultPath, read: NoteText) {
        self.version = self.version.wrapping_add(1);
        let is_new = self.add_note(path);
        self.set_read(path, read);
        if is_new {
            // Links elsewhere that named this note may now resolve to it.
            self.notes_changed(path);
        }
    }

    /// Remove a note from the graph (deleted, or moved away).
    pub fn remove_note(&mut self, path: &VaultPath) {
        if !self.notes.remove(path) {
            return;
        }
        self.version = self.version.wrapping_add(1);
        self.clear_links(path);
        self.headings.remove(path);
        self.values.remove(path);
        self.embeds.remove(path);
        let [key, name] = keys_of(path);
        self.by_path.remove(&key);
        if let Some(list) = self.by_name.get_mut(&name) {
            list.retain(|p| p != path);
            if list.is_empty() {
                self.by_name.remove(&name);
            }
        }
        // Links to it now resolve elsewhere, or nowhere.
        self.notes_changed(path);
    }

    /// Every heading of the vault, with its note.
    pub fn all_headings(&self) -> impl Iterator<Item = (&VaultPath, &str)> {
        self.headings.iter().flat_map(|(note, titles)| titles.iter().map(move |t| (note, t.as_str())))
    }

    /// Get incoming backlinks for a note.
    pub fn backlinks(&self, target: &VaultPath) -> Vec<VaultPath> {
        self.incoming.get(target).map(|s| s.iter().cloned().collect()).unwrap_or_default()
    }

    /// Get outgoing wikilinks from a note.
    pub fn outgoing_links(&self, source: &VaultPath) -> &[WikiLink] {
        self.outgoing.get(source).map(Vec::as_slice).unwrap_or_default()
    }

    /// Whether the vault holds this note.
    pub fn contains(&self, note: &VaultPath) -> bool {
        self.notes.contains(note)
    }

    /// The tags of a note, sorted.
    pub fn tags_of(&self, note: &VaultPath) -> Vec<String> {
        self.note_tags.get(note).map_or(Vec::new(), |t| t.iter().cloned().collect())
    }

    /// A note's properties with their values, as its file holds them.
    pub fn values_of(&self, note: &VaultPath) -> Option<&BTreeMap<String, pyrite_model::PropValue>> {
        self.values.get(note)
    }

    /// What a note embeds, the targets as written.
    pub fn embeds_of(&self, note: &VaultPath) -> &[String] {
        self.embeds.get(note).map(Vec::as_slice).unwrap_or_default()
    }

    /// The notes that have this tag, sorted.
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

    #[test]
    fn markdown_links_are_links() {
        let p = |s: &str| VaultPath::new(s).unwrap();
        let (top, a, b, sib) = (p("Top.md"), p("dir/A.md"), p("dir/sub/B c.md"), p("dir/Sib.md"));
        let mut g = LinkGraph::with_notes([&top, &a, &b, &sib]);
        g.index_note(&top, "[x](dir/A.md) [web](https://a.b/Top.md)");
        g.index_note(&a, "[b](sub/B%20c.md) [s](Sib.md) [t](../Top.md) [r](/dir/A.md) [n](Top.md)");
        g.index_note(&b, "[s](<../Sib.md#Part>)");
        g.index_note(&sib, "");
        assert_eq!(g.backlinks(&a), vec![top.clone(), a.clone()]);
        assert_eq!(g.backlinks(&b), vec![a.clone()]);
        assert_eq!(g.backlinks(&sib), vec![a.clone(), b.clone()]);
        assert_eq!(g.backlinks(&top), vec![a.clone()], "../Top.md, and Top.md from the root as no dir/Top.md exists");
        assert_eq!(g.markdown_target(&a, "Sib.md"), ("dir/Sib.md".to_string(), true));
        assert_eq!(g.markdown_target(&a, "Top.md"), ("Top.md".to_string(), false));
        assert_eq!(g.markdown_target(&top, "../../x.md"), ("x.md".to_string(), false));
        assert_eq!(normalize("a/./b/../../../c"), "c");
    }

    /// Backlinks recomputed from scratch, to check the incremental ones against.
    fn naive_incoming(g: &LinkGraph) -> BTreeMap<VaultPath, BTreeSet<VaultPath>> {
        let mut incoming: BTreeMap<VaultPath, BTreeSet<VaultPath>> = BTreeMap::new();
        for (source, links) in &g.outgoing {
            for link in links {
                if let Some(target) = g.resolve(&link.target) {
                    incoming.entry(target.clone()).or_default().insert(source.clone());
                }
            }
        }
        incoming
    }

    #[test]
    fn incremental_backlinks_match_a_full_rebuild() {
        let p = |s: &str| VaultPath::new(s).unwrap();
        let mut g = LinkGraph::new();
        // Shadowing by name: `b` first resolves to `deep/x/b.md`, then to the shorter `x/b.md`.
        g.index_note(&p("a.md"), "[[b]] [[c]] [[x/b]] #t");
        g.index_note(&p("deep/x/b.md"), "[[a]]");
        assert_eq!(naive_incoming(&g), g.incoming);
        assert_eq!(g.backlinks(&p("deep/x/b.md")), vec![p("a.md")]);
        g.index_note(&p("x/b.md"), "[[c]] #t #u");
        assert_eq!(naive_incoming(&g), g.incoming);
        assert_eq!(g.backlinks(&p("x/b.md")), vec![p("a.md")]);
        assert!(g.backlinks(&p("deep/x/b.md")).is_empty());
        g.index_note(&p("c.md"), "");
        assert_eq!(naive_incoming(&g), g.incoming);
        g.remove_note(&p("x/b.md"));
        assert_eq!(naive_incoming(&g), g.incoming);
        assert_eq!(g.backlinks(&p("deep/x/b.md")), vec![p("a.md")]);
        assert_eq!(g.notes_with_tag("u"), Vec::<VaultPath>::new());
        assert!(!g.tags.contains_key("u"));
        g.index_note(&p("a.md"), "nothing");
        assert_eq!(naive_incoming(&g), g.incoming);
        assert_eq!(g.incoming.keys().collect::<Vec<_>>(), vec![&p("a.md")]);
        assert_eq!(g.notes_with_tag("t"), Vec::<VaultPath>::new());
    }

    /// Owner's bug « Opening a large vault »: indexing was quadratic (5,000 notes took minutes).
    #[test]
    fn indexing_thousands_of_notes_is_fast() {
        let n = 5_000;
        let started = std::time::Instant::now();
        let paths: Vec<VaultPath> =
            (0..n).map(|i| VaultPath::new(&format!("dir{}/Note {i}.md", i % 10)).unwrap()).collect();
        // One by one, each new note re-resolving the links that name it.
        let mut g = LinkGraph::new();
        // Then as `vault.open` does it: every note known first.
        let mut bulk = LinkGraph::with_notes(&paths);
        for (i, path) in paths.iter().enumerate() {
            let mut text = String::new();
            for j in 1..=40 {
                text.push_str(&format!("Line {j} links [[Note {}]] and tag #t{}\n", (i + j * 7) % n, j % 9));
            }
            g.index_note(path, &text);
            bulk.index_note(path, &text);
        }
        let elapsed = started.elapsed();
        assert_eq!(g.notes().count(), n);
        assert_eq!(g.incoming.len(), n);
        assert_eq!(g.incoming, bulk.incoming);
        // Both, release: ~3 s; debug builds are ~10× slower. Quadratic took minutes. Under QEMU
        // (the emulated CI job sets `QEMU_LD_PREFIX`) the same code takes over a minute: the
        // counts above still hold there, the bound is for native runs.
        let emulated = std::env::var_os("QEMU_LD_PREFIX").is_some();
        assert!(emulated || elapsed.as_secs() < 30, "indexing {n} notes took {elapsed:?}");
    }
}
