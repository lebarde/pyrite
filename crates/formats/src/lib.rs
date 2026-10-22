//! L2: file formats. Readers take bytes (never a path: the engine owns file access) and return
//! a validated [`Document`]; writers return bytes.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::sync::Arc;

use pyrite_model::{Block, Document, MAX_BLOCKS, MAX_DOC_BYTES, ModelError, SourceStyle, VaultPath, WikiLink};

/// Inputs above this size are refused before parsing (JSON overhead included).
pub const MAX_INPUT_BYTES: usize = MAX_DOC_BYTES.saturating_mul(2);

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum FormatError {
    #[error("unknown file type `{0}` (known: {known})", known = Format::KNOWN)]
    UnknownType(String),
    #[error("the file is larger than {0} bytes")]
    TooLarge(usize),
    #[error("the file is not valid UTF-8 text")]
    NotUtf8,
    #[error("unreadable {format} file: {message}")]
    Corrupt { format: &'static str, message: String },
    #[error(transparent)]
    Model(#[from] ModelError),
}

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
    pub const KNOWN: &'static str = "md, markdown, pyrite, json, txt";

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
    let mut source = SourceStyle { crlf, bom, final_newline, frontmatter: None };
    if lines.first().is_some_and(|l| is_delimiter(l))
        && let Some(close) = lines.iter().skip(1).position(|l| is_delimiter(l))
    {
        let close = close.saturating_add(1);
        let fm: Vec<String> = lines.drain(..=close).map(str::to_string).collect();
        doc.frontmatter = parse_frontmatter(&fm);
        source.frontmatter = Some(fm);
        if lines.is_empty() {
            // Nothing after the frontmatter: one empty line stands for the line break after it.
            lines.push("");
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
        let key = line.split_once(':').map(|(k, _)| k.trim()).filter(|k| top && !k.is_empty());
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

fn unquote(v: &str) -> &str {
    v.trim().trim_matches('"').trim_matches('\'')
}

/// The value of an entry as the properties commands see it: a scalar unquoted, a list (inline
/// `[a, b]` or `- item` lines) joined with `, `.
fn entry_value(e: &Entry<'_>) -> String {
    let first = e.lines.first().and_then(|l| l.split_once(':')).map_or("", |(_, v)| v.trim());
    if let Some(inner) = first.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        return inner.split(',').map(unquote).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
    }
    if first.is_empty() {
        let items: Vec<&str> = e
            .lines
            .iter()
            .skip(1)
            .filter_map(|l| l.trim_start().strip_prefix('-'))
            .map(unquote)
            .filter(|x| !x.is_empty())
            .collect();
        return items.join(", ");
    }
    unquote(first).to_string()
}

fn parse_frontmatter(fm: &[String]) -> BTreeMap<String, String> {
    let inner = fm.get(1..fm.len().saturating_sub(1)).unwrap_or(&[]);
    entries(inner).into_iter().filter_map(Result::ok).map(|e| (e.key.to_string(), entry_value(&e))).collect()
}

/// Write `key: value` in the style the entry had: a `- item` list stays a list, `[a, b]` stays
/// inline.
fn write_entry(key: &str, value: &str, old: Option<&Entry<'_>>, out: &mut Vec<String>) {
    let first = old.and_then(|e| e.lines.first()).and_then(|l| l.split_once(':')).map_or("", |(_, v)| v.trim());
    let items: Vec<&str> = value.split(',').map(str::trim).filter(|x| !x.is_empty()).collect();
    if first.starts_with('[') {
        out.push(format!("{key}: [{}]", items.join(", ")));
    } else if let Some(e) = old.filter(|e| first.is_empty() && e.lines.len() > 1) {
        let item_prefix = e
            .lines
            .get(1)
            .and_then(|l| l.find('-').and_then(|d| l.get(..d.saturating_add(1))))
            .unwrap_or("  -")
            .to_string();
        out.push(format!("{key}:"));
        out.extend(items.iter().map(|it| format!("{item_prefix} {it}")));
    } else {
        out.push(format!("{key}: {value}"));
    }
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
    lines.extend(doc.blocks.iter().map(|b| b.text.as_str()));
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
            let head = raw.split('|').next().unwrap_or("");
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
    pub range: std::ops::Range<usize>,
    pub path: String,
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

fn parse_wikilink_inner(inner: &str) -> Option<WikiLink> {
    let (target_and_heading, alias) = match inner.split_once('|') {
        Some((th, a)) => (th.trim(), Some(a.trim().to_string())),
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
        assert_eq!(doc.frontmatter.get("tags").map(String::as_str), Some("a, b"));
        assert_eq!(doc.frontmatter.get("aliases").map(String::as_str), Some("x, y"));
        doc.frontmatter.insert("tags".into(), "a, b, c".into());
        doc.frontmatter.insert("aliases".into(), "z".into());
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
        assert_eq!(doc.frontmatter.get("title").map(String::as_str), Some("My Note"));
        assert_eq!(doc.frontmatter.get("status").map(String::as_str), Some("active"));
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
