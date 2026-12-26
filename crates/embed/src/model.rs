//! A model, read from its files, and what is the same for every kind: the text cut in pieces, a long one read in
//! several windows, the vector brought to length 1.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};

use candle_core::safetensors::SliceSafetensors;
use serde::Deserialize;
use tokenizers::Tokenizer;

use crate::Error;
use crate::encoder::{Encoder, Shape};
use crate::memory::{give_back, last_of_pool};
use crate::table::Table;

/// The most pieces read at once. A model may take thousands, but its time grows with their square, and those
/// chosen for a map of notes say what they have to in the first hundreds.
pub(crate) const WINDOW: usize = 512;
/// The most windows of a text that are read; the rest of it isn't.
const MAX_WINDOWS: usize = 4;

/// A model's files, as they are.
#[derive(Clone, Copy, Debug, Default)]
pub struct Files<'a> {
    /// `config.json`: its kind and its sizes.
    pub config: &'a [u8],
    /// `tokenizer.json`: how it cuts a text.
    pub tokenizer: &'a [u8],
    /// `model.safetensors`: what it learnt.
    pub weights: &'a [u8],
    /// `modules.json`: what is done with what it says, one step after the other.
    pub modules: Option<&'a [u8]>,
    /// `1_Pooling/config.json`: how the pieces' vectors make one.
    pub pooling: Option<&'a [u8]>,
    /// `config_sentence_transformers.json`: what is put before a text.
    pub prompts: Option<&'a [u8]>,
}

/// What a text is: some models were taught to tell a question from what answers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A note.
    Passage,
    /// A question asked of the notes.
    Question,
}

/// What a text gave: its vector, or none when it says nothing to the model.
pub type Embedded = Result<Option<Vec<f32>>, Error>;

/// A model ready to work.
pub struct Model {
    tokenizer: Tokenizer,
    kind: Kind,
    /// The pieces put around a text, counted.
    around: usize,
    before_passage: String,
    before_question: String,
}

enum Kind {
    Table(Table),
    Encoder(Encoder),
}

/// How the vectors of a text's pieces make one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pooling {
    First,
    Mean,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pools {
    pooling_mode_cls_token: bool,
    pooling_mode_mean_tokens: bool,
    /// How newer files say it.
    pooling_mode: Option<String>,
}

#[derive(Deserialize)]
struct Step {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Prompts {
    prompts: std::collections::BTreeMap<String, String>,
}

fn json<T: for<'a> Deserialize<'a>>(file: &'static str, bytes: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(bytes).map_err(|e| Error::File { file, why: e.to_string() })
}

/// What a model does after its encoder that this crate doesn't: refused, not skipped.
fn check_steps(modules: Option<&[u8]>) -> Result<(), Error> {
    let steps: Vec<Step> = modules.map_or(Ok(Vec::new()), |b| json("modules.json", b))?;
    for step in steps {
        let name = step.kind.rsplit('.').next().unwrap_or_default();
        if !["Transformer", "Pooling", "Normalize", "StaticEmbedding"].contains(&name) {
            return Err(Error::Unknown(format!("the model has a step that isn't known here: {name}")));
        }
    }
    Ok(())
}

fn pooling(file: Option<&[u8]>) -> Result<Pooling, Error> {
    let Some(file) = file else { return Ok(Pooling::Mean) };
    let said: Pools = json("1_Pooling/config.json", file)?;
    match (said.pooling_mode.as_deref(), said.pooling_mode_cls_token, said.pooling_mode_mean_tokens) {
        (Some("mean"), ..) | (None, false, true) => Ok(Pooling::Mean),
        (Some("cls"), ..) | (None, true, false) => Ok(Pooling::First),
        _ => Err(Error::Unknown("the model gathers its vectors in a way that isn't known here".into())),
    }
}

impl Model {
    /// Whether a model whose `config.json` and `modules.json` are these is of a kind known here, which can be told
    /// before its weights are downloaded.
    pub fn could_read(config: &[u8], modules: Option<&[u8]>) -> Result<(), Error> {
        check_steps(modules)?;
        // (A table's says nothing of layers: its weights alone tell.)
        let said: serde_json::Value = json("config.json", config)?;
        if said.get("hidden_size").is_none() { Ok(()) } else { json::<Shape>("config.json", config)?.check() }
    }

    /// Read a model.
    pub fn read(files: &Files) -> Result<Model, Error> {
        check_steps(files.modules)?;
        let mut tokenizer = guarded(|| Tokenizer::from_bytes(files.tokenizer))?;
        // Windows are cut here, and texts read one by one: nothing to cut or to fill.
        let _ = tokenizer.with_truncation(None);
        tokenizer.with_padding(None);
        let weights = SliceSafetensors::new(files.weights)
            .map_err(|e| Error::File { file: "model.safetensors", why: e.to_string() })?;
        let kind = match Table::read(&weights, &tokenizer)? {
            Some(table) => Kind::Table(table),
            None => {
                let shape: Shape = json("config.json", files.config)?;
                Kind::Encoder(Encoder::read(&shape, &weights, pooling(files.pooling)?)?)
            }
        };
        let around = match kind {
            Kind::Table(_) => 0,
            Kind::Encoder(_) => pieces(&tokenizer, "", true)?.len(),
        };
        let said: Prompts = files.prompts.map_or(Ok(Prompts::default()), |b| json("its prompts", b))?;
        let before = |names: &[&str]| names.iter().find_map(|n| said.prompts.get(*n)).cloned().unwrap_or_default();
        Ok(Model {
            tokenizer,
            kind,
            around,
            before_passage: before(&["document", "passage"]),
            before_question: before(&["query"]),
        })
    }

    /// Put these before a text, for a model whose files don't say it.
    #[must_use]
    pub fn with_prompts(mut self, passage: &str, question: &str) -> Model {
        self.before_passage = passage.to_string();
        self.before_question = question.to_string();
        self
    }

    /// How many numbers its vectors have.
    pub fn dimensions(&self) -> usize {
        match &self.kind {
            Kind::Table(t) => t.dimensions(),
            Kind::Encoder(e) => e.dimensions(),
        }
    }

    /// The vector of a text, of length 1; `None` when nothing in it says anything to the model.
    pub fn embed(&self, text: &str, role: Role) -> Embedded {
        // (The sums' libraries stop on what they didn't foresee.)
        let stopped = |_| Err(Error::Sums(candle_core::Error::Msg("its sums stopped".into())));
        catch_unwind(AssertUnwindSafe(|| self.read_text(text, role))).unwrap_or_else(stopped)
    }

    fn read_text(&self, text: &str, role: Role) -> Embedded {
        let before = if role == Role::Question { &self.before_question } else { &self.before_passage };
        let whole = format!("{before}{}", text.trim());
        let encoder = match &self.kind {
            Kind::Table(table) => return table.embed(&pieces(&self.tokenizer, &whole, false)?),
            Kind::Encoder(encoder) => encoder,
        };
        let all = pieces(&self.tokenizer, &whole, true)?;
        if all.len() <= self.around {
            return Ok(None);
        }
        let most = encoder.longest().min(WINDOW);
        if all.len() <= most {
            return Ok(unit(encoder.embed(&all)?));
        }
        self.by_windows(encoder, &all, most)
    }

    /// A text too long to be read at once: the middle of its windows' vectors, each between the pieces the model
    /// wants around a text.
    fn by_windows(&self, encoder: &Encoder, all: &[u32], most: usize) -> Result<Option<Vec<f32>>, Error> {
        // One piece before and the others after, as every tokenizer of these kinds does.
        let (first, rest) = all.split_at(self.around.min(1));
        let (said, last) = rest.split_at(rest.len().saturating_sub(self.around.saturating_sub(1)));
        let room = most.saturating_sub(self.around).max(1);
        let mut sum = vec![0.0f32; encoder.dimensions()];
        for part in said.chunks(room).take(MAX_WINDOWS) {
            // (The last may be short: it counts for what it holds.)
            let share = part.len() as f32 / room as f32;
            if let Some(v) = unit(encoder.embed(&[first, part, last].concat())?) {
                sum.iter_mut().zip(v).for_each(|(s, x)| *s += x * share);
            }
        }
        Ok(unit(sum))
    }

    /// The vectors of many notes. `go` is asked before each, and stops the work by `false`: `None` then.
    ///
    /// A core works on one text from its beginning to its end. The matrices' library would share the sums
    /// of each text between all the cores, and texts read side by side would then wait for one another: a pool of one
    /// thread for each is what stops it. One text for each real core, too: the second thread a core may offer has
    /// nothing left to do sums with (measured on 12 cores of two threads: 339 notes a second by 12 texts, 301 by 23).
    pub fn embed_all(&self, texts: &[String], go: &(dyn Fn() -> bool + Sync)) -> Option<Vec<Embedded>> {
        let cores = num_cpus::get_physical().min(num_cpus::get().saturating_sub(1)).max(1);
        let next = AtomicUsize::new(0);
        let work = || {
            let mut done = Vec::new();
            while let Some((i, text)) =
                Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, texts.get(i)?)))
            {
                if !go() {
                    return None;
                }
                done.push((i, self.embed(text, Role::Passage)));
            }
            Some(done)
        };
        let whole = || (work(), last_of_pool());
        let alone = || match rayon::ThreadPoolBuilder::new().num_threads(1).build() {
            Ok(pool) => pool.install(whole),
            Err(_) => whole(),
        };
        let ended: Vec<(Option<Vec<_>>, Vec<u8>)> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..cores.min(texts.len())).map(|_| scope.spawn(alone)).collect();
            threads.into_iter().map(|t| t.join().unwrap_or_default()).collect()
        });
        give_back();
        let (parts, _last): (Vec<_>, Vec<_>) = ended.into_iter().unzip();
        let parts: Option<Vec<_>> = parts.into_iter().collect();
        let mut all: Vec<(usize, Embedded)> = parts?.into_iter().flatten().collect();
        all.sort_by_key(|(i, _)| *i);
        Some(all.into_iter().map(|(_, v)| v).collect())
    }
}

/// What the library that cuts texts gives. It trusts its file, and stops on one that contradicts itself (a mark
/// named but never told, `a_tokenizer_that_contradicts_itself_is_an_error`): an error here, as any spoilt file is.
fn guarded<T>(f: impl FnOnce() -> tokenizers::Result<T>) -> Result<T, Error> {
    let why = |why: String| Error::File { file: "tokenizer.json", why };
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(done) => done.map_err(|e| why(e.to_string())),
        Err(_) => Err(why("it contradicts itself".into())),
    }
}

/// The numbers of a text's pieces.
fn pieces(tokenizer: &Tokenizer, text: &str, with_marks: bool) -> Result<Vec<u32>, Error> {
    let cut = guarded(|| tokenizer.encode_fast(text, with_marks))?;
    Ok(cut.get_ids().to_vec())
}

/// A vector brought to length 1; `None` for one that has no direction.
pub(crate) fn unit(mut vector: Vec<f32>) -> Option<Vec<f32>> {
    let long = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
    if !long.is_finite() || long <= 1e-12 {
        return None;
    }
    vector.iter_mut().for_each(|x| *x /= long);
    Some(vector)
}
