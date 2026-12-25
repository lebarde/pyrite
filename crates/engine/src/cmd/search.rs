//! Finding: in the vault, in the note, from match to match; replacing in the note; the tags; the
//! Quick Switcher.
//!
//! A search reads the notes themselves, on every core at once; there is no index of words to keep up
//! to date, and `docs/performance.md` has what it costs. The open note is searched as it is on the
//! screen, saved or not. Every search is in the pane, and F3 goes from a match to the next, through
//! the notes (`every_search_is_in_the_pane_and_f3_goes_from_match_to_match`): one place to look, one
//! language of queries ([`crate::query`]).

use crate::shows::Shows;
use pyrite_model::{Document, Pos, VaultPath};
use serde_json::{Value, json};

use crate::query::Query;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, io, params};

params! {
    pub struct Find {
        /// The text to find. Default: the selected text (on one line), else the pane's query.
        query: Option<String>,
        case_sensitive: Option<bool> = false,
    }
}

params! {
    pub struct Replace {
        /// The text to replace (default: the selected text).
        find: Option<String>,
        /// What replaces it.
        replace: String,
        /// Every match, not only the next one.
        all: Option<bool> = false,
        case_sensitive: Option<bool> = true,
    }
}

params! {
    pub struct Tags {
        /// A tag, with or without `#`.
        tag: Option<String>,
    }
}

params! {
    pub struct Switcher {
        /// Fuzzy text over note names.
        query: Option<String>,
    }
}

params! {
    /// Each note with its matching lines: block, text, highlighted byte ranges.
    pub struct Global {
        /// Words that must all appear, "exact phrases", -excluded, path:…, file:…, tag:….
        query: String,
        case_sensitive: Option<bool> = false,
        /// Notes, at most 1000.
        limit: Option<usize> = 200,
        /// Their order; default: the search pane's (`search.setSort`).
        sort: Option<crate::options::SearchSort>,
        /// Each line with the lines around it (`before`, `after`), and longer; default: the
        /// search pane's (`search.setContext`).
        context: Option<bool>,
        /// The query explained (`explain`: see `search.setExplain`); default: the pane's.
        explain: Option<bool>,
        /// Only this note (its path in the vault); default: the whole vault.
        file: Option<String>,
    }
}

params! {
    pub struct Meaning {
        /// A few words or a sentence. Default: the search pane's query.
        query: Option<String>,
        /// Notes, at most 50.
        limit: Option<usize> = 10,
    }
}

params! {
    pub struct Scope {
        /// The note the search pane looks in (its path in the vault); none: the whole vault.
        file: Option<String>,
    }
}

/// How the notes a search finds are given: their order, the context around their lines, the
/// query explained, and where it looks (one note, or the whole vault).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    /// Their order.
    pub sort: crate::options::SearchSort,
    /// Give the lines around each one found.
    pub context: bool,
    /// Say how the query was read.
    pub explain: bool,
    /// Look in this note only.
    pub file: Option<VaultPath>,
}

const MAX_SEARCH_RESULTS: usize = 1_000;

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("find.find", "Find in File", "Search › In File", find_in_file)
            .note("the search pane, on the open note only; F3 goes from one match to the next (`search.next`)")
            .shows(Shows::SearchField)
            .key("Mod+F")
            .example(r#"{"query": "Pyrite"}"#)
            .keeps_document(),
        CommandSpec::new("search.next", "Find Next", "Search › In File", find_next)
            .note("the next match of the search pane's query: in the open note after the caret, then in the next note found (or again from the top, on one note)")
            .shows(Shows::Reveal)
            .key("F3")
            .keeps_document(),
        CommandSpec::new("search.previous", "Find Previous", "Search › In File", find_previous)
            .note("the match before the caret, then in the note found before")
            .shows(Shows::Reveal)
            .key("Shift+F3")
            .keeps_document(),
        CommandSpec::new("search.setScope", "Search the Whole Vault", "Search › Vault", set_scope)
            .note("where the search pane looks: `file`, one note; none, the whole vault")
            .shows(Shows::SearchField)
            .keeps_document(),
        CommandSpec::new("find.replace", "Replace in File", "Search › In File", replace_in_file)
            .key("Mod+H")
            .example(r#"{"find": "Pyrite", "replace": "Pyrite App", "all": false}"#),
        CommandSpec::new("search.tags", "Search Tags", "Search › Tags", search_tags)
            .note("with a tag: its notes; without: every tag, and `counts`: each tag and nested-tag parent with its number of notes. The window searches a tag in the search pane (`tag:#name`)")
            .not_in_palette()
            .example(r#"{"tag": "project"}"#)
            .keeps_document(),
        CommandSpec::new("nav.quickSwitcher", "Open Quick Switcher", "Search › Quick Switcher", quick_switcher)
            .shows(Shows::QuickSwitcher)
            .key("Mod+O")
            .example(r#"{"query": "Note"}"#)
            .keeps_document(),
        CommandSpec::new("search.global", "Search in Vault", "Search › Vault", search_global)
            .note("the notes found, for agents and the search pane, which shows them (Search in All Files, `workspace.showSearch`)")
            .not_in_palette()
            .example(r#"{"query": "Pyrite"}"#)
            .keeps_document(),
        CommandSpec::new("search.meaning", "Near in Meaning", "Search › Vault", search_meaning)
            .note("the notes that speak of it, whatever their words and their language, by the model that reads the vault's notes: {\"query\", \"results\": [{\"path\", \"name\", \"near\": 0 to 1, \"begins\"}], \"waiting\"}. A window's model answers in a moment: `waiting` is true until then, ask again. A server's model gets the query")
            .not_in_palette()
            .example(r#"{"query": "how to sleep better"}"#)
            .when(no_meaning)
            .keeps_document(),
    ]
}

/// Longest question, in characters.
const MAX_QUESTION: usize = 1000;

fn no_meaning(s: &Session) -> Option<&'static str> {
    let none = || s.embedding_source().is_none().then_some("no model reads the notes (Settings › Embeddings)");
    crate::embeddings::refused(s).or_else(|| crate::vault_map::refused(s)).or_else(none)
}

/// The notes nearest in meaning: here and now, or by the window beside itself.
fn search_meaning(s: &mut Session, v: Meaning) -> CmdResult {
    use crate::embeddings::{self, search};
    let query: String = v.query.unwrap_or_else(|| s.search_query.clone()).trim().chars().take(MAX_QUESTION).collect();
    if query.trim().is_empty() {
        return Err(CmdError::Params("`query` has nothing to look for".into()));
    }
    let query = query.trim().to_string();
    let now = s.graph.version();
    if search::found(s, &query).is_none_or(|f| f.is_behind(now)) {
        s.embeddings.sought = Some(query.clone());
        if !s.vault_map.background
            && let Some(work) = embeddings::work(s)
        {
            embeddings::take(s, work.run(&|_, _| true));
            if let Some(why) = &s.embeddings.problem {
                return Err(CmdError::Failed(format!("the notes couldn't be read by the model: {why}")));
            }
        }
    }
    let near = search::found(s, &query).map_or(&[][..], |f| &f.notes);
    let one = |n: &search::Near| {
        let name = VaultPath::new(&n.path).map(|p| p.note_name().to_string()).unwrap_or_default();
        json!({"path": n.path, "name": name, "near": (f64::from(n.near) * 100.0).round() / 100.0, "begins": n.begins})
    };
    let results: Vec<Value> = near.iter().take(v.limit.unwrap_or(10).clamp(1, search::MOST)).map(one).collect();
    Ok(json!({"query": query, "results": results, "waiting": s.embeddings.is_sought()}))
}

/// Most matching lines listed per note.
const MAX_LINES_PER_NOTE: usize = 50;
/// Notes read at once by `search.global` (shared out between the cores).
const SEARCH_BATCH: usize = 1024;
/// Longest line text answered (a longer line is cut around its first hit); with context, three
/// times longer.
const MAX_SNIPPET: usize = 240;
/// How far a line of context is looked for, in lines.
const CONTEXT_REACH: usize = 3;

/// Every note of the vault (by its files), or the indexed ones without a vault.
pub(super) fn vault_notes(s: &Session) -> Vec<VaultPath> {
    // The index knows every note of the vault: Pyrite's own changes update it, outside ones
    // reach it through `vault.refresh`. Asking it costs no walk of the disk, which the Quick
    // Switcher would otherwise pay on every keystroke (20 ms on 20,000 notes, far more on a
    // network drive). Without a vault: the notes the index was told about, and the ones they
    // link from.
    // Already sorted and unique; the notes only linked from are added after (rare).
    let mut known: Vec<VaultPath> = s.graph.notes().cloned().collect();
    let linked_from: Vec<VaultPath> = s.graph.outgoing.keys().filter(|k| !s.graph.contains(k)).cloned().collect();
    if !linked_from.is_empty() {
        known.extend(linked_from);
        known.sort();
        known.dedup();
    }
    known.retain(VaultPath::is_markdown);
    known
}

/// Whether the query matches `note`, whose text is `doc`.
pub(super) fn note_matches(q: &Query, graph: &crate::graph::LinkGraph, note: &VaultPath, doc: &Document) -> bool {
    let text = doc.plain_text();
    let tags = graph.tags_of(note);
    let cand = crate::query::Candidate {
        path: note.as_str(),
        name: note.note_name(),
        text: &text,
        tags: &tags,
        properties: &doc.frontmatter,
    };
    q.matches(&cand)
}

/// A line's text for a result: at most [`MAX_SNIPPET`] bytes around its first hit, and its hits
/// shifted to match.
fn snippet(line: &str, hits: &[(usize, usize)], max: usize) -> (String, Vec<(usize, usize)>) {
    if line.len() <= max {
        return (line.to_string(), hits.to_vec());
    }
    let first = hits.first().map_or(0, |h| h.0);
    let mut from = first.saturating_sub(max / 3);
    while from > 0 && !line.is_char_boundary(from) {
        from -= 1;
    }
    let mut to = from.saturating_add(max).min(line.len());
    while to < line.len() && !line.is_char_boundary(to) {
        to += 1;
    }
    let text = line.get(from..to).unwrap_or("").to_string();
    let shifted: Vec<(usize, usize)> =
        hits.iter().filter(|(a, b)| *a >= from && *b <= to).map(|(a, b)| (a - from, b - from)).collect();
    let prefix = if from > 0 { "…" } else { "" };
    let suffix = if to < line.len() { "…" } else { "" };
    let shift = prefix.len();
    (
        format!("{prefix}{text}{suffix}"),
        shifted.into_iter().map(|(a, b): (usize, usize)| (a + shift, b + shift)).collect(),
    )
}

/// The search pane's search: every note matching the query (see [`crate::query`]), with its
/// matching lines (block index, text, highlighted ranges). The open note is searched as it is
/// in the editor, unsaved changes included.
fn search_global(s: &mut Session, v: Global) -> CmdResult {
    let pane = &s.options.search;
    let shape = Shape {
        sort: v.sort.unwrap_or(pane.sort),
        context: v.context.unwrap_or(pane.context),
        explain: v.explain.unwrap_or(pane.explain),
        file: match v.file.as_deref() {
            Some(f) => Some(VaultPath::new(f)?),
            None => None,
        },
    };
    search_shaped(s, &v.query, v.case_sensitive.unwrap_or(false), v.limit.unwrap_or(200), shape)
}

/// The notes a query finds, with their lines (see [`Global`]), by name: also what an embedded
/// search shows, which reads the session without changing it.
impl Session {
    /// How the search pane compares text: case as asked, accents as its options say.
    pub fn search_compare(&self, case_sensitive: bool) -> crate::query::Compare {
        crate::query::Compare { case_sensitive, ignore_accents: self.options.search.ignore_accents }
    }
}

/// Search the notes, their order and what is given with them being the default ones.
pub fn search(s: &Session, raw: &str, case_sensitive: bool, limit: usize) -> CmdResult {
    search_shaped(s, raw, case_sensitive, limit, Shape::default())
}

/// How a note found sorts: its date (for the orders by date), its relevance (for that order),
/// its file's name (ordered as the explorer orders names, [`io::name_order`]).
type Rank = (Option<std::time::SystemTime>, usize, String);

/// Points a name that matches is worth, against one per match in the text: the note named after
/// what is looked for comes first.
const NAME_RELEVANCE: usize = 20;

/// [`search`], in the order and with the context `shape` asks for.
pub fn search_shaped(s: &Session, raw: &str, case_sensitive: bool, limit: usize, shape: Shape) -> CmdResult {
    let q = crate::query::Query::parse_with(raw, s.search_compare(case_sensitive));
    if let Some(e) = &q.error {
        return Err(CmdError::Params(e.clone()));
    }
    if q.is_empty() {
        return Err(CmdError::Params("`query` has nothing to look for".into()));
    }
    let limit = limit.clamp(1, MAX_SEARCH_RESULTS);
    let reader = Reader {
        access: &s.access,
        graph: &s.graph,
        root: s.vault_root.as_deref(),
        open: &s.tab.doc,
        active: s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p)),
        q: &q,
        shape: &shape,
    };
    // The notes are read in batches, each shared out between the cores, in the vault's order;
    // the search stops reading at [`MAX_SEARCH_RESULTS`] notes found, then sorts them and
    // keeps the first `limit`.
    let mut results: Vec<(Rank, Value)> = Vec::new();
    let mut truncated = false;
    'batches: for batch in searched(s, &shape).chunks(SEARCH_BATCH) {
        for found in crate::parallel::map(batch, &|note| reader.examine(note)).into_iter().flatten() {
            if results.len() >= MAX_SEARCH_RESULTS {
                truncated = true;
                break 'batches;
            }
            results.push(found);
        }
    }
    results.sort_by(|a, b| by_rank(shape.sort, &a.0, &b.0));
    if results.len() > limit {
        results.truncate(limit);
        truncated = true;
    }
    let matches: usize = results.iter().map(|(_, r)| r["matches"].as_array().map_or(0, Vec::len)).sum();
    let mut answer = json!({
        "query": raw,
        "count": results.len(),
        "lines": matches,
        "truncated": truncated,
        "sort": shape.sort,
        "results": results.into_iter().map(|(_, r)| r).collect::<Vec<_>>(),
    });
    if shape.explain
        && let Some(o) = answer.as_object_mut()
    {
        o.insert("explain".into(), q.explain());
    }
    Ok(answer)
}

/// The notes a search goes through: one only, or the vault's less the excluded files; without
/// a vault, the open document alone.
fn searched(s: &Session, shape: &Shape) -> Vec<VaultPath> {
    let excluded = crate::excluded::Filter::of(s);
    let mut notes = vault_notes(s);
    notes.retain(|n| shape.file.as_ref().is_none_or(|only| n == only) && !excluded.hides(n.as_str()));
    if notes.is_empty() && s.vault_root.is_none() {
        let title = if s.tab.doc.title.is_empty() { "Untitled" } else { &s.tab.doc.title };
        notes.push(VaultPath::new(&format!("{title}.md")).unwrap_or_default());
    }
    notes
}

/// Two notes found, in the order asked for.
fn by_rank(sort: crate::options::SearchSort, a: &Rank, b: &Rank) -> std::cmp::Ordering {
    use crate::options::SearchSort;
    let by_name = |a: &Rank, b: &Rank| io::name_order(&a.2, &b.2, true);
    match sort {
        SearchSort::Relevance => b.1.cmp(&a.1).then_with(|| by_name(a, b)),
        SearchSort::NameAsc => by_name(a, b),
        SearchSort::NameDesc => by_name(b, a),
        // New to old: the newest first; a note without a date last.
        SearchSort::ModifiedNew | SearchSort::CreatedNew => b.0.cmp(&a.0).then_with(|| by_name(a, b)),
        SearchSort::ModifiedOld | SearchSort::CreatedOld => {
            (a.0.is_none(), a.0).cmp(&(b.0.is_none(), b.0)).then_with(|| by_name(a, b))
        }
    }
}

/// What reads each note of a search, on several cores at once.
struct Reader<'a> {
    access: &'a crate::FileAccess,
    graph: &'a crate::graph::LinkGraph,
    root: Option<&'a std::path::Path>,
    /// The open document, searched as it is in the editor, and its note.
    open: &'a pyrite_model::Document,
    active: Option<VaultPath>,
    q: &'a crate::query::Query,
    shape: &'a Shape,
}

impl Reader<'_> {
    /// One note: read, matched, its lines gathered. `None`: it doesn't match.
    fn examine(&self, note: &VaultPath) -> Option<(Rank, Value)> {
        use crate::options::FileSort;
        let is_active = self.active.as_ref() == Some(note) || self.root.is_none();
        let loaded;
        let doc = if is_active {
            self.open
        } else {
            (loaded, _) = io::open_path(self.access, &self.root?.join(note.as_str())).ok()?;
            &loaded
        };
        if !note_matches(self.q, self.graph, note, doc) {
            return None;
        }
        let name = note.note_name();
        let (lines, relevance) = if self.q.has_content_terms() { self.lines(name, doc) } else { (Vec::new(), 0) };
        let when = match self.shape.sort.by_file() {
            None | Some(FileSort::NameAsc | FileSort::NameDesc) => None,
            Some(order) => self.root.and_then(|r| io::sort_time(self.access, &r.join(note.as_str()), order)),
        };
        let rank = (when, relevance, note.file_name().to_string());
        Some((rank, json!({"path": note.as_str(), "name": name, "active": is_active, "matches": lines})))
    }

    /// The lines of note `name` the query finds, and how relevant they make it.
    fn lines(&self, name: &str, doc: &pyrite_model::Document) -> (Vec<Value>, usize) {
        let room = if self.shape.context { MAX_SNIPPET * 3 } else { MAX_SNIPPET };
        let mut relevance = NAME_RELEVANCE.saturating_mul(usize::from(!self.q.hits(name).is_empty()));
        let mut lines = Vec::new();
        for (i, b) in doc.blocks.iter().enumerate() {
            let hits = self.q.hits(&b.text);
            if hits.is_empty() {
                continue;
            }
            relevance = relevance.saturating_add(hits.len());
            if lines.len() >= MAX_LINES_PER_NOTE {
                break;
            }
            let (text, ranges) = snippet(&b.text, &hits, room);
            let mut line = json!({"block": i, "text": text, "ranges": ranges});
            if self.shape.context
                && let Some(o) = line.as_object_mut()
            {
                // The nearest written line on each side (blank lines between paragraphs are
                // lines too), a few lines away at most: cut, without hits.
                let written = |p: usize| {
                    let text = doc.blocks.get(p)?.text.as_str();
                    (!text.trim().is_empty()).then(|| snippet(text, &[], MAX_SNIPPET).0)
                };
                let before = (i.saturating_sub(CONTEXT_REACH)..i).rev().find_map(written);
                o.insert("before".into(), json!(before));
                o.insert("after".into(), json!((i + 1..=i + CONTEXT_REACH).find_map(written)));
            }
            lines.push(line);
        }
        (lines, relevance)
    }
}

/// Mod+F: the search pane, on the open note only (Obsidian finds in a bar over the note; here
/// every search is in the pane). The query (`query`, else the selected text on one line, else
/// the pane's) is searched there; the caret stays where it is: F3 goes to the matches
/// (`search.next`). The answer lists them in the note's order.
fn find_in_file(s: &mut Session, v: Find) -> CmdResult {
    let selected = s.selected_text();
    match v.query {
        Some(q) => s.search_query = q.chars().take(crate::options::MAX_QUERY_CHARS).collect(),
        None if !selected.trim().is_empty() && !selected.contains('\n') => {
            s.search_query = selected.chars().take(crate::options::MAX_QUERY_CHARS).collect();
        }
        None => {}
    }
    s.search_file = s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p));
    s.workspace.left_view = crate::LeftView::Search;
    s.workspace.left_sidebar = true;
    let query = s.search_query.clone();
    let compare = s.search_compare(v.case_sensitive.unwrap_or(false));
    let mut matches = Vec::new();
    if !query.is_empty() {
        'blocks: for (blk_idx, blk) in s.tab.doc.blocks.iter().enumerate() {
            let text = blk.text.as_str();
            for (off, end) in crate::query::occurrences(text, &query, compare) {
                if matches.len() >= MAX_SEARCH_RESULTS {
                    break 'blocks;
                }
                matches.push(json!({"block": blk_idx, "off": off, "len": end - off, "text": text}));
            }
        }
    }
    Ok(json!({"query": query, "file": s.search_file, "count": matches.len(), "matches": matches}))
}

fn set_scope(s: &mut Session, v: Scope) -> CmdResult {
    s.search_file = match v.file.as_deref() {
        Some(f) => Some(VaultPath::new(f)?),
        None => None,
    };
    s.workspace.left_view = crate::LeftView::Search;
    s.workspace.left_sidebar = true;
    Ok(json!({"file": s.search_file}))
}

fn find_next(s: &mut Session, _: crate::params::NoParams) -> CmdResult {
    step(s, false)
}

fn find_previous(s: &mut Session, _: crate::params::NoParams) -> CmdResult {
    step(s, true)
}

/// The places of `q`'s hits in a note, in its order: (block, start, end).
fn hits_in(doc: &Document, q: &Query) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    for (i, b) in doc.blocks.iter().enumerate() {
        for (a, e) in q.hits(&b.text) {
            if out.len() >= MAX_SEARCH_RESULTS {
                return out;
            }
            out.push((i, a, e));
        }
    }
    out
}

/// Select a hit; the answer says where.
fn select_hit(s: &mut Session, (block, a, e): (usize, usize, usize), wrapped: bool) -> CmdResult {
    s.tab.sel = Selection { anchor: Pos::new(block, a), focus: Pos::new(block, e) };
    let file = s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p));
    Ok(json!({"file": file, "block": block, "off": a, "len": e.saturating_sub(a), "wrapped": wrapped}))
}

/// F3 and Shift+F3: from the caret to the next (or previous) match of the pane's query, in the
/// open note, then in the next note of the pane's list (on one note: again from its top).
fn step(s: &mut Session, back: bool) -> CmdResult {
    let raw = s.search_query.clone();
    let q = Query::parse(&raw, false);
    if q.error.is_some() || q.is_empty() || !q.has_content_terms() {
        return Err(CmdError::Disabled("nothing to find: type a word in the search pane first".into()));
    }
    let active = s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p));
    // The pane looks in another note than the open one: that note, from its top.
    if let Some(only) = s.search_file.clone()
        && active.as_ref() != Some(&only)
    {
        s.run("file.open", &json!({"path": only.as_str()}))?;
        return edge_hit(s, &q, back, false);
    }
    let hits = hits_in(&s.tab.doc, &q);
    let (start, end) = s.tab.sel.ordered();
    let found = if back {
        hits.iter().rev().find(|h| Pos::new(h.0, h.1) < start)
    } else {
        hits.iter().find(|h| Pos::new(h.0, h.1) >= end && Pos::new(h.0, h.2) != end)
    };
    if let Some(h) = found.copied() {
        return select_hit(s, h, false);
    }
    // Past the last match of the note: the next note found, in the pane's order.
    if s.search_file.is_none() && s.vault_root.is_some() {
        let shape = Shape { sort: s.options.search.sort, ..Shape::default() };
        let found = search_shaped(s, &raw, false, MAX_SEARCH_RESULTS, shape)?;
        let notes: Vec<String> = found
            .get("results")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|r| r.get("matches").and_then(Value::as_array).is_some_and(|m| !m.is_empty()))
            .filter_map(|r| r.get("path").and_then(Value::as_str).map(String::from))
            .collect();
        let here = active.as_ref().and_then(|a| notes.iter().position(|n| n == a.as_str()));
        let n = notes.len();
        let next = match (here, back) {
            (_, _) if n == 0 => None,
            (Some(i), false) => Some((i + 1) % n),
            (Some(i), true) => Some((i + n - 1) % n),
            (None, false) => Some(0),
            (None, true) => Some(n - 1),
        };
        if let Some(path) =
            next.and_then(|i| notes.get(i)).filter(|p| Some(p.as_str()) != active.as_ref().map(VaultPath::as_str))
        {
            s.run("file.open", &json!({"path": path}))?;
            return edge_hit(s, &q, back, false);
        }
    }
    // Again from the top (or the bottom) of this note.
    edge_hit(s, &q, back, true)
}

/// The first match of the open note (the last, going back).
fn edge_hit(s: &mut Session, q: &Query, back: bool, wrapped: bool) -> CmdResult {
    let hits = hits_in(&s.tab.doc, q);
    let edge = if back { hits.last() } else { hits.first() };
    match edge.copied() {
        Some(h) => select_hit(s, h, wrapped),
        None => Err(CmdError::Failed("no match in this note".into())),
    }
}

fn replace_in_file(s: &mut Session, v: Replace) -> CmdResult {
    let find_str = match v.find.as_deref() {
        Some(f) if !f.is_empty() => f.to_string(),
        _ => {
            let sel = s.selected_text();
            if sel.is_empty() {
                return Err(CmdError::Params("`find` is required or select text first".into()));
            }
            sel
        }
    };
    // Required: a missing `replace` must not silently delete the text found.
    let replace_str = v.replace.as_str();
    // A block is one line: a line break in the replacement would corrupt the document.
    if replace_str.contains(['\n', '\r']) {
        return Err(CmdError::Params("`replace` is one line (no line break)".into()));
    }
    let replace_all = v.all.unwrap_or(false);
    let case_sensitive = v.case_sensitive.unwrap_or(true);

    if !case_sensitive {
        return Err(CmdError::Params("case-insensitive replacement is not supported yet".into()));
    }

    let mut count = 0usize;
    let n_blocks = s.tab.doc.blocks.len();
    for blk_idx in 0..n_blocks {
        let current_text = s.tab.doc.block(blk_idx).map_or("", |b| b.text.as_str()).to_string();
        if current_text.contains(&find_str) {
            let new_text = if replace_all {
                let occurrences = current_text.matches(&find_str).count();
                count = count.saturating_add(occurrences);
                current_text.replace(&find_str, replace_str)
            } else if count == 0 {
                count = 1;
                current_text.replacen(&find_str, replace_str, 1)
            } else {
                current_text
            };

            let pos = Pos::new(blk_idx, 0);
            let _ = s.tab.doc.update_blocks(pos, pos, |b| {
                b.text = new_text.clone();
            });

            if !replace_all && count > 0 {
                break;
            }
        }
    }

    if count > 0 {
        s.tab.dirty = true;
    }
    Ok(json!({"replaced": count}))
}

fn search_tags(s: &mut Session, v: Tags) -> CmdResult {
    let tag = v.tag.as_deref().map(|t| t.strip_prefix('#').unwrap_or(t).trim());
    match tag {
        Some(t) if !t.is_empty() => {
            let notes = s.graph.notes_with_tag(t);
            let paths: Vec<String> = notes.iter().map(|p| p.as_str().to_string()).collect();
            Ok(json!({"tag": t, "count": paths.len(), "notes": paths}))
        }
        _ => {
            // Every tag with its number of notes; nested tags (`a/b`) count toward their parents.
            // Each tag and parent with the tags it gathers; only a parent of several needs their
            // notes merged (the panel opened in 45 ms on 20,000 notes, merging every tag's).
            let mut gathers: std::collections::BTreeMap<String, Vec<&std::collections::BTreeSet<VaultPath>>> =
                std::collections::BTreeMap::new();
            for (tag, notes) in &s.graph.tags {
                let mut prefix = String::new();
                for part in tag.split('/') {
                    if !prefix.is_empty() {
                        prefix.push('/');
                    }
                    prefix.push_str(part);
                    gathers.entry(prefix.clone()).or_default().push(notes);
                }
            }
            let count = |sets: &[&std::collections::BTreeSet<VaultPath>]| match sets {
                [one] => one.len(),
                _ => sets.iter().flat_map(|n| n.iter()).collect::<std::collections::HashSet<&VaultPath>>().len(),
            };
            let list: Vec<Value> = gathers
                .iter()
                .map(|(t, sets)| json!({"tag": t, "count": count(sets), "nested": t.contains('/')}))
                .collect();
            let tags: Vec<String> = s.graph.tags.keys().cloned().collect();
            Ok(json!({"tags": tags, "counts": list}))
        }
    }
}

/// The files for the Quick Switcher, best fuzzy match first (the name counts more than the
/// path): the notes, the canvases and bases, the attachments (Show attachments); then the names
/// links give that no note has (unless Show existing only).
fn quick_switcher(s: &mut Session, v: Switcher) -> CmdResult {
    // Opened (no query yet): the index catches up with the vault first, so a note another
    // program added while Pyrite was in front is found, as the explorer lists it. Typing
    // doesn't walk the vault again.
    if v.query.is_none() {
        let _ = crate::disk::refresh(s);
    }
    let query = v.query.as_deref().unwrap_or("").trim().to_string();
    let mut notes = vault_notes(s);
    let attachments = s.options.switcher_attachments;
    notes.extend(
        switcher_files(s)
            .into_iter()
            .filter(|f| attachments || matches!(pyrite_model::split_extension(f.file_name()).1, "canvas" | "base")),
    );
    let fuzzy = crate::fuzzy::Query::new(&query);
    let mut found: Vec<(i32, &VaultPath)> = notes
        .iter()
        .filter_map(|n| {
            let full = n.as_str().strip_suffix(".md").unwrap_or(n.as_str());
            fuzzy.score_named(n.note_name(), full).map(|sc| (sc, n))
        })
        .collect();
    // Excluded files come last.
    let excluded = crate::excluded::Filter::of(s);
    found.sort_by(|a, b| {
        excluded
            .hides(a.1.as_str())
            .cmp(&excluded.hides(b.1.as_str()))
            .then_with(|| b.0.cmp(&a.0))
            .then_with(|| a.1.as_str().cmp(b.1.as_str()))
    });
    let filtered: Vec<String> = found.iter().map(|(_, p)| p.as_str().to_string()).collect();
    // The notes links name that don't exist yet (not a missing picture an embed names).
    let mut missing: Vec<(i32, &str)> = if s.options.switcher_existing_only || s.vault_root.is_none() {
        Vec::new()
    } else {
        switcher_missing(s)
            .iter()
            .map(String::as_str)
            .filter_map(|k| fuzzy.score_named(pyrite_model::split_folder(k).1, k).map(|sc| (sc, k)))
            .collect()
    };
    missing.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    let unresolved: Vec<&str> = missing.into_iter().map(|(_, k)| k).collect();
    Ok(json!({
        "query": query,
        "count": filtered.len(),
        "notes": filtered,
        "unresolved": unresolved,
    }))
}

/// The notes the vault's links name that don't exist yet (not a missing picture an embed
/// names): found again when the links changed.
fn switcher_missing(s: &mut Session) -> &[String] {
    let key = (s.vault_root.clone(), s.graph.version());
    if s.switcher_missing.as_ref().is_none_or(|(k, _)| *k != key) {
        let missing = s
            .graph
            .unresolved()
            .into_iter()
            .filter(|k| !crate::cmd::explorer::known_type(k))
            .map(str::to_string)
            .collect();
        s.switcher_missing = Some((key, missing));
    }
    s.switcher_missing.as_ref().map_or(&[], |(_, m)| m.as_slice())
}

/// The vault's files other than notes that the Quick Switcher may list: those of the kinds the
/// explorer shows (canvases, bases, pictures, PDFs, sound, video, the formats Pyrite opens).
/// Read again only when the vault's files changed.
fn switcher_files(s: &mut Session) -> Vec<VaultPath> {
    let Some(root) = s.vault_root.clone() else { return Vec::new() };
    if let Some((version, files)) = &s.switcher_files
        && *version == s.files_version
    {
        return files.clone();
    }
    let files: Vec<VaultPath> = io::scan_vault(&s.access, &root)
        .map(|tree| {
            tree.notes()
                .filter(|p| !p.is_markdown() && crate::cmd::explorer::known_type(p.file_name()))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    s.switcher_files = Some((s.files_version, files.clone()));
    files
}
