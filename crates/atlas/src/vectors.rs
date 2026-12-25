//! The vectors a model gave for the notes, kept from one day to the next: making them again costs a
//! model's time, and maybe a trip to a server. One file for each model.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::given::{MAX_LENGTH, is_sound, length};
use crate::store::{In, Out, sealed, unsealed};

const MAGIC: &[u8; 8] = b"PYVECTS1";

/// A note's vector, and what it was made from.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    /// What the note's text was: another text, and the vector is out of date.
    pub text: u64,
    /// The vector.
    pub vector: Arc<[f32]>,
}

/// The vectors of one model, by note.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vectors {
    /// The model's name.
    pub model: String,
    /// Each note's.
    pub notes: BTreeMap<String, Kept>,
}

impl Vectors {
    /// Keep a note's vector; `false` when it can't be used: not numbers, or not as long as the others.
    pub fn keep(&mut self, note: &str, text: u64, vector: Vec<f32>) -> bool {
        let long = self.notes.values().next().map_or(vector.len(), |k| k.vector.len());
        if !is_sound(&vector) || vector.len() != long {
            return false;
        }
        self.notes.insert(note.to_string(), Kept { text, vector: vector.into() });
        true
    }

    /// The `count` notes that point the most the way `to` does, the nearest first, and how much: 1 the same way, 0
    /// nothing in common. What all the vectors share is taken out first: a model's lean the same way, which
    /// would make every note near every question. None for a vector of another length.
    pub fn nearest(&self, to: &[f32], count: usize) -> Vec<(&str, f32)> {
        let sound = |v: &[f32]| is_sound(v) && v.len() == to.len();
        let notes: Vec<(&str, &[f32])> = self.notes.iter().map(|(n, k)| (n.as_str(), &*k.vector)).collect();
        if !is_sound(to) || !notes.iter().all(|(_, v)| sound(v)) {
            return Vec::new();
        }
        let mut middle = vec![0.0f64; to.len()];
        for (_, v) in &notes {
            let by = f64::from(length(v)) * notes.len() as f64;
            middle.iter_mut().zip(*v).for_each(|(m, x)| *m += f64::from(*x) / by);
        }
        let own = |v: &[f32]| -> Vec<f32> {
            let by = length(v);
            let mut out: Vec<f32> = v.iter().zip(&middle).map(|(x, m)| x / by - *m as f32).collect();
            let long = length(&out);
            // (All that a note alone in its vault says is what all say.)
            out.iter_mut().for_each(|x| *x = if long > 1e-6 { *x / long } else { 0.0 });
            out
        };
        let to = own(to);
        let near = |v: &[f32]| own(v).iter().zip(&to).map(|(x, y)| x * y).sum::<f32>();
        let mut all: Vec<(&str, f32)> = notes.iter().map(|(n, v)| (*n, near(v))).filter(|(_, w)| *w > 0.0).collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        all.truncate(count);
        all
    }

    /// Its bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Out(MAGIC.to_vec());
        out.text(&self.model);
        out.size(self.notes.len());
        for (note, kept) in &self.notes {
            out.text(note);
            out.0.extend(kept.text.to_le_bytes());
            out.size(kept.vector.len());
            out.floats(&kept.vector);
        }
        sealed(out)
    }

    /// The vectors these bytes are; `None` if they are none.
    pub fn from_bytes(bytes: &[u8]) -> Option<Vectors> {
        let mut from = In(unsealed(bytes, MAGIC)?);
        let mut out = Vectors { model: from.text()?, ..Vectors::default() };
        for _ in 0..from.size(usize::MAX)? {
            let note = from.text()?;
            let text = u64::from_le_bytes(from.chunk()?);
            let long = from.size(MAX_LENGTH)?;
            let vector = from.floats(long)?;
            out.keep(&note, text, vector).then_some(())?;
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_are_told_by_what_the_vectors_dont_share() {
        // They all lean the first way: only the two others tell them apart.
        let mut v = Vectors::default();
        assert!(v.keep("bread.md", 1, vec![9.0, 1.0, 0.0]) && v.keep("stars.md", 1, vec![9.0, 0.0, 1.0]));
        assert!(v.keep("yeast.md", 1, vec![18.0, 1.9, 0.1]));
        let near = v.nearest(&[9.0, 1.1, 0.0], 5);
        assert_eq!(near.iter().map(|n| n.0).collect::<Vec<_>>(), ["bread.md", "yeast.md"]);
        assert!(near[0].1 <= 1.001 && near[1].1 > 0.5, "{near:?}");
        assert_eq!(v.nearest(&[9.0, 1.1, 0.0], 1).len(), 1);
        assert!(v.nearest(&[1.0, 0.0], 5).is_empty() && v.nearest(&[f32::NAN; 3], 5).is_empty());
        assert!(Vectors::default().nearest(&[1.0], 5).is_empty());
        v.notes.retain(|n, _| n == "bread.md");
        assert!(v.nearest(&[1.0, 0.0, 0.0], 5).is_empty(), "alone, it is near to nothing");
    }

    #[test]
    fn vectors_come_back_as_they_were_kept() {
        let mut v = Vectors { model: "m".into(), ..Vectors::default() };
        assert!(v.keep("a.md", 1, vec![1.0, 2.0]) && v.keep("é.md", 2, vec![0.5, -1.0]));
        assert!(!v.keep("b.md", 1, vec![1.0]), "another length");
        assert!(!v.keep("b.md", 1, vec![f32::NAN, 1.0]) && !v.keep("b.md", 1, vec![0.0, 0.0]));
        let bytes = v.to_bytes();
        assert_eq!(Vectors::from_bytes(&bytes), Some(v));
        for i in 0..bytes.len() {
            let mut b = bytes.clone();
            b[i] ^= 4;
            assert_eq!(Vectors::from_bytes(&b), None);
        }
    }
}
