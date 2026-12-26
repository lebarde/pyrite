//! A model run in Pyrite: its files read from their folder, its vectors. The web has none of it, and says so.

use std::path::Path;

/// The files a model can't do without.
pub const NEEDED: [&str; 3] = ["config.json", "tokenizer.json", WEIGHTS];
/// What it learnt: nearly all of its size.
pub const WEIGHTS: &str = "model.safetensors";
/// Those that say how it is used, when it has them.
pub const HELPFUL: [&str; 3] = ["modules.json", "1_Pooling/config.json", "config_sentence_transformers.json"];
/// The biggest weights taken: a model of half a billion numbers. A bigger one is a server's.
pub const MAX_WEIGHTS: usize = 2 * 1024 * 1024 * 1024;
/// The biggest of the other files: a tokenizer of many languages has some 35 MB.
pub const MAX_OTHER: usize = 128 * 1024 * 1024;

/// What some families of models were taught to see before a note and before a question, by a word of their name: their
/// pages say it, their files often don't.
const BEFORE: &[(&str, &str, &str)] = &[
    ("e5", "passage: ", "query: "),
    ("nomic", "search_document: ", "search_query: "),
    ("embeddinggemma", "title: none | text: ", "task: search result | query: "),
];

/// What to put before a note and before a question for a model of this name.
pub fn before(name: &str) -> Option<(&'static str, &'static str)> {
    let name = name.to_lowercase();
    let says = |word: &str| name.split(|c: char| !c.is_ascii_alphanumeric()).any(|part| part == word);
    BEFORE.iter().find(|(word, ..)| says(word)).map(|(_, note, question)| (*note, *question))
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::path::Path;
    use std::sync::Arc;

    use pyrite_embed::{Files, Model, Role};

    use super::{MAX_OTHER, MAX_WEIGHTS, NEEDED, WEIGHTS, before};
    use crate::{FileAccess, io};

    /// A model in memory.
    pub type Engine = Model;

    /// Read the model of a folder.
    pub fn open(folder: &Path) -> Result<Engine, String> {
        let read = |name: &str| {
            let max = if name == WEIGHTS { MAX_WEIGHTS } else { MAX_OTHER };
            io::read_bytes(&FileAccess::Unrestricted, &folder.join(name), max).map_err(|e| e.to_string())
        };
        let maybe = |name: &str| read(name).ok();
        let [config, tokenizer, weights] = NEEDED.map(read);
        let (config, tokenizer, weights) = (config?, tokenizer?, weights?);
        let (modules, pooling) = (maybe("modules.json"), maybe("1_Pooling/config.json"));
        let prompts = maybe("config_sentence_transformers.json");
        let files = Files {
            config: &config,
            tokenizer: &tokenizer,
            weights: &weights,
            modules: modules.as_deref(),
            pooling: pooling.as_deref(),
            prompts: prompts.as_deref(),
        };
        let model = Model::read(&files).map_err(|e| e.to_string())?;
        Ok(match before(&super::super::name_of(folder)) {
            Some((note, question)) if prompts.is_none() => model.with_prompts(note, question),
            _ => model,
        })
    }

    /// The vectors of some notes; `None` when `go` said to stop. A text that says nothing to the model has none.
    pub fn notes(
        model: &Engine,
        texts: &[String],
        go: &(dyn Fn() -> bool + Sync),
    ) -> Option<Result<Vec<Option<Vec<f32>>>, String>> {
        let all = model.embed_all(texts, go)?;
        Some(all.into_iter().collect::<Result<_, _>>().map_err(|e| e.to_string()))
    }

    /// Drop a model, and give the system the memory it leaves; beside the window, which would wait some hundredths of a
    /// second for it.
    pub fn let_go(model: Arc<Engine>) {
        let job = move || {
            drop(model);
            pyrite_embed::give_back();
        };
        // (No thread to be had: the job is dropped here, the model with it.)
        if std::thread::Builder::new().name("rest".into()).spawn(job).is_err() {
            pyrite_embed::give_back();
        }
    }

    /// The vector of a question.
    pub fn question(model: &Engine, text: &str) -> Result<Option<Vec<f32>>, String> {
        model.embed(text, Role::Question).map_err(|e| e.to_string())
    }

    /// Whether a model of these files could be run, before the biggest one is downloaded.
    pub fn could_run(config: &[u8], modules: Option<&[u8]>) -> Result<(), String> {
        Model::could_read(config, modules).map_err(|e| e.to_string())
    }
}

#[cfg(target_arch = "wasm32")]
mod native {
    use std::path::Path;

    /// There is none on the web.
    pub enum Engine {}

    const NONE: &str = "a web page can't hold a language model";

    pub fn open(_: &Path) -> Result<Engine, String> {
        Err(NONE.into())
    }

    pub fn notes(
        model: &Engine,
        _: &[String],
        _: &(dyn Fn() -> bool + Sync),
    ) -> Option<Result<Vec<Option<Vec<f32>>>, String>> {
        match *model {}
    }

    pub fn let_go(model: std::sync::Arc<Engine>) {
        match *model {}
    }

    pub fn question(model: &Engine, _: &str) -> Result<Option<Vec<f32>>, String> {
        match *model {}
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::could_run;
pub use native::{Engine, let_go, notes, open, question};

/// Read a model and have it say something: what the person adds works, or they are told why it doesn't.
pub fn try_out(folder: &Path) -> Result<(), String> {
    let model = open(folder)?;
    match question(&model, "A note about bread, stars and music.")? {
        Some(_) => Ok(()),
        None => Err("the model gives no vector".into()),
    }
}
