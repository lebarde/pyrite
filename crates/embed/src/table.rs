//! A model that is a table: a vector for each piece of word, and a text is their mean (Model2Vec's static
//! models). It doesn't know the order of the words, and needs no sums to speak of.

use candle_core::safetensors::SliceSafetensors;
use candle_core::{DType, Device, Tensor};
use tokenizers::Tokenizer;

use crate::Error;
use crate::model::unit;

/// The names of the table in the files of the tools that make them.
const NAMES: &[&str] = &["embeddings", "embedding.weight"];

/// The table.
pub struct Table {
    /// One row per piece, kept as the file writes it (a small number may take one byte).
    rows: Tensor,
    /// How much each piece counts, when they don't all count the same.
    weights: Option<Vec<f32>>,
    /// The row of each piece, when pieces share rows.
    rows_of: Option<Vec<u32>>,
    /// The piece that stands for what the model has no piece for: it says nothing.
    unknown: Option<u32>,
}

impl Table {
    /// The table of these files, if they hold one.
    pub fn read(weights: &SliceSafetensors, tokenizer: &Tokenizer) -> Result<Option<Table>, Error> {
        let every = weights.tensors();
        let has = |name: &str| every.iter().any(|(n, _)| n == name);
        let Some(name) = NAMES.iter().find(|n| has(n)) else { return Ok(None) };
        let load = |name: &str| weights.load(name, &Device::Cpu);
        let rows = load(name)?;
        rows.dims2()?;
        let counts =
            if has("weights") { Some(load("weights")?.flatten_all()?.to_dtype(DType::F32)?.to_vec1()?) } else { None };
        let rows_of =
            if has("mapping") { Some(load("mapping")?.flatten_all()?.to_dtype(DType::U32)?.to_vec1()?) } else { None };
        let unknown = ["[UNK]", "<unk>"].iter().find_map(|t| tokenizer.token_to_id(t));
        Ok(Some(Table { rows, weights: counts, rows_of, unknown }))
    }

    /// How many numbers a vector has.
    pub fn dimensions(&self) -> usize {
        self.rows.dim(1).unwrap_or(0)
    }

    /// The vector of a text cut in these pieces.
    pub fn embed(&self, pieces: &[u32]) -> Result<Option<Vec<f32>>, Error> {
        let known: Vec<u32> = pieces.iter().copied().filter(|p| Some(*p) != self.unknown).collect();
        if known.is_empty() {
            return Ok(None);
        }
        let at = |list: &Option<Vec<u32>>, p: u32| match list {
            Some(list) => list.get(p as usize).copied().unwrap_or(u32::MAX),
            None => p,
        };
        let which: Vec<u32> = known.iter().map(|p| at(&self.rows_of, *p)).collect();
        let count = which.len();
        let picked = self.rows.index_select(&Tensor::from_vec(which, count, &Device::Cpu)?, 0)?;
        let mut picked = picked.to_dtype(DType::F32)?;
        if let Some(weights) = &self.weights {
            let of: Vec<f32> = known.iter().map(|p| weights.get(*p as usize).copied().unwrap_or(0.0)).collect();
            picked = picked.broadcast_mul(&Tensor::from_vec(of, (count, 1), &Device::Cpu)?)?;
        }
        Ok(unit(picked.sum(0)?.to_vec1()?))
    }
}
