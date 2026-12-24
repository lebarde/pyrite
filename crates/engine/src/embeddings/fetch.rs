//! What goes on the network for the models, and nothing else does: a download from Hugging Face when the person asks,
//! each time (`embeddings.download`, whose `acceptNetwork` the window sets after saying what it means); and the
//! server they chose to read a vault's notes, which gets their text.

use std::path::Path;

use super::{here, is_id, offered};
use crate::chat::Server;
use crate::{CmdError, FileAccess, io};

/// Where models are published.
pub const HOST: &str = "https://huggingface.co";
/// What the host says of the visitors it logs.
pub const PRIVACY_STATEMENT: &str = "https://huggingface.co/privacy";

/// The owner, the name and the revision of `model`: one offered (its id), or another by its name there
/// (`owner/name`, as at the top of its page; its address does too).
fn named(model: &str) -> Result<(&str, &str, &str), CmdError> {
    if let Some(m) = offered::by_id(model) {
        return Ok((m.owner, m.id, m.revision));
    }
    let short = model.trim().trim_start_matches(HOST).trim_matches('/');
    match short.split_once('/') {
        Some((owner, name)) if is_id(owner) && is_id(name) => Ok((owner, name, "main")),
        _ => Err(CmdError::Params(format!("`{model}` isn't a model's name (owner/name, as on its page)"))),
    }
}

/// The same, when no model of `home` has its name.
pub(super) fn free<'a>(model: &'a str, home: &Path) -> Result<(&'a str, &'a str, &'a str), CmdError> {
    let found = named(model)?;
    if io::exists(&FileAccess::Unrestricted, &home.join(found.1)) {
        return Err(CmdError::Params(format!("there is a model `{}` already", found.1)));
    }
    Ok(found)
}

/// Download `model` in a folder of its own in `home`, once each file was read whole and the model gave a vector: a broken
/// download leaves nothing. Its id. `go` is told the bytes done and to do, and stops it by `false`. It takes a
/// while: a window runs it on another thread.
pub fn download(model: &str, home: &Path, go: &dyn Fn(u64, u64) -> bool) -> Result<String, CmdError> {
    let (owner, name, revision) = free(model, home)?;
    let access = FileAccess::Unrestricted;
    let whole = home.join(name);
    // (Not a model's name, and not listed: a half of one is never taken for one.)
    let part = home.join(format!(".{name}"));
    let forget = || if io::exists(&access, &part) { io::delete_path(&access, &part) } else { Ok(()) };
    forget()?;
    let done = files(&format!("{HOST}/{owner}/{name}/resolve/{revision}"), name, &part, go)
        .and_then(|()| here::try_out(&part).map_err(CmdError::Failed))
        .and_then(|()| io::rename_file(&access, &part, &whole));
    if done.is_err() {
        let _ = forget();
    }
    done.map(|_| name.to_string())
}

/// The model's files, put in `folder`: the small ones first, which say whether the big one is worth it.
#[cfg(not(target_arch = "wasm32"))]
fn files(from: &str, name: &str, folder: &Path, go: &dyn Fn(u64, u64) -> bool) -> Result<(), CmdError> {
    let access = FileAccess::Unrestricted;
    let quiet = |_: u64, _: u64| true;
    let needed = |file: &str, max: usize, go: &dyn Fn(u64, u64) -> bool| {
        let bytes = net::file(&format!("{from}/{file}"), max, go)?;
        bytes.ok_or_else(|| CmdError::Failed(format!("{name} can't be run here: it has no {file}")))
    };
    let config = needed("config.json", here::MAX_OTHER, &quiet)?;
    let mut others = Vec::new();
    for file in here::HELPFUL {
        others.extend(net::file(&format!("{from}/{file}"), here::MAX_OTHER, &quiet)?.map(|bytes| (file, bytes)));
    }
    let modules = others.iter().find(|(f, _)| *f == "modules.json").map(|(_, b)| b.as_slice());
    here::could_run(&config, modules).map_err(|e| CmdError::Failed(format!("{name}: {e}")))?;
    others.push(("config.json", config));
    others.push(("tokenizer.json", needed("tokenizer.json", here::MAX_OTHER, &quiet)?));
    let weights = needed(here::WEIGHTS, here::MAX_WEIGHTS, go)?;
    if offered::by_id(name).is_some_and(|m| m.sha256 != net::sum(&weights)) {
        return Err(CmdError::Failed(format!("{name}: what came isn't the model Pyrite knows")));
    }
    others.push((here::WEIGHTS, weights));
    for (file, bytes) in others {
        io::write_bytes(&access, &folder.join(file), &bytes)?;
    }
    Ok(())
}

/// The web has its browser's rules, and no room for a model.
#[cfg(target_arch = "wasm32")]
fn files(_: &str, _: &str, _: &Path, _: &dyn Fn(u64, u64) -> bool) -> Result<(), CmdError> {
    Err(CmdError::Failed("a web page can't hold a language model".into()))
}

#[cfg(target_arch = "wasm32")]
pub(super) fn vectors(_: &Server, _: &str, _: &[String]) -> Result<Vec<Vec<f32>>, String> {
    Err("a web page can't ask a server for vectors".into())
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) use net::vectors;

#[cfg(not(target_arch = "wasm32"))]
mod net {
    use std::io::Read;
    use std::time::Duration;

    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    use super::Server;
    use crate::CmdError;

    /// How long a host has to begin to answer.
    const PATIENCE: Duration = Duration::from_secs(30);
    /// How long a server has for the vectors of a few notes: it may have to load its model first.
    const THINKING: Duration = Duration::from_secs(300);
    /// Bytes read between two looks at whether to go on.
    const CHUNK: usize = 256 * 1024;
    /// A server's answer, at most.
    const MAX_ANSWER: u64 = 64 * 1024 * 1024;
    /// What is told of an error's text.
    const MAX_ERROR: u64 = 400;

    /// A file of the network of at most `max` bytes; `None`: there is none.
    pub fn file(url: &str, max: usize, go: &dyn Fn(u64, u64) -> bool) -> Result<Option<Vec<u8>>, CmdError> {
        let failed = |e: &dyn std::fmt::Display| CmdError::Failed(format!("couldn't download {url}: {e}"));
        let config =
            ureq::Agent::config_builder().timeout_connect(Some(PATIENCE)).timeout_recv_response(Some(PATIENCE));
        let agent: ureq::Agent = config.build().into();
        let answer = match agent.get(url).call() {
            Err(ureq::Error::StatusCode(404)) => return Ok(None),
            answer => answer.map_err(|e| failed(&e))?,
        };
        let length = answer.body().content_length();
        if length.is_some_and(|n| n > max as u64) {
            return Err(failed(&format!("it is larger than {} MB", max / 1_000_000)));
        }
        let mut reader = answer.into_body().into_with_config().limit(max as u64).reader();
        let mut all = Vec::new();
        loop {
            let before = all.len();
            reader.by_ref().take(CHUNK as u64).read_to_end(&mut all).map_err(|e| failed(&e))?;
            if !go(all.len() as u64, length.unwrap_or(0)) {
                return Err(CmdError::Failed("the download was stopped".into()));
            }
            if all.len() == before {
                break;
            }
        }
        if length.is_some_and(|n| n != all.len() as u64) {
            return Err(failed(&"it came cut short"));
        }
        Ok(Some(all))
    }

    /// The SHA-256 of these bytes, as it is written.
    pub fn sum(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// The vectors a server gives for these texts, in their order (`POST address/embeddings`, as OpenAI's, which
    /// Ollama, LM Studio, vLLM and others answer too). An error never holds the key.
    pub fn vectors(server: &Server, model: &str, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        let builder = ureq::Agent::config_builder().timeout_global(Some(THINKING)).http_status_as_error(false);
        let agent: ureq::Agent = builder.build().into();
        let mut request = agent.post(format!("{}/embeddings", server.address.trim_end_matches('/')));
        if let Some(key) = &server.key {
            request = request.header("Authorization", format!("Bearer {}", key.reveal()));
        }
        let body = json!({"model": model, "input": texts}).to_string();
        let sent = request.header("Content-Type", "application/json").send(body);
        let mut answer = sent.map_err(|e| format!("{}: {e}", server.address))?;
        if !answer.status().is_success() {
            let mut why = String::new();
            let _ = answer.body_mut().as_reader().take(MAX_ERROR).read_to_string(&mut why);
            return Err(format!("{}: {} {}", server.address, answer.status(), why.trim()));
        }
        let text = answer.body_mut().with_config().limit(MAX_ANSWER).read_to_string().map_err(|e| e.to_string())?;
        read(&text, texts.len()).ok_or_else(|| format!("{}: this model gave no vectors", server.address))
    }

    /// The vectors of an answer to `count` texts: all of them, or it isn't one.
    fn read(text: &str, count: usize) -> Option<Vec<Vec<f32>>> {
        let said: Value = serde_json::from_str(text).ok()?;
        let mut all: Vec<Option<Vec<f32>>> = vec![None; count];
        for (i, one) in said.get("data")?.as_array()?.iter().enumerate() {
            let at = one.get("index").and_then(Value::as_u64).map_or(Some(i), |n| usize::try_from(n).ok())?;
            let numbers = one.get("embedding")?.as_array()?.iter().map(|x| x.as_f64().map(|x| x as f32));
            *all.get_mut(at)? = Some(numbers.collect::<Option<_>>()?);
        }
        all.into_iter().collect()
    }
}
