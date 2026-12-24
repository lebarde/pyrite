//! Mentions: where a note is linked from (with the lines), where its name appears without a
//! link (Obsidian's "unlinked mentions"), turning such a mention into a link, and a note's
//! outgoing links.

use pyrite_model::{BlockKind, Document, Pos, VaultPath};
use serde_json::{Value, json};

use crate::params::{FilePath, NoParams};
use crate::{CmdError, CmdResult, CommandSpec, Session, io, params};

params! {
    pub struct Mentions {
        /// Default: the open note.
        path: Option<FilePath>,
        /// Also look for the name without a link (reads the whole vault).
        unlinked: Option<bool> = true,
    }
}

params! {
    pub struct LinkMention {
        /// The note with the mention.
        path: FilePath,
        block: usize,
        /// A byte offset in the block.
        off: usize,
        /// In bytes.
        len: usize,
        /// Default: the open note.
        target: Option<FilePath>,
    }
}

params! {
    pub struct Outgoing {
        /// Default: the open note.
        path: Option<FilePath>,
    }
}

/// Most notes listed in each kind of mention.
pub const MAX_MENTION_NOTES: usize = 500;
/// Most lines listed per note.
const MAX_LINES: usize = 20;
/// Names shorter than this are not looked for as mentions (too many false hits).
const MIN_NAME: usize = 2;
/// Notes read at once when looking for unlinked mentions (shared out between the cores).
const MENTION_BATCH: usize = 1024;

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("link.mentions", "Show Mentions", "Links › Navigation", mentions)
            .note("answers {\"linked\": [{\"path\", \"lines\": [{\"block\", \"text\", \"links\": [[start, end]]}]}, then the canvases pointing to it: {\"path\", \"canvas\": true, \"cards\": [id]}], \"unlinked\": [{\"path\", \"lines\": [{\"block\", \"off\", \"len\", \"text\"}]}]}")
            .example(r#"{"path": "My Note.md"}"#)
            .keeps_document(),
        CommandSpec::new("canvas.backlinks", "Backlinks from Canvases", "Links › Navigation", canvas_backlinks)
            .note("the canvases whose note cards show the note, or whose text cards link to it, each with those cards' ids; the backlinks panel lists them after the notes")
            .example(r#"{"path": "My Note.md"}"#)
            .when(|s| if s.vault_root.is_some() { None } else { Some("no vault is open") })
            .keeps_document(),
        CommandSpec::new("link.linkMention", "Link Mention", "Links › Creation", link_mention)
            .not_in_palette()
            .note("the mention becomes [[Target]], or [[Target|mention]] when written differently")
            .example(r#"{"path": "Other.md", "block": 3, "off": 10, "len": 7, "target": "My Note.md"}"#)
            .when(|s| if s.vault_root.is_none() { Some("no vault is open") } else { None }),
        CommandSpec::new("link.outgoing", "Show Outgoing Links", "Links › Navigation", outgoing)
            .note("answers {\"links\": [{\"target\", \"resolved\": path | null}], \"mentions\": [{\"path\", \"block\", \"off\", \"len\"}]}: the mentions are other notes named in its text without a link")
            .example(r#"{"path": "My Note.md"}"#)
            .keeps_document(),
        CommandSpec::new("workspace.showOutgoing", "Show Outgoing Links", "View › Sidebars", show_outgoing).keeps_document(),
    ]
}

fn show_outgoing(s: &mut Session, _: NoParams) -> CmdResult {
    s.workspace.right_view = crate::RightView::Outgoing;
    s.workspace.right_sidebar = true;
    Ok(json!({"workspace": s.workspace}))
}

fn note_param(s: &Session, given: Option<&str>, key: &str) -> Result<VaultPath, CmdError> {
    match given {
        Some(p) => Ok(VaultPath::new(p)?),
        None => s
            .tab
            .path
            .clone()
            .and_then(|p| crate::vault::note_path(s, &p))
            .ok_or_else(|| CmdError::Params(format!("`{key}` is required when no vault note is open"))),
    }
}

/// A note's document: the open one as edited, else read from its file.
fn load(s: &Session, note: &VaultPath) -> Option<Document> {
    let active = s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p));
    if active.as_ref() == Some(note) {
        return Some(s.tab.doc.clone());
    }
    let root = s.vault_root.as_ref()?;
    io::open_path(&s.access, &root.join(note.as_str())).ok().map(|(d, _)| d)
}

/// The names a note goes by: its name and its `aliases`.
fn names_of(s: &Session, note: &VaultPath) -> Vec<String> {
    let mut names = vec![note.note_name().to_string()];
    if let Some(doc) = load(s, note) {
        for key in ["aliases", "alias"] {
            if let Some(v) = doc.frontmatter.get(key) {
                names.extend(v.items());
            }
        }
    }
    names.retain(|n| n.chars().count() >= MIN_NAME);
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    names.dedup();
    names
}

/// The byte ranges of `line` taken by links and inline code (mentions there don't count).
fn taken(line: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut rest = 0usize;
    while let Some(i) = line.get(rest..).and_then(|r| r.find("[[")) {
        let start = rest.saturating_add(i);
        let end = line
            .get(start..)
            .and_then(|r| r.find("]]"))
            .map_or(line.len(), |e| start.saturating_add(e).saturating_add(2));
        out.push((start, end));
        rest = end;
    }
    for l in pyrite_formats::markdown_link_spans(line) {
        let start = line.get(..l.range.start).and_then(|h| h.rfind('[')).unwrap_or(l.range.start);
        out.push((start, l.range.end.saturating_add(1)));
    }
    let mut code = None;
    for (i, c) in line.char_indices() {
        if c == '`' {
            match code.take() {
                Some(a) => out.push((a, i.saturating_add(1))),
                None => code = Some(i),
            }
        }
    }
    out
}

/// Where `name` appears in `line` as a whole word, case ignored, outside links and code.
fn find_name(line: &str, name: &str, taken: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let lower = name.to_lowercase();
    let len = name.len();
    let mut out = Vec::new();
    for (i, _) in line.char_indices() {
        let end = i.saturating_add(len);
        let Some(cand) = line.get(i..end) else { continue };
        if cand.to_lowercase() != lower {
            continue;
        }
        let before = line.get(..i).and_then(|h| h.chars().next_back());
        let after = line.get(end..).and_then(|t| t.chars().next());
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        if word(before) || word(after) || taken.iter().any(|(a, b)| i < *b && end > *a) {
            continue;
        }
        if out.last().is_some_and(|(_, e)| i < *e) {
            continue;
        }
        out.push((i, end));
    }
    out
}

/// The mentions of any of `names` in a document: (block, off, len, line).
fn mentions_in(doc: &Document, names: &[String]) -> Vec<(usize, usize, usize, String)> {
    let mut out = Vec::new();
    for (bi, b) in doc.blocks.iter().enumerate() {
        if matches!(b.kind, BlockKind::CodeBlock) || out.len() >= MAX_LINES {
            continue;
        }
        let taken = taken(&b.text);
        let mut hits: Vec<(usize, usize)> = Vec::new();
        for n in names {
            for h in find_name(&b.text, n, &taken) {
                if !hits.iter().any(|(a, e)| h.0 < *e && h.1 > *a) {
                    hits.push(h);
                }
            }
        }
        hits.sort_unstable();
        for (a, e) in hits {
            out.push((bi, a, e.saturating_sub(a), b.text.clone()));
        }
    }
    out
}

/// The links of a block that resolve to `target`: their byte ranges, in order (a wikilink's
/// inside its brackets, a Markdown link's whole).
fn links_to(s: &Session, source: &VaultPath, text: &str, target: &VaultPath) -> Vec<(usize, usize)> {
    let wiki = pyrite_formats::wikilink_spans(text)
        .into_iter()
        .filter(|(_, l)| s.graph.resolve(&l.target) == Some(target))
        .map(|(r, _)| (r.start, r.end));
    let markdown = pyrite_formats::markdown_link_spans(text)
        .into_iter()
        .filter(|l| s.graph.resolve(&s.graph.markdown_target(source, &l.path).0) == Some(target))
        .map(|l| (l.range.start, l.range.end));
    let mut out: Vec<_> = wiki.chain(markdown).collect();
    out.sort_unstable();
    out
}

fn canvas_backlinks(s: &mut Session, v: Outgoing) -> CmdResult {
    let target = note_param(s, v.path.as_deref(), "path")?;
    let boards = crate::canvas::links::linking(s, &target)?;
    let boards: Vec<_> = boards.iter().map(|(p, cards)| json!({"path": p.as_str(), "cards": cards})).collect();
    Ok(json!({"target": target.as_str(), "canvases": boards}))
}

fn mentions(s: &mut Session, v: Mentions) -> CmdResult {
    let target = note_param(s, v.path.as_deref(), "path")?;
    let mut linked = Vec::new();
    for source in s.graph.backlinks(&target).into_iter().take(MAX_MENTION_NOTES) {
        let Some(doc) = load(s, &source) else { continue };
        let lines: Vec<Value> = doc
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                let links = links_to(s, &source, &b.text, &target);
                (!links.is_empty()).then(|| json!({"block": i, "text": b.text, "links": links}))
            })
            .take(MAX_LINES)
            .collect();
        linked.push(json!({"path": source.as_str(), "lines": lines}));
    }
    // The canvases whose cards show the note or link to it (Obsidian 1.12), after the notes.
    let room = MAX_MENTION_NOTES.saturating_sub(linked.len());
    for (board, cards) in crate::canvas::links::linking(s, &target).unwrap_or_default().into_iter().take(room) {
        linked.push(json!({"path": board.as_str(), "canvas": true, "cards": cards, "lines": []}));
    }
    let mut unlinked = Vec::new();
    let mut truncated = false;
    if v.unlinked.unwrap_or(true) {
        let names = names_of(s, &target);
        let linking: std::collections::BTreeSet<VaultPath> = s.graph.backlinks(&target).into_iter().collect();
        let excluded = crate::excluded::Filter::of(s);
        let notes: Vec<&VaultPath> =
            s.graph.notes().filter(|n| **n != target && !linking.contains(*n) && !excluded.hides(n.as_str())).collect();
        // Every other note is read: in batches shared out between the cores, kept in the
        // vault's order (the first notes found are the same as one by one), stopping once
        // there are enough.
        let active = s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p));
        let (access, root, tab_doc) = (&s.access, s.vault_root.as_ref(), &s.tab.doc);
        let examine = |note: &&VaultPath| -> Option<Value> {
            let read;
            let doc = if active.as_ref() == Some(*note) {
                tab_doc
            } else {
                read = io::open_path(access, &root?.join(note.as_str())).ok()?.0;
                &read
            };
            let found = mentions_in(doc, &names);
            if found.is_empty() {
                return None;
            }
            let lines: Vec<Value> = found
                .into_iter()
                .map(|(block, off, len, text)| json!({"block": block, "off": off, "len": len, "text": text}))
                .collect();
            Some(json!({"path": note.as_str(), "lines": lines}))
        };
        'batches: for batch in notes.chunks(MENTION_BATCH) {
            for found in crate::parallel::map(batch, &examine).into_iter().flatten() {
                if unlinked.len() >= MAX_MENTION_NOTES {
                    truncated = true;
                    break 'batches;
                }
                unlinked.push(found);
            }
        }
    }
    Ok(json!({"target": target.as_str(), "linked": linked, "unlinked": unlinked, "truncated": truncated}))
}

/// The link text for a mention: `[[Name]]` when written like the name, else
/// `[[Name|mention]]` (the shortest target that resolves, else the path).
fn link_text(s: &Session, target: &VaultPath, source: &VaultPath, mention: &str) -> String {
    let t = crate::cmd::links::link_text_from(s, target, Some(source));
    crate::cmd::links::written_link(s, &if mention == t { t.clone() } else { format!("{t}|{mention}") })
}

fn link_mention(s: &mut Session, v: LinkMention) -> CmdResult {
    let note = VaultPath::new(&v.path)?;
    let target = note_param(s, v.target.as_deref(), "target")?;
    let (block, off, len) = (v.block, v.off, v.len);
    let active = s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p)).as_ref() == Some(&note);
    let mut doc = load(s, &note).ok_or_else(|| CmdError::Failed(format!("cannot read {}", note.as_str())))?;
    let (a, b) = (Pos { block, off }, Pos { block, off: off.saturating_add(len) });
    doc.check(a)?;
    doc.check(b)?;
    let mention = doc.text_range(a, b)?;
    if mention.is_empty() || mention.contains('\n') {
        return Err(CmdError::Params("`off` and `len` must cover the mention on one line".into()));
    }
    let link = link_text(s, &target, &note, &mention);
    if active {
        // Through the editor's commands: one undo step.
        s.run("select.set", &json!({"anchor": {"block": block, "off": off}, "focus": {"block": block, "off": b.off}}))?;
        s.run("text.insert", &json!({"text": link}))?;
        return Ok(json!({"path": note.as_str(), "link": link}));
    }
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Failed("no vault is open".into()))?;
    let file = root.join(note.as_str());
    doc.delete_range(a, b)?;
    doc.insert_text(a, &link)?;
    let (_, written) = io::save_path(&s.access, &file, &doc)?;
    if let Ok(text) = pyrite_formats::write(pyrite_formats::Format::Markdown, &doc) {
        s.graph.index_note(&note, &String::from_utf8_lossy(&text));
    }
    crate::disk::indexed(s, &note, &written);
    crate::relink::reload(s, &written);
    s.files_version = s.files_version.wrapping_add(1);
    Ok(json!({"path": note.as_str(), "link": link}))
}

fn outgoing(s: &mut Session, v: Outgoing) -> CmdResult {
    let source = note_param(s, v.path.as_deref(), "path")?;
    let links: Vec<Value> = s
        .graph
        .outgoing
        .get(&source)
        .into_iter()
        .flatten()
        .map(|l| json!({"target": l.target, "resolved": s.graph.resolve(&l.target).map(VaultPath::as_str)}))
        .collect();
    let mut mentions = Vec::new();
    if let Some(doc) = load(s, &source) {
        let linked: std::collections::BTreeSet<&VaultPath> =
            s.graph.outgoing.get(&source).into_iter().flatten().filter_map(|l| s.graph.resolve(&l.target)).collect();
        let excluded = crate::excluded::Filter::of(s);
        for note in s.graph.notes() {
            if *note == source
                || linked.contains(note)
                || excluded.hides(note.as_str())
                || mentions.len() >= MAX_MENTION_NOTES
            {
                continue;
            }
            let name = note.note_name();
            if name.chars().count() < MIN_NAME {
                continue;
            }
            if let Some((block, off, len, _)) = mentions_in(&doc, &[name.to_string()]).into_iter().next() {
                mentions.push(json!({"path": note.as_str(), "block": block, "off": off, "len": len}));
            }
        }
    }
    Ok(json!({"source": source.as_str(), "links": links, "mentions": mentions}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_found_as_words_outside_links_and_code() {
        let line = "My note, [[My Note]], `my note` and mynote; MY NOTE! [x](My%20Note.md)";
        let t = taken(line);
        let hits = find_name(line, "My Note", &t);
        let words: Vec<&str> = hits.iter().map(|(a, b)| &line[*a..*b]).collect();
        assert_eq!(words, vec!["My note", "MY NOTE"]);
        assert!(find_name("İİİ", "i̇", &[]).len() <= 3);
        let _ = find_name("é", "éé", &[]);
        let _ = taken("[[ unclosed ` [a](");
    }
}
