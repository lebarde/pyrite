//! Pyrite's assistant in an editor that speaks the Agent Client Protocol (Zed, for one):
//! `pyrite-cli acp`. The editor holds the conversation; here are the same tools, the same
//! permissions and the same kept conversations as in the window's chat ([`Talk`]).
//!
//! Version 1 of the protocol, read on 2026-12-24 at <https://agentclientprotocol.com>: the one its
//! editors speak, version 2 being a preview. Written here over JSON rather than on the protocol's
//! own library: that one wants an asynchronous runtime, and a dozen messages don't. The tests run a
//! second time in `conformance/`, out of the workspace, where the types the protocol publishes read
//! all that is sent (`all_that_is_sent_is_the_protocols`): run them there when this file changes.
//!
//! What holds:
//!
//! - **The person answers through the editor**, for each change, as in the window; an answer that
//!   can't be read is a no (`an_answer_that_isnt_one_is_a_no`).
//! - **It reaches the vault and nothing else.** The editor's files stay the editor's: what it
//!   attaches is read from the message, never from the disk.
//! - **The MCP servers the editor offers are left alone**: connecting to one is the person's
//!   decision, and Pyrite doesn't do it yet.

mod stdio;
mod wire;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pyrite_engine::Session;
use pyrite_engine::chat::{ChatMode, Model};
use pyrite_engine::conversations::is_dream;
use pyrite_engine::slash::Typed;
use pyrite_harness::{Agent, Answer, Failure, Record};
use pyrite_i18n::{fill, tr};
use serde_json::{Value, json};

use crate::{Talk, note};
use wire::Told;

/// The version of the protocol spoken.
pub const VERSION: u64 = 1;

/// The protocol's error codes ([`Refusal`]).
const INVALID_REQUEST: i64 = -32600;
const NO_METHOD: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const FAILED: i64 = -32603;
const NOT_FOUND: i64 = -32002;

/// Conversations open at once.
const MAX_OPEN: usize = 64;
/// Kept conversations listed at once.
const PAGE: usize = 50;
/// Characters of one message, what the editor attached included.
const MAX_MESSAGE: usize = 200_000;

/// Calls the server back when a model said something, from another thread.
pub type Wake = Box<dyn Fn() + Send + Sync>;

/// What the program that serves the protocol gives it: vaults, and a way to reach the models.
pub trait Host {
    /// The vault for an editor that works in `cwd`.
    fn vault(&self, cwd: &Path) -> Result<PathBuf, String>;
    /// A session on that vault, with the person's connectors and models.
    fn open(&self, vault: &Path) -> Result<Session, String>;
    /// What reaches `model`.
    fn connect(&self, model: &Model, wake: Wake) -> Box<dyn Agent>;
}

/// The assistant as the protocol's agent: messages in ([`Server::hear`]), messages out
/// ([`Server::say`]), nothing read nor written by itself.
pub struct Server<'a> {
    host: &'a dyn Host,
    /// Makes what wakes the program up when a model speaks.
    wake: &'a dyn Fn() -> Wake,
    ready: bool,
    /// The editor shows summaries of what came before.
    shows_summaries: bool,
    vaults: BTreeMap<PathBuf, Session>,
    open: BTreeMap<String, Open>,
    /// The questions the editor was asked: the conversation, and the call.
    asked: BTreeMap<u64, (String, String)>,
    questions: u64,
    out: Vec<Value>,
}

/// A conversation open in the editor.
struct Open {
    vault: PathBuf,
    talk: Talk,
    mode: ChatMode,
    /// `connector/name`: the one the person chose, and the one the conversation is with.
    model: String,
    with: String,
    /// The editor's request that waits for the turn's end.
    prompt: Option<Value>,
    told: Told,
}

/// An error of the protocol.
struct Refusal {
    code: i64,
    message: String,
    data: Option<Value>,
}

impl Refusal {
    fn new(code: i64, message: impl Into<String>) -> Refusal {
        Refusal { code, message: message.into(), data: None }
    }

    fn unknown(id: &str) -> Refusal {
        let message = "Resource not found".to_string();
        Refusal { code: NOT_FOUND, message, data: Some(json!({"sessionId": id})) }
    }
}

type Answered = Result<Value, Refusal>;

impl<'a> Server<'a> {
    /// A server with nothing open. `wake` makes what the models call when they speak: the program
    /// then calls [`Server::say`].
    pub fn new(host: &'a dyn Host, wake: &'a dyn Fn() -> Wake) -> Server<'a> {
        Server {
            host,
            wake,
            ready: false,
            shows_summaries: false,
            vaults: BTreeMap::new(),
            open: BTreeMap::new(),
            asked: BTreeMap::new(),
            questions: 0,
            out: Vec::new(),
        }
    }

    /// Hear one message of the editor's: a request, a notification, or its answer to a question.
    pub fn hear(&mut self, message: &Value) {
        let id = message.get("id").filter(|id| !id.is_null());
        let method = message.get("method").and_then(Value::as_str);
        let none = json!({});
        let params = message.get("params").unwrap_or(&none);
        match (method, id) {
            (Some(method), Some(id)) => {
                let answer = match method {
                    "session/prompt" => self.prompt(id, params),
                    _ => self.request(method, params).map(Some),
                };
                match answer {
                    Ok(Some(result)) => self.reply(id, Ok(result)),
                    // The turn's end answers it.
                    Ok(None) => {}
                    Err(refusal) => self.reply(id, Err(refusal)),
                }
                self.after(method, params);
            }
            (Some(method), None) => self.notified(method, params),
            (None, Some(id)) => self.answered(id, message),
            (None, None) => {
                self.reply(&Value::Null, Err(Refusal::new(INVALID_REQUEST, "neither a request nor an answer")));
            }
        }
    }

    /// A line that isn't JSON.
    pub fn hear_junk(&mut self) {
        self.reply(&Value::Null, Err(Refusal::new(-32700, "Parse error")));
    }

    /// Do what can be done now; all there is to send, in order.
    pub fn say(&mut self) -> Vec<Value> {
        let ids: Vec<String> = self.open.keys().cloned().collect();
        for id in ids {
            self.turn(&id);
        }
        std::mem::take(&mut self.out)
    }

    /// The editor is gone: nothing more is asked of the models.
    pub fn close(&mut self) {
        for open in self.open.values_mut() {
            open.talk.stop();
        }
    }

    fn reply(&mut self, id: &Value, answer: Answered) {
        self.out.push(match answer {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err(Refusal { code, message, data }) => {
                let mut error = json!({"code": code, "message": message});
                if let (Some(data), Some(e)) = (data, error.as_object_mut()) {
                    e.insert("data".into(), data);
                }
                json!({"jsonrpc": "2.0", "id": id, "error": error})
            }
        });
    }

    fn update(&mut self, id: &str, update: Value) {
        self.out.push(wire::update(id, update));
    }

    fn request(&mut self, method: &str, params: &Value) -> Answered {
        if method == "initialize" {
            return Ok(self.initialize(params));
        }
        if !self.ready {
            return Err(Refusal::new(INVALID_REQUEST, "`initialize` comes first"));
        }
        match method {
            "session/new" => self.begin(params),
            "session/load" | "session/resume" => self.reopen(params, method == "session/load"),
            "session/list" => self.list(params),
            "session/close" => {
                let id = text(params, "sessionId")?;
                self.forget(id);
                Ok(json!({}))
            }
            "session/set_mode" => {
                let (id, mode) = (text(params, "sessionId")?, text(params, "modeId")?);
                self.set(id, "mode", mode)?;
                let options = self.options(id)?;
                self.update(id, json!({"sessionUpdate": "config_option_update", "configOptions": options}));
                Ok(json!({}))
            }
            "session/set_config_option" => {
                let (id, option) = (text(params, "sessionId")?, text(params, "configId")?);
                self.set(id, option, text(params, "value")?)?;
                if option == "mode" {
                    let mode = self.opened(id)?.mode.as_str();
                    self.update(id, json!({"sessionUpdate": "current_mode_update", "currentModeId": mode}));
                }
                Ok(json!({"configOptions": self.options(id)?}))
            }
            _ => Err(Refusal::new(NO_METHOD, "Method not found")),
        }
    }

    fn initialize(&mut self, params: &Value) -> Value {
        self.ready = true;
        self.shows_summaries = params.pointer("/clientCapabilities/session/compaction").is_some_and(|c| !c.is_null());
        json!({
            "protocolVersion": VERSION,
            "agentCapabilities": {
                "loadSession": true,
                "promptCapabilities": {"embeddedContext": true},
                "sessionCapabilities": {"list": {}, "resume": {}, "close": {}},
            },
            "agentInfo": {"name": "pyrite", "title": "Pyrite", "version": env!("CARGO_PKG_VERSION")},
            "authMethods": [],
        })
    }

    /// The vault for an editor working in the request's `cwd`, opened if it wasn't.
    fn vault(&mut self, params: &Value) -> Result<PathBuf, Refusal> {
        let cwd = Path::new(text(params, "cwd")?);
        if !cwd.is_absolute() {
            return Err(Refusal::new(INVALID_PARAMS, "`cwd` is an absolute path"));
        }
        let failed = |why: String| Refusal::new(FAILED, why);
        let vault = self.host.vault(cwd).map_err(failed)?;
        if !self.vaults.contains_key(&vault) {
            let session = self.host.open(&vault).map_err(failed)?;
            self.vaults.insert(vault.clone(), session);
        }
        Ok(vault)
    }

    fn begin(&mut self, params: &Value) -> Answered {
        let vault = self.vault(params)?;
        let session = self.vaults.get(&vault).ok_or_else(|| Refusal::unknown(""))?;
        let id = session.new_conversation_id(false, |id| self.open.contains_key(id));
        let open = self.with_model(&vault, |agent, mode, _| Ok(Talk::named(&id, agent, mode)))?;
        self.open.insert(id.clone(), open);
        self.described(&id, true)
    }

    /// A kept conversation, told again to the editor (`replay`) or only gone on with.
    fn reopen(&mut self, params: &Value, replay: bool) -> Answered {
        let id = text(params, "sessionId")?.to_string();
        let vault = self.vault(params)?;
        self.forget(&id);
        let mut open = self
            .with_model(&vault, |agent, mode, s| Talk::open(s, agent, mode, &id).map_err(|_| Refusal::unknown(&id)))?;
        let updates = open.told.records(open.talk.records(), &vault, self.shows_summaries, true);
        if replay {
            updates.into_iter().for_each(|u| self.update(&id, u));
        }
        self.open.insert(id.clone(), open);
        self.described(&id, false)
    }

    /// A conversation with the model the person talks with in Pyrite, in the mode they chose there.
    fn with_model(
        &self,
        vault: &Path,
        talk: impl FnOnce(Box<dyn Agent>, ChatMode, &Session) -> Result<Talk, Refusal>,
    ) -> Result<Open, Refusal> {
        if self.open.len() >= MAX_OPEN {
            return Err(Refusal::new(FAILED, format!("at most {MAX_OPEN} conversations are open at once")));
        }
        let session = self.vaults.get(vault).ok_or_else(|| Refusal::unknown(""))?;
        let current = session.chat.models().into_iter().find(|m| m.current).map(|m| m.model);
        let model = current.ok_or_else(|| {
            Refusal::new(FAILED, tr("Choose the assistant's model in Pyrite first: Settings › Assistant"))
        })?;
        let mode = session.chat.mode();
        let agent = self.agent(session, &model)?;
        let talk = talk(agent, mode, session)?;
        let with = model.clone();
        Ok(Open { vault: vault.to_path_buf(), talk, mode, model, with, prompt: None, told: Told::default() })
    }

    fn agent(&self, session: &Session, model: &str) -> Result<Box<dyn Agent>, Refusal> {
        let reached = session
            .chat
            .reach(model)
            .ok_or_else(|| Refusal::new(INVALID_PARAMS, format!("`{model}` isn't one of the assistant's models")))?;
        Ok(self.host.connect(&reached, (self.wake)()))
    }

    /// What the editor is told of a conversation it opens; `new`: with its id.
    fn described(&self, id: &str, new: bool) -> Answered {
        let open = self.opened(id)?;
        let mut answer = json!({"configOptions": self.options(id)?, "modes": wire::modes(open.mode)});
        if let (true, Some(a)) = (new, answer.as_object_mut()) {
            a.insert("sessionId".into(), json!(id));
        }
        Ok(answer)
    }

    fn opened(&self, id: &str) -> Result<&Open, Refusal> {
        self.open.get(id).ok_or_else(|| Refusal::unknown(id))
    }

    fn options(&self, id: &str) -> Answered {
        let open = self.opened(id)?;
        let models = self.vaults.get(&open.vault).map(|s| s.chat.models()).unwrap_or_default();
        Ok(wire::options(open.mode, &open.model, &models))
    }

    /// The person changes an option in the editor, for this conversation alone. Another model
    /// begins with the next message.
    fn set(&mut self, id: &str, option: &str, value: &str) -> Result<(), Refusal> {
        let open = self.open.get_mut(id).ok_or_else(|| Refusal::unknown(id))?;
        match option {
            "mode" => {
                let modes = [ChatMode::Plan, ChatMode::Ask, ChatMode::Auto];
                let mode = modes.into_iter().find(|m| m.as_str() == value);
                open.mode = mode.ok_or_else(|| Refusal::new(INVALID_PARAMS, format!("no mode `{value}`")))?;
                open.talk.set_mode(open.mode);
            }
            "model" => {
                let models = self.vaults.get(&open.vault).map(|s| s.chat.models()).unwrap_or_default();
                if !models.iter().any(|m| m.model == value) {
                    return Err(Refusal::new(INVALID_PARAMS, format!("no model `{value}`")));
                }
                open.model = value.to_string();
            }
            _ => return Err(Refusal::new(INVALID_PARAMS, format!("no option `{option}`"))),
        }
        Ok(())
    }

    /// The vault's kept conversations, the last begun first, a page at a time. A dream isn't one:
    /// what it proposes is reviewed in Pyrite.
    fn list(&mut self, params: &Value) -> Answered {
        let cwd = match params.get("cwd").and_then(Value::as_str) {
            Some(cwd) => cwd.to_string(),
            None => match self.vaults.keys().next() {
                Some(vault) => vault.display().to_string(),
                None => return Ok(json!({"sessions": []})),
            },
        };
        let vault = self.vault(&json!({"cwd": cwd}))?;
        let from: usize = match params.get("cursor").filter(|c| !c.is_null()) {
            Some(cursor) => cursor
                .as_str()
                .and_then(|c| c.parse().ok())
                .ok_or_else(|| Refusal::new(INVALID_PARAMS, "`cursor` isn't one of ours"))?,
            None => 0,
        };
        let mut kept = self.vaults.get(&vault).map(Session::conversations).unwrap_or_default();
        kept.retain(|k| !is_dream(&k.id));
        let page: Vec<Value> = kept.iter().skip(from).take(PAGE).map(|k| wire::listed(k, &cwd)).collect();
        let mut answer = json!({"sessions": page});
        let next = from.saturating_add(PAGE);
        if let (true, Some(a)) = (next < kept.len(), answer.as_object_mut()) {
            a.insert("nextCursor".into(), json!(next.to_string()));
        }
        Ok(answer)
    }

    fn forget(&mut self, id: &str) {
        if let Some(mut open) = self.open.remove(id) {
            open.talk.stop();
            if let Some(session) = self.vaults.get_mut(&open.vault) {
                open.talk.tick(session);
            }
            if let Some(prompt) = open.prompt {
                self.reply(&prompt, Ok(json!({"stopReason": "cancelled"})));
            }
        }
        self.asked.retain(|_, (of, _)| of != id);
    }

    /// After a conversation opens: the commands its vault defines.
    fn after(&mut self, method: &str, params: &Value) {
        if !matches!(method, "session/new" | "session/load" | "session/resume") {
            return;
        }
        let opened = self.out.last().and_then(|m| m.get("result")).map(|r| r.get("sessionId").cloned());
        let Some(id) = opened.and_then(|id| id.or_else(|| params.get("sessionId").cloned())) else { return };
        let Some(id) = id.as_str().map(String::from) else { return };
        let commands = self
            .open
            .get(&id)
            .and_then(|o| self.vaults.get(&o.vault))
            .map(|s| wire::commands(&s.slash_commands("")))
            .unwrap_or_default();
        self.update(&id, json!({"sessionUpdate": "available_commands_update", "availableCommands": commands}));
    }

    /// The person speaks. `None`: the turn's end will answer.
    fn prompt(&mut self, request: &Value, params: &Value) -> Result<Option<Value>, Refusal> {
        if !self.ready {
            return Err(Refusal::new(INVALID_REQUEST, "`initialize` comes first"));
        }
        let id = text(params, "sessionId")?;
        let open = self.open.get_mut(id).ok_or_else(|| Refusal::unknown(id))?;
        let session = self.vaults.get_mut(&open.vault).ok_or_else(|| Refusal::unknown(id))?;
        if open.prompt.is_some() || open.talk.assistant().busy() {
            return Err(Refusal::new(INVALID_REQUEST, "a turn is under way in this conversation"));
        }
        let blocks = params.get("prompt").and_then(Value::as_array);
        let blocks = blocks.ok_or_else(|| Refusal::new(INVALID_PARAMS, "`prompt` is missing"))?;
        let (said, attached) = wire::message(blocks, &open.vault)?;
        if said.chars().count().saturating_add(attached.chars().count()) > MAX_MESSAGE {
            return Err(Refusal::new(INVALID_PARAMS, format!("a message has at most {MAX_MESSAGE} characters")));
        }
        // What the editor, or Pyrite's window, wrote since.
        let _ = session.run("vault.refresh", &json!({}));
        if open.with != open.model {
            let reached = session.chat.reach(&open.model);
            let reached = reached.ok_or_else(|| Refusal::new(FAILED, format!("no model `{}`", open.model)))?;
            let agent = self.host.connect(&reached, (self.wake)());
            open.talk.go_on_with(agent, open.mode);
            open.with = open.model.clone();
        }
        open.talk.set_context(session.chat.context_of(&open.model));
        let whole = |text: &str| if attached.is_empty() { text.to_string() } else { format!("{text}\n\n{attached}") };
        match session.typed_in_chat(&said) {
            Typed::Text => open.talk.send(session, &whole(&said), None),
            Typed::Say(prompt) => open.talk.send(session, &whole(&prompt), Some(&said)),
            Typed::Run(command, params) => {
                let answer = run(session, &mut open.talk, command, &params);
                if let Some(answer) = answer {
                    self.update(id, wire::said(&answer, "pyrite"));
                    return Ok(Some(json!({"stopReason": "end_turn"})));
                }
            }
        }
        open.told.skip_what_was_typed(open.talk.records());
        open.prompt = Some(request.clone());
        Ok(None)
    }

    fn notified(&mut self, method: &str, params: &Value) {
        let id = match method {
            "session/cancel" => params.get("sessionId").and_then(Value::as_str).map(String::from),
            // The same, by the request it cancels.
            "$/cancel_request" => {
                let request = params.get("requestId");
                self.open
                    .iter()
                    .find(|(_, o)| o.prompt.is_some() && o.prompt.as_ref() == request)
                    .map(|(id, _)| id.clone())
            }
            _ => None,
        };
        let Some(id) = id else { return };
        if let Some(open) = self.open.get_mut(&id) {
            open.talk.stop();
            open.told.cancelled = true;
        }
        self.asked.retain(|_, (of, _)| *of != id);
    }

    /// The editor's answer to a question. Nothing but the two words offered is a yes.
    fn answered(&mut self, id: &Value, message: &Value) {
        let Some((session, call)) = id.as_u64().and_then(|id| self.asked.remove(&id)) else { return };
        let chosen = message.pointer("/result/outcome").filter(|o| o.get("outcome") == Some(&json!("selected")));
        let answer = match chosen.and_then(|o| o.get("optionId")).and_then(Value::as_str) {
            Some(wire::ALLOW) => Answer::Allow,
            Some(wire::ALWAYS) => Answer::AllowAlways,
            _ => Answer::Refuse,
        };
        if let Some(open) = self.open.get_mut(&session) {
            open.talk.answer(&call, answer);
        }
    }

    /// Turn one conversation, and tell what came of it.
    fn turn(&mut self, id: &str) {
        let Some(open) = self.open.get_mut(id) else { return };
        let Some(session) = self.vaults.get_mut(&open.vault) else { return };
        open.talk.tick(session);
        let assistant = open.talk.assistant();
        let mut out: Vec<Value> = Vec::new();
        let mut updates = open.told.records(open.talk.records(), &open.vault, self.shows_summaries, false);
        if self.shows_summaries {
            updates.extend(open.told.summing_up(assistant.summing_up(), open.talk.records()));
        }
        out.extend(updates.into_iter().map(|u| wire::update(id, u)));
        for question in assistant.questions() {
            let pending = |(of, call): &(String, String)| of == id && *call == question.call.id;
            if !self.asked.values().any(pending) {
                self.questions = self.questions.saturating_add(1);
                self.asked.insert(self.questions, (id.to_string(), question.call.id.clone()));
                out.push(wire::permission(self.questions, id, &question, &open.vault));
            }
        }
        let mut ended = None;
        if !assistant.busy()
            && let Some(prompt) = open.prompt.take()
        {
            if let Some(room) = assistant.context() {
                let usage = json!({"sessionUpdate": "usage_update", "used": assistant.held(), "size": room});
                out.push(wire::update(id, usage));
            }
            let cancelled = std::mem::take(&mut open.told.cancelled);
            ended = Some((prompt, end(open.talk.records(), cancelled)));
        }
        self.out.extend(out);
        if let Some((prompt, answer)) = ended {
            self.reply(&prompt, answer);
        }
    }
}

/// Run one of Pyrite's own commands typed in the editor: what to answer at once, or `None` when a
/// turn began.
fn run(s: &mut Session, talk: &mut Talk, command: &str, params: &Value) -> Option<String> {
    let given = |name: &str| params.get(name).and_then(Value::as_str);
    match command {
        "chat.compact" if talk.sum_up(given("focus").unwrap_or_default()) => None,
        "chat.compact" => Some(tr("Nothing to sum up since the last time").to_string()),
        "chat.makeNote" => Some(match note::make(s, talk.records(), given("name")) {
            Ok(path) => fill(tr("Created {note}"), &[("note", &format!("`{path}`"))]),
            Err(why) => why,
        }),
        _ => Some(tr("This command is for Pyrite's window: your editor has its own").to_string()),
    }
}

/// How a turn ended, for the editor.
fn end(records: &[Record], cancelled: bool) -> Answered {
    let reason = |reason: &str| Ok(json!({"stopReason": reason}));
    if cancelled {
        return reason("cancelled");
    }
    let last = records.iter().rev().find(|r| !matches!(r, Record::Spent(_)));
    match last {
        Some(Record::Failed(Failure::TooManyCalls)) => reason("max_turn_requests"),
        Some(Record::Failed(Failure::TooLong)) => reason("max_tokens"),
        Some(Record::Failed(Failure::Model(why))) => {
            Err(Refusal::new(FAILED, fill(tr("The model gave no answer: {error}"), &[("error", why)])))
        }
        _ => reason("end_turn"),
    }
}

/// A text parameter, which must be there.
fn text<'v>(params: &'v Value, name: &str) -> Result<&'v str, Refusal> {
    let missing = || Refusal::new(INVALID_PARAMS, format!("`{name}` is missing, or isn't a text"));
    params.get(name).and_then(Value::as_str).ok_or_else(missing)
}

pub use stdio::serve_stdio;

#[cfg(test)]
mod reads;
#[cfg(test)]
mod tests;
