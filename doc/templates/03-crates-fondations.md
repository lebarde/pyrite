# 03 · Les crates de fondation : L0 `geom`, L1 `model`, L2 `formats`

Le bas de la pile : aucune de ces crates ne connaît l'interface, les fichiers du disque ou les
commandes. Elles sont pures, testables en isolation, compilent pour wasm, et **ne paniquent
jamais** : toutes leurs fonctions faillibles rendent un `Result`, toutes les positions et
tailles qui viennent de l'extérieur sont vérifiées.

Le modèle fourni est volontairement minimal (un document = une liste de blocs de texte avec
un style), pour que le squelette compile et que chaque mécanisme (positions, frontières de
caractères, snapshots `Arc` bon marché, limites d'allocation, tests de propriétés) soit visible.
**Remplacez-le par le modèle de votre domaine** (cellules d'un tableur, calques d'un éditeur
d'image, pistes d'un montage…) en gardant les mêmes règles. Voir
[`../doc/04-session-undo-transactions.md`](../doc/04-session-undo-transactions.md).

Règles appliquées ici, à recopier dans vos propres crates :

1. En tête de `lib.rs` : `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic,
   clippy::unimplemented, clippy::todo, clippy::unreachable, clippy::indexing_slicing)]`.
2. Un type d'erreur par crate (`thiserror`), des messages lisibles par un humain **et** par un agent.
3. Les blocs du document sont dans des `Arc` : cloner le document (pour l'annulation) ne copie
   que des pointeurs ; `Arc::make_mut` ne copie que le bloc modifié.
4. Des constantes de plafond (`MAX_DOC_BYTES`…) pour toute taille venue de l'extérieur.
5. Des tests de propriétés (`proptest`) : « n'importe quelle suite d'éditions sur n'importe
   quelles positions ne panique pas et laisse le document valide ».

## L0 · `geom`

<!-- file: crates/geom/Cargo.toml -->
````toml
[package]
name = "{{app}}-geom"
version.workspace = true
edition.workspace = true
license.workspace = true
description = "{{App}} L0: units and measurements"

[dependencies]
thiserror = { workspace = true }

[dev-dependencies]
proptest = { workspace = true }

[lints]
workspace = true
````

<!-- file: crates/geom/src/lib.rs -->
````rust
//! L0: units and measurements. No workspace dependency.
//!
//! Every number that reaches the model from outside (a file, a command parameter, a control
//! request) goes through these helpers: parsed with an error, never assumed finite, clamped to a
//! sane range.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

/// Points per inch (the internal unit is the typographic point).
pub const PT_PER_INCH: f64 = 72.0;
/// The largest length the model accepts, in points (about 350 m): beyond is hostile input.
pub const MAX_LENGTH_PT: f64 = 1_000_000.0;

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum GeomError {
    #[error("not a measurement: `{0}` (examples: 12pt, 1in, 2.5cm, 10mm)")]
    Parse(String),
    #[error("measurement out of range: {0} pt (allowed: 0 to {MAX_LENGTH_PT} pt)")]
    Range(f64),
}

/// Parse `12pt`, `1in`, `2.5cm`, `10mm` or a bare number (points) into points.
pub fn parse_length(s: &str) -> Result<f64, GeomError> {
    let t = s.trim();
    let (num, factor) = if let Some(n) = t.strip_suffix("pt") {
        (n, 1.0)
    } else if let Some(n) = t.strip_suffix("in") {
        (n, PT_PER_INCH)
    } else if let Some(n) = t.strip_suffix("cm") {
        (n, PT_PER_INCH / 2.54)
    } else if let Some(n) = t.strip_suffix("mm") {
        (n, PT_PER_INCH / 25.4)
    } else {
        (t, 1.0)
    };
    let v: f64 = num.trim().parse().map_err(|_| GeomError::Parse(s.chars().take(40).collect()))?;
    let pt = v * factor;
    if !pt.is_finite() || !(0.0..=MAX_LENGTH_PT).contains(&pt) {
        return Err(GeomError::Range(pt));
    }
    Ok(pt)
}

/// `v` if it is finite, clamped to `min..=max`; `default` otherwise (NaN, ±inf).
pub fn clamp_finite(v: f64, min: f64, max: f64, default: f64) -> f64 {
    if v.is_finite() { v.clamp(min, max) } else { default }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn parses_units() {
        assert_eq!(parse_length("72"), Ok(72.0));
        assert_eq!(parse_length("1in"), Ok(72.0));
        assert!((parse_length("2.54cm").unwrap() - 72.0).abs() < 1e-9);
        assert!(parse_length("-1pt").is_err());
        assert!(parse_length("1e308in").is_err());
        assert!(parse_length("NaN").is_err());
        assert!(parse_length("douze").is_err());
    }

    #[test]
    fn clamps_non_finite_to_default() {
        assert_eq!(clamp_finite(f64::NAN, 0.0, 10.0, 5.0), 5.0);
        assert_eq!(clamp_finite(1e300, 0.0, 10.0, 5.0), 10.0);
    }

    proptest! {
        #[test]
        fn parse_never_panics(s in "\\PC{0,40}") {
            let _ = parse_length(&s);
        }
    }
}
````

## L1 · `model`

<!-- file: crates/model/Cargo.toml -->
````toml
[package]
name = "{{app}}-model"
version.workspace = true
edition.workspace = true
license.workspace = true
description = "{{App}} L1: the document model and its edit primitives"

[dependencies]
{{app}}-geom = { workspace = true }
serde = { workspace = true }
thiserror = { workspace = true }

[dev-dependencies]
proptest = { workspace = true }
serde_json = { workspace = true }

[lints]
workspace = true
````

<!-- file: crates/model/src/lib.rs -->
````rust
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
````

## L2 · `formats`

Import et export. Le format natif est le JSON du modèle (complet, sans perte) ; le texte brut
sert d'exemple de format « avec perte ». Chaque lecteur plafonne la taille d'entrée et valide
le document produit : un fichier est une entrée hostile.

<!-- file: crates/formats/Cargo.toml -->
````toml
[package]
name = "{{app}}-formats"
version.workspace = true
edition.workspace = true
license.workspace = true
description = "{{App}} L2: file formats (native JSON, plain text)"

[dependencies]
{{app}}-model = { workspace = true }
serde_json = { workspace = true }
thiserror = { workspace = true }

[lints]
workspace = true
````

<!-- file: crates/formats/src/lib.rs -->
````rust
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

use {{app}}_model::{Document, MAX_DOC_BYTES, ModelError};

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
    /// The native format: the model as JSON, lossless.
    Native,
    /// Plain UTF-8 text: one block per line, kinds and bold are lost.
    Text,
}

impl Format {
    pub const KNOWN: &'static str = "{{app}}, json, txt";

    pub fn from_extension(ext: &str) -> Result<Format, FormatError> {
        match ext.to_ascii_lowercase().as_str() {
            "{{app}}" | "json" => Ok(Format::Native),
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
            .map_err(|e| FormatError::Corrupt { format: "{{app}}", message: e.to_string() })?,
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
            .map_err(|e| FormatError::Corrupt { format: "{{app}}", message: e.to_string() }),
        Format::Text => {
            let mut t = doc.plain_text();
            t.push('\n');
            Ok(t.into_bytes())
        }
    }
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
    fn hostile_files_are_errors_not_panics() {
        for junk in [&b"{"[..], b"\xff\xfe", b"{\"blocks\":[]}", b"{\"blocks\":[{\"text\":\"a\\nb\"}]}", b"null"] {
            assert!(read(Format::Native, junk).is_err(), "{junk:?}");
        }
        assert_eq!(read(Format::Text, b"\xff"), Err(FormatError::NotUtf8));
    }

    #[test]
    fn text_strips_a_bom() {
        assert_eq!(read(Format::Text, "\u{feff}hi".as_bytes()).unwrap().plain_text(), "hi");
    }
}
````
