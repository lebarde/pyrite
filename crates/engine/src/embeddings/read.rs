//! The notes read by the model: which ones changed since they were, their vectors, and where these are kept.
//!
//! **Who does the work**: as for the map ([`crate::vault_map`]), [`work`] gives a value that needs nothing of the
//! session, [`Work::run`] does it on any thread, [`take`] puts the result in the session.
//!
//! **A long work is never lost.** A big vault takes minutes the first time. What was read is written now and then,
//! and when it is stopped; the next time goes on from there. Until most of the vault is read ([`ENOUGH`]), the map is
//! the words' one: a map drawn from a tenth of the vectors would be neither.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use pyrite_atlas::Vectors;

use super::{Source, fetch, here, search};
use crate::{FileAccess, Session, io, vault_map};

/// What is given of a note to read, in characters: some thousand pieces of words, two windows of a small model.
const MAX_TEXT: usize = 4000;
/// Notes read between two looks at the clock, here and by a server.
const AT_ONCE: (usize, usize) = (128, 32);
/// What was read is written at least this often.
const SAVE_EVERY: Duration = Duration::from_secs(20);
/// Of ten notes, how many must have their vector for the map to be drawn from the model.
const ENOUGH: usize = 8;
/// Largest file of vectors read back.
const MAX_BYTES: usize = 512 * 1024 * 1024;

/// What notes are read for: another key, and there may be some to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Key {
    root: PathBuf,
    graph: u64,
    excluded: Vec<String>,
    model: String,
}

/// Notes to read, a question of the map's, a search, on any thread.
pub struct Work {
    access: FileAccess,
    key: Key,
    id: String,
    source: Source,
    engine: Option<Arc<here::Engine>>,
    notes: Vec<String>,
    kept: Option<Arc<Vectors>>,
    file: Option<PathBuf>,
    question: Option<String>,
    sought: Option<String>,
}

/// Notes read.
pub struct Done {
    key: Key,
    id: String,
    engine: Option<Arc<here::Engine>>,
    vectors: Vectors,
    /// All that were to be.
    whole: bool,
    question: Option<(String, Vec<f32>)>,
    found: Option<search::Found>,
    problem: Option<String>,
}

/// The name of the vectors of a model: another file of weights under the same name is another model.
fn mark(s: &Session, id: &str, source: &Source) -> String {
    // (One offered is known to the byte when Pyrite downloaded it; in a folder of the person's, it may be another.)
    let is_known = |folder: &PathBuf| super::offered::by_id(id).is_some() && folder.parent() == s.embeddings.home();
    match source {
        Source::Here(folder) if !is_known(folder) => {
            let stamp = io::stamp(&FileAccess::Unrestricted, &folder.join(here::WEIGHTS));
            let since = stamp.and_then(|s| s.modified?.duration_since(std::time::UNIX_EPOCH).ok());
            format!("{id}@{:x}-{}", since.map_or(0, |d| d.as_secs()), stamp.map_or(0, |s| s.len))
        }
        _ => id.to_string(),
    }
}

fn key(s: &Session, id: &str, source: &Source) -> Option<Key> {
    let (root, excluded) = (s.vault_root.clone()?, s.options.excluded.clone());
    Some(Key { root, graph: s.graph.version(), excluded, model: mark(s, id, source) })
}

/// The notes the vault's model is to read, or the questions; `None` when there is nothing, no model, or when it failed on the
/// same ones.
pub fn work(s: &mut Session) -> Option<Work> {
    let (id, source) = s.embedding_source()?;
    let key = key(s, &id, &source)?;
    let (question, sought) = (s.embeddings.asked.clone(), s.embeddings.sought.clone());
    let idle = question.is_none() && sought.is_none();
    if vault_map::refused(s).is_some() || (idle && s.embeddings.read_for.as_ref() == Some(&key)) {
        return None;
    }
    let excluded = crate::excluded::Filter::new(&key.excluded);
    let notes = s.graph.notes().filter(|n| !excluded.hides(n.as_str())).map(|n| n.as_str().to_string());
    let engine = s.embeddings.loaded.as_ref().filter(|(of, ..)| *of == key.model).map(|(_, e, _)| Arc::clone(e));
    Some(Work {
        access: s.access.clone(),
        notes: notes.collect(),
        kept: s.vault_map.vectors().filter(|v| v.model == key.model),
        file: vault_map::vectors_file(s, &key.model),
        id,
        source,
        engine,
        question,
        sought,
        key,
    })
}

/// The vectors kept in a file for a model, if they are.
fn kept_in(access: &FileAccess, file: Option<&PathBuf>, model: &str) -> Option<Vectors> {
    let bytes = io::read_bytes(access, file.filter(|f| io::exists(access, f))?, MAX_BYTES).ok()?;
    Vectors::from_bytes(&bytes).filter(|v| v.model == model)
}

/// The vectors the map of the open vault is drawn from now: its model's, when most of its notes were read.
pub(crate) fn ready(s: &Session) -> Option<(String, Option<Vectors>)> {
    let (id, source) = s.embedding_source()?;
    let model = mark(s, &id, &source);
    if s.vault_map.vectors().is_some_and(|v| v.model == model) {
        return Some((model, None));
    }
    let kept = kept_in(&s.access, vault_map::vectors_file(s, &model).as_ref(), &model)?;
    is_enough(&kept, s.graph.note_count()).then_some((model, Some(kept)))
}

fn is_enough(vectors: &Vectors, notes: usize) -> bool {
    !vectors.notes.is_empty() && vectors.notes.len() >= notes * ENOUGH / 10
}

/// What a model reads of a note.
struct Told {
    path: String,
    text: String,
    /// Another for another text.
    number: u64,
}

impl Work {
    /// Read them. `go` is told how many are done and how many there are, and stops the work by `false`.
    pub fn run(mut self, go: &(dyn Fn(usize, usize) -> bool + Sync)) -> Done {
        let kept = self.kept.take().map(|v| v.as_ref().clone());
        let vectors = kept.or_else(|| kept_in(&self.access, self.file.as_ref(), &self.key.model));
        let mut vectors = vectors.unwrap_or_else(|| Vectors { model: self.key.model.clone(), ..Vectors::default() });
        let (mut question, mut found) = (None, None);
        let (whole, problem) = match self.answer(&mut vectors, &mut question, &mut found, go) {
            Ok(whole) => (whole, None),
            Err(why) => (false, Some(why)),
        };
        Done { key: self.key, id: self.id, engine: self.engine, vectors, whole, question, found, problem }
    }

    /// The questions first, which someone waits for; then the notes, and what the search finds among them. Whether it
    /// went to its end.
    fn answer(
        &mut self,
        vectors: &mut Vectors,
        question: &mut Option<(String, Vec<f32>)>,
        found: &mut Option<search::Found>,
        go: &(dyn Fn(usize, usize) -> bool + Sync),
    ) -> Result<bool, String> {
        if let Some(asked) = self.question.take() {
            *question = self.asked(&asked)?.map(|v| (asked, v));
        }
        let sought = match self.sought.take() {
            Some(query) => Some((self.asked(&query)?.unwrap_or_default(), query)),
            None => None,
        };
        let whole = self.read(vectors, go)?;
        if let Some((vector, query)) = sought.filter(|_| whole) {
            let notes = search::nearest(&self.access, &self.key.root, vectors, &vector);
            *found = Some(search::Found { query, notes, graph: self.key.graph });
        }
        Ok(whole)
    }

    /// Whether it went to its end.
    fn read(&mut self, vectors: &mut Vectors, go: &(dyn Fn(usize, usize) -> bool + Sync)) -> Result<bool, String> {
        let told: Vec<Option<Told>> = crate::parallel::map(&self.notes, &|path: &String| self.told(path));
        let told: Vec<Told> = told.into_iter().flatten().collect();
        let known: std::collections::HashSet<&str> = told.iter().map(|t| t.path.as_str()).collect();
        let before = vectors.notes.len();
        vectors.notes.retain(|path, _| known.contains(path.as_str()));
        let mut changed = vectors.notes.len() != before;
        let lacks = |v: &Vectors, t: &Told| v.notes.get(&t.path).is_none_or(|k| k.text != t.number);
        let mut lacking: Vec<&Told> = told.iter().filter(|t| lacks(vectors, t)).collect();
        let mut saved = std::time::Instant::now();
        let at_once = if matches!(self.source, Source::Here(_)) { AT_ONCE.0 } else { AT_ONCE.1 };
        let (mut done, mut whole) = (0, true);
        while done < lacking.len() && whole {
            let part = lacking.get(done..(done + at_once).min(lacking.len())).unwrap_or_default();
            let (told_done, all) = (done, lacking.len());
            let texts: Vec<String> = part.iter().map(|t| t.text.clone()).collect();
            let given = self.vectors_of(&texts, &|n| go(told_done + n, all))?;
            let Some(given) = given else {
                whole = false;
                break;
            };
            // A server whose model changed under its name: none of the others can be compared to these.
            let long = |v: &Vectors| v.notes.values().next().map(|k| k.vector.len());
            let new = given.iter().flatten().map(Vec::len).next();
            if done == 0 && long(vectors).is_some() && new.is_some() && long(vectors) != new {
                vectors.notes.clear();
                lacking = told.iter().collect();
                continue;
            }
            for (t, v) in part.iter().zip(given) {
                changed |= v.is_some_and(|v| vectors.keep(&t.path, t.number, v));
            }
            done += part.len();
            if saved.elapsed() > SAVE_EVERY {
                self.save(vectors);
                saved = std::time::Instant::now();
            }
        }
        if changed {
            self.save(vectors);
        }
        Ok(whole)
    }

    /// Keep the vectors. (A disk that is full costs reading the notes again.)
    fn save(&self, vectors: &Vectors) {
        let file = self.file.as_ref();
        if let Some(Err(e)) = file.map(|f| io::write_bytes(&self.access, f, &vectors.to_bytes())) {
            crate::log::debug(&format!("the notes' vectors not kept: {e}"));
        }
    }

    fn told(&self, path: &str) -> Option<Told> {
        let text = io::read_text(&self.access, &self.key.root.join(path), pyrite_model::MAX_DOC_BYTES).ok()?;
        let parts = vault_map::fields(path, &text);
        let whole = [parts.title, parts.tags.join(", "), parts.headings, parts.body].join("\n");
        let text: String = whole.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TEXT).collect();
        Some(Told { path: path.to_string(), number: crate::recovery::hash(&text), text })
    }

    /// The model, read if it isn't in memory.
    fn engine(&mut self) -> Result<Arc<here::Engine>, String> {
        if let (None, Source::Here(folder)) = (&self.engine, &self.source) {
            self.engine = Some(Arc::new(here::open(folder)?));
        }
        self.engine.clone().ok_or_else(|| "a server's model isn't here".to_string())
    }

    /// The vectors of these texts; `None` when told to stop.
    fn vectors_of(
        &mut self,
        texts: &[String],
        go: &(dyn Fn(usize) -> bool + Sync),
    ) -> Result<Option<Vec<Option<Vec<f32>>>>, String> {
        if let Source::There(server, name) = &self.source {
            if !go(0) {
                return Ok(None);
            }
            let before = here::before(name).map_or("", |(note, _)| note);
            let whole: Vec<String> = texts.iter().map(|t| format!("{before}{t}")).collect();
            return fetch::vectors(server, name, &whole).map(|all| Some(all.into_iter().map(Some).collect()));
        }
        let engine = self.engine()?;
        let begun = std::sync::atomic::AtomicUsize::new(0);
        let next = || go(begun.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        here::notes(&engine, texts, &next).transpose()
    }

    fn asked(&mut self, question: &str) -> Result<Option<Vec<f32>>, String> {
        if let Source::There(server, name) = &self.source {
            let before = here::before(name).map_or("", |(_, question)| question);
            return fetch::vectors(server, name, &[format!("{before}{question}")]).map(|all| all.into_iter().next());
        }
        here::question(self.engine()?.as_ref(), question)
    }
}

/// Put what was read in the session. What was read for another vault or another model is dropped (it is in its file).
pub fn take(s: &mut Session, done: Done) {
    let now = s.embedding_source().and_then(|(id, source)| key(s, &id, &source));
    let same = now.is_some_and(|k| (&k.root, &k.model) == (&done.key.root, &done.key.model));
    s.embeddings.reading = None;
    if !same {
        done.engine.into_iter().for_each(here::let_go);
        return;
    }
    let used = crate::clock::system_now();
    s.embeddings.loaded = done.engine.map(|e| (done.key.model.clone(), e, used));
    if done.whole || done.problem.is_some() {
        s.embeddings.read_for = Some(done.key);
    }
    if let Some(why) = &done.problem {
        crate::log::debug(&format!("the model {}: {why}", done.id));
        (s.embeddings.asked, s.embeddings.sought) = (None, None);
    }
    s.embeddings.problem = done.problem;
    if done.whole || is_enough(&done.vectors, s.graph.note_count()) {
        vault_map::set_vectors(s, done.vectors);
    }
    if let Some(found) = done.found {
        s.embeddings.sought.take_if(|q| *q == found.query);
        s.embeddings.found = Some(found);
    }
    if let Some((question, vector)) = done.question {
        if s.embeddings.asked.as_ref() == Some(&question) {
            s.embeddings.asked = None;
        }
        vault_map::place(s, question, &vector);
    }
}
