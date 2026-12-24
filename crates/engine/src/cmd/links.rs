//! Links: written, offered while one is typed, followed, listed.
//!
//! Each question about a link is asked of whoever knows. What is a link at the caret: the renderer
//! (`link_at`), so what looks like one is what a click follows. Which note a target names:
//! [`crate::graph`]. How a new one is written: the settings (`link_text`), whichever command
//! writes it (`the_new_link_format_names_the_note_as_chosen`).
//!
//! Following a link to a note that isn't there makes it, as in Obsidian
//! (`following_an_unresolved_link_creates_the_note`). An address on the web is only answered: the
//! engine starts no program, whoever called opens it.

use crate::shows::Shows;
use pyrite_formats::format_wikilink;
use pyrite_model::{Pos, VaultPath, WikiLink};
use serde_json::{Value, json};

use crate::options::LinkFormat;
use crate::params::FilePath;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

params! {
    pub struct InsertLink {
        /// The note to link to (default: the selected text; none: `[[]]` to type it).
        target: Option<String>,
        /// A heading of it (`#Heading`).
        heading: Option<String>,
        /// The text shown instead (`|alias`).
        alias: Option<String>,
    }
}

params! {
    pub struct MarkdownLink {
        /// The address (none: the caret goes between the parentheses).
        url: Option<String>,
        /// The text shown (default: the selected text, else "link").
        text: Option<String>,
    }
}

params! {
    pub struct Embed {
        /// What to embed (default: the selected text).
        target: Option<String>,
        /// A heading of it.
        heading: Option<String>,
    }
}

params! {
    pub struct NotePath {
        /// A note of the vault (default: the open note).
        path: Option<FilePath>,
    }
}

params! {
    pub struct Follow {
        /// The link to follow (default: the link at `at`).
        target: Option<String>,
        /// A place in the note (default: the caret).
        at: Option<Pos>,
        /// Open it in a new tab.
        new_tab: Option<bool>,
    }
}

params! {
    /// The note opens in a new pane on the right; a note open already shows where it is.
    pub struct Split {
        /// The link to follow (default: the link at `at`).
        target: Option<String>,
        /// A place in the note (default: the caret).
        at: Option<Pos>,
    }
}

params! {
    /// Notes ranked: name starts with the query, then a word of it, then contains it, then
    /// the path does; `note#…`: its headings; `note|…`: its aliases.
    pub struct Suggest {
        /// Default: what follows an open `[[` before the caret.
        query: Option<String>,
        /// At most 200.
        limit: Option<usize> = 20,
    }
}

params! {
    /// Replaces what follows the open `[[` before the caret; closes it with `]]`.
    pub struct Complete {
        /// The link's target, one line.
        target: String,
        /// With a target ending in `#^`: the line of that note to give an id to.
        block: Option<usize>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("link.insertWikilink", "Insert Wikilink", "Links › Creation", insert_wikilink)
            .key("Mod+K")
            .example(r#"{"target": "My Note"}"#),
        CommandSpec::new("link.insertMarkdownLink", "Insert Markdown Link", "Links › Creation", insert_markdown_link)
            .example(r#"{"url": "https://example.com", "text": "Example"}"#),
        CommandSpec::new("link.insertEmbed", "Insert Embed", "Links › Creation", insert_embed)
            .example(r#"{"target": "My Note"}"#),
        CommandSpec::new("link.showBacklinks", "Show Backlinks", "Links › Navigation", show_backlinks)
            .example(r#"{"path": "My Note.md"}"#)
            .keeps_document(),
        CommandSpec::new("link.followLink", "Follow Link", "Links › Navigation", follow_link)
            .shows(Shows::Reveal)
            .key("Mod+Enter")
            .example(r#"{"target": "My Note"}"#)
            .keeps_document(),
        CommandSpec::new("link.openInSplit", "Open Link in Split", "Links › Navigation", open_in_split)
            .key("Mod+Alt+Enter")
            .example(r#"{"target": "My Note"}"#)
            .keeps_document(),
        CommandSpec::new("link.suggest", "Suggest Links", "Links › Creation", suggest)
            .example(r#"{"query": "note"}"#)
            .keeps_document(),
        CommandSpec::new("link.completeWikilink", "Complete Link", "Links › Creation", complete_wikilink)
            .not_in_palette()
            .example(r#"{"target": "My Note"}"#)
            .when(|s| if typing_link(s).is_some() { None } else { Some("no link is being typed at the caret") }),
    ]
}

/// Most suggestions answered at once.
pub const MAX_SUGGESTIONS: usize = 200;

/// The link being typed: an open `[[` before the caret in its line, with no `]]` or `[`
/// since. Its query starts at `start` (just after the `[[`) and ends at the caret; it may hold
/// a `#heading` and an `|alias` part.
pub fn typing_link(s: &Session) -> Option<(Pos, String)> {
    if !s.tab.sel.is_collapsed() {
        return None;
    }
    let at = s.tab.sel.focus;
    let text = s.tab.doc.block(at.block)?.text.get(..at.off)?;
    let open = text.rfind("[[")?.saturating_add(2);
    let query = text.get(open..)?;
    if query.contains("]]") || query.contains('[') || query.matches('|').count() > 1 {
        return None;
    }
    Some((Pos::new(at.block, open), query.to_string()))
}

/// How well a note matches (lower is better), or `None`.
fn rank(note: &VaultPath, q: &str) -> Option<u8> {
    if q.is_empty() {
        return Some(3);
    }
    let name = note.note_name().to_lowercase();
    if name.starts_with(q) {
        Some(0)
    } else if name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(q)) {
        Some(1)
    } else if name.contains(q) {
        Some(2)
    } else if note.as_str().to_lowercase().contains(q) {
        Some(3)
    } else {
        None
    }
}

/// The text a link to `note`, written in the open note, names it with.
pub fn link_text(s: &Session, note: &VaultPath) -> String {
    let source = s.tab.path.as_deref().and_then(|p| crate::vault::note_path(s, p));
    link_text_from(s, note, source.as_ref())
}

/// The text a link to `note`, written in `source`, names it with: as the New link format
/// setting says, without `.md`.
pub(crate) fn link_text_from(s: &Session, note: &VaultPath, source: Option<&VaultPath>) -> String {
    let path = note.as_str().strip_suffix(".md").unwrap_or(note.as_str());
    match s.options.new_link_format {
        LinkFormat::Shortest if s.graph.resolve(note.note_name()) == Some(note) => note.note_name().to_string(),
        LinkFormat::Shortest | LinkFormat::Absolute => path.to_string(),
        LinkFormat::Relative => {
            let dir = source.and_then(VaultPath::parent).map(|f| f.as_str().to_string()).unwrap_or_default();
            let relative = crate::relink::relative(&dir, path);
            // Only `./` and `../` are read from the note's folder ([`LinkGraph::wiki_target`]).
            if dir.is_empty() || relative.starts_with("../") { relative } else { format!("./{relative}") }
        }
    }
}

/// A link to `target` (`Note`, `Note#anchor`, `Note|shown`) as the settings write new links.
pub(crate) fn written_link(s: &Session, target: &str) -> String {
    if s.options.use_wikilinks {
        return format!("[[{target}]]");
    }
    let (place, alias) = target.split_once('|').map_or((target, None), |(p, a)| (p, Some(a)));
    let (note, anchor) = place.split_once('#').map_or((place, None), |(n, a)| (n, Some(a)));
    let name = note.rsplit('/').next().unwrap_or(note);
    let shown = alias.unwrap_or(if name.is_empty() { anchor.unwrap_or("") } else { name }).replace(['[', ']'], "");
    let path = if note.is_empty() { String::new() } else { pyrite_formats::percent_encode_path(&format!("{note}.md")) };
    let anchor = anchor.map_or(String::new(), |a| format!("#{}", pyrite_formats::percent_encode_path(a)));
    format!("[{shown}]({path}{anchor})")
}

fn suggest(s: &mut Session, v: Suggest) -> CmdResult {
    let typing = typing_link(s);
    let query = match (v.query.as_deref(), &typing) {
        (Some(q), _) => q.to_string(),
        (None, Some((_, q))) => q.clone(),
        (None, None) => return Ok(json!({"typing": false, "notes": []})),
    };
    let limit = v.limit.unwrap_or(20).min(MAX_SUGGESTIONS);
    let start = typing.as_ref().map(|(p, _)| *p);
    // `##words`: the headings of the whole vault.
    if let Some(words) = query.strip_prefix("##") {
        let items = crate::cmd::anchors::vault_heading_items(s, words, limit);
        return Ok(
            json!({"typing": typing.is_some(), "query": query, "start": start, "mode": "heading", "notes": items}),
        );
    }
    // `target|alias`: the target's aliases; `target#heading`: its headings.
    if let Some((target, alias)) = query.split_once('|') {
        let target = target.split('#').next().unwrap_or("");
        let items = suggest_aliases(s, target, alias, limit);
        return Ok(
            json!({"typing": typing.is_some(), "query": query, "start": start, "mode": "alias", "notes": items}),
        );
    }
    if let Some((target, words)) = query.split_once("#^") {
        let items = crate::cmd::anchors::block_items(s, target, words, limit);
        return Ok(
            json!({"typing": typing.is_some(), "query": query, "start": start, "mode": "block", "notes": items}),
        );
    }
    if let Some((target, heading)) = query.split_once('#') {
        let items = suggest_headings(s, target, heading, limit);
        return Ok(
            json!({"typing": typing.is_some(), "query": query, "start": start, "mode": "heading", "notes": items}),
        );
    }
    let q = query.trim().to_lowercase();
    let mut found: Vec<(u8, &VaultPath)> = s.graph.notes().filter_map(|n| rank(n, &q).map(|r| (r, n))).collect();
    // Excluded files come last.
    let excluded = crate::excluded::Filter::of(s);
    found.sort_by(|a, b| {
        excluded
            .hides(a.1.as_str())
            .cmp(&excluded.hides(b.1.as_str()))
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| a.1.note_name().len().cmp(&b.1.note_name().len()))
            .then_with(|| a.1.as_str().to_lowercase().cmp(&b.1.as_str().to_lowercase()))
    });
    let notes: Vec<Value> = found
        .into_iter()
        .take(limit)
        .map(|(_, n)| {
            json!({
                "path": n.as_str(),
                "name": n.note_name(),
                "folder": n.parent().map(|f| f.as_str().to_string()).unwrap_or_default(),
                "link": link_text(s, n),
            })
        })
        .collect();
    Ok(json!({"typing": typing.is_some(), "query": query, "start": start, "mode": "note", "notes": notes}))
}

/// The document a link target names: the open note for `""` or its own name, else the note
/// read from the vault.
pub(crate) fn linked_doc(s: &Session, target: &str) -> Option<(pyrite_model::Document, String)> {
    let active = s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p));
    if target.trim().is_empty() {
        return Some((s.tab.doc.clone(), String::new()));
    }
    let named = active.as_ref().map_or_else(|| target.to_string(), |a| s.graph.wiki_target(a, target));
    let note = s.graph.resolve(&named)?.clone();
    if active.as_ref() == Some(&note) {
        return Some((s.tab.doc.clone(), link_text(s, &note)));
    }
    let root = s.vault_root.as_ref()?;
    let (doc, _) = crate::io::open_path(&s.access, &root.join(note.as_str())).ok()?;
    Some((doc, link_text(s, &note)))
}

/// The headings of the note `target` matching `q` (fuzzy), in the note's order.
fn suggest_headings(s: &Session, target: &str, q: &str, limit: usize) -> Vec<Value> {
    let Some((doc, link)) = linked_doc(s, target) else { return Vec::new() };
    crate::cmd::document::headings(&doc)
        .into_iter()
        .filter(|(_, text, _)| crate::fuzzy::score(q, text).is_some())
        .take(limit)
        .map(|(level, text, _)| {
            json!({"name": text, "folder": "#".repeat(usize::from(level)), "link": format!("{link}#{text}"), "level": level})
        })
        .collect()
}

/// A note's aliases: its `aliases` (or `alias`) property, a list.
pub fn aliases(doc: &pyrite_model::Document) -> Vec<String> {
    let raw = doc.frontmatter.get("aliases").or_else(|| doc.frontmatter.get("alias"));
    raw.map(pyrite_model::PropValue::items).unwrap_or_default()
}

/// The aliases of the note `target` matching `q`, then the note's name itself.
fn suggest_aliases(s: &Session, target: &str, q: &str, limit: usize) -> Vec<Value> {
    let Some((doc, link)) = linked_doc(s, target) else { return Vec::new() };
    let base = target.trim();
    let head = if base.is_empty() { link } else { base.to_string() };
    aliases(&doc)
        .into_iter()
        .filter(|a| crate::fuzzy::score(q, a).is_some())
        .take(limit)
        .map(|a| json!({"name": a, "folder": "alias", "link": format!("{head}|{a}")}))
        .collect()
}

/// Accept a suggestion: the query becomes `target]]` (a `]]` already after the caret is
/// reused), and the caret goes after it.
fn complete_wikilink(s: &mut Session, v: Complete) -> CmdResult {
    if v.target.contains(['\n', '\r']) || v.target.contains("]]") {
        return Err(CmdError::Params("`target` is one line without `]]`".into()));
    }
    let target = match (v.block, v.target.strip_suffix("#^")) {
        (Some(line), Some(note)) => format!("{note}#^{}", crate::cmd::anchors::write_block_id(s, note, line)?),
        _ => v.target.clone(),
    };
    let (start, _) = typing_link(s).ok_or_else(|| CmdError::Params("no link is being typed at the caret".into()))?;
    let at = s.tab.sel.focus;
    let after = s.tab.doc.block(at.block).and_then(|b| b.text.get(at.off..)).unwrap_or("");
    let end = if after.starts_with("]]") { Pos::new(at.block, at.off.saturating_add(2)) } else { at };
    let open = Pos { off: start.off.saturating_sub(2), ..start };
    s.tab.doc.delete_range(open, end)?;
    let caret = s.tab.doc.insert_text(open, &written_link(s, &target))?;
    s.tab.sel = crate::Selection::caret(caret);
    Ok(json!({"caret": caret}))
}

/// Follow a link into a new pane on the right (Obsidian's "Open link in new pane").
fn open_in_split(s: &mut Session, v: Split) -> CmdResult {
    let (target, external) = link_target(s, v.target, v.at)?;
    let in_note = target.split(['#', '^']).next().is_none_or(|n| n.trim().is_empty());
    if external {
        return Ok(json!({"external": target}));
    }
    if in_note {
        return follow_link(s, Follow { target: Some(target), at: None, new_tab: None });
    }
    s.run("workspace.splitVertical", &json!({}))?;
    let pane_tab = s.tab_id();
    let followed = s.run("link.followLink", &json!({"target": target}));
    // The note was open already (it showed where it is), or it failed: the new pane goes.
    if (s.tab_id() != pane_tab || followed.is_err())
        && let Some(i) = s.tab_index(pane_tab)
    {
        let _ = s.run("workspace.closeTab", &json!({"index": i}));
    }
    let mut res = followed?;
    if let Some(obj) = res.as_object_mut() {
        obj.insert("split".to_string(), json!(s.panes().pane_count() > 1));
    }
    Ok(res)
}

fn insert_markdown_link(s: &mut Session, v: MarkdownLink) -> CmdResult {
    let url = v.url.as_deref().unwrap_or("");
    let label = match v.text.as_deref() {
        Some(t) => t.to_string(),
        None => {
            let sel = s.selected_text();
            if sel.is_empty() { "link".to_string() } else { sel }
        }
    };
    let formatted = format!("[{label}]({url})");

    let (a, b) = s.tab.sel.ordered();
    let at = s.tab.doc.delete_range(a, b)?;
    let to = s.tab.doc.insert_text(at, &formatted)?;
    // No address yet: the caret goes between the parentheses, to type it.
    let caret = if url.is_empty() { Pos { block: to.block, off: to.off.saturating_sub(1) } } else { to };
    s.tab.sel = crate::Selection::caret(caret);
    Ok(json!({"inserted": formatted}))
}

fn insert_embed(s: &mut Session, v: Embed) -> CmdResult {
    let target = match v.target.as_deref() {
        Some(t) => t.to_string(),
        None => {
            let sel = s.selected_text();
            if sel.is_empty() {
                return Err(CmdError::Params("`target` is required or select text first".into()));
            }
            sel
        }
    };

    let heading = v.heading.as_deref();
    let formatted = match heading {
        Some(h) if !h.is_empty() => format!("![[{target}#{h}]]"),
        _ => format!("![[{target}]]"),
    };

    let (a, b) = s.tab.sel.ordered();
    let at = s.tab.doc.delete_range(a, b)?;
    let to = s.tab.doc.insert_text(at, &formatted)?;
    s.tab.sel = crate::Selection::caret(to);
    Ok(json!({"inserted": formatted}))
}

fn insert_wikilink(s: &mut Session, v: InsertLink) -> CmdResult {
    let target = match v.target.as_deref() {
        Some(t) => t.to_string(),
        None => {
            let sel = s.selected_text();
            if sel.is_empty() {
                // Nothing to link yet: `[[]]` with the caret inside, where the suggestions
                // open (like Obsidian).
                let at = s.tab.doc.insert_text(s.tab.sel.focus, "[[]]")?;
                s.tab.sel = crate::Selection::caret(Pos { block: at.block, off: at.off.saturating_sub(2) });
                return Ok(json!({"inserted": "[[]]"}));
            }
            sel
        }
    };

    let heading = v.heading.as_deref().map(ToString::to_string);
    let alias = v.alias.as_deref().map(ToString::to_string);
    let link = WikiLink { target, heading, alias };
    let formatted = format_wikilink(&link);

    let (a, b) = s.tab.sel.ordered();
    let at = s.tab.doc.delete_range(a, b)?;
    let to = s.tab.doc.insert_text(at, &formatted)?;
    s.tab.sel = crate::Selection::caret(to);
    Ok(json!({"inserted": formatted}))
}

fn show_backlinks(s: &mut Session, v: NotePath) -> CmdResult {
    let target_path = match v.path.as_deref() {
        Some(p) => VaultPath::new(p)?,
        // The open note, by its path in the vault.
        None => match s.tab.path.clone().and_then(|p| crate::vault::note_path(s, &p)) {
            Some(p) => p,
            None => return Err(CmdError::Params("`path` is required when no vault note is open".into())),
        },
    };

    let list = s.graph.backlinks(&target_path);
    let paths: Vec<String> = list.iter().map(|p| p.as_str().to_string()).collect();
    let canvases = crate::canvas::links::linking(s, &target_path).unwrap_or_default();
    let canvases: Vec<&str> = canvases.iter().map(|(p, _)| p.as_str()).collect();
    Ok(json!({"target": target_path.as_str(), "backlinks": paths, "canvases": canvases}))
}

/// The link at a position of the document (any kind: wikilink, embed, Markdown link, URL),
/// as the renderer finds it: its target and whether it points outside the vault.
pub(crate) fn link_at(s: &Session, at: Pos) -> Option<(String, bool)> {
    let b = s.tab.doc.block(at.block)?;
    link_in(s, b, at.off, s.tab.path.as_deref())
}

/// The link at a place of the open note, for its menu (#35, M12: a long touch on it).
#[derive(Clone, Debug, PartialEq)]
pub struct LinkHere {
    /// Its target as written (`Note#Heading`, `https://…`), and where that is in its line.
    pub written: String,
    /// Its line.
    pub block: usize,
    /// Its bytes in it.
    pub at: std::ops::Range<usize>,
    /// It leads to the web.
    pub external: bool,
    /// Its note (or file) is in the vault: following it opens it, else creates it.
    pub exists: bool,
}

/// The link at `at` in the open note, if any (not in a code block).
pub fn link_here(s: &Session, at: Pos) -> Option<LinkHere> {
    let b = s.tab.doc.block(at.block)?;
    if b.kind == pyrite_model::BlockKind::CodeBlock {
        return None;
    }
    let found = pyrite_render::inline::parse(&b.text, b.content_start()..b.text.len());
    let link = found.links.into_iter().find(|l| l.range.start <= at.off && at.off <= l.range.end)?;
    let (target, external) = link_in(s, b, at.off, s.tab.path.as_deref())?;
    let source = b.text.get(link.range.clone()).unwrap_or("");
    // Where its target is written in it (not found as written, a Markdown link's escaped
    // target: its whole source).
    let place = match source.find(link.target.as_str()) {
        Some(i) => link.range.start + i..link.range.start + i + link.target.len(),
        None => link.range.clone(),
    };
    let written = link.target;
    let note = target.split(['#', '^']).next().unwrap_or("").trim();
    let exists = external
        || note.is_empty()
        || s.graph.resolve(note).is_some()
        || s.vault_root.as_ref().is_some_and(|root| crate::io::exists(&s.access, &root.join(note)));
    Some(LinkHere { block: at.block, at: place, written, external, exists })
}

/// The address a browser opens for a link to the web (`www.example.org`, a canvas card's
/// `example.org`): as written when it names its scheme (`https:`, `mailto:`), else on `https://`.
pub fn web_address(link: &str) -> String {
    let link = link.trim();
    let scheme = link.split_once(':').map(|(name, _)| name).filter(|name| {
        let mut chars = name.chars();
        chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    // `localhost:8080` is a host and its port, not a scheme.
    let port = link.split_once(':').is_some_and(|(_, rest)| rest.starts_with(|c: char| c.is_ascii_digit()));
    if scheme.is_some() && !port { link.to_string() } else { format!("https://{link}") }
}

/// The link at byte `off` of a line of the note at `note`, as `link_at` answers: a pane
/// other than the active one has its own note, and its Markdown links start from its folder.
pub fn link_in(
    s: &Session,
    b: &pyrite_model::Block,
    off: usize,
    note: Option<&std::path::Path>,
) -> Option<(String, bool)> {
    if b.kind == pyrite_model::BlockKind::CodeBlock {
        return None;
    }
    let found = pyrite_render::inline::parse(&b.text, b.content_start()..b.text.len());
    let link = found.links.into_iter().find(|l| l.range.start <= off && off <= l.range.end)?;
    let lower = link.target.to_ascii_lowercase();
    let external = lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("www.")
        || lower.starts_with("mailto:");
    if external || link.kind != pyrite_render::inline::Kind::Link {
        return Some((link.target, external));
    }
    // A Markdown link names a file by its path, `%20`-escaped or `<bracketed>`, from the
    // note's folder or the vault's root.
    let raw = link.target.trim().trim_start_matches('<').trim_end_matches('>');
    let (path, heading) = raw.split_once('#').map_or((raw, None), |(p, h)| (p, Some(h)));
    let path = pyrite_formats::percent_decode(path);
    let source = note.and_then(|p| crate::vault::note_path(s, p));
    let target = match source {
        Some(src) if !path.is_empty() => s.graph.markdown_target(&src, &path).0,
        _ => path,
    };
    Some((heading.map_or_else(|| target.clone(), |h| format!("{target}#{}", pyrite_formats::percent_decode(h))), false))
}

/// The link a command follows: `target`, else the link at `at` or the caret; whether it is a
/// web address.
pub(crate) fn link_target(s: &Session, target: Option<String>, at: Option<Pos>) -> Result<(String, bool), CmdError> {
    let (target, external) = match target {
        Some(t) => (t, false),
        None => {
            let at = at.unwrap_or(s.tab.sel.focus);
            s.tab.doc.check(at)?;
            link_at(s, at).ok_or_else(|| CmdError::Params("no link there (give `target` or `at`)".into()))?
        }
    };
    Ok((if external { target } else { from_the_open_note(s, target) }, external))
}

/// `target` with a `./` or `../` read from the open note's folder.
fn from_the_open_note(s: &Session, target: String) -> String {
    let Some(source) = s.tab.path.as_deref().and_then(|p| crate::vault::note_path(s, p)) else { return target };
    let split = target.find('#').unwrap_or(target.len());
    let (note, rest) = (target.get(..split).unwrap_or(""), target.get(split..).unwrap_or(""));
    let named = s.graph.wiki_target(&source, note);
    // What leads to no note stays as written: a `..` above the vault is refused later.
    if s.graph.resolve(&named).is_some() { format!("{named}{rest}") } else { target }
}

/// Follow a link: the `target` given, else the link at `at`, else the link under the caret.
/// An internal target is resolved in the vault like Obsidian (exact path, then the shortest
/// path with that note name), without `#heading` or `^block`; an external one is returned
/// as `{"external": url}` for the caller to open (the engine never launches programs).
fn follow_link(s: &mut Session, v: Follow) -> CmdResult {
    let (target, external) = link_target(s, v.target, v.at)?;
    if external {
        return Ok(json!({"external": target}));
    }
    let (note, rest) = match target.find(['#', '^']) {
        Some(i) => (target.get(..i).unwrap_or(""), target.get(i..).unwrap_or("")),
        None => (target.as_str(), ""),
    };
    let note = note.trim();
    if note.is_empty() {
        // `[[#Heading]]`: a place in this note.
        crate::cmd::anchors::go_to_anchor(s, rest);
        return Ok(json!({"inNote": rest}));
    }
    let tree = s.vault_root.clone().and_then(|root| crate::io::scan_vault(&s.access, &root).ok());
    let notes: Vec<VaultPath> = tree.iter().flat_map(|t| t.notes().cloned()).collect();
    let path = match pyrite_formats::resolve_wikilink(note, &notes) {
        Some(p) => p.as_str().to_string(),
        None if note.ends_with(".md") => note.to_string(),
        None => format!("{note}.md"),
    };
    let new_tab = v.new_tab == Some(true);
    let created = match s.vault_root.clone() {
        Some(root) if !notes.iter().any(|n| n.as_str() == path) => create_linked_note(s, &root, &path, new_tab)?,
        _ => None,
    };
    let opened = created.as_ref().map_or_else(|| json!(path), |p| json!(p));
    let from = s.active_tab();
    s.run("file.open", &json!({"path": opened, "newTab": new_tab}))?;
    crate::cmd::anchors::go_to_anchor(s, rest);
    if new_tab && !s.options.focus_new_tabs && s.active_tab() != from {
        crate::cmd::workspace::leave(s)?;
        s.switch_tab(from);
    }
    let created = created.map(|p| {
        crate::vault::saved(s, &p);
        crate::vault::note_path(s, &p).map_or_else(|| p.display().to_string(), |n| n.as_str().to_string())
    });
    Ok(json!({"opened": created.clone().unwrap_or(path), "anchor": rest, "created": created}))
}

/// The folder new notes go to, relative to the vault (`""`: its root), as the "Default
/// location for new notes" setting says (`files.setNewNoteLocation`).
pub fn new_note_folder(s: &Session) -> String {
    folder_at(s, s.options.new_note_location, &s.options.new_note_folder)
}

/// A note yet to be made that `title` names, in the folder for new notes: what a name can't hold
/// left out of it, cut to `max` characters, with a number when it is taken.
pub fn free_note(s: &Session, title: &str, max: usize) -> Result<VaultPath, CmdError> {
    let root = s.vault_root.as_ref().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let name: String = super::composer::note_name_from(title).chars().take(max).collect();
    let name = if name.trim().is_empty() { s.options.new_note_name() } else { name.trim().to_string() };
    let folder = new_note_folder(s);
    let dir = if folder.is_empty() { root.clone() } else { root.join(VaultPath::new(&folder)?.as_str()) };
    let file = crate::io::free_name(&dir, &name, "md");
    let file = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(VaultPath::new(&if folder.is_empty() { file } else { format!("{folder}/{file}") })?)
}

/// The folder a location setting means (`""`: the vault's root): the one it names, or the open
/// note's.
pub fn folder_at(s: &Session, location: crate::options::NewNoteLocation, named: &str) -> String {
    use crate::options::NewNoteLocation;
    match location {
        NewNoteLocation::Root => String::new(),
        NewNoteLocation::Folder => named.to_string(),
        NewNoteLocation::Current => {
            let note = s.tab.path.as_deref().and_then(|p| crate::vault::note_path(s, p));
            note.and_then(|n| n.parent()).map(|f| f.as_str().to_string()).unwrap_or_default()
        }
    }
}

/// A link to a note that doesn't exist creates it, like Obsidian: an empty note at the link's
/// path when it names folders (`[[Projects/Plan]]`), else in the folder for new notes.
/// The current note must be leavable first, unless it stays in its tab (it is checked before
/// anything is created). `None` when the file is there already (not listed as a note: it is
/// opened as it is).
fn create_linked_note(
    s: &Session,
    root: &std::path::Path,
    path: &str,
    new_tab: bool,
) -> Result<Option<std::path::PathBuf>, CmdError> {
    let rel = VaultPath::new(path)?;
    let folder = new_note_folder(s);
    let full = if rel.as_str().contains('/') || folder.is_empty() {
        root.join(rel.as_str())
    } else {
        root.join(VaultPath::new(&folder)?.as_str()).join(rel.as_str())
    };
    if crate::io::exists(&s.access, &full) {
        return Ok(None);
    }
    if s.tab.dirty && s.tab.path.is_none() && !new_tab {
        return Err(CmdError::Params(
            "the current note has unsaved changes and no file: save it first, then follow the link".into(),
        ));
    }
    if let Some(dir) = full.parent() {
        crate::io::ensure_folder(&s.access, dir)?;
    }
    crate::io::create_file(&s.access, &full).map(Some)
}

#[cfg(test)]
mod tests {
    use super::web_address;

    #[test]
    fn a_web_link_opens_on_https_unless_it_names_its_scheme() {
        assert_eq!(web_address("www.example.org/a"), "https://www.example.org/a");
        assert_eq!(web_address(" example.org "), "https://example.org");
        assert_eq!(web_address("localhost:8080/x"), "https://localhost:8080/x");
        assert_eq!(web_address("http://example.org"), "http://example.org");
        assert_eq!(web_address("mailto:me@example.org"), "mailto:me@example.org");
        assert_eq!(web_address("HTTPS://EXAMPLE.ORG"), "HTTPS://EXAMPLE.ORG");
    }
}
