//! L1: what a note is. The document, its positions, and the only code that edits them.
//!
//! # A note is its Markdown source
//!
//! A [`Document`] is a list of [`Block`]s, **one per source line**. A block's `text` is the line
//! exactly as written, prefix included (`- [ ] buy milk`); its [`BlockKind`] is derived from that
//! text ([`line::classify`], [`Document::reclassify`]), never set by hand. So there is nothing to
//! keep in sync: what is on screen, in the file and in memory are one thing read three ways, and
//! saving an untouched note writes back the same bytes.
//!
//! A position is local on purpose: [`Pos`] is a line and a byte offset *within that line*.
//! Editing one line can't shift a position in another, so a cumulative sum of lengths has no
//! place here, and code that needs one has gone wrong.
//!
//! # Why blocks in `Arc`s, not a rope
//!
//! Each block is shared through an [`Arc`]. Copying a document, which every undo step does,
//! copies pointers; an edit copies only the line it changes (`Arc::make_mut`). A rope would make
//! edits inside a huge line cheaper, but notes are lines, the rest of the program thinks in
//! lines, and undo gets its snapshots for free. A view can also tell a line hasn't changed by
//! comparing pointers, which is what its caches key on.
//!
//! # Input is hostile
//!
//! Positions and text come from users, files and agents. Every primitive checks its positions
//! and returns a [`ModelError`] instead of panicking, and sizes are capped ([`MAX_DOC_BYTES`],
//! [`MAX_BLOCKS`]). `hostile_positions_are_errors` and the property test
//! `random_edits_never_panic` hold it to that.
//!
//! # Also here
//!
//! The vault's types, for layers above to share: [`VaultPath`], a normalized relative path that
//! can't leave the vault; [`WikiLink`], `[[target#heading|alias]]`; [`NoteMeta`]; [`VaultItem`],
//! the folder tree.

#![warn(missing_docs)]

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub mod line;

/// Hard cap on the document's text, in bytes: bigger input is refused, not allocated.
pub const MAX_DOC_BYTES: usize = 64 * 1024 * 1024;
/// Hard cap on the number of blocks.
pub const MAX_BLOCKS: usize = 1_000_000;
/// Max length of a vault relative path.
pub const MAX_PATH_BYTES: usize = 1024;
/// Max nesting depth of folders in a vault.
pub const MAX_FOLDER_DEPTH: usize = 32;

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
/// What the model refuses: an edit out of the document, or input over its limits.
pub enum ModelError {
    #[error("no block {0} (the document has {1})")]
    /// Block `.0` doesn't exist in a document of `.1` blocks.
    NoBlock(usize, usize),
    #[error("offset {off} is past the end of block {block} ({len} bytes)")]
    /// An offset beyond the block's last byte.
    PastEnd {
        /// The block.
        block: usize,
        /// The offset.
        off: usize,
        /// The length of the block, in bytes.
        len: usize,
    },
    #[error("offset {off} of block {block} is inside a character")]
    /// An offset in the middle of a UTF-8 sequence.
    NotCharBoundary {
        /// The block.
        block: usize,
        /// The offset.
        off: usize,
    },
    #[error("the document would exceed {0} bytes")]
    /// The edit would pass [`MAX_DOC_BYTES`], here `.0`.
    TooLarge(usize),
    #[error("invalid document: {0}")]
    /// A document broken in itself (loaded from a hostile file, say).
    Invalid(String),
    #[error("invalid vault path `{0}`: {1}")]
    /// Path `.0` breaks a rule of [`VaultPath`], given by `.1`.
    InvalidPath(String, String),
}

/// The model's result.
pub type Result<T> = std::result::Result<T, ModelError>;

/// A place in the document: a block index and a byte offset at a character boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Pos {
    /// The block's index in [`Document::blocks`].
    pub block: usize,
    /// A byte offset in the block's text, on a character boundary.
    pub off: usize,
}

impl Pos {
    /// The position `off` bytes into block `block`. Nothing is checked here: edits check it.
    pub const fn new(block: usize, off: usize) -> Self {
        Pos { block, off }
    }
}

/// The semantic kind of a block in Markdown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlockKind {
    #[default]
    /// A paragraph's line, or an empty one.
    Normal,
    /// `# `.
    Heading1,
    /// `## `.
    Heading2,
    /// `### `.
    Heading3,
    /// `#### `.
    Heading4,
    /// `##### `.
    Heading5,
    /// `###### `.
    Heading6,
    /// `> `.
    Quote,
    /// A line of a code fence, its two fences included.
    CodeBlock,
    /// `- `, `* ` or `+ `.
    ListBullet,
    /// `1. ` or `1) `.
    ListNumbered,
    /// `- [ ] `, or `- [x] ` when `checked`.
    ListTask {
        #[serde(default)]
        /// The box is ticked.
        checked: bool,
    },
}

impl BlockKind {
    /// A bullet, numbered or to-do item.
    pub fn is_list_item(self) -> bool {
        matches!(self, BlockKind::ListBullet | BlockKind::ListNumbered | BlockKind::ListTask { .. })
    }

    /// Heading level if this block is a heading (1..=6), or `None`.
    pub const fn heading_level(self) -> Option<u8> {
        match self {
            BlockKind::Heading1 => Some(1),
            BlockKind::Heading2 => Some(2),
            BlockKind::Heading3 => Some(3),
            BlockKind::Heading4 => Some(4),
            BlockKind::Heading5 => Some(5),
            BlockKind::Heading6 => Some(6),
            _ => None,
        }
    }
}

/// One line of the note. `text` is the Markdown source line, verbatim (`- [ ] buy milk`,
/// `## Plan`): offsets point into it, and saving writes it back unchanged. `kind` is derived
/// from the text (see [`line::classify`]) and kept in sync by [`Document::reclassify`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    /// The line, without its line ending.
    pub text: String,
    #[serde(default)]
    /// What the text makes it: see [`line::classify`].
    pub kind: BlockKind,
    /// View state, never saved: a heading's section is folded; on a callout's first line (a
    /// quote), the reader flipped the fold its source asks for (`[!type]-` / `[!type]+`).
    #[serde(default)]
    pub folded: bool,
}

impl Block {
    /// The line `text`, of [`BlockKind::Normal`] until it is classified.
    pub fn new(text: impl Into<String>) -> Self {
        Block { text: text.into(), ..Block::default() }
    }

    /// A block whose kind is already known (code-fence lines, built by a command). The kind is
    /// recomputed by the next [`Document::reclassify`] anyway.
    pub fn with_kind(text: impl Into<String>, kind: BlockKind) -> Self {
        Block { text: text.into(), kind, ..Block::default() }
    }

    /// Byte offset where the content starts, after the line's Markdown prefix (`0` in a code
    /// block, whose lines have no prefix).
    pub fn content_start(&self) -> usize {
        match self.kind {
            BlockKind::CodeBlock => 0,
            _ => line::classify(&self.text).prefix_len,
        }
    }

    /// The text after the line's Markdown prefix.
    pub fn content(&self) -> &str {
        self.text.get(self.content_start()..).unwrap_or(&self.text)
    }
}

/// How the note's file was written, so saving reproduces it byte for byte: line endings, byte
/// order mark, final newline, and the frontmatter as it was (comments, lists, quoting).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceStyle {
    /// `\r\n` line endings instead of `\n`.
    pub crlf: bool,
    /// The file started with a UTF-8 byte order mark.
    pub bom: bool,
    /// The last line ended with a line break.
    pub final_newline: bool,
    /// The frontmatter lines as read, delimiters included (`None`: the note had none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frontmatter: Option<Vec<String>>,
    /// The file ended on the frontmatter's closing `---`, without a line break after it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ends_in_frontmatter: bool,
}

impl Default for SourceStyle {
    fn default() -> Self {
        SourceStyle { crlf: false, bom: false, final_newline: true, frontmatter: None, ends_in_frontmatter: false }
    }
}

/// A bidirection wikilink reference: `[[Target#Heading|Alias]]`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WikiLink {
    /// Note title or relative path target (without `.md` extension).
    pub target: String,
    /// Optional heading anchor inside the target note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    /// Optional custom display alias.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
}

impl WikiLink {
    /// `[[target]]`.
    pub fn new(target: impl Into<String>) -> Self {
        WikiLink { target: target.into(), heading: None, alias: None }
    }

    /// `[[target|alias]]`.
    pub fn with_alias(target: impl Into<String>, alias: impl Into<String>) -> Self {
        WikiLink { target: target.into(), heading: None, alias: Some(alias.into()) }
    }

    /// `[[target#heading]]`.
    pub fn with_heading(target: impl Into<String>, heading: impl Into<String>) -> Self {
        WikiLink { target: target.into(), heading: Some(heading.into()), alias: None }
    }

    /// The text to display for this link (alias if present, target otherwise).
    pub fn display_text(&self) -> &str {
        if let Some(alias) = &self.alias { alias.as_str() } else { self.target.as_str() }
    }
}

/// A normalized, safe relative path inside a Vault.
///
/// Guaranteed invariants:
/// - UTF-8, `/` separated, never empty, never starts or ends with `/`.
/// - Never contains `..` or `.` components.
/// - Never contains backslashes or null bytes.
/// - Length capped by `MAX_PATH_BYTES` and nesting capped by `MAX_FOLDER_DEPTH`.
///
/// Shared, not copied, when cloned: the link index holds each note's path in a dozen places
/// (200,000 links on a big vault), each a clone.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct VaultPath(Arc<str>);

impl VaultPath {
    /// `raw` cleaned up, or why it can't be a path in a vault.
    pub fn new(raw: &str) -> Result<Self> {
        let clean = normalize_vault_path(raw)?;
        Ok(VaultPath(clean.into()))
    }

    /// The path, `/` separated.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this is the default value: [`VaultPath::new`] never makes an empty path.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Note title / base name without folder and without `.md` extension.
    pub fn note_name(&self) -> &str {
        let file = self.0.rsplit('/').next().unwrap_or(&self.0);
        file.strip_suffix(".md").unwrap_or(file)
    }

    /// Whether this file ends with `.md`.
    pub fn is_markdown(&self) -> bool {
        self.0.ends_with(".md")
    }

    /// The folder it is in, `/` separated (`""` at the vault's root).
    pub fn folder(&self) -> &str {
        split_folder(&self.0).0
    }

    /// Its file's name, extension included (`Note.md`).
    pub fn file_name(&self) -> &str {
        split_folder(&self.0).1
    }

    /// Parent folder path, or `None` if this path is at the vault root.
    pub fn parent(&self) -> Option<VaultPath> {
        let idx = self.0.rfind('/')?;
        let p = self.0.get(..idx)?;
        Some(VaultPath(p.into()))
    }
}

impl std::fmt::Display for VaultPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A `/` separated path cut before its last name: `("a/b", "Note.md")`; `("", "Note.md")` at
/// the vault's root.
pub fn split_folder(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// A file's name cut before its extension: `("Note", "md")`; `("README", "")` without one. A
/// leading dot starts a hidden file's name (`.env`), not its extension.
pub fn split_extension(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => (stem, ext),
        _ => (name, ""),
    }
}

/// The characters a note's or folder's name can't hold, as in Obsidian: `/` and `\` separate
/// folders, and the others are refused by Windows (a vault synced there must still open).
pub const FORBIDDEN_NAME_CHARS: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// The first character of `name` (one file or folder name, no folders) that a name can't hold.
pub fn forbidden_name_char(name: &str) -> Option<char> {
    name.chars().find(|c| FORBIDDEN_NAME_CHARS.contains(c) || c.is_control())
}

fn normalize_vault_path(raw: &str) -> Result<String> {
    if raw.is_empty() {
        return Err(ModelError::InvalidPath(raw.into(), "path cannot be empty".into()));
    }
    if raw.len() > MAX_PATH_BYTES {
        return Err(ModelError::InvalidPath(raw.into(), format!("exceeds {MAX_PATH_BYTES} bytes")));
    }
    if raw.contains('\0') {
        return Err(ModelError::InvalidPath(raw.into(), "contains null bytes".into()));
    }
    if raw.contains('\\') {
        return Err(ModelError::InvalidPath(raw.into(), "use '/' as path separator".into()));
    }

    let trimmed = raw.trim_matches('/');
    if trimmed.is_empty() {
        return Err(ModelError::InvalidPath(raw.into(), "path cannot be root only".into()));
    }

    let mut parts = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(ModelError::InvalidPath(raw.into(), "parent dir '..' is forbidden".into()));
        }
        if seg.contains(':') {
            return Err(ModelError::InvalidPath(raw.into(), "drive prefix or ':' is forbidden".into()));
        }
        parts.push(seg);
        if parts.len() > MAX_FOLDER_DEPTH {
            return Err(ModelError::InvalidPath(raw.into(), format!("exceeds max depth of {MAX_FOLDER_DEPTH}")));
        }
    }

    if parts.is_empty() {
        return Err(ModelError::InvalidPath(raw.into(), "path is empty".into()));
    }

    Ok(parts.join("/"))
}

/// Metadata attached to a note in the vault.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteMeta {
    /// Where the note is.
    pub path: VaultPath,
    /// Its title.
    pub title: String,
    #[serde(default)]
    /// Its tags.
    pub tags: Vec<String>,
    #[serde(default)]
    /// The notes it links to.
    pub links: Vec<WikiLink>,
    #[serde(default)]
    /// Its properties, as text.
    pub frontmatter: BTreeMap<String, String>,
}

/// An entry in the vault's hierarchical file tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum VaultItem {
    /// A folder and what is in it.
    Folder {
        /// Where it is.
        path: VaultPath,
        /// Its name, for the file tree.
        name: String,
        /// What it holds.
        children: Vec<VaultItem>,
    },
    /// A note.
    Note {
        /// Where it is.
        path: VaultPath,
        /// Its name, for the file tree.
        name: String,
        #[serde(default)]
        /// The file's size.
        size_bytes: usize,
    },
}

impl VaultItem {
    /// Where the entry is.
    pub fn path(&self) -> &VaultPath {
        match self {
            VaultItem::Folder { path, .. } | VaultItem::Note { path, .. } => path,
        }
    }

    /// The entry's name, for the file tree.
    pub fn name(&self) -> &str {
        match self {
            VaultItem::Folder { name, .. } | VaultItem::Note { name, .. } => name.as_str(),
        }
    }

    /// This entry, then everything below it, depth first in the explorer's order. Without
    /// recursion: a tree of any depth can't overflow the stack.
    pub fn walk(&self) -> impl Iterator<Item = &VaultItem> {
        let mut stack = vec![self];
        std::iter::from_fn(move || {
            let item = stack.pop()?;
            if let VaultItem::Folder { children, .. } = item {
                stack.extend(children.iter().rev());
            }
            Some(item)
        })
    }

    /// The files below (notes, and the other files the scan kept), in [`VaultItem::walk`]'s order.
    pub fn notes(&self) -> impl Iterator<Item = &VaultPath> {
        self.walk().filter_map(|i| match i {
            VaultItem::Note { path, .. } => Some(path),
            VaultItem::Folder { .. } => None,
        })
    }

    /// The folders below this one (itself left out), in [`VaultItem::walk`]'s order.
    pub fn folders(&self) -> impl Iterator<Item = &VaultPath> {
        self.walk().skip(1).filter_map(|i| match i {
            VaultItem::Folder { path, .. } => Some(path),
            VaultItem::Note { .. } => None,
        })
    }
}

/// A frontmatter property's value, as the file holds it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PropValue {
    /// One value, unquoted: a text, a number, a date, `true`.
    Text(String),
    /// A list (`[a, b]` or `- item` lines).
    List(Vec<String>),
    /// What properties don't edit (a nested map, a block of text): the entry's lines as
    /// written, its key included, kept as they are.
    Other {
        /// Those lines.
        raw: String,
    },
}

impl PropValue {
    /// The value as one text: a list joined with `, `.
    pub fn text(&self) -> String {
        match self {
            PropValue::Text(t) => t.clone(),
            PropValue::List(items) => items.join(", "),
            PropValue::Other { raw } => raw.clone(),
        }
    }

    /// The value as a list: a text holds its comma-separated parts (`tags: a, b` is a list in
    /// Obsidian too).
    pub fn items(&self) -> Vec<String> {
        match self {
            PropValue::Text(t) => t.split(',').map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect(),
            PropValue::List(items) => items.clone(),
            PropValue::Other { .. } => Vec::new(),
        }
    }
}

impl From<&str> for PropValue {
    fn from(t: &str) -> Self {
        PropValue::Text(t.to_string())
    }
}

impl From<String> for PropValue {
    fn from(t: String) -> Self {
        PropValue::Text(t)
    }
}

/// The document represents the active note in the workspace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    #[serde(default)]
    /// Its title.
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Where it is in the vault, when it is in one.
    pub path: Option<VaultPath>,
    #[serde(default)]
    /// The properties of its frontmatter.
    pub frontmatter: BTreeMap<String, PropValue>,
    /// Its lines, shared with the snapshots of undo: see [`Block`].
    pub blocks: Vec<Arc<Block>>,
    /// How the file was written (formats read it and write it back).
    #[serde(default)]
    pub source: SourceStyle,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// One empty block: a document is never empty.
    pub fn new() -> Self {
        Document {
            title: String::new(),
            path: None,
            frontmatter: BTreeMap::new(),
            blocks: vec![Arc::new(Block::default())],
            source: SourceStyle::default(),
        }
    }

    /// A property's value as one text.
    pub fn property(&self, key: &str) -> Option<String> {
        self.frontmatter.get(key).map(PropValue::text)
    }

    /// One block per line, kinds derived from the Markdown of each line.
    pub fn from_text(text: &str) -> Result<Self> {
        let mut d = Document::new();
        d.set_text(text)?;
        Ok(d)
    }

    /// Recompute every block's kind from its text and the code fences before it. Blocks whose
    /// kind is unchanged are not touched (undo snapshots keep sharing them). `Session::run` calls
    /// this after every command; formats call it after reading.
    pub fn reclassify(&mut self) {
        let fences = self.fences();
        let mut fence = fences.iter().peekable();
        for (i, b) in self.blocks.iter_mut().enumerate() {
            while fence.next_if(|f| f.lines.end <= i).is_some() {}
            let in_code = fence.peek().is_some_and(|f| f.lines.contains(&i));
            let kind = if in_code { BlockKind::CodeBlock } else { line::classify(&b.text).kind };
            set_kind(b, kind);
        }
    }

    /// [`Document::reclassify`] after an edit of `before` (the document as it was, classified;
    /// its blocks are shared with this one where unchanged): only the lines that changed, and
    /// those after them a fence opened or closed there reaches. A keystroke in a note of
    /// 200,000 lines classifies a few lines, not all of them.
    pub fn reclassify_changed(&mut self, before: &[Arc<Block>]) {
        let (old, new) = (before, &self.blocks);
        let start = old.iter().zip(new).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
        let room = old.len().min(new.len()).saturating_sub(start);
        let end = old.iter().rev().zip(new.iter().rev()).take(room).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
        let changed = start..new.len().saturating_sub(end);
        if changed.is_empty() && old.len() == new.len() {
            return;
        }
        self.reclassify_range(changed);
    }

    /// [`Document::reclassify`] when only the lines `changed` were edited, added or removed
    /// (the others keep the kinds a full pass gave them). The fence state before `changed` is
    /// read from the kinds above it; the pass goes on past `changed` until a line that is
    /// outside a code block both before and after the edit: from there on nothing can differ.
    pub fn reclassify_range(&mut self, changed: Range<usize>) {
        let n = self.blocks.len();
        let from = changed.start.min(n);
        // The code lines just above: their first one opened a fence outside any code block.
        let mut top = from;
        while top > 0 && self.blocks.get(top - 1).is_some_and(|b| b.kind == BlockKind::CodeBlock) {
            top -= 1;
        }
        let mut open: Option<(u8, usize)> = None;
        for b in self.blocks.get(top..from).unwrap_or(&[]) {
            open = next_fence(open, &b.text).1;
        }
        for i in from..n {
            let Some(b) = self.blocks.get_mut(i) else { break };
            // An unchanged line outside code, before the edit (its kind says) and after it:
            // the rest is as the full pass left it.
            if i >= changed.end
                && open.is_none()
                && b.kind != BlockKind::CodeBlock
                && line::fence_open(&b.text).is_none()
            {
                break;
            }
            let (in_code, next) = next_fence(open, &b.text);
            open = next;
            let kind = if in_code { BlockKind::CodeBlock } else { line::classify(&b.text).kind };
            set_kind(b, kind);
        }
    }

    /// The way line `i` shows: its own, else the way of the lines before it
    /// ([`line::carried`]); a code block's lines show left to right whatever they hold (they
    /// still count for the lines after them), as in Obsidian 1.15.1.
    pub fn direction(&self, i: usize) -> line::Direction {
        if self.blocks.get(i).is_none_or(|b| b.kind == BlockKind::CodeBlock) {
            return line::Direction::Ltr;
        }
        let before = self.blocks.get(..=i).unwrap_or_default();
        before.iter().rev().find_map(|b| line::direction(&b.text)).unwrap_or(line::Direction::Ltr)
    }

    /// The fenced code blocks ([`line::fences`]).
    pub fn fences(&self) -> Vec<line::Fence> {
        line::fences(self.blocks.iter().map(|b| b.text.as_str()))
    }

    /// Move the lines `lines` past the line above or below them, which goes to their other
    /// side. `false`: they are at that end of the note, or there are no such lines.
    pub fn move_lines(&mut self, lines: Range<usize>, down: bool) -> bool {
        let span =
            if down { lines.start..lines.end.saturating_add(1) } else { lines.start.saturating_sub(1)..lines.end };
        let moves = !lines.is_empty() && (down || lines.start > 0);
        match self.blocks.get_mut(span).filter(|_| moves) {
            Some(span) if down => span.rotate_right(1),
            Some(span) => span.rotate_left(1),
            None => return false,
        }
        true
    }

    /// Line `i`, if there is one.
    pub fn block(&self, i: usize) -> Option<&Block> {
        self.blocks.get(i).map(|b| b.as_ref())
    }

    fn block_mut(&mut self, i: usize) -> Result<&mut Block> {
        let n = self.blocks.len();
        self.blocks.get_mut(i).map(Arc::make_mut).ok_or(ModelError::NoBlock(i, n))
    }

    /// The bytes of all the lines, line endings left out.
    pub fn len_bytes(&self) -> usize {
        self.blocks.iter().map(|b| b.text.len()).fold(0usize, usize::saturating_add)
    }

    /// The start of the note.
    pub fn start(&self) -> Pos {
        Pos::new(0, 0)
    }

    /// The end of the note.
    pub fn end(&self) -> Pos {
        let last = self.blocks.len().saturating_sub(1);
        Pos::new(last, self.block(last).map_or(0, |b| b.text.len()))
    }

    /// `Ok` if `p` names a character boundary of an existing block.
    pub fn check(&self, p: Pos) -> Result<()> {
        let b = self.block(p.block).ok_or(ModelError::NoBlock(p.block, self.blocks.len()))?;
        if p.off > b.text.len() {
            return Err(ModelError::PastEnd { block: p.block, off: p.off, len: b.text.len() });
        }
        if !b.text.is_char_boundary(p.off) {
            return Err(ModelError::NotCharBoundary { block: p.block, off: p.off });
        }
        Ok(())
    }

    /// The nearest valid position to `p` (for selections that outlived an edit).
    pub fn clamp(&self, p: Pos) -> Pos {
        let block = p.block.min(self.blocks.len().saturating_sub(1));
        let Some(b) = self.block(block) else { return Pos::default() };
        let mut off = p.off.min(b.text.len());
        while off > 0 && !b.text.is_char_boundary(off) {
            off = off.saturating_sub(1);
        }
        Pos::new(block, off)
    }

    /// The position one character before `p` (crossing block ends), or `None` at the start.
    pub fn prev(&self, p: Pos) -> Option<Pos> {
        let b = self.block(p.block)?;
        if p.off > 0 {
            let before = b.text.get(..p.off)?;
            let len = before.chars().next_back()?.len_utf8();
            return Some(Pos::new(p.block, p.off - len));
        }
        let prev = p.block.checked_sub(1)?;
        Some(Pos::new(prev, self.block(prev)?.text.len()))
    }

    /// The position one character after `p` (crossing block ends), or `None` at the end.
    pub fn next(&self, p: Pos) -> Option<Pos> {
        let b = self.block(p.block)?;
        if p.off < b.text.len() {
            let len = b.text.get(p.off..)?.chars().next()?.len_utf8();
            return Some(Pos::new(p.block, p.off + len));
        }
        let next = p.block.checked_add(1)?;
        self.block(next).map(|_| Pos::new(next, 0))
    }

    /// Insert `text` at `p`; `\n` starts a new block (which keeps the current block's kind).
    /// Returns the position after the inserted text.
    pub fn insert_text(&mut self, p: Pos, text: &str) -> Result<Pos> {
        self.check(p)?;
        if self.len_bytes().saturating_add(text.len()) > MAX_DOC_BYTES {
            return Err(ModelError::TooLarge(MAX_DOC_BYTES));
        }
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut parts = text.split('\n');
        let first = parts.next().unwrap_or("");
        let rest: Vec<&str> = parts.collect();
        if self.blocks.len().saturating_add(rest.len()) > MAX_BLOCKS {
            return Err(ModelError::TooLarge(MAX_DOC_BYTES));
        }
        let b = self.block_mut(p.block)?;
        if rest.is_empty() {
            b.text.insert_str(p.off, first);
            return Ok(Pos::new(p.block, p.off + first.len()));
        }
        let tail = b.text.split_off(p.off);
        b.text.push_str(first);
        // The kind of new lines comes from their text at the next `reclassify`.
        let template = Block { text: String::new(), kind: b.kind, folded: false };
        let mut at = p.block;
        let mut end = Pos::new(p.block, 0);
        let count = rest.len();
        for (i, piece) in rest.into_iter().enumerate() {
            at += 1;
            let mut nb = template.clone();
            nb.text.push_str(piece);
            let off = nb.text.len();
            if i + 1 == count {
                nb.text.push_str(&tail);
            }
            self.blocks.insert(at, Arc::new(nb));
            end = Pos::new(at, off);
        }
        Ok(end)
    }

    /// Delete the text between `a` and `b` (any order), joining blocks. Returns the start.
    pub fn delete_range(&mut self, a: Pos, b: Pos) -> Result<Pos> {
        self.check(a)?;
        self.check(b)?;
        let (s, e) = if a <= b { (a, b) } else { (b, a) };
        if s == e {
            return Ok(s);
        }
        if s.block == e.block {
            let blk = self.block_mut(s.block)?;
            blk.text.replace_range(s.off..e.off, "");
            return Ok(s);
        }
        let tail = self.block(e.block).and_then(|blk| blk.text.get(e.off..)).unwrap_or("").to_string();
        let first = self.block_mut(s.block)?;
        first.text.truncate(s.off);
        first.text.push_str(&tail);
        self.blocks.drain(s.block + 1..=e.block);
        Ok(s)
    }

    /// The plain text between `a` and `b` (blocks joined with `\n`).
    pub fn text_range(&self, a: Pos, b: Pos) -> Result<String> {
        self.check(a)?;
        self.check(b)?;
        let (s, e) = if a <= b { (a, b) } else { (b, a) };
        let mut out = String::new();
        for i in s.block..=e.block {
            let t = self.block(i).map_or("", |blk| blk.text.as_str());
            let from = if i == s.block { s.off } else { 0 };
            let to = if i == e.block { e.off } else { t.len() };
            out.push_str(t.get(from..to).unwrap_or(""));
            if i != e.block {
                out.push('\n');
            }
        }
        Ok(out)
    }

    /// The note's lines joined by `\n`, Markdown and all.
    pub fn plain_text(&self) -> String {
        self.blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join("\n")
    }

    /// Replace everything with `text` (one block per line).
    pub fn set_text(&mut self, text: &str) -> Result<()> {
        if text.len() > MAX_DOC_BYTES {
            return Err(ModelError::TooLarge(MAX_DOC_BYTES));
        }
        let mut d = Document {
            title: std::mem::take(&mut self.title),
            path: self.path.clone(),
            frontmatter: std::mem::take(&mut self.frontmatter),
            blocks: vec![Arc::new(Block::default())],
            source: std::mem::take(&mut self.source),
        };
        d.insert_text(Pos::default(), text)?;
        d.reclassify();
        *self = d;
        Ok(())
    }

    /// Apply `f` to every block touched by `a..b`.
    pub fn update_blocks(&mut self, a: Pos, b: Pos, mut f: impl FnMut(&mut Block)) -> Result<()> {
        self.check(a)?;
        self.check(b)?;
        let (s, e) = if a <= b { (a, b) } else { (b, a) };
        for i in s.block..=e.block {
            f(self.block_mut(i)?);
        }
        Ok(())
    }

    /// Words of content: list markers, heading hashes and quote marks don't count.
    pub fn word_count(&self) -> usize {
        self.blocks.iter().map(|b| block_words(b)).fold(0usize, usize::saturating_add)
    }

    /// Re-establish the invariants after an operation that may have broken them.
    pub fn ensure_nonempty(&mut self) {
        if self.blocks.is_empty() {
            self.blocks.push(Arc::new(Block::default()));
        }
    }

    /// Check the invariants of a document that came from outside (a file).
    pub fn validate(&self) -> Result<()> {
        if self.blocks.is_empty() {
            return Err(ModelError::Invalid("no block".into()));
        }
        if self.blocks.len() > MAX_BLOCKS || self.len_bytes() > MAX_DOC_BYTES {
            return Err(ModelError::TooLarge(MAX_DOC_BYTES));
        }
        if self.blocks.iter().any(|b| b.text.contains('\n')) {
            return Err(ModelError::Invalid("a block holds a line break".into()));
        }
        Ok(())
    }
}

/// Give a block its kind. Blocks whose kind is unchanged are not touched (undo snapshots
/// keep sharing them).
fn set_kind(b: &mut Arc<Block>, kind: BlockKind) {
    let folds = kind.heading_level().is_some() || kind == BlockKind::Quote || kind.is_list_item();
    if b.kind != kind || (b.folded && !folds) {
        let m = Arc::make_mut(b);
        m.kind = kind;
        // Only a heading or a list item folds (and a callout's first line, a quote, flips its fold):
        // a line that stopped being one unfolds.
        m.folded &= folds;
    }
}

/// One line through [`line::fences`]' rule: whether it is part of a code block, and the fence
/// open after it.
fn next_fence(open: Option<(u8, usize)>, text: &str) -> (bool, Option<(u8, usize)>) {
    match open {
        Some(f) if line::fence_closes(text, f) => (true, None),
        Some(f) => (true, Some(f)),
        None => match line::fence_open(text) {
            Some(f) => (true, Some(f)),
            None => (false, None),
        },
    }
}

fn block_words(b: &Block) -> usize {
    b.content().split_whitespace().count()
}

/// [`Document::word_count`], kept up to date for a document shown at every frame (the status
/// bar): only the lines that changed since the last count are counted again, found by their
/// blocks' addresses (as a note's structure is kept). It holds the blocks it counted, so an
/// address can't be reused by a new block meanwhile.
#[derive(Debug, Default)]
pub struct WordCounter {
    blocks: Vec<Arc<Block>>,
    counts: Vec<usize>,
    total: usize,
}

impl WordCounter {
    /// The document's word count.
    pub fn count(&mut self, doc: &Document) -> usize {
        let (old, new) = (&self.blocks, &doc.blocks);
        let start = old.iter().zip(new).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
        let room = old.len().min(new.len()).saturating_sub(start);
        let end = old.iter().rev().zip(new.iter().rev()).take(room).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
        let (gone, came) = (start..old.len().saturating_sub(end), start..new.len().saturating_sub(end));
        if gone.is_empty() && came.is_empty() {
            return self.total;
        }
        let was: usize = self.counts.get(gone.clone()).unwrap_or(&[]).iter().fold(0, |a, &n| a.saturating_add(n));
        let counted: Vec<usize> = new.get(came.clone()).unwrap_or(&[]).iter().map(|b| block_words(b)).collect();
        let now = counted.iter().fold(0usize, |a, &n| a.saturating_add(n));
        self.total = self.total.saturating_sub(was).saturating_add(now);
        if gone.end <= self.counts.len() && gone.end <= self.blocks.len() {
            self.counts.splice(gone.clone(), counted);
            self.blocks.splice(gone, new.get(came).unwrap_or(&[]).iter().cloned());
        } else {
            self.blocks = new.clone();
            self.counts = new.iter().map(|b| block_words(b)).collect();
            self.total = self.counts.iter().fold(0, |a, &n| a.saturating_add(n));
        }
        self.total
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_code_block_shows_left_to_right_and_counts_for_the_lines_after() {
        use super::line::Direction::{Ltr, Rtl};
        let doc = super::Document::from_text("שלום\n```\nשלום\n```\n123").unwrap_or_default();
        let ways: Vec<super::line::Direction> = (0..doc.blocks.len()).map(|i| doc.direction(i)).collect();
        assert_eq!(ways, [Rtl, Ltr, Ltr, Ltr, Rtl]);
    }

    proptest::proptest! {
        /// Classifying only what an edit changed gives what classifying every line gives.
        #[test]
        fn reclassifying_what_changed_is_reclassifying_everything(
            lines in proptest::collection::vec(proptest::prop_oneof![
                proptest::strategy::Just("```"), proptest::strategy::Just("~~~"), proptest::strategy::Just("```rust"),
                proptest::strategy::Just("# h"), proptest::strategy::Just("- item"), proptest::strategy::Just("text"),
                proptest::strategy::Just("> q"), proptest::strategy::Just(""), proptest::strategy::Just("````"),
            ], 0..20),
            at in 0usize..24, off in 0usize..8, insert in proptest::prop_oneof![
                proptest::strategy::Just("```"), proptest::strategy::Just("\n```\n"), proptest::strategy::Just("x"),
                proptest::strategy::Just("\n"), proptest::strategy::Just("# "), proptest::strategy::Just("~~~\nz"),
                proptest::strategy::Just("`"),
            ],
            delete in 0usize..4,
        ) {
            let before = Document::from_text(&lines.join("\n")).unwrap_or_default();
            let mut edited = before.clone();
            let b = at.min(edited.blocks.len().saturating_sub(1));
            let len = edited.blocks.get(b).map_or(0, |x| x.text.len());
            let p = Pos::new(b, off.min(len));
            if delete > 0 {
                let e = (b + delete).min(edited.blocks.len().saturating_sub(1));
                let _ = edited.delete_range(p, Pos::new(e, 0));
            }
            let _ = edited.insert_text(p, insert);
            let mut full = edited.clone();
            full.reclassify();
            edited.reclassify_changed(&before.blocks);
            let kinds = |d: &Document| d.blocks.iter().map(|b| (b.kind, b.folded)).collect::<Vec<_>>();
            proptest::prop_assert_eq!(kinds(&edited), kinds(&full));
        }
    }

    #[test]
    fn the_word_counter_follows_edits_as_a_full_count_would() {
        let mut doc = Document::from_text("# Title here\n- one two\n\nthree four five").unwrap_or_default();
        let mut wc = WordCounter::default();
        assert_eq!(wc.count(&doc), doc.word_count());
        let _ = doc.insert_text(Pos::new(3, 0), "six seven ");
        assert_eq!(wc.count(&doc), doc.word_count());
        let _ = doc.insert_text(Pos::new(1, 9), "\nnew line words");
        assert_eq!(wc.count(&doc), doc.word_count());
        let _ = doc.delete_range(Pos::new(0, 0), Pos::new(2, 3));
        assert_eq!(wc.count(&doc), doc.word_count());
        let other = Document::from_text("a b").unwrap_or_default();
        assert_eq!(wc.count(&other), 2);
        assert_eq!(wc.count(&doc), doc.word_count());
    }

    use super::*;
    use proptest::prelude::*;

    #[test]
    fn names_refuse_separators_and_windows_characters() {
        assert_eq!(forbidden_name_char("Notes du jour"), None);
        assert_eq!(forbidden_name_char("a/b"), Some('/'));
        assert_eq!(forbidden_name_char("Ouverture : toujours pas"), Some(':'));
        assert_eq!(forbidden_name_char(r"back\slash"), Some('\\'));
        assert_eq!(forbidden_name_char("new\nline"), Some('\n'));
    }

    #[test]
    fn insert_split_and_join() {
        let mut d = Document::new();
        let end = d.insert_text(Pos::default(), "Hello\nWorld").unwrap();
        assert_eq!(d.blocks.len(), 2);
        assert_eq!(end, Pos::new(1, 5));
        d.delete_range(Pos::new(0, 5), Pos::new(1, 0)).unwrap();
        assert_eq!(d.plain_text(), "HelloWorld");
    }

    #[test]
    fn hostile_positions_are_errors() {
        let mut d = Document::from_text("é").unwrap();
        assert!(matches!(d.insert_text(Pos::new(0, 1), "x"), Err(ModelError::NotCharBoundary { .. })));
        assert!(matches!(d.insert_text(Pos::new(9, 0), "x"), Err(ModelError::NoBlock(9, 1))));
        assert!(matches!(d.delete_range(Pos::new(0, 0), Pos::new(0, 99)), Err(ModelError::PastEnd { .. })));
        assert_eq!(d.clamp(Pos::new(7, 99)), Pos::new(0, 2));
    }

    #[test]
    fn snapshots_share_untouched_blocks() {
        let mut d = Document::from_text("a\nb").unwrap();
        let snapshot = d.clone();
        d.insert_text(Pos::new(0, 1), "!").unwrap();
        assert!(Arc::ptr_eq(&d.blocks[1], &snapshot.blocks[1]), "block 1 was not copied");
        assert!(!Arc::ptr_eq(&d.blocks[0], &snapshot.blocks[0]));
    }

    #[test]
    fn kinds_follow_the_text_and_code_fences() {
        let mut d = Document::from_text("# T\n- a\n```\n# not a heading\n```\n> q").unwrap();
        let kinds: Vec<BlockKind> = d.blocks.iter().map(|b| b.kind).collect();
        use BlockKind::*;
        assert_eq!(kinds, vec![Heading1, ListBullet, CodeBlock, CodeBlock, CodeBlock, Quote]);
        assert_eq!(d.block(1).unwrap().content(), "a");
        assert_eq!(d.block(3).unwrap().content(), "# not a heading");
        // Editing a line re-derives its kind; untouched blocks stay shared.
        let before = d.clone();
        d.insert_text(Pos::new(1, 0), "#").unwrap();
        d.delete_range(Pos::new(1, 1), Pos::new(1, 2)).unwrap();
        d.reclassify();
        assert_eq!(d.block(1).unwrap().kind, Heading1);
        assert!(Arc::ptr_eq(&d.blocks[0], &before.blocks[0]));
        assert_eq!(d.word_count(), 9);
    }

    #[test]
    fn json_round_trip() {
        let mut d = Document::from_text("Title\nBody").unwrap();
        d.path = Some(VaultPath::new("notes/daily.md").unwrap());
        d.frontmatter.insert("tag".into(), "project".into());
        let json_str = serde_json::to_string(&d).unwrap();
        let back: Document = serde_json::from_str(&json_str).unwrap();
        assert_eq!(d, back);
    }

    #[test]
    fn a_vault_path_names_its_folder_and_its_file() {
        let p = VaultPath::new("a/b/Note.md").unwrap();
        assert_eq!((p.folder(), p.file_name()), ("a/b", "Note.md"));
        let top = VaultPath::new("Note.md").unwrap();
        assert_eq!((top.folder(), top.file_name()), ("", "Note.md"));
        assert_eq!(split_folder("a/b/Note.md"), ("a/b", "Note.md"));
        assert_eq!(split_folder("Note.md"), ("", "Note.md"));
        assert_eq!(split_extension("Note.md"), ("Note", "md"));
        assert_eq!(split_extension("archive.tar.gz"), ("archive.tar", "gz"));
        assert_eq!(split_extension("README"), ("README", ""));
        // A leading dot starts a hidden file's name, not its extension.
        assert_eq!(split_extension(".env"), (".env", ""));
        assert_eq!(split_extension("trailing."), ("trailing.", ""));
    }

    #[test]
    fn walking_a_tree_meets_each_entry_in_the_explorers_order() {
        let path = |p: &str| VaultPath::new(p).unwrap();
        let note =
            |p: &str| VaultItem::Note { path: path(p), name: p.rsplit('/').next().unwrap().into(), size_bytes: 0 };
        let folder = |p: &str, children| VaultItem::Folder { path: path(p), name: p.into(), children };
        let tree = VaultItem::Folder {
            path: VaultPath::default(),
            name: String::new(),
            children: vec![folder("a", vec![note("a/1.md"), folder("a/b", vec![note("a/b/2.md")])]), note("3.md")],
        };
        let seen: Vec<&str> = tree.walk().skip(1).map(|i| i.path().as_str()).collect();
        assert_eq!(seen, ["a", "a/1.md", "a/b", "a/b/2.md", "3.md"]);
        let notes: Vec<&str> = tree.notes().map(VaultPath::as_str).collect();
        assert_eq!(notes, ["a/1.md", "a/b/2.md", "3.md"]);
        let folders: Vec<&str> = tree.folders().map(VaultPath::as_str).collect();
        assert_eq!(folders, ["a", "a/b"]);
    }

    #[test]
    fn vault_path_validations() {
        assert!(VaultPath::new("").is_err());
        assert!(VaultPath::new("/").is_err());
        assert!(VaultPath::new("../secret").is_err());
        assert!(VaultPath::new("foo/../bar").is_err());
        assert!(VaultPath::new("foo\\bar").is_err());
        assert!(VaultPath::new("C:foo").is_err());

        let vp = VaultPath::new("folder/sub/note.md").unwrap();
        assert_eq!(vp.as_str(), "folder/sub/note.md");
        assert_eq!(vp.note_name(), "note");
        assert!(vp.is_markdown());
        assert_eq!(vp.parent().unwrap().as_str(), "folder/sub");

        let root_note = VaultPath::new("Readme.md").unwrap();
        assert_eq!(root_note.note_name(), "Readme");
        assert_eq!(root_note.parent(), None);
    }

    #[test]
    fn wikilink_helpers() {
        let l1 = WikiLink::new("Daily Note");
        assert_eq!(l1.display_text(), "Daily Note");

        let l2 = WikiLink::with_alias("Daily Note", "Today");
        assert_eq!(l2.display_text(), "Today");

        let l3 = WikiLink::with_heading("Daily Note", "Tasks");
        assert_eq!(l3.heading.as_deref(), Some("Tasks"));
    }

    #[test]
    fn vault_item_tree() {
        let note = VaultItem::Note {
            path: VaultPath::new("work/meeting.md").unwrap(),
            name: "meeting.md".into(),
            size_bytes: 42,
        };
        assert_eq!(note.name(), "meeting.md");
        assert_eq!(note.path().as_str(), "work/meeting.md");
    }

    #[derive(Debug, Clone)]
    enum Op {
        Insert(usize, usize, String),
        Delete(usize, usize, usize, usize),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            (0..6usize, 0..12usize, "[a-zé\\n ]{0,8}").prop_map(|(b, o, t)| Op::Insert(b, o, t)),
            (0..6usize, 0..12usize, 0..6usize, 0..12usize).prop_map(|(a, b, c, d)| Op::Delete(a, b, c, d)),
        ]
    }

    proptest! {
        /// Any edits at any positions: never a panic, and the document stays valid.
        #[test]
        fn random_edits_never_panic(ops in proptest::collection::vec(op(), 0..40)) {
            let mut d = Document::from_text("début\nmilieu\nfin").unwrap();
            for o in ops {
                let _ = match o {
                    Op::Insert(b, off, t) => d.insert_text(Pos::new(b, off), &t).map(|_| ()),
                    Op::Delete(a, b, c, e) => d.delete_range(Pos::new(a, b), Pos::new(c, e)).map(|_| ()),
                };
                prop_assert!(d.validate().is_ok());
            }
        }

        #[test]
        fn random_vault_paths_never_panic(s in "\\PC{0,100}") {
            let _ = VaultPath::new(&s);
        }
    }
}
