//! L2: bytes in, [`Document`] out, and back. Readers take bytes, never a path: the engine owns
//! file access, so this crate can't touch a disk and is trivial to test.
//!
//! The promise that matters is **lossless Markdown**: a note read and written without an edit
//! comes back byte for byte (`unedited_notes_are_written_back_unchanged`, and the property test
//! `markdown_round_trip_is_byte_exact`), CRLF, a BOM or a missing final newline included. What
//! lines don't carry is kept beside them in `Document::source`. Someone's files are theirs:
//! opening them in Pyrite must leave no trace.
//!
//! Also here, because they read the same text: links (`extract_wikilinks`, `markdown_link_spans`)
//! and the frontmatter's properties. A file that can't be read is an error, never a panic
//! (`hostile_files_are_errors_not_panics`).

pub mod yaml;

use std::collections::BTreeMap;
use std::sync::Arc;

use pyrite_model::{
    Block, Document, MAX_BLOCKS, MAX_DOC_BYTES, ModelError, PropValue, SourceStyle, VaultPath, WikiLink,
};

/// Inputs above this size are refused before parsing (JSON overhead included).
pub const MAX_INPUT_BYTES: usize = MAX_DOC_BYTES.saturating_mul(2);

/// Why a file can't be read or written, in a sentence for the person or the agent who asked.
#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum FormatError {
    /// The extension isn't one of [`Format::KNOWN`].
    #[error("unknown file type `{0}` (known: {known})", known = Format::KNOWN)]
    UnknownType(String),
    /// Over the limit named, in bytes.
    #[error("the file is larger than {0} bytes")]
    TooLarge(usize),
    /// Not text. Nothing is guessed: read as another encoding then saved, the note would be spoilt.
    #[error("the file is not valid UTF-8 text")]
    NotUtf8,
    /// The native format doesn't hold together.
    #[allow(missing_docs)]
    #[error("unreadable {format} file: {message}")]
    Corrupt { format: &'static str, message: String },
    /// The text given for the frontmatter would end it early.
    #[error("the frontmatter can't hold a `---` line")]
    Frontmatter,
    /// The document itself is over the model's limits.
    #[error(transparent)]
    Model(#[from] ModelError),
}

/// What a file is written in, from its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Markdown (.md, .markdown): the primary format for Obsidian notes.
    Markdown,
    /// The native format: the model as JSON, lossless.
    Native,
    /// Plain UTF-8 text: one block per line, kinds and formatting lost.
    Text,
}

impl Format {
    /// The extensions, for a person or an agent who got one wrong.
    pub const KNOWN: &'static str = "md, markdown, pyrite, json, txt";

    /// The format of a file named `.ext` (in any case).
    pub fn from_extension(ext: &str) -> Result<Format, FormatError> {
        match ext.to_ascii_lowercase().as_str() {
            "md" | "markdown" => Ok(Format::Markdown),
            "pyrite" | "json" => Ok(Format::Native),
            "txt" | "text" => Ok(Format::Text),
            other => Err(FormatError::UnknownType(other.chars().take(16).collect())),
        }
    }

    /// Whether saving in this format loses information (the UI warns, agents are told).
    pub fn is_lossy(self) -> bool {
        matches!(self, Format::Text)
    }
}

/// Read a file's bytes. They are hostile: too many, not text or cut short, the answer is an error.
pub fn read(format: Format, bytes: &[u8]) -> Result<Document, FormatError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(FormatError::TooLarge(MAX_INPUT_BYTES));
    }
    let doc = match format {
        Format::Native => {
            let mut doc = serde_json::from_slice::<Document>(bytes)
                .map_err(|e| FormatError::Corrupt { format: "pyrite", message: e.to_string() })?;
            doc.reclassify();
            doc
        }
        Format::Markdown => {
            let text = std::str::from_utf8(bytes).map_err(|_| FormatError::NotUtf8)?;
            match text.strip_prefix('\u{feff}') {
                Some(rest) => read_markdown(rest, true)?,
                None => read_markdown(text, false)?,
            }
        }
        Format::Text => {
            let text = std::str::from_utf8(bytes).map_err(|_| FormatError::NotUtf8)?;
            Document::from_text(text.strip_prefix('\u{feff}').unwrap_or(text))?
        }
    };
    doc.validate()?;
    Ok(doc)
}

/// The bytes to save. For Markdown, those that were read when nothing was changed.
pub fn write(format: Format, doc: &Document) -> Result<Vec<u8>, FormatError> {
    match format {
        Format::Native => serde_json::to_vec_pretty(doc)
            .map_err(|e| FormatError::Corrupt { format: "pyrite", message: e.to_string() }),
        Format::Markdown => Ok(write_markdown(doc).into_bytes()),
        Format::Text => {
            let mut t = doc.plain_text();
            t.push('\n');
            Ok(t.into_bytes())
        }
    }
}

/// Markdown is read line by line, verbatim: each line becomes a block whose text is the line
/// itself, and [`SourceStyle`] records what the lines don't (line endings, BOM, final newline,
/// the frontmatter as written). Writing an unedited note gives back the same bytes.
fn read_markdown(text: &str, bom: bool) -> Result<Document, FormatError> {
    if text.len() > MAX_DOC_BYTES {
        return Err(FormatError::TooLarge(MAX_DOC_BYTES));
    }
    let mut doc = Document::new();
    let crlf = text.find('\n').is_some_and(|i| i > 0 && text.as_bytes().get(i - 1) == Some(&b'\r'));
    let final_newline = text.ends_with('\n');
    let body = if final_newline { text.get(..text.len().saturating_sub(1)).unwrap_or("") } else { text };
    let mut lines: Vec<&str> =
        body.split('\n').map(|l| if crlf { l.strip_suffix('\r').unwrap_or(l) } else { l }).collect();
    if lines.len() > MAX_BLOCKS {
        return Err(FormatError::TooLarge(MAX_DOC_BYTES));
    }

    // Frontmatter: `---` on the first line, up to the next `---` line. Without a closing line
    // there is no frontmatter (the note's text is never swallowed).
    let mut source = SourceStyle { crlf, bom, final_newline, frontmatter: None, ends_in_frontmatter: false };
    if lines.first().is_some_and(|l| is_delimiter(l))
        && let Some(close) = lines.iter().skip(1).position(|l| is_delimiter(l))
    {
        let close = close.saturating_add(1);
        let fm: Vec<String> = lines.drain(..=close).map(str::to_string).collect();
        doc.frontmatter = parse_frontmatter(&fm);
        source.frontmatter = Some(fm);
        if lines.is_empty() {
            // Nothing after the frontmatter: one empty line stands for the line break after it,
            // or for nothing when the file ends on the closing `---`.
            lines.push("");
            source.ends_in_frontmatter = !final_newline;
            source.final_newline = false;
        }
    }
    doc.source = source;
    doc.blocks = lines.into_iter().map(|l| Arc::new(Block::new(l))).collect();
    doc.ensure_nonempty();
    doc.reclassify();
    Ok(doc)
}

fn is_delimiter(line: &str) -> bool {
    line.trim_end() == "---"
}

/// A frontmatter entry: a top-level `key: value` line and the lines that continue it (indented
/// lines, `- item` lines). Other lines (comments, blanks) belong to no entry.
struct Entry<'a> {
    key: &'a str,
    lines: &'a [String],
}

/// Split the lines between the delimiters into entries (`Ok`) and other lines (`Err`).
fn entries(inner: &[String]) -> Vec<Result<Entry<'_>, &String>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(line) = inner.get(i) {
        let top = !line.starts_with([' ', '\t', '-', '#']) && line.contains(':');
        let key = line.split_once(':').map(|(k, _)| key_of(k)).filter(|k| top && !k.is_empty());
        let Some(key) = key else {
            out.push(Err(line));
            i = i.saturating_add(1);
            continue;
        };
        let mut end = i.saturating_add(1);
        while inner.get(end).is_some_and(|l| l.starts_with([' ', '\t']) || l.starts_with("- ") || l.as_str() == "-") {
            end = end.saturating_add(1);
        }
        if let Some(lines) = inner.get(i..end) {
            out.push(Ok(Entry { key, lines }));
        }
        i = end;
    }
    out
}

/// A property's name, as written before its `:`. YAML's white space is the space and the tab: a
/// no-break space (`status\u{a0}: done`, as French types it) is a letter of the name, and makes
/// another property of it.
fn key_of(written: &str) -> &str {
    written.trim_matches([' ', '\t'])
}

/// A quoted scalar's text: `Some` with what follows the closing quote, or `None` when `v` isn't
/// quoted or the quote never closes.
fn quoted(v: &str) -> Option<(String, &str)> {
    let quote = v.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let mut out = String::new();
    let mut chars = v.char_indices().skip(1).peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' if quote == '"' => match chars.next() {
                Some((_, 'n')) => out.push('\n'),
                Some((_, 't')) => out.push('\t'),
                Some((_, other)) => out.push(other),
                None => return None,
            },
            '\'' if quote == '\'' && chars.peek().is_some_and(|(_, n)| *n == '\'') => {
                chars.next();
                out.push('\'');
            }
            c if c == quote => return Some((out, v.get(i.saturating_add(1)..).unwrap_or(""))),
            c => out.push(c),
        }
    }
    None
}

/// A plain scalar without its ` # comment`.
fn plain(v: &str) -> &str {
    v.find(" #").and_then(|i| v.get(..i)).unwrap_or(v).trim()
}

/// A scalar's text: unquoted, or without its comment.
fn scalar(v: &str) -> String {
    let v = v.trim();
    match quoted(v) {
        Some((text, _)) => text,
        None => plain(v).to_string(),
    }
}

/// The items of a flow list's inside (`a, "b, c"`); `None` when it holds more than scalars.
fn flow_items(inner: &str) -> Option<Vec<String>> {
    let mut items = Vec::new();
    let mut rest = inner.trim();
    while !rest.is_empty() {
        let (item, after) = match quoted(rest) {
            Some((text, after)) => {
                let after = after.trim_start();
                if !after.is_empty() && !after.starts_with(',') {
                    return None;
                }
                (text, after)
            }
            None => {
                let end = rest.find(',').unwrap_or(rest.len());
                let item = rest.get(..end)?.trim();
                if item.starts_with(['[', '{']) || item.contains(": ") {
                    return None;
                }
                (item.to_string(), rest.get(end..)?)
            }
        };
        if !item.is_empty() {
            items.push(item);
        }
        rest = after.strip_prefix(',').unwrap_or(after).trim_start();
    }
    Some(items)
}

/// The value after an entry's key on its first line, without a comment after a flow list.
fn first_value<'a>(e: &Entry<'a>) -> &'a str {
    e.lines.first().and_then(|l| l.split_once(':')).map_or("", |(_, v)| v.trim())
}

/// The `- item` lines of an entry as a list; `None` when they hold more than one level of
/// scalars.
fn block_items(lines: &[String]) -> Option<Vec<String>> {
    let indent = |l: &str| l.len().saturating_sub(l.trim_start().len());
    let first = indent(lines.first()?);
    let mut items = Vec::new();
    for line in lines {
        let item = line.trim_start();
        let item = if item == "-" { "" } else { item.strip_prefix("- ")? }.trim();
        if indent(line) != first {
            return None;
        }
        let nested =
            item.ends_with(':') || item.contains(": ") || item.starts_with(['[', '{']) || item.starts_with("- ");
        if quoted(item).is_none() && nested {
            return None;
        }
        let text = scalar(item);
        if !text.is_empty() {
            items.push(text);
        }
    }
    Some(items)
}

/// The value of an entry: a text unquoted, a list (inline `[a, b]` or `- item` lines), or the
/// lines as written for what properties don't edit.
fn entry_value(e: &Entry<'_>) -> PropValue {
    let first = first_value(e);
    let rest = e.lines.get(1..).unwrap_or(&[]);
    let other = || PropValue::Other { raw: e.lines.join("\n") };
    let flow = first.strip_prefix('[').map(|r| plain(r).strip_suffix(']').map(flow_items));
    match flow {
        Some(Some(Some(items))) if rest.is_empty() => return PropValue::List(items),
        Some(_) => return other(),
        None => {}
    }
    if first.is_empty() {
        return match block_items(rest) {
            Some(items) => PropValue::List(items),
            None if rest.is_empty() => PropValue::Text(String::new()),
            None => other(),
        };
    }
    if !rest.is_empty() || first.starts_with(['|', '>', '{', '&', '*', '!']) {
        return other();
    }
    PropValue::Text(scalar(first))
}

fn parse_frontmatter(fm: &[String]) -> BTreeMap<String, PropValue> {
    let inner = fm.get(1..fm.len().saturating_sub(1)).unwrap_or(&[]);
    entries(inner).into_iter().filter_map(Result::ok).map(|e| (e.key.to_string(), entry_value(&e))).collect()
}

/// `text` as a YAML scalar, quoted when bare it would read as something else; `flow`: inside
/// `[…]`, where more characters mean something.
fn yaml_scalar(text: &str, flow: bool) -> String {
    let bare = !text.is_empty()
        && text == text.trim()
        && !text
            .starts_with(['[', ']', '{', '}', '&', '*', '!', '|', '>', '\'', '"', '%', '@', '`', '#', ',', '?', ':'])
        && !text.starts_with("- ")
        && text != "-"
        && !text.contains(": ")
        && !text.contains(" #")
        && !text.ends_with(':')
        && !text.contains(['\n', '\t', '\r'])
        && !(flow && text.contains([',', '[', ']', '{', '}']));
    if bare {
        return text.to_string();
    }
    let body = text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\t', "\\t");
    format!("\"{body}\"")
}

/// Write an entry in the style it had: a `- item` list stays one, `[a, b]` stays inline. A new
/// list takes `- item` lines, as Obsidian writes them.
fn write_entry(key: &str, value: &PropValue, old: Option<&Entry<'_>>, out: &mut Vec<String>) {
    let items = match value {
        PropValue::Text(t) if t.is_empty() => {
            out.push(format!("{key}:"));
            return;
        }
        PropValue::Text(t) => {
            out.push(format!("{key}: {}", yaml_scalar(t, false)));
            return;
        }
        PropValue::Other { raw } => {
            out.extend(raw.lines().map(str::to_string));
            return;
        }
        PropValue::List(items) => items,
    };
    let first = old.map_or("", first_value);
    if first.starts_with('[') || items.is_empty() {
        let inside: Vec<String> = items.iter().map(|it| yaml_scalar(it, true)).collect();
        out.push(format!("{key}: [{}]", inside.join(", ")));
        return;
    }
    let item_prefix = old
        .filter(|e| first.is_empty() && e.lines.len() > 1)
        .and_then(|e| e.lines.get(1))
        .and_then(|l| l.find('-').and_then(|d| l.get(..d.saturating_add(1))))
        .unwrap_or("  -");
    out.push(format!("{key}:"));
    out.extend(items.iter().map(|it| format!("{item_prefix} {}", yaml_scalar(it, false))));
}

/// The properties of a note's text, read from its top only (the index reads every note).
pub fn text_properties(text: &str) -> BTreeMap<String, PropValue> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l));
    if !lines.next().is_some_and(is_delimiter) {
        return BTreeMap::new();
    }
    let mut fm = vec![String::from("---")];
    for line in lines {
        if is_delimiter(line) {
            fm.push(String::from("---"));
            return parse_frontmatter(&fm);
        }
        fm.push(line.to_string());
    }
    BTreeMap::new()
}

/// The note's property names in the order of its file, then the ones not written yet.
pub fn property_order(doc: &Document) -> Vec<String> {
    let inner = doc.source.frontmatter.as_deref().unwrap_or(&[]);
    let inner = inner.get(1..inner.len().saturating_sub(1)).unwrap_or(&[]);
    let mut keys: Vec<String> = entries(inner)
        .into_iter()
        .filter_map(Result::ok)
        .map(|e| e.key.to_string())
        .filter(|k| doc.frontmatter.contains_key(k))
        .collect();
    let new: Vec<String> = doc.frontmatter.keys().filter(|k| !keys.contains(k)).cloned().collect();
    keys.extend(new);
    keys
}

/// Rename a property where it stands in the file. `false`: the note has no such property.
pub fn rename_property(doc: &mut Document, old: &str, new: &str) -> bool {
    let Some(value) = doc.frontmatter.remove(old) else { return false };
    doc.frontmatter.insert(new.to_string(), value);
    if let Some(fm) = &mut doc.source.frontmatter {
        let at = fm.iter().skip(1).position(|l| l.split_once(':').is_some_and(|(k, _)| key_of(k) == old));
        if let Some(line) = at.and_then(|i| fm.get_mut(i.saturating_add(1)))
            && let Some((_, rest)) = line.split_once(':')
        {
            *line = format!("{new}:{rest}");
        }
    }
    true
}

/// The frontmatter as YAML, without its delimiters: what the note's file holds now.
pub fn frontmatter_source(doc: &Document) -> String {
    let lines = frontmatter_lines(doc).unwrap_or_default();
    lines.get(1..lines.len().saturating_sub(1)).unwrap_or(&[]).join("\n")
}

/// Replace the frontmatter with this YAML (without its delimiters).
pub fn set_frontmatter_source(doc: &mut Document, yaml: &str) -> Result<(), FormatError> {
    if yaml.lines().any(is_delimiter) {
        return Err(FormatError::Frontmatter);
    }
    let yaml = yaml.trim_end();
    if yaml.is_empty() {
        doc.frontmatter.clear();
        doc.source.frontmatter = None;
        return Ok(());
    }
    let mut fm = vec![String::from("---")];
    fm.extend(yaml.lines().map(str::to_string));
    fm.push(String::from("---"));
    doc.frontmatter = parse_frontmatter(&fm);
    doc.source.frontmatter = Some(fm);
    Ok(())
}

/// The frontmatter lines to write: the original lines where the properties didn't change, new
/// lines only for what a command changed.
fn frontmatter_lines(doc: &Document) -> Option<Vec<String>> {
    let Some(fm) = &doc.source.frontmatter else {
        if doc.frontmatter.is_empty() {
            return None;
        }
        let mut out = vec!["---".to_string()];
        for (k, v) in &doc.frontmatter {
            write_entry(k, v, None, &mut out);
        }
        out.push("---".to_string());
        return Some(out);
    };
    if parse_frontmatter(fm) == doc.frontmatter {
        return Some(fm.clone());
    }
    let (open, close) = (fm.first().cloned().unwrap_or_else(|| "---".into()), fm.last().cloned().unwrap_or_default());
    let inner = fm.get(1..fm.len().saturating_sub(1)).unwrap_or(&[]);
    let mut out = vec![open];
    let mut seen: Vec<&str> = Vec::new();
    for item in entries(inner) {
        match item {
            Err(other) => out.push(other.clone()),
            Ok(e) => {
                seen.push(e.key);
                match doc.frontmatter.get(e.key) {
                    None => {}
                    Some(v) if *v == entry_value(&e) => out.extend(e.lines.iter().cloned()),
                    Some(v) => write_entry(e.key, v, Some(&e), &mut out),
                }
            }
        }
    }
    for (k, v) in doc.frontmatter.iter().filter(|(k, _)| !seen.contains(&k.as_str())) {
        write_entry(k, v, None, &mut out);
    }
    if doc.frontmatter.is_empty() && out.iter().skip(1).all(|l| l.trim().is_empty() || l.trim_start().starts_with('#'))
    {
        // Every property was removed: the frontmatter goes with them.
        return None;
    }
    out.push(close);
    Some(out)
}

fn write_markdown(doc: &Document) -> String {
    let eol = if doc.source.crlf { "\r\n" } else { "\n" };
    let mut lines: Vec<&str> = Vec::with_capacity(doc.blocks.len().saturating_add(8));
    let fm = frontmatter_lines(doc);
    if let Some(fm) = &fm {
        lines.extend(fm.iter().map(String::as_str));
    }
    let bare_end = fm.is_some()
        && doc.source.ends_in_frontmatter
        && matches!(doc.blocks.as_slice(), [only] if only.text.is_empty());
    if !bare_end {
        lines.extend(doc.blocks.iter().map(|b| b.text.as_str()));
    }
    let mut out = String::new();
    if doc.source.bom {
        out.push('\u{feff}');
    }
    out.push_str(&lines.join(eol));
    if doc.source.final_newline {
        out.push_str(eol);
    }
    out
}

/// Extract all `[[WikiLink]]` occurrences from a text.
pub fn extract_wikilinks(text: &str) -> Vec<WikiLink> {
    wikilink_spans(text).into_iter().map(|(_, link)| link).collect()
}

/// Every `[[WikiLink]]` of a text with the byte range of its target as written (trimmed,
/// before any `#heading` or `|alias`): what renaming a note rewrites, leaving the rest of the
/// text byte for byte.
pub fn wikilink_spans(text: &str) -> Vec<(std::ops::Range<usize>, WikiLink)> {
    let mut links = Vec::new();
    let mut base = 0usize;
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let Some(after) = rest.get(start.saturating_add(2)..) else { break };
        let Some(end) = after.find("]]") else { break };
        let Some(raw) = after.get(..end) else { break };
        let inner_at = base.saturating_add(start).saturating_add(2);
        let inner = raw.trim();
        if !inner.is_empty()
            && let Some(link) = parse_wikilink_inner(inner)
        {
            // The target is what comes before the first `|`, then before the first `#`.
            let head = match raw.split_once('|') {
                Some((head, _)) => head.trim_end().strip_suffix('\\').unwrap_or(head),
                None => raw,
            };
            let target_raw = head.split('#').next().unwrap_or("");
            let lead = target_raw.len().saturating_sub(target_raw.trim_start().len());
            let from = inner_at.saturating_add(lead);
            links.push((from..from.saturating_add(target_raw.trim().len()), link));
        }
        let consumed = start.saturating_add(2).saturating_add(end).saturating_add(2);
        base = base.saturating_add(consumed);
        rest = match rest.get(consumed..) {
            Some(r) => r,
            None => break,
        };
    }
    links
}

/// A Markdown link to a file of the vault, `[text](path)` or `![alt](path)`: the byte range of
/// its path as written (inside `<…>` if bracketed, before any `#heading`), the path decoded
/// (`%20` → space), its heading. Links with a scheme (`https:`, `mailto:`…) and `#heading`-only
/// links are not vault links and are left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownLink {
    /// The path's bytes in the text: what a rename rewrites, and nothing around it.
    pub range: std::ops::Range<usize>,
    /// The path, decoded.
    pub path: String,
    /// What follows `#`, decoded.
    pub heading: Option<String>,
    /// Written `<like this>` (spaces stay spaces).
    pub angle: bool,
}

/// Most Markdown links read from one text.
const MAX_MD_LINKS: usize = 10_000;

/// Every Markdown link to a vault file in `text` (see [`MarkdownLink`]).
pub fn markdown_link_spans(text: &str) -> Vec<MarkdownLink> {
    let mut out = Vec::new();
    let mut from = 0usize;
    while out.len() < MAX_MD_LINKS {
        let Some(rel) = text.get(from..).and_then(|r| r.find("](")) else { break };
        let open = from.saturating_add(rel).saturating_add(2);
        from = open;
        // A `[` must open the text before (on the same line), and not be a wikilink's.
        let head = text.get(..open.saturating_sub(2)).unwrap_or("");
        let line_head = head.rsplit('\n').next().unwrap_or("");
        if !line_head.contains('[') || line_head.ends_with(']') {
            continue;
        }
        let Some(rest) = text.get(open..) else { break };
        let (start, raw, angle) = if let Some(inner) = rest.strip_prefix('<') {
            let Some(end) = inner.find(['>', '\n']) else { continue };
            if !inner.get(end..).is_some_and(|r| r.starts_with('>')) {
                continue;
            }
            (open.saturating_add(1), inner.get(..end).unwrap_or(""), true)
        } else {
            let mut level = 0usize;
            let mut end = rest.len();
            for (i, c) in rest.char_indices() {
                match c {
                    '(' => level = level.saturating_add(1),
                    ')' if level == 0 => {
                        end = i;
                        break;
                    }
                    ')' => level = level.saturating_sub(1),
                    c if c.is_whitespace() => {
                        end = i;
                        break;
                    }
                    _ => {}
                }
            }
            (open, rest.get(..end).unwrap_or(""), false)
        };
        let (path_raw, heading) = match raw.split_once('#') {
            Some((p, h)) => (p, Some(percent_decode(h)).filter(|h| !h.is_empty())),
            None => (raw, None),
        };
        if path_raw.is_empty() || has_scheme(path_raw) {
            continue;
        }
        let path = if angle { path_raw.to_string() } else { percent_decode(path_raw) };
        out.push(MarkdownLink { range: start..start.saturating_add(path_raw.len()), path, heading, angle });
    }
    out
}

/// `https:`, `mailto:`, `obsidian:`…: a URL, not a vault path (`C:` drive letters aside).
fn has_scheme(s: &str) -> bool {
    match s.split_once(':') {
        Some((scheme, _)) => {
            scheme.len() > 1
                && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        }
        None => false,
    }
}

/// `%XX` escapes decoded; the text as written when they don't make UTF-8.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while let Some(&b) = bytes.get(i) {
        let hex = bytes.get(i.saturating_add(1)..i.saturating_add(3)).and_then(|h| std::str::from_utf8(h).ok());
        match hex.filter(|_| b == b'%').and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(v) => {
                out.push(v);
                i = i.saturating_add(3);
            }
            None => {
                out.push(b);
                i = i.saturating_add(1);
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// A vault path as a Markdown link writes it: spaces and the characters that would end or
/// break the link escaped.
pub fn percent_encode_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '#' => out.push_str("%23"),
            '%' => out.push_str("%25"),
            c => out.push(c),
        }
    }
    out
}

/// What comes before a link's alias bar, without the `\` a table escapes the bar with.
fn unescape_bar(head: &str) -> &str {
    let head = head.trim();
    head.strip_suffix('\\').map_or(head, str::trim)
}

fn parse_wikilink_inner(inner: &str) -> Option<WikiLink> {
    let (target_and_heading, alias) = match inner.split_once('|') {
        // In a table the alias bar is escaped: `[[Note\|alias]]`.
        Some((th, a)) => (unescape_bar(th), Some(a.trim().to_string())),
        None => (inner.trim(), None),
    };
    let (target, heading) = match target_and_heading.split_once('#') {
        Some((t, h)) => (t.trim(), Some(h.trim().to_string())),
        None => (target_and_heading.trim(), None),
    };
    if target.is_empty() && heading.is_none() {
        return None;
    }
    Some(WikiLink { target: target.to_string(), heading, alias })
}

/// Format a [`WikiLink`] into a Markdown link string `[[Target#Heading|Alias]]`.
pub fn format_wikilink(link: &WikiLink) -> String {
    let mut s = String::from("[[");
    s.push_str(&link.target);
    if let Some(h) = &link.heading {
        s.push('#');
        s.push_str(h);
    }
    if let Some(a) = &link.alias {
        s.push('|');
        s.push_str(a);
    }
    s.push_str("]]");
    s
}

/// Resolve a wikilink target against a collection of known vault note paths.
///
/// Follows Obsidian's resolution logic:
/// 1. Exact path match (`folder/note` -> `folder/note.md`)
/// 2. Basename match (`note` -> `sub/note.md`)
/// 3. If multiple match, picks the shortest path.
pub fn resolve_wikilink<'a>(target: &str, all_notes: &'a [VaultPath]) -> Option<&'a VaultPath> {
    let target = target.strip_suffix(".md").unwrap_or(target);

    // 1. Exact match on path without .md
    for p in all_notes {
        let p_str = p.as_str().strip_suffix(".md").unwrap_or(p.as_str());
        if p_str == target {
            return Some(p);
        }
    }

    // 2. Basename match (shortest path if multiple)
    let mut matches: Vec<&'a VaultPath> = all_notes.iter().filter(|p| p.note_name() == target).collect();
    matches.sort_by_key(|p| p.as_str().len());
    matches.first().copied()
}

/// Extract all `#tags` from a text.
pub fn extract_tags(text: &str) -> Vec<String> {
    let mut tags = Vec::new();
    for word in text.split_whitespace() {
        let trimmed = word.trim_matches(|c: char| c.is_ascii_punctuation() && c != '#' && c != '/');
        if let Some(tag_body) = trimmed.strip_prefix('#')
            && !tag_body.is_empty()
            && !tag_body.starts_with('#')
            && tag_body.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == '/')
        {
            tags.push(tag_body.to_string());
        }
    }
    tags.sort();
    tags.dedup();
    tags
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use pyrite_model::{BlockKind, Pos};

    /// The span is the target as written: what follows (`#heading`, `|alias`) and the spaces
    /// around it are not part of it.
    #[test]
    fn wikilink_spans_cover_the_target_only() {
        let text = "a [[ Note #Sec | Alias ]] b ![[dir/Pic.png]] [[#Local]] [[]] [[x|y#z]] é[[É]]";
        let got: Vec<(&str, String)> =
            wikilink_spans(text).into_iter().map(|(r, l)| (text.get(r).unwrap(), l.target)).collect();
        assert_eq!(
            got,
            vec![
                ("Note", "Note".into()),
                ("dir/Pic.png", "dir/Pic.png".into()),
                ("", "".into()),
                ("x", "x".into()),
                ("É", "É".into())
            ]
        );
    }

    /// In a table the alias bar is escaped (`\|`): the `\` belongs to neither the target nor its
    /// heading (a ghost note « X.base\ » showed in the graph, 2026-12-14).
    #[test]
    fn a_table_escaped_alias_bar_is_not_part_of_the_target() {
        let text = "| [[Composers.base\\|the base]] | [[Note#Sec \\| s]] |";
        let got: Vec<(&str, String, Option<String>, Option<String>)> = wikilink_spans(text)
            .into_iter()
            .map(|(r, l)| (text.get(r).unwrap(), l.target, l.heading, l.alias))
            .collect();
        assert_eq!(
            got,
            vec![
                ("Composers.base", "Composers.base".into(), None, Some("the base".into())),
                ("Note", "Note".into(), Some("Sec".into()), Some("s".into())),
            ]
        );
    }

    proptest! {
        /// Spans are char-aligned ranges of the text, whatever it holds.
        #[test]
        fn wikilink_spans_never_panic(text in ".{0,80}", extra in "[\\[\\]|#a ]{0,40}") {
            let t = format!("{text}{extra}");
            for (r, l) in wikilink_spans(&t) {
                prop_assert_eq!(t.get(r).map(str::trim), Some(l.target.as_str()));
            }
        }
    }

    fn round_trip(input: &str) -> String {
        String::from_utf8(write(Format::Markdown, &read(Format::Markdown, input.as_bytes()).unwrap()).unwrap()).unwrap()
    }

    /// An unedited note is written back byte for byte: Pyrite never alters a note it only read.
    #[test]
    fn unedited_notes_are_written_back_unchanged() {
        for input in [
            "",
            "\n",
            "no final newline",
            "a\n\n\nb\n\n",
            "* star\n+ plus\n  - nested\n    1) deep\n3. three\n",
            "- [ ] todo\n- [X] done\n- [?] custom\n",
            ">quote\n> > nested\n",
            "```rust\n# not a heading\n- not a list\n```\n~~~\ncode\n~~~\n",
            "line one\r\nline two\r\n",
            "\u{feff}# BOM\n",
            "---\ntitle: \"Quoted\" # comment\ntags:\n  - a\n  - b\naliases: [x, y]\n\n---\n# Body\n",
            "---\nunclosed: frontmatter\nis just text\n",
            "---\nonly: frontmatter\n---\n",
            "---\nonly: frontmatter\n---",
            "---\r\nonly: frontmatter\r\n---",
            "| a | b |\n|---|---|\n| 1 | 2 |\n$$\nx^2\n$$\n<div>html</div>\n",
        ] {
            assert_eq!(round_trip(input), input, "{input:?}");
        }
    }

    #[test]
    fn markdown_links_to_vault_files() {
        let text = "See [a](My%20Note.md), ![img](pics/a.png#x) [b](<dir/B c.md#Sec>) [w](https://x.y) [h](#top) [[w]](x) [c](C.md \"title\") [d]( ) (no)[e](f(1).md)";
        let links = markdown_link_spans(text);
        let paths: Vec<&str> = links.iter().map(|l| l.path.as_str()).collect();
        assert_eq!(paths, vec!["My Note.md", "pics/a.png", "dir/B c.md", "C.md", "f(1).md"]);
        let first = links.first().unwrap();
        assert_eq!(&text[first.range.clone()], "My%20Note.md");
        assert_eq!(links[2].heading.as_deref(), Some("Sec"));
        assert!(links[2].angle);
        assert_eq!(&text[links[2].range.clone()], "dir/B c.md");
        assert_eq!(percent_decode("%E2%9C%93%2"), "✓%2");
        assert_eq!(percent_decode("%FF"), "%FF");
        assert_eq!(percent_encode_path("a b(1)#.md"), "a%20b%281%29%23.md");
        for junk in ["](", "[](", "[a](<", "[a](<b", "[a](%", "[a](%e", "é](ü", "[\n](x)"] {
            let _ = markdown_link_spans(junk);
        }
    }

    #[test]
    fn frontmatter_lists_parse_and_untouched_entries_stay_verbatim() {
        let input = "---\ntitle: \"Quoted\"\n# keep me\ntags:\n  - a\n  - b\naliases: [x, y]\n---\nbody\n";
        let mut doc = read(Format::Markdown, input.as_bytes()).unwrap();
        assert_eq!(doc.property("tags").as_deref(), Some("a, b"));
        assert_eq!(doc.property("aliases").as_deref(), Some("x, y"));
        let list = |items: &[&str]| PropValue::List(items.iter().map(ToString::to_string).collect());
        doc.frontmatter.insert("tags".into(), list(&["a", "b", "c"]));
        doc.frontmatter.insert("aliases".into(), list(&["z"]));
        doc.frontmatter.insert("status".into(), "draft".into());
        let out = String::from_utf8(write(Format::Markdown, &doc).unwrap()).unwrap();
        assert_eq!(
            out,
            "---\ntitle: \"Quoted\"\n# keep me\ntags:\n  - a\n  - b\n  - c\naliases: [z]\nstatus: draft\n---\nbody\n"
        );
        doc.frontmatter.clear();
        let out = String::from_utf8(write(Format::Markdown, &doc).unwrap()).unwrap();
        assert_eq!(out, "body\n");
    }

    fn front(body: &str) -> Document {
        read(Format::Markdown, format!("---\n{body}\n---\nbody\n").as_bytes()).unwrap()
    }

    #[test]
    fn frontmatter_values_keep_their_kind() {
        let list = |items: &[&str]| PropValue::List(items.iter().map(ToString::to_string).collect());
        let doc = front(
            "a: \"x, y\"\nb: 'it''s'\nc: [\"Doe, John\", plain]\nd: plain # note\ne:\n  - \"[[Note]]\"\n  - two\n\
             f:\ng: []\nh: \"\\\"q\\\" \\\\\"\nmap:\n  sub: 1\nnested:\n  - - x\nitems:\n  - k: v\ntext: |\n  one\n  two\n\
             flow: [a, [b]]\ninline: {x: 1}\nunclosed: [a",
        );
        let get = |k: &str| doc.frontmatter.get(k).cloned().unwrap();
        assert_eq!(get("a"), "x, y".into());
        assert_eq!(get("b"), "it's".into());
        assert_eq!(get("c"), list(&["Doe, John", "plain"]));
        assert_eq!(get("d"), "plain".into());
        assert_eq!(get("e"), list(&["[[Note]]", "two"]));
        assert_eq!(get("f"), "".into());
        assert_eq!(get("g"), list(&[]));
        assert_eq!(get("h"), "\"q\" \\".into());
        for k in ["map", "nested", "items", "text", "flow", "inline", "unclosed"] {
            assert!(matches!(get(k), PropValue::Other { .. }), "{k}: {:?}", get(k));
        }
    }

    /// What Pyrite writes reads back as what it was given, whatever the value holds; what it
    /// can't edit stays as it was.
    #[test]
    fn written_values_read_back_the_same() {
        let texts = [
            "a: b",
            "#tag",
            "[[Note]]",
            "- x",
            "x #y",
            "ends:",
            "\"q\"",
            "back\\slash",
            "tab\tin",
            " padded ",
            "{m}",
            "true",
            "2026-11-05",
            "12",
            "-5",
            "it's",
            "é, ü",
            "*star",
            "&anchor",
            "!bang",
            "|",
            ">",
            "%",
            "@a",
            "`c`",
        ];
        for t in texts {
            let mut doc = Document::new();
            doc.frontmatter.insert("k".into(), t.into());
            doc.frontmatter.insert("list".into(), PropValue::List(vec![t.to_string(), "next".into()]));
            let bytes = write(Format::Markdown, &doc).unwrap();
            let again = read(Format::Markdown, &bytes).unwrap();
            assert_eq!(again.frontmatter, doc.frontmatter, "{t:?}: {}", String::from_utf8_lossy(&bytes));
        }
        let mut flow = front("k: [a, b]");
        flow.frontmatter.insert("k".into(), PropValue::List(vec!["a, b".into(), "[c]".into()]));
        let bytes = write(Format::Markdown, &flow).unwrap();
        assert_eq!(read(Format::Markdown, &bytes).unwrap().frontmatter, flow.frontmatter);
        assert!(String::from_utf8_lossy(&bytes).contains("k: [\"a, b\", \"[c]\"]"));

        let mut other = front("map:\n  sub: 1\nk: 1");
        other.frontmatter.insert("k".into(), "2".into());
        let out = String::from_utf8(write(Format::Markdown, &other).unwrap()).unwrap();
        assert_eq!(out, "---\nmap:\n  sub: 1\nk: 2\n---\nbody\n");
    }

    #[test]
    fn a_new_list_takes_item_lines_and_an_emptied_value_no_trailing_space() {
        let mut doc = front("a: 1\nb: 2");
        doc.frontmatter.insert("a".into(), PropValue::List(vec!["x".into(), "y".into()]));
        doc.frontmatter.insert("b".into(), "".into());
        doc.frontmatter.insert("c".into(), PropValue::List(Vec::new()));
        let out = String::from_utf8(write(Format::Markdown, &doc).unwrap()).unwrap();
        assert_eq!(out, "---\na:\n  - x\n  - y\nb:\nc: []\n---\nbody\n");
    }

    #[test]
    fn properties_keep_the_file_order_and_rename_in_place() {
        let mut doc = front("zebra: 1\n# note\napple: 2");
        doc.frontmatter.insert("mango".into(), "3".into());
        assert_eq!(property_order(&doc), ["zebra", "apple", "mango"]);
        assert!(rename_property(&mut doc, "zebra", "yak"));
        assert!(!rename_property(&mut doc, "absent", "x"));
        assert_eq!(property_order(&doc), ["yak", "apple", "mango"]);
        let out = String::from_utf8(write(Format::Markdown, &doc).unwrap()).unwrap();
        assert_eq!(out, "---\nyak: 1\n# note\napple: 2\nmango: 3\n---\nbody\n");
    }

    #[test]
    fn the_frontmatter_can_be_replaced_as_text() {
        let mut doc = front("a: 1 # keep");
        doc.frontmatter.insert("b".into(), "2".into());
        assert_eq!(frontmatter_source(&doc), "a: 1 # keep\nb: 2");
        set_frontmatter_source(&mut doc, "c: [x]\n# note\n").unwrap();
        assert_eq!(doc.frontmatter.get("c"), Some(&PropValue::List(vec!["x".into()])));
        assert!(set_frontmatter_source(&mut doc, "a: 1\n---\nb: 2").is_err());
        let out = String::from_utf8(write(Format::Markdown, &doc).unwrap()).unwrap();
        assert_eq!(out, "---\nc: [x]\n# note\n---\nbody\n");
        set_frontmatter_source(&mut doc, "  \n").unwrap();
        assert!(doc.frontmatter.is_empty());
        assert_eq!(write(Format::Markdown, &doc).unwrap(), b"body\n");
    }

    #[test]
    fn a_notes_top_gives_its_properties() {
        assert_eq!(text_properties("---\r\na: 1\r\n---\r\nb: 2\r\n").get("a"), Some(&"1".into()));
        assert_eq!(text_properties("\u{feff}---\na: [x]\n---\n").len(), 1);
        assert!(text_properties("---\na: 1\n").is_empty(), "never closed");
        assert!(text_properties("text\n---\na: 1\n---\n").is_empty());
    }

    #[test]
    fn edits_keep_the_line_endings_of_the_file() {
        let mut doc = read(Format::Markdown, b"a\r\nb\r\n").unwrap();
        doc.insert_text(Pos::new(1, 1), "\nc").unwrap();
        assert_eq!(write(Format::Markdown, &doc).unwrap(), b"a\r\nb\r\nc\r\n");
    }

    proptest! {
        /// Any text made of Markdown-ish lines comes back unchanged.
        #[test]
        fn markdown_round_trip_is_byte_exact(lines in proptest::collection::vec("[ \t#>*+\\-0-9.)\\[\\]xX`~é:a|]{0,12}", 0..12), crlf in any::<bool>(), last in any::<bool>()) {
            let eol = if crlf { "\r\n" } else { "\n" };
            let mut input = lines.join(eol);
            if last && !lines.is_empty() {
                input.push_str(eol);
            }
            // A lone `\r` inside a CRLF file can't be told apart from a line ending.
            prop_assume!(!input.replace("\r\n", "").contains('\r'));
            prop_assert_eq!(round_trip(&input), input);
        }
    }

    #[test]
    fn native_round_trip_is_lossless() {
        let mut d = Document::from_text("a\nb").unwrap();
        d.title = "T".into();
        let back = read(Format::Native, &write(Format::Native, &d).unwrap()).unwrap();
        assert_eq!(d, back);
    }

    #[test]
    fn markdown_round_trip_with_frontmatter_and_blocks() {
        let input = "---\ntitle: My Note\nstatus: active\n---\n# Main Title\n\n- [ ] Task item\n> A quote\n1. First step\nNormal paragraph\n";
        let doc = read(Format::Markdown, input.as_bytes()).unwrap();
        assert_eq!(doc.property("title").as_deref(), Some("My Note"));
        assert_eq!(doc.property("status").as_deref(), Some("active"));
        assert_eq!(doc.blocks.first().unwrap().kind, BlockKind::Heading1);
        assert_eq!(doc.blocks.first().unwrap().text, "# Main Title");
        assert_eq!(doc.blocks.first().unwrap().content(), "Main Title");

        let written = write(Format::Markdown, &doc).unwrap();
        let re_read = read(Format::Markdown, &written).unwrap();
        assert_eq!(re_read.frontmatter, doc.frontmatter);
        assert_eq!(re_read.blocks.len(), doc.blocks.len());
    }

    #[test]
    fn hostile_files_are_errors_not_panics() {
        for junk in [&b"{"[..], b"\xff\xfe", b"{\"blocks\":[]}", b"{\"blocks\":[{\"text\":\"a\\nb\"}]}", b"null"] {
            assert!(read(Format::Native, junk).is_err(), "{junk:?}");
        }
        assert_eq!(read(Format::Text, b"\xff"), Err(FormatError::NotUtf8));
        assert_eq!(read(Format::Markdown, b"\xff"), Err(FormatError::NotUtf8));
    }

    #[test]
    fn text_strips_a_bom() {
        assert_eq!(read(Format::Text, "\u{feff}hi".as_bytes()).unwrap().plain_text(), "hi");
        assert_eq!(read(Format::Markdown, "\u{feff}# Heading".as_bytes()).unwrap().blocks[0].kind, BlockKind::Heading1);
    }

    #[test]
    fn wikilink_extraction_formatting_and_resolution() {
        let text = "Here is a [[Simple Note]] and another [[Folder/Project#Goals|My Goals]] and #important tag.";
        let links = extract_wikilinks(text);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].target, "Simple Note");
        assert_eq!(links[0].heading, None);
        assert_eq!(links[0].alias, None);

        assert_eq!(links[1].target, "Folder/Project");
        assert_eq!(links[1].heading.as_deref(), Some("Goals"));
        assert_eq!(links[1].alias.as_deref(), Some("My Goals"));
        assert_eq!(format_wikilink(&links[1]), "[[Folder/Project#Goals|My Goals]]");

        let tags = extract_tags(text);
        assert_eq!(tags, vec!["important"]);

        let all_notes = vec![
            VaultPath::new("Simple Note.md").unwrap(),
            VaultPath::new("Folder/Project.md").unwrap(),
            VaultPath::new("Archive/Old.md").unwrap(),
        ];

        let res1 = resolve_wikilink("Simple Note", &all_notes);
        assert_eq!(res1.map(|p| p.as_str()), Some("Simple Note.md"));

        let res2 = resolve_wikilink("Project", &all_notes);
        assert_eq!(res2.map(|p| p.as_str()), Some("Folder/Project.md"));

        let res3 = resolve_wikilink("Unknown", &all_notes);
        assert_eq!(res3, None);
    }
}
