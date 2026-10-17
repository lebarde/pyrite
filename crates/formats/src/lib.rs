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

use std::sync::Arc;

use pyrite_model::{Block, BlockKind, Document, MAX_BLOCKS, MAX_DOC_BYTES, ModelError, VaultPath, WikiLink};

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
        Format::Native => serde_json::from_slice::<Document>(bytes)
            .map_err(|e| FormatError::Corrupt { format: "pyrite", message: e.to_string() })?,
        Format::Markdown => {
            let text = std::str::from_utf8(bytes).map_err(|_| FormatError::NotUtf8)?;
            read_markdown(text.strip_prefix('\u{feff}').unwrap_or(text))?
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

fn read_markdown(text: &str) -> Result<Document, FormatError> {
    if text.len() > MAX_DOC_BYTES {
        return Err(FormatError::TooLarge(MAX_DOC_BYTES));
    }
    let mut doc = Document::new();
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = text.lines().peekable();

    // Parse YAML frontmatter if present: starts with `---` as first line
    if lines.peek() == Some(&"---") {
        let _ = lines.next();
        for line in lines.by_ref() {
            if line.trim() == "---" {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim().to_string();
                let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
                if !key.is_empty() {
                    doc.frontmatter.insert(key, val);
                }
            }
        }
    }

    let mut blocks = Vec::new();
    let mut in_code_fence = false;

    for line in lines {
        if blocks.len() >= MAX_BLOCKS {
            return Err(FormatError::TooLarge(MAX_DOC_BYTES));
        }

        if line.trim_start().starts_with("```") {
            in_code_fence = !in_code_fence;
            blocks.push(Arc::new(Block::with_kind(line, BlockKind::CodeBlock)));
            continue;
        }

        if in_code_fence {
            blocks.push(Arc::new(Block::with_kind(line, BlockKind::CodeBlock)));
            continue;
        }

        let trimmed = line.trim_start();
        let (kind, content) = if let Some(rest) = trimmed.strip_prefix("###### ") {
            (BlockKind::Heading6, rest)
        } else if let Some(rest) = trimmed.strip_prefix("##### ") {
            (BlockKind::Heading5, rest)
        } else if let Some(rest) = trimmed.strip_prefix("#### ") {
            (BlockKind::Heading4, rest)
        } else if let Some(rest) = trimmed.strip_prefix("### ") {
            (BlockKind::Heading3, rest)
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            (BlockKind::Heading2, rest)
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            (BlockKind::Heading1, rest)
        } else if let Some(rest) = trimmed.strip_prefix("> ") {
            (BlockKind::Quote, rest)
        } else if let Some(rest) = trimmed.strip_prefix("- [ ] ") {
            (BlockKind::ListTask { checked: false }, rest)
        } else if let Some(rest) = trimmed.strip_prefix("- [x] ").or_else(|| trimmed.strip_prefix("- [X] ")) {
            (BlockKind::ListTask { checked: true }, rest)
        } else if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            (BlockKind::ListBullet, rest)
        } else if let Some(rest) = strip_numbered_prefix(trimmed) {
            (BlockKind::ListNumbered, rest)
        } else {
            (BlockKind::Normal, line)
        };

        blocks.push(Arc::new(Block::with_kind(content, kind)));
    }

    if blocks.is_empty() {
        blocks.push(Arc::new(Block::default()));
    }
    doc.blocks = blocks;
    Ok(doc)
}

fn strip_numbered_prefix(s: &str) -> Option<&str> {
    let mut digits = 0;
    for c in s.chars() {
        if c.is_ascii_digit() {
            digits += 1;
        } else {
            break;
        }
    }
    if digits > 0 && s.get(digits..digits + 2) == Some(". ") { s.get(digits + 2..) } else { None }
}

fn write_markdown(doc: &Document) -> String {
    let mut out = String::new();

    // Write YAML frontmatter if present
    if !doc.frontmatter.is_empty() {
        out.push_str("---\n");
        for (k, v) in &doc.frontmatter {
            out.push_str(k);
            out.push_str(": ");
            out.push_str(v);
            out.push('\n');
        }
        out.push_str("---\n");
    }

    let mut in_code_fence = false;
    for (i, b) in doc.blocks.iter().enumerate() {
        if i > 0 || !doc.frontmatter.is_empty() {
            // Newline before block
        }
        match b.kind {
            BlockKind::Heading1 => {
                out.push_str("# ");
                out.push_str(&b.text);
            }
            BlockKind::Heading2 => {
                out.push_str("## ");
                out.push_str(&b.text);
            }
            BlockKind::Heading3 => {
                out.push_str("### ");
                out.push_str(&b.text);
            }
            BlockKind::Heading4 => {
                out.push_str("#### ");
                out.push_str(&b.text);
            }
            BlockKind::Heading5 => {
                out.push_str("##### ");
                out.push_str(&b.text);
            }
            BlockKind::Heading6 => {
                out.push_str("###### ");
                out.push_str(&b.text);
            }
            BlockKind::Quote => {
                out.push_str("> ");
                out.push_str(&b.text);
            }
            BlockKind::ListBullet => {
                out.push_str("- ");
                out.push_str(&b.text);
            }
            BlockKind::ListNumbered => {
                out.push_str("1. ");
                out.push_str(&b.text);
            }
            BlockKind::ListTask { checked: false } => {
                out.push_str("- [ ] ");
                out.push_str(&b.text);
            }
            BlockKind::ListTask { checked: true } => {
                out.push_str("- [x] ");
                out.push_str(&b.text);
            }
            BlockKind::CodeBlock => {
                if !in_code_fence && !b.text.starts_with("```") {
                    out.push_str("```\n");
                    in_code_fence = true;
                }
                out.push_str(&b.text);
                if in_code_fence && b.text.starts_with("```") {
                    in_code_fence = false;
                }
            }
            BlockKind::Normal => {
                out.push_str(&b.text);
            }
        }
        out.push('\n');
    }

    out
}

/// Extract all `[[WikiLink]]` occurrences from a text.
pub fn extract_wikilinks(text: &str) -> Vec<WikiLink> {
    let mut links = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let after = match rest.get(start + 2..) {
            Some(a) => a,
            None => break,
        };
        let Some(end) = after.find("]]") else {
            break;
        };
        let inner = match after.get(..end) {
            Some(i) => i.trim(),
            None => break,
        };
        if !inner.is_empty()
            && let Some(link) = parse_wikilink_inner(inner)
        {
            links.push(link);
        }
        rest = match after.get(end + 2..) {
            Some(r) => r,
            None => break,
        };
    }
    links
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
        assert_eq!(doc.blocks.first().unwrap().text, "Main Title");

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
