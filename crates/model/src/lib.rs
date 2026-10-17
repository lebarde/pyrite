//! L1: the document model and its edit primitives.
//!
//! A [`Document`] is a list of blocks; each block is shared through an [`Arc`], so cloning the
//! whole document (one undo snapshot) copies pointers, and an edit copies only the block it
//! changes (`Arc::make_mut`). Every primitive checks its positions and returns a [`ModelError`]
//! instead of panicking: positions come from users, files and agents, and are hostile.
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

use serde::{Deserialize, Serialize};

/// Hard cap on the document's text, in bytes: bigger input is refused, not allocated.
pub const MAX_DOC_BYTES: usize = 64 * 1024 * 1024;
/// Hard cap on the number of blocks.
pub const MAX_BLOCKS: usize = 1_000_000;

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum ModelError {
    #[error("no block {0} (the document has {1})")]
    NoBlock(usize, usize),
    #[error("offset {off} is past the end of block {block} ({len} bytes)")]
    PastEnd { block: usize, off: usize, len: usize },
    #[error("offset {off} of block {block} is inside a character")]
    NotCharBoundary { block: usize, off: usize },
    #[error("the document would exceed {0} bytes")]
    TooLarge(usize),
    #[error("invalid document: {0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, ModelError>;

/// A place in the document: a block index and a byte offset at a character boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Pos {
    pub block: usize,
    pub off: usize,
}

impl Pos {
    pub const fn new(block: usize, off: usize) -> Self {
        Pos { block, off }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlockKind {
    #[default]
    Normal,
    Heading1,
    Heading2,
    Quote,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    pub text: String,
    #[serde(default)]
    pub kind: BlockKind,
    #[serde(default)]
    pub bold: bool,
}

impl Block {
    pub fn new(text: impl Into<String>) -> Self {
        Block { text: text.into(), ..Block::default() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    #[serde(default)]
    pub title: String,
    pub blocks: Vec<Arc<Block>>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// One empty block: a document is never empty.
    pub fn new() -> Self {
        Document { title: String::new(), blocks: vec![Arc::new(Block::default())] }
    }

    pub fn from_text(text: &str) -> Result<Self> {
        let mut d = Document::new();
        d.set_text(text)?;
        Ok(d)
    }

    pub fn block(&self, i: usize) -> Option<&Block> {
        self.blocks.get(i).map(|b| b.as_ref())
    }

    fn block_mut(&mut self, i: usize) -> Result<&mut Block> {
        let n = self.blocks.len();
        self.blocks.get_mut(i).map(Arc::make_mut).ok_or(ModelError::NoBlock(i, n))
    }

    pub fn len_bytes(&self) -> usize {
        self.blocks.iter().map(|b| b.text.len()).fold(0usize, usize::saturating_add)
    }

    pub fn start(&self) -> Pos {
        Pos::new(0, 0)
    }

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
            off -= 1;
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
        let template = Block { text: String::new(), kind: b.kind, bold: b.bold };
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

    pub fn plain_text(&self) -> String {
        self.blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join("\n")
    }

    /// Replace everything with `text` (one block per line).
    pub fn set_text(&mut self, text: &str) -> Result<()> {
        if text.len() > MAX_DOC_BYTES {
            return Err(ModelError::TooLarge(MAX_DOC_BYTES));
        }
        let mut d = Document { title: std::mem::take(&mut self.title), blocks: vec![Arc::new(Block::default())] };
        d.insert_text(Pos::default(), text)?;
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

    pub fn word_count(&self) -> usize {
        self.blocks.iter().map(|b| b.text.split_whitespace().count()).sum()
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

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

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
    fn json_round_trip() {
        let d = Document::from_text("Title\nBody").unwrap();
        let back: Document = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert_eq!(d, back);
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
    }
}
