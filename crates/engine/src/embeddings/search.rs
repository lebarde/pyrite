//! Notes found by what a search means, not by its words (`search.meaning`): « bread that rises » finds the note on
//! sourdough that says neither. The search pane shows them under those the words found, when a model reads the vault's notes.
//!
//! The model reads the question where it reads the notes ([`super::Work`]): beside a window, whose pane shows the
//! answer when it comes; here and now for the command line. It needs the notes' vectors and not the map: a vault
//! whose map nobody opened has none to draw.

use pyrite_atlas::Vectors;

use crate::query::Query;
use crate::{FileAccess, Session, io, vault_map};

/// Most notes an answer has.
pub const MOST: usize = 50;
/// Notes less near than this are near by chance; nor is one less than half as near as the first worth its line.
/// (No number tells what the vault speaks of from what it doesn't: the first note for a question on nothing it says
/// is often as near as a good one. Hence few of them, under the words' own.)
const LEAST_NEAR: f32 = 0.2;
/// How much of a note is told, in characters.
const BEGINS: usize = 160;
/// Fewer characters are the start of a word being typed.
const FEWEST: usize = 3;

/// A note near a search.
#[derive(Clone, Debug, PartialEq)]
pub struct Near {
    /// Its path in the vault.
    pub path: String,
    /// How near, 0 to 1.
    pub near: f32,
    /// Its first words.
    pub begins: String,
}

/// What a search found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// The search.
    pub query: String,
    /// The notes, the nearest first.
    pub notes: Vec<Near>,
    /// The state of the vault it was found in.
    pub(super) graph: u64,
}

impl Found {
    /// The vault changed since.
    pub(crate) fn is_behind(&self, graph: u64) -> bool {
        self.graph != graph
    }
}

/// Whether the search pane also goes by meaning for this query: a model reads the vault, and the query is words, as
/// a question is. One with operators or quotes says exactly what it wants.
pub fn is_for(s: &Session, raw: &str) -> bool {
    let whole = s.search_file.is_none() && !s.options.search.words_only && s.embedding_model().is_some();
    let long = raw.trim().chars().count() >= FEWEST && !raw.contains('"');
    whole && long && Query::parse(raw, false).is_only_words()
}

/// What was found for this query, if it was.
pub fn found<'a>(s: &'a Session, raw: &str) -> Option<&'a Found> {
    s.embeddings.found.as_ref().filter(|f| f.query == raw.trim())
}

/// The notes nearest to a question's vector, and how each begins.
pub(super) fn nearest(access: &FileAccess, root: &std::path::Path, vectors: &Vectors, question: &[f32]) -> Vec<Near> {
    let mut near = vectors.nearest(question, MOST);
    let least = near.first().map_or(0.0, |(_, w)| w / 2.0).max(LEAST_NEAR);
    near.retain(|(_, w)| *w >= least);
    let told = |(path, near): (&str, f32)| {
        let text = io::read_text(access, &root.join(path), pyrite_model::MAX_DOC_BYTES).unwrap_or_default();
        let parts = vault_map::fields(path, &text);
        let said = if parts.body.trim().is_empty() { parts.headings } else { parts.body };
        Near { path: path.to_string(), near, begins: begins(&said) }
    };
    near.into_iter().map(told).collect()
}

/// The first words of a text, on one line, without what marks its lists and its quotes: a first line alone is
/// often a date.
fn begins(text: &str) -> String {
    let is_mark = |w: &&str| w.chars().all(|c| "-*+>#".contains(c));
    let words = text.lines().flat_map(|l| l.split_whitespace().skip_while(is_mark));
    let mut out = String::new();
    for word in words {
        if out.chars().count() >= BEGINS {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(word.chars().take(BEGINS));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_begins_by_its_words_on_one_line() {
        assert_eq!(begins("15 mars\n\n- **Levain** : 100 g\n> * dit-on"), "15 mars **Levain** : 100 g dit-on");
        assert_eq!(begins(" \n--\n"), "");
        let long = "é".repeat(5000);
        assert!(begins(&long).chars().count() == BEGINS && begins(&"a b ".repeat(5000)).chars().count() <= 2 * BEGINS);
    }
}
