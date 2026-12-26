//! The language models that read the notes for the map ([`crate::embeddings`]): which there are, which is used,
//! those to download or to add, as commands and as the settings show them.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::embeddings::{self, Errand, offered};
use crate::params::NoParams;
use crate::shows::{Dialog, Shows};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// The settings' id of the models.
pub const MODELS: &str = "embeddings";

params! {
    pub struct Choice {
        /// One of `embeddings.list`; a server's as `connector/name` (`Ollama/nomic-embed-text`), its connector being
        /// one of the chat's; empty: the notes' own words.
        model: Option<String>,
        /// Must be true for a server's: it gets the text of every note of the open vault, and again when one
        /// changes.
        accept_sending: Option<bool>,
    }
}

params! {
    pub struct Download {
        /// One offered, or any of Hugging Face's of a known kind, by its name there: `intfloat/multilingual-e5-small`.
        model: Option<String>,
        /// Must be true: the files come from Hugging Face, which sees who asks.
        accept_network: Option<bool>,
    }
}

params! {
    pub struct Folder {
        /// The folder that holds its `config.json`, `tokenizer.json` and `model.safetensors`.
        path: Option<String>,
    }
}

params! {
    pub struct Named {
        /// One of `embeddings.list`.
        model: String,
    }
}

params! {
    pub struct Rest {
        /// Minutes without work, 0 to 60; 0: it stays in memory until Pyrite closes.
        minutes: u64,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    let place = "Settings › Embeddings";
    vec![
        CommandSpec::new("embeddings.list", "List Embedding Models", place, list)
            .note("the small language models that can read the notes by their meaning, for the search and the map: those offered, those added, the server's in use; `current`: the one that draws this vault's map (null: the notes' words); `coming`: one being downloaded or tried, with the bytes done and to do")
            .not_in_palette()
            .keeps_document(),
        CommandSpec::new("embeddings.use", "Choose the Embedding Model", place, choose)
            .note("what the search by meaning, the map of subjects and the related notes are worked out from: a model that runs in Pyrite, for every vault, or a server's, for this one")
            .example(r#"{"model": ""}"#)
            .when(embeddings::refused)
            .shows(Shows::SettingsAt(MODELS))
            .keeps_document(),
        CommandSpec::new("embeddings.download", "Download an Embedding Model", place, download)
            .note("goes on the network, to Hugging Face; a window asks first, and downloads beside itself (`embeddings.list` tells when it is here)")
            .example(r#"{"model": "granite-embedding-97m-multilingual-r2", "acceptNetwork": true}"#)
            .when(embeddings::refused)
            .shows(Shows::SettingsAt(MODELS))
            .keeps_document(),
        CommandSpec::new("embeddings.addFolder", "Add an Embedding Model from a Folder", place, add_folder)
            .note("a model downloaded from Hugging Face by other means, of the kind BERT, RoBERTa, XLM-RoBERTa, ModernBERT or Model2Vec; it stays where it is")
            .example(r#"{"path": "/home/me/models/multilingual-e5-small"}"#)
            .when(embeddings::refused)
            .shows(Shows::Asks(&["path"], Dialog::OpenFolder))
            .keeps_document(),
        CommandSpec::new("embeddings.remove", "Remove an Embedding Model", place, remove)
            .note("one Pyrite downloaded is deleted; one added from a folder is only taken off the list")
            .example(r#"{"model": "granite-embedding-97m-multilingual-r2"}"#)
            .when(embeddings::refused)
            .not_in_palette()
            .keeps_document(),
        CommandSpec::new("embeddings.setRest", "Free the Memory After", place, set_rest)
            .note("a model that runs in Pyrite holds hundreds of megabytes: after this many minutes without work it leaves the memory, and comes back by itself when it is needed")
            .example(r#"{"minutes": 2}"#)
            .when(embeddings::refused)
            .keeps_document(),
    ]
}

fn list(s: &mut Session, _: NoParams) -> CmdResult {
    Ok(described(s))
}

/// The models, for an answer and for the settings.
fn described(s: &Session) -> Value {
    let row = |r: &embeddings::Row| {
        let mut out = json!(r);
        if let (Some(o), Some(m)) = (out.as_object_mut(), offered::by_id(&r.model)) {
            o.insert("name".into(), m.name.into());
            o.insert("why".into(), m.why.into());
            o.insert("megabytes".into(), m.megabytes.into());
            o.insert("licence".into(), m.licence.into());
            o.insert("page".into(), m.page().into());
        }
        out
    };
    let reading = s.embeddings.reading.map(|(done, all)| json!({"done": done, "all": all}));
    json!({
        "current": s.embedding_model(),
        "models": s.embedding_models().iter().map(row).collect::<Vec<_>>(),
        "reading": reading,
        "coming": s.embeddings.doing.as_ref().map(|(model, done, all)| json!({"model": model, "done": done, "all": all})),
        "problem": s.embeddings.problem,
    })
}

fn choose(s: &mut Session, v: Choice) -> CmdResult {
    let Some(model) = v.model else { return Ok(described(s)) };
    let model = model.trim();
    if model.contains('/') && v.accept_sending != Some(true) {
        let why = "the server gets the text of every note of this vault: `acceptSending` must be true";
        return Err(CmdError::Params(why.into()));
    }
    embeddings::choose(s, Some(model).filter(|m| !m.is_empty()))?;
    Ok(described(s))
}

fn download(s: &mut Session, v: Download) -> CmdResult {
    let Some(model) = v.model else { return Ok(described(s)) };
    if v.accept_network != Some(true) {
        return Err(CmdError::Params("this goes on the network: `acceptNetwork` must be true".into()));
    }
    embeddings::check_name(s, &model)?;
    send(s, Errand::Download(model))
}

fn add_folder(s: &mut Session, v: Folder) -> CmdResult {
    let Some(path) = v.path else { return Ok(described(s)) };
    let folder = s.access.check_read(Path::new(path.trim()))?;
    embeddings::check_folder(s, &folder)?;
    send(s, Errand::Try(folder))
}

/// Do it here and now, or have the window do it beside itself.
fn send(s: &mut Session, errand: Errand) -> CmdResult {
    if s.embeddings.doing.is_some() {
        return Err(CmdError::Disabled("a model is on its way: wait for it".into()));
    }
    if s.vault_map.background {
        s.embeddings.problem = None;
        let model = errand.model();
        s.embeddings.errand = Some(errand);
        return Ok(json!({"coming": model}));
    }
    let home = s.embeddings.home().map(PathBuf::from);
    let home = home.ok_or_else(|| CmdError::Disabled("this session keeps no models".into()))?;
    let result = errand.run(&home, &|_, _| true);
    embeddings::settle(s, errand, result)?;
    Ok(described(s))
}

fn remove(s: &mut Session, v: Named) -> CmdResult {
    embeddings::remove(s, &v.model)?;
    Ok(described(s))
}

fn set_rest(s: &mut Session, v: Rest) -> CmdResult {
    s.embeddings.set_rest_minutes(v.minutes)?;
    Ok(json!({"minutes": s.embeddings.rest_minutes()}))
}

/// The models' section of the settings (`kind: "embeddings"`).
pub(super) fn section(s: &Session) -> Value {
    let mut row = json!({
        "id": MODELS, "label": "Embedding model", "kind": "embeddings",
        "doc": "A small language model that reads the notes by their meaning, for the search, the map of subjects and the related notes: it knows synonyms and brings languages together. Without one, they go by shared words",
        "connectors": s.chat.connectors(),
    });
    if let (Some(o), Value::Object(more)) = (row.as_object_mut(), described(s)) {
        o.extend(more);
    }
    let rest = json!({
        "id": "embeddingsRest", "label": "Free the Memory After", "kind": "number", "value": s.embeddings.rest_minutes(),
        "doc": "Minutes without work before a model that runs in Pyrite leaves the memory (0: when Pyrite closes). It comes back by itself when it is needed",
        "min": 0, "max": embeddings::MAX_REST_MINUTES, "unit": "min", "command": "embeddings.setRest", "param": "minutes",
    });
    json!({"id": MODELS, "label": "Embeddings", "settings": [row, rest]})
}
