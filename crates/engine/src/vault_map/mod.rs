//! The map of the vault: its notes laid out by what they say ([`pyrite_atlas`]), read from the vault, kept
//! in the user's cache folder, and drawn where it doesn't hold anyone up.
//!
//! **Who does the work.** Reading and drawing a big vault takes seconds. [`work`] gives it as a value that
//! needs nothing of the session, [`Work::run`] does it on any thread, [`take`] puts the result in the session.
//! The window runs it beside itself ([`VaultMap::background`]); the command line and agents, who asked and
//! wait, run it where they are ([`current`]).
//!
//! **What is kept, and where.** The map goes to the user's cache folder, not to the vault: it is worked out
//! from the notes and can be again, and a vault that is synchronised or versioned shouldn't carry
//! megabytes that change with each note. What it holds of them: their paths, and the words that name
//! regions.
//!
//! **What it is drawn from.** The notes' words, or their vectors when the person chose a model
//! ([`crate::embeddings`]): then the words still name the regions, and stand for a note the model hasn't read.

mod fields;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

pub use fields::fields;
use pyrite_atlas::{Atlas, Given, MAX_NOTES, Spot, Vectors};

use crate::{CmdError, FileAccess, Session, embeddings, io};

/// The folder under the cache folder.
pub const DIR: &str = "maps";
/// Largest map read back.
const MAX_BYTES: usize = 512 * 1024 * 1024;
/// A map changed by a few notes is written at most this often: it is read again as fast.
const SAVE_EVERY: Duration = Duration::from_secs(300);
/// Most notes where the map is drawn on the window's own thread (the web has no other): under two seconds
/// of a page that doesn't answer. Beside the window, the slowest device bears [`MAX_NOTES`]
/// (measured: `docs/semantic-map.md`).
const MAX_IN_THE_WAY: usize = 750;

/// What the session keeps of the map.
#[derive(Clone, Default)]
pub struct VaultMap {
    /// The map as last drawn, whatever changed since.
    map: Option<Arc<Atlas>>,
    /// What it was drawn from.
    made_of: Option<Key>,
    /// Bumped when the map is another one.
    pub version: u64,
    /// The window draws it on a thread of its own: commands take the last one, or say to come back.
    pub background: bool,
    /// A command needed it while the window hadn't drawn it: the window draws it.
    pub wanted: bool,
    /// The map is to be drawn from nothing the next time.
    afresh: bool,
    /// What was asked of it last (`map.search`).
    pub question: Option<Question>,
    /// The vectors the map is drawn from, when a model gave some.
    vectors: Option<Arc<Vectors>>,
    /// Bumped when they are others.
    vectors_version: u64,
    saved: Option<SystemTime>,
}

impl VaultMap {
    /// The vectors the map is drawn from, if a model gave some.
    pub(crate) fn vectors(&self) -> Option<Arc<Vectors>> {
        self.vectors.clone()
    }
}

/// What a map is drawn from: another key, and it may have changed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    root: PathBuf,
    graph: u64,
    excluded: Vec<String>,
    vectors: u64,
}

/// A question placed on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    /// As it was asked.
    pub text: String,
    /// Where it belongs.
    pub spot: Spot,
    /// The words that name its region, if it has one.
    pub words: Vec<String>,
    /// The notes nearest to it, by path, and how near, 0 to 1.
    pub near: Vec<(String, f32)>,
}

/// A map to draw or to bring up to date, on any thread.
pub struct Work {
    access: FileAccess,
    key: Key,
    /// Each note and what its file is now.
    notes: Vec<(String, u64)>,
    before: Option<Arc<Atlas>>,
    /// Where it is kept, when it is.
    file: Option<PathBuf>,
    afresh: bool,
    vectors: Option<Arc<Vectors>>,
    saved: Option<SystemTime>,
}

/// A map drawn.
pub struct Done {
    map: Arc<Atlas>,
    key: Key,
    saved: Option<SystemTime>,
}

/// Why this vault has no map, if it can't have one: a reason the window translates.
pub fn refused(s: &Session) -> Option<&'static str> {
    if s.vault_root.is_none() {
        return Some("no vault is open");
    }
    let most = most_notes(cfg!(target_arch = "wasm32"));
    (s.graph.note_count() > most).then_some("the vault has too many notes for a map on this device")
}

/// The most notes a map is drawn for; `in_the_way`: on the window's own thread.
fn most_notes(in_the_way: bool) -> usize {
    if in_the_way { MAX_IN_THE_WAY } else { MAX_NOTES }
}

fn key(s: &Session) -> Option<Key> {
    let vectors = s.vault_map.vectors_version;
    let excluded = s.options.excluded.clone();
    Some(Key { root: s.vault_root.clone()?, graph: s.graph.version(), excluded, vectors })
}

/// Where the open vault's maps are kept, for a session that keeps them.
fn folder(s: &Session) -> Option<PathBuf> {
    let root = s.vault_root.as_ref().filter(|_| !s.vault_temporary)?;
    let name = crate::recovery::hash(&root.to_string_lossy());
    Some(s.maps.as_ref()?.join(format!("{name:016x}")))
}

/// A file of the open vault's folder: of its words' (`""`) or of a model's.
fn file(s: &Session, what: &str, model: &str) -> Option<PathBuf> {
    let name = match model {
        "" => what.to_string(),
        model => format!("{what}-{:016x}", crate::recovery::hash(model)),
    };
    Some(folder(s)?.join(name))
}

/// Where the vectors a model gave for the open vault's notes are kept.
pub(crate) fn vectors_file(s: &Session, model: &str) -> Option<PathBuf> {
    file(s, "vectors", model)
}

/// Draw the map from these vectors from now on.
pub(crate) fn set_vectors(s: &mut Session, vectors: Vectors) {
    let own = &mut s.vault_map;
    if own.vectors.as_ref().is_none_or(|v| **v != vectors) {
        own.vectors = Some(Arc::new(vectors));
        own.vectors_version += 1;
    }
}

/// Have the vectors of the vault's model in memory when they are ready, and no others.
fn follow_model(s: &mut Session) {
    match embeddings::ready(s) {
        Some((_, None)) => {}
        Some((_, Some(kept))) => set_vectors(s, kept),
        None if s.vault_map.vectors.is_some() => {
            s.vault_map.vectors = None;
            s.vault_map.vectors_version += 1;
        }
        None => {}
    }
}

/// The map to draw for the vault to have its own as it is now; `None` when it has, or can't have one.
pub fn work(s: &mut Session) -> Option<Work> {
    follow_model(s);
    let key = key(s)?;
    let own = &s.vault_map;
    if (own.made_of.as_ref() == Some(&key) && !own.afresh) || refused(s).is_some() {
        return None;
    }
    let same_vault = own.made_of.as_ref().is_some_and(|k| k.root == key.root);
    let excluded = crate::excluded::Filter::new(&key.excluded);
    let shown = s.graph.notes().filter(|n| !excluded.hides(n.as_str()));
    let notes = shown.map(|n| (n.as_str().to_string(), stamp(s, n, own.vectors.as_deref()))).collect();
    let model = own.vectors.as_ref().map_or("", |v| &v.model);
    Some(Work {
        access: s.access.clone(),
        notes,
        before: own.map.clone().filter(|_| same_vault && !own.afresh),
        file: file(s, "map", model),
        afresh: own.afresh,
        vectors: own.vectors.clone(),
        saved: own.saved.filter(|_| same_vault),
        key,
    })
}

/// What a note's file is now, and its vector: another number, and it is read again.
fn stamp(s: &Session, note: &pyrite_model::VaultPath, vectors: Option<&Vectors>) -> u64 {
    let file = s.disk.stamp_of(note).map_or(0, |st| {
        let since = st.modified.and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok());
        since.map_or(1, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)) ^ st.len.rotate_left(48)
    });
    let vector = vectors.and_then(|v| v.notes.get(note.as_str())).map_or(0, |k| k.text | 1);
    file ^ vector.rotate_left(17)
}

impl Work {
    /// Draw it, or bring it up to date. `go` is told how far along it is (0 to 1), and stops it by `false`.
    pub fn run(self, go: &(dyn Fn(f32) -> bool + Sync)) -> Option<Done> {
        let kept = || {
            let file = self.file.as_ref().filter(|f| !self.afresh && io::exists(&self.access, f))?;
            io::read_bytes(&self.access, file, MAX_BYTES).ok().and_then(|b| Atlas::from_bytes(&b)).map(Arc::new)
        };
        let before = self.before.clone().or_else(kept);
        let read = |i: usize| {
            let (path, _) = self.notes.get(i)?;
            let text = io::read_text(&self.access, &self.key.root.join(path), pyrite_model::MAX_DOC_BYTES).ok()?;
            Some(fields(path, &text))
        };
        let of = |i: usize| {
            let (path, _) = self.notes.get(i)?;
            self.vectors.as_ref()?.notes.get(path).map(|k| k.vector.to_vec())
        };
        let given = self.vectors.as_ref().map(|v| Given { model: &v.model, of: &of });
        let map = Arc::new(Atlas::of(&self.notes, &read, given.as_ref(), before.as_deref(), go)?);
        let saved = self.save(&map, before.as_deref());
        Some(Done { map, key: self.key, saved })
    }

    /// Keep the map: at once when it was drawn whole, now and then when a few notes changed. When it was last
    /// kept. (Only a cache: a disk that is full costs a drawing the next time.)
    fn save(&self, map: &Atlas, before: Option<&Atlas>) -> Option<SystemTime> {
        let now = crate::clock::system_now();
        let changes = map.changes();
        let is_new = before.is_none_or(|b| changes < b.changes() || b.model() != map.model());
        let is_old = self.saved.is_none_or(|s| now.duration_since(s).is_ok_and(|d| d > SAVE_EVERY));
        let file = self.file.as_ref()?;
        if !is_new && (changes == 0 || !is_old) {
            return self.saved;
        }
        match io::write_bytes(&self.access, file, &map.to_bytes()) {
            Ok(_) => Some(now),
            Err(e) => {
                crate::log::debug(&format!("the vault's map not kept: {e}"));
                self.saved
            }
        }
    }
}

/// Put a map drawn by [`Work::run`] in the session. One of another vault, or drawn before it was asked to be
/// drawn from nothing, is dropped.
pub fn take(s: &mut Session, done: Done) {
    if s.vault_root.as_ref() != Some(&done.key.root) {
        return;
    }
    let own = &mut s.vault_map;
    let other = own.map.as_ref().is_none_or(|m| **m != *done.map);
    own.map = Some(done.map);
    own.made_of = Some(done.key);
    own.saved = done.saved;
    (own.wanted, own.afresh) = (false, false);
    if other {
        own.version = own.version.wrapping_add(1);
    }
}

/// The map as last drawn, if the open vault has one; it may be behind the last changes.
pub fn shown(s: &Session) -> Option<Arc<Atlas>> {
    let same = s.vault_map.made_of.as_ref().is_some_and(|k| Some(&k.root) == s.vault_root.as_ref());
    s.vault_map.map.clone().filter(|_| same)
}

/// The vault's map, for a command: drawn here and now if it must be, but in a window, whose thread it would
/// hold: there it is the last one drawn. A model that can't read the notes is an error, not a map of another kind.
pub fn current(s: &mut Session) -> Result<Arc<Atlas>, CmdError> {
    if let Some(reason) = refused(s) {
        return Err(CmdError::Disabled(reason.into()));
    }
    if s.vault_map.background {
        s.vault_map.wanted = work(s).is_some();
        return shown(s).ok_or_else(|| CmdError::Disabled("the map is being drawn: ask again in a moment".into()));
    }
    if let Some(work) = embeddings::work(s) {
        embeddings::take(s, work.run(&|_, _| true));
        if let Some(why) = &s.embeddings.problem {
            return Err(CmdError::Failed(format!("the notes couldn't be read by the model: {why}")));
        }
    }
    if let Some(done) = work(s).and_then(|w| w.run(&|_| true)) {
        take(s, done);
    }
    shown(s).ok_or_else(|| CmdError::Failed("the map couldn't be drawn".into()))
}

/// How few notes answer a question at most.
const ANSWERS: usize = 12;
/// Notes less near than this share nothing worth telling.
pub(crate) const LEAST_NEAR: f32 = 0.15;

/// Place a question among these notes, the nearest first; no question on the map when there are none.
fn place_among(s: &mut Session, map: &Atlas, text: String, near: &[(u32, f32)]) {
    s.vault_map.question = map.spot(near).map(|spot| {
        let words = spot.region.and_then(|r| map.regions.get(usize::from(r))).map(|r| r.named.words.clone());
        let path = |(i, w): &(u32, f32)| Some((map.notes.get(*i as usize)?.id.clone(), *w));
        Question { text, spot, words: words.unwrap_or_default(), near: near.iter().filter_map(path).collect() }
    });
}

/// Place a question by its own words; those the map doesn't know are looked for in the notes.
pub(crate) fn place_by_words(s: &mut Session, map: &Atlas, text: String) {
    let mut near = map.nearest_to(&pyrite_atlas::Text { body: &text, ..Default::default() }, ANSWERS);
    near.retain(|(_, w)| *w >= LEAST_NEAR);
    if near.is_empty() {
        near = that_say(s, map, &text);
    }
    place_among(s, map, text, &near);
}

/// The notes that hold a question's words, when those are too rare to have a place of their own on the map (a
/// name one note alone says).
fn that_say(s: &mut Session, map: &Atlas, text: &str) -> Vec<(u32, f32)> {
    let found = s.run("search.global", &serde_json::json!({"query": text})).unwrap_or_default();
    let notes = found.get("results").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
    let place = |n: &serde_json::Value| u32::try_from(map.find(n.get("path")?.as_str()?)?).ok();
    notes.iter().filter_map(place).take(ANSWERS).map(|i| (i, 1.0)).collect()
}

/// Place a question by the vector the vault's model gave it, if the map is drawn from that model.
pub(crate) fn place(s: &mut Session, text: String, vector: &[f32]) {
    let Some(map) = shown(s) else { return };
    let mut near = map.nearest_to_given(vector, ANSWERS);
    near.retain(|(_, w)| *w >= LEAST_NEAR);
    if !near.is_empty() {
        place_among(s, &map, text, &near);
    }
}

/// Another vault opens: nothing of this one's map stays.
pub(crate) fn forget(s: &mut Session) {
    embeddings::forget(s);
    let (background, version) = (s.vault_map.background, s.vault_map.version.wrapping_add(1));
    s.vault_map = VaultMap { background, version, ..VaultMap::default() };
}

/// Have the map drawn from nothing the next time it is needed.
pub fn afresh(s: &mut Session) {
    s.vault_map.afresh = true;
    s.vault_map.wanted = s.vault_map.background;
}

#[cfg(test)]
pub(crate) mod tests;
