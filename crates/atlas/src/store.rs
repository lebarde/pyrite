//! The map as bytes, to find it again the next time: its places first of all, which people know by heart, and
//! what it takes to place a note without reading the vault.
//!
//! A cache, not a document: bytes of another version, cut short or changed by one bit are no map
//! (`bytes_that_were_touched_are_no_map`), and it is drawn again. The lands aren't in it, they follow
//! from the rest.

use std::sync::Arc;

use crate::atlas::{Atlas, HUES, MAX_NOTES, Named, Note, Region};
use crate::given::{Directions, MAX_LENGTH, Other, Space};
use crate::weigh::{Basis, MOST_KEYS, Vector};
use crate::words::mix;

/// What the bytes start with: another number when their meaning, or how a map is drawn, changes.
const MAGIC: &[u8; 8] = b"PYATLAS2";
/// Longest text in it (a path, a word), in bytes.
const LONGEST: usize = 4096;
/// Most words in a name, and parts in a region.
const MOST: usize = 4096;

impl Atlas {
    /// Its bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Out(MAGIC.to_vec());
        let basis = &self.space.basis;
        out.size(basis.keys.len());
        basis.keys.iter().for_each(|k| out.0.extend(k.to_le_bytes()));
        out.floats(&basis.rare);
        out.vectors(&basis.ways);
        out.text(self.space.model());
        if let Some(other) = &self.space.other {
            out.size(other.mean.len());
            out.floats(&other.mean);
            out.vectors(&other.ways);
        }
        out.size(self.regions.len());
        for r in &self.regions {
            out.0.push(r.hue);
            out.words(&r.named.words);
            out.size(r.parts.len());
            r.parts.iter().for_each(|p| out.words(&p.words));
        }
        out.size(self.gone);
        out.size(self.notes.len());
        for n in &self.notes {
            out.text(&n.id);
            out.0.extend(n.stamp.to_le_bytes());
            out.floats(&[n.at.0, n.at.1]);
            [n.region, n.part].iter().for_each(|r| out.0.extend(r.unwrap_or(u16::MAX).to_le_bytes()));
            out.0.push(u8::from(n.changed));
        }
        out.vectors(&self.vectors.own);
        out.size(self.vectors.words.len());
        out.vectors(&self.vectors.words);
        sealed(out)
    }

    /// The map these bytes are; `None` if they are none.
    pub fn from_bytes(bytes: &[u8]) -> Option<Atlas> {
        let mut from = In(unsealed(bytes, MAGIC)?);
        let count = from.size(MOST_KEYS)?;
        let keys = (0..count).map(|_| from.chunk().map(u64::from_le_bytes)).collect::<Option<Vec<u64>>>()?;
        let basis = Basis { keys, rare: from.floats(count)?, ways: from.vectors(count)? };
        let model = from.text()?;
        let other = if model.is_empty() {
            None
        } else {
            let long = from.size(MAX_LENGTH)?;
            Some(Arc::new(Other { model, mean: from.floats(long)?, ways: from.vectors(long)? }))
        };
        let regions = (0..from.size(MAX_NOTES)?).map(|_| from.region()).collect::<Option<Vec<Region>>>()?;
        let gone = from.size(usize::MAX)?;
        let count = from.size(MAX_NOTES)?;
        let notes = (0..count).map(|_| from.note(&regions)).collect::<Option<Vec<Note>>>()?;
        let own = from.vectors(count)?;
        let words = from.size(MAX_NOTES).filter(|n| *n == if other.is_some() { count } else { 0 })?;
        let vectors = Directions { own, words: from.vectors(words)? };
        // (A search by name needs them in order.)
        let in_order = notes.is_sorted_by(|a, b| a.id < b.id) && basis.keys.is_sorted_by(|a, b| a < b);
        (from.0.is_empty() && in_order).then_some(())?;
        let space = Space { basis: Arc::new(basis), other };
        let mut out = Atlas { notes, regions, space, vectors, gone, ..Atlas::default() };
        out.measure();
        Some(out)
    }
}

/// Any bit changed changes it.
fn checksum(bytes: &[u8]) -> u64 {
    let (words, rest) = bytes.as_chunks::<8>();
    let sum = words.iter().fold(bytes.len() as u64, |h, w| mix(h ^ u64::from_le_bytes(*w)));
    rest.iter().fold(sum, |h, b| mix(h ^ u64::from(*b)))
}

/// What was written, its checksum at the end.
pub(crate) fn sealed(mut out: Out) -> Vec<u8> {
    let sum = checksum(&out.0);
    out.0.extend(sum.to_le_bytes());
    out.0
}

/// What is between the first bytes, `magic`, and the checksum, if both are right.
pub(crate) fn unsealed<'a>(bytes: &'a [u8], magic: &[u8]) -> Option<&'a [u8]> {
    let (body, sum) = bytes.split_last_chunk::<8>()?;
    (u64::from_le_bytes(*sum) == checksum(body)).then_some(())?;
    body.strip_prefix(magic)
}

pub(crate) struct Out(pub Vec<u8>);

impl Out {
    pub fn size(&mut self, n: usize) {
        self.0.extend(u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes());
    }

    pub fn text(&mut self, text: &str) {
        self.size(text.len());
        self.0.extend(text.as_bytes());
    }

    fn words(&mut self, words: &[String]) {
        self.size(words.len());
        words.iter().for_each(|w| self.text(w));
    }

    pub fn floats(&mut self, all: &[f32]) {
        all.iter().for_each(|x| self.0.extend(x.to_le_bytes()));
    }

    fn vectors(&mut self, all: &[Vector]) {
        all.iter().for_each(|v| self.floats(v));
    }
}

/// What is left to read. Nothing is taken on trust: a size is held to what it can be, and room is made
/// only for bytes that are there.
pub(crate) struct In<'a>(pub &'a [u8]);

impl In<'_> {
    pub fn chunk<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (chunk, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*chunk)
    }

    pub fn size(&mut self, most: usize) -> Option<usize> {
        usize::try_from(u32::from_le_bytes(self.chunk()?)).ok().filter(|n| *n <= most)
    }

    fn bytes(&mut self, count: usize) -> Option<&[u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    pub fn text(&mut self) -> Option<String> {
        let long = self.size(LONGEST)?;
        String::from_utf8(self.bytes(long)?.to_vec()).ok()
    }

    fn words(&mut self) -> Option<Vec<String>> {
        (0..self.size(MOST)?).map(|_| self.text()).collect()
    }

    pub fn floats(&mut self, count: usize) -> Option<Vec<f32>> {
        let taken = self.bytes(count.checked_mul(4)?)?;
        let all: Vec<f32> = taken.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        all.iter().all(|x| x.is_finite()).then_some(all)
    }

    fn vectors(&mut self, count: usize) -> Option<Vec<Vector>> {
        let all = self.floats(count.checked_mul(size_of::<Vector>() / 4)?)?;
        Some(all.as_chunks().0.to_vec())
    }

    fn region(&mut self) -> Option<Region> {
        let hue = self.chunk::<1>().map(|[h]| h).filter(|h| *h < HUES)?;
        let named = Named { words: self.words()?, ..Named::default() };
        let parts = (0..self.size(MOST)?).map(|_| Some(Named { words: self.words()?, ..Named::default() }));
        Some(Region { named, hue, parts: parts.collect::<Option<Vec<Named>>>()? })
    }

    fn note(&mut self, regions: &[Region]) -> Option<Note> {
        let id = self.text()?;
        let stamp = u64::from_le_bytes(self.chunk()?);
        let at = self.floats(2)?;
        let at = at.first().copied().zip(at.get(1).copied())?;
        let region = Some(u16::from_le_bytes(self.chunk()?)).filter(|r| regions.get(usize::from(*r)).is_some());
        let part = Some(u16::from_le_bytes(self.chunk()?)).filter(|p| {
            region.and_then(|r| regions.get(usize::from(r))).is_some_and(|r| usize::from(*p) < r.parts.len())
        });
        Some(Note { id, stamp, at, region, part, changed: self.chunk::<1>()? != [0] })
    }
}
