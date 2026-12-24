//! Vectors from elsewhere: the door by which a model's idea of each note comes in, whoever asks the model.
//!
//! Pyrite asks no model for them: `map.missingVectors` says which notes lack one and gives the text to turn
//! into numbers, `map.giveVectors` takes the numbers, `map.setSource` draws the map from them. A script,
//! an agent or, one day, a part of Pyrite does the rest: so nothing leaves the machine by this door
//! unless what holds it open sends it.

use std::path::PathBuf;
use std::sync::Arc;

use pyrite_atlas::Vectors;
use serde_json::{Value, json};

use super::{MAX_BYTES, fields, folder};
use crate::{CmdError, Session, io};

/// Longest name of a model.
const MAX_MODEL: usize = 200;
/// What is given of a note to turn into a vector, in characters: a small model reads some 500 words.
const MAX_TEXT: usize = 4000;

/// The file of the map (`map`) or the vectors (`vectors`) of a model, in the vault's folder.
pub(super) fn file_name(what: &str, model: &str) -> String {
    if model.is_empty() { what.to_string() } else { format!("{what}-{:016x}", crate::recovery::hash(model)) }
}

fn file(s: &Session, model: &str) -> Option<PathBuf> {
    Some(folder(s)?.join(file_name("vectors", model)))
}

/// The vectors kept for a model, none yet for a new one.
fn kept(s: &Session, model: &str) -> Result<Vectors, CmdError> {
    if model.trim().is_empty() || model.len() > MAX_MODEL {
        return Err(CmdError::Params(format!("`model` is a name of at most {MAX_MODEL} bytes")));
    }
    if let Some(v) = s.vault_map.vectors.as_ref().filter(|v| v.model == model) {
        return Ok(v.as_ref().clone());
    }
    let read =
        file(s, model).filter(|f| io::exists(&s.access, f)).and_then(|f| io::read_bytes(&s.access, &f, MAX_BYTES).ok());
    let read = read.and_then(|b| Vectors::from_bytes(&b)).filter(|v| v.model == model);
    Ok(read.unwrap_or_else(|| Vectors { model: model.to_string(), ..Vectors::default() }))
}

/// Have the vectors the map is drawn from in memory, as the vault's setting says (`map.setSource`).
pub(super) fn follow_setting(s: &mut Session) {
    let model = s.options.graph.vectors.clone();
    if s.vault_map.vectors.as_ref().map_or("", |v| &v.model) == model {
        return;
    }
    s.vault_map.vectors = kept(s, &model).ok().map(Arc::new);
    s.vault_map.vectors_version += 1;
}

/// What is turned into a vector for a note, and a number that is another for another text.
fn told(s: &Session, path: &str) -> Option<(String, u64)> {
    let file = s.vault_root.as_ref()?.join(path);
    let text = io::read_text(&s.access, &file, pyrite_model::MAX_DOC_BYTES).ok()?;
    let parts = fields(path, &text);
    let whole = [parts.title, parts.tags.join(", "), parts.headings, parts.body].join("\n");
    let text: String = whole.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TEXT).collect();
    let number = crate::recovery::hash(&text);
    Some((text, number))
}

/// The notes a model has given no vector for, or an out of date one, `limit` at most, with the text to turn into
/// one; and how many there are in all.
pub fn missing(s: &Session, model: &str, limit: usize) -> Result<Value, CmdError> {
    let kept = kept(s, model)?;
    let excluded = crate::excluded::Filter::new(&s.options.excluded);
    let notes: Vec<&pyrite_model::VaultPath> = s.graph.notes().filter(|n| !excluded.hides(n.as_str())).collect();
    let lacking = crate::parallel::map(&notes, &|n: &&pyrite_model::VaultPath| {
        let (text, number) = told(s, n.as_str())?;
        let is_there = kept.notes.get(n.as_str()).is_some_and(|k| k.text == number);
        (!is_there).then(|| json!({"path": n.as_str(), "text": text, "of": format!("{number:016x}")}))
    });
    let lacking: Vec<Value> = lacking.into_iter().flatten().collect();
    let count = lacking.len();
    Ok(json!({"model": model, "missing": count, "notes": lacking.into_iter().take(limit).collect::<Vec<_>>()}))
}

/// Keep the vectors of some notes: their path, what they were made from (`of`, as [`missing`] gave it) and the
/// numbers. How many were kept, and which weren't.
pub fn give(s: &mut Session, model: &str, notes: Vec<(String, String, Vec<f32>)>) -> Result<Value, CmdError> {
    let mut kept = kept(s, model)?;
    let mut refused: Vec<String> = Vec::new();
    let mut count = 0usize;
    for (path, of, vector) in notes {
        let is_note = pyrite_model::VaultPath::new(&path).is_ok_and(|p| s.graph.contains(&p));
        match u64::from_str_radix(&of, 16) {
            Ok(of) if is_note && kept.keep(&path, of, vector) => count += 1,
            _ => refused.push(path),
        }
    }
    // Those of notes that are gone go too.
    kept.notes.retain(|path, _| pyrite_model::VaultPath::new(path).is_ok_and(|p| s.graph.contains(&p)));
    if let Some(file) = file(s, model) {
        io::write_bytes(&s.access, &file, &kept.to_bytes())?;
    }
    let total = kept.notes.len();
    if s.vault_map.vectors.as_ref().is_some_and(|v| v.model == model) || s.options.graph.vectors == model {
        s.vault_map.vectors = Some(Arc::new(kept));
        s.vault_map.vectors_version += 1;
    }
    Ok(json!({"model": model, "kept": count, "refused": refused, "vectors": total}))
}

/// Draw the map from a model's vectors, or from the notes' words (`""`).
pub fn use_model(s: &mut Session, model: &str) -> Result<usize, CmdError> {
    if model.is_empty() {
        s.options.graph.vectors.clear();
        return Ok(0);
    }
    let count = kept(s, model)?.notes.len();
    if count == 0 {
        return Err(CmdError::Params(format!("no vectors were given for `{model}` (map.giveVectors)")));
    }
    s.options.graph.vectors = model.to_string();
    Ok(count)
}
