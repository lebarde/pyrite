//! The vectors a model gave for the notes, kept from one day to the next: making them again costs a
//! model's time, and maybe a trip to a server. One file for each model.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::given::{MAX_LENGTH, is_sound};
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
