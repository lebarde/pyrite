//! A text turned into a few hundred numbers by a small language model, so that texts of near meanings have
//! near numbers, whatever their words and their language: an *embedding*.
//!
//! **What it takes.** A model as its authors publish it on Hugging Face: `config.json`, `tokenizer.json` and
//! `model.safetensors`, with two small files that say how it is used ([`Files`]). So a model Pyrite has never
//! heard of works if it is of a kind it knows:
//!
//! | Kind | File | What it is |
//! |---|---|---|
//! | a table | `table.rs` | one vector per piece of word, and their mean (Model2Vec): a dictionary, a thousand times faster |
//! | a transformer | `encoder.rs` | BERT, RoBERTa, XLM-RoBERTa, ModernBERT: words read in their sentence |
//!
//! Another kind is refused by its name, never run as if it were one of these: wrong vectors look like any others
//! (`what_it_does_not_know_is_refused`).
//!
//! **What it isn't.** It opens no file and no connection: the engine reads the files, downloads them when the
//! person asks, and keeps the vectors (`pyrite_engine::embeddings`). It is not built for the web, where a page can't
//! hold such a model.
//!
//! **The numbers are the reference's.** The tests hold vectors against those Hugging Face's own
//! `sentence-transformers` gives for the same tiny models (`tests/`), and `real` does it for whole ones.

mod encoder;
mod memory;
mod model;
mod table;

pub use memory::give_back;
pub use model::{Embedded, Files, Model, Role};

/// Why a model can't be used, or a text turned.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file isn't what it should be.
    #[error("{file} can't be read: {why}")]
    File {
        /// Its name.
        file: &'static str,
        /// What is wrong.
        why: String,
    },
    /// A kind of model this crate doesn't run.
    #[error("{0}")]
    Unknown(String),
    /// The sums went wrong: sizes that don't agree, most often.
    #[error("the model doesn't work: {0}")]
    Sums(#[from] candle_core::Error),
}

#[cfg(test)]
mod tests;
