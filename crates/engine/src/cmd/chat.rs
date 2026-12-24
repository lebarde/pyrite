//! The chat with the assistant ([`crate::chat`]): `chat.*`.

use serde_json::json;

use crate::chat::{Answer, ChatMode, Key, Request};
use crate::params::NoParams;
use crate::shows::{List, Shows};
use crate::slash::Typed;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// Characters of one message.
const MAX_MESSAGE: usize = 100_000;
/// Characters of an address, of a key, or of a model's name.
const MAX_NAME: usize = 1_000;
/// Characters of a connector's name.
const MAX_CONNECTOR: usize = 60;
/// The settings' ids of the connectors and the models.
pub const CONNECTORS: &str = "connectors";
/// The models', beside [`CONNECTORS`].
pub const MODELS: &str = "models";

params! {
    pub struct Message {
        /// what to say to the assistant
        text: String,
    }
}

params! {
    pub struct TypedName {
        /// the start of a command's name; absent: all of them
        typed: Option<String>,
    }
}

params! {
    pub struct SetConnector {
        /// its name, in the settings and the chat's menu; its host when absent
        name: Option<String>,
        /// where it speaks OpenAI's format: `http://127.0.0.1:11434/v1`
        address: Option<String>,
        /// the key it wants, if any (empty: forget it); another address forgets it too
        apikey: Option<String>,
    }
}

params! {
    pub struct ConnectorNamed {
        /// a connector's name
        name: String,
    }
}

params! {
    pub struct NewModel {
        /// its connector and its name there: `Ollama/gemma4:12b`
        model: Option<String>,
    }
}

params! {
    pub struct ModelNamed {
        /// one of the chat's models: `Ollama/gemma4:12b`
        model: String,
    }
}

params! {
    pub struct MaybeModel {
        /// one of the chat's models: `Ollama/gemma4:12b`
        model: Option<String>,
    }
}

params! {
    pub struct DefaultModel {
        /// one of the chat's models (empty: none)
        model: Option<String>,
    }
}

params! {
    pub struct SetMode {
        /// `plan` (it reads only), `ask` (it asks before each change) or `auto` (it makes the
        /// changes that can be put back, and asks before the others); absent: the next one
        mode: Option<ChatMode>,
    }
}

params! {
    pub struct AnswerQuestion {
        /// `allow`, `always` (this tool, for the conversation) or `refuse`
        answer: Answer,
        /// the call asked about (`chat.questions`); absent: the first question
        id: Option<String>,
    }
}

params! {
    pub struct CallNamed {
        /// a call of the assistant's that changed something
        id: String,
    }
}

params! {
    pub struct Conversation {
        /// a kept conversation's id; absent: answers those of the vault
        id: Option<String>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("chat.send", "Send a Message", "Agents", send)
            .note("to the window's assistant, which reads the vault's notes to answer, and sends what it reads to the model's server; a message that starts with /name runs that command (`chat.commands`)")
            .example(r#"{"text": "What did I write about the concert?"}"#)
            .when(can_send)
            .not_in_palette()
            .keeps_document(),
        CommandSpec::new("chat.commands", "The Chat's Commands", "Agents", commands)
            .note("those a message may start with: Pyrite's, and those the vault defines in AGENTS.md (a line that starts with /name, up to a blank line) or in its settings folder's commands/")
            .example(r#"{"typed": "mo"}"#)
            .when(available)
            .not_in_palette()
            .keeps_document(),
        CommandSpec::new("chat.stop", "Stop the Answer", "Agents", stop).when(answering).keeps_document(),
        CommandSpec::new("chat.new", "New Conversation", "Agents", new_conversation)
            .note("the window's conversation with the assistant is forgotten")
            .when(available)
            .keeps_document(),
        CommandSpec::new("chat.setMode", "Set the Chat's Mode", "Agents", set_mode)
            .note("what the assistant may do without asking, for this conversation and the next ones; kept for the user")
            .example(r#"{"mode": "ask"}"#)
            .when(available)
            .keeps_document(),
        CommandSpec::new("chat.questions", "The Assistant's Questions", "Agents", questions)
            .note("the changes the assistant waits to make, oldest first, each with what it would do (`shown`), and the calls whose change may be put back; `busy`: it is answering, or waits for an answer")
            .when(available)
            .not_in_palette()
            .keeps_document(),
        CommandSpec::new("chat.answer", "Answer the Assistant", "Agents", answer)
            .note("allows or refuses the change the assistant asks to make")
            .example(r#"{"answer": "allow"}"#)
            .when(asking)
            .not_in_palette()
            .keeps_document(),
        CommandSpec::new("chat.putBack", "Put Back a Change", "Agents", put_back)
            .note("the note is as it was before that call of the assistant's; refused when it changed since")
            .example(r#"{"id": "call-1"}"#)
            .when(available)
            .not_in_palette()
            .keeps_document(),
        CommandSpec::new("chat.history", "Open a Conversation", "Agents", history)
            .note("goes on with a conversation kept in the vault (its settings folder's assistant/); without `id`, answers those there are, the last begun first")
            .example(r#"{"id": "2026-12-21_10-30-12"}"#)
            .when(has_vault_and_assistant)
            .shows(Shows::Picks("id", List::Conversations))
            .keeps_document(),
        CommandSpec::new("chat.setModel", "Set the Chat's Model", "Agents", set_model)
            .note("the conversation goes on with it; the next one begins with the default model. Without `model`, answers the models to choose from")
            .example(r#"{"model": "Ollama/gemma4:12b"}"#)
            .when(available)
            .shows(Shows::Picks("model", List::Models))
            .keeps_document(),
        CommandSpec::new("chat.setDefaultModel", "Set the Default Model", "Agents", set_default)
            .note("the one conversations begin with. Without `model`, answers the models to choose from")
            .example(r#"{"model": "Ollama/gemma4:12b"}"#)
            .when(available)
            .shows(Shows::Picks("model", List::Models))
            .keeps_document(),
        CommandSpec::new("chat.setConnector", "Add a Connector", "Agents", set_connector)
            .note("a server that runs models; one of the same name is changed. The notes the assistant reads go to it")
            .example(r#"{"name": "Ollama", "address": "http://127.0.0.1:11434/v1"}"#)
            .when(available)
            .shows(Shows::SettingsAt(CONNECTORS))
            .keeps_document(),
        CommandSpec::new("chat.removeConnector", "Remove a Connector", "Agents", remove_connector)
            .note("its key and its models go with it")
            .example(r#"{"name": "Ollama"}"#)
            .when(available)
            .not_in_palette()
            .keeps_document(),
        CommandSpec::new("chat.addModel", "Add an AI Model", "Agents", add_model)
            .example(r#"{"model": "Ollama/gemma4:12b"}"#)
            .when(available)
            .shows(Shows::SettingsAt(MODELS))
            .keeps_document(),
        CommandSpec::new("chat.removeModel", "Remove a Model", "Agents", remove_model)
            .example(r#"{"model": "Ollama/gemma4:12b"}"#)
            .when(available)
            .not_in_palette()
            .keeps_document(),
    ]
}

/// The window has an assistant.
pub(crate) fn available(s: &Session) -> Option<&'static str> {
    (!s.chat.available).then_some("this window has no assistant")
}

fn asking(s: &Session) -> Option<&'static str> {
    available(s).or(s.chat.questions.is_empty().then_some("the assistant asks nothing"))
}

fn has_vault_and_assistant(s: &Session) -> Option<&'static str> {
    available(s).or(s.settings_dir().is_none().then_some("open a vault first"))
}

fn set_mode(s: &mut Session, v: SetMode) -> CmdResult {
    let mode = v.mode.unwrap_or_else(|| s.chat.mode().next());
    s.chat.set_mode(mode)?;
    Ok(json!({"mode": mode.as_str()}))
}

fn questions(s: &mut Session, _: NoParams) -> CmdResult {
    Ok(json!({"busy": s.chat.busy, "mode": s.chat.mode().as_str(), "questions": s.chat.questions,
        "putBack": s.chat.put_back}))
}

fn answer(s: &mut Session, v: AnswerQuestion) -> CmdResult {
    let id = match v.id {
        Some(id) if s.chat.questions.iter().any(|q| q.id == id) => id,
        Some(id) => return Err(CmdError::Params(format!("the assistant asks nothing about `{id}`"))),
        None => s.chat.questions.first().map(|q| q.id.clone()).unwrap_or_default(),
    };
    s.chat.questions.retain(|q| q.id != id);
    s.chat.requests.push(Request::Answer(Some(id.clone()), v.answer));
    Ok(json!({"id": id, "answer": v.answer.as_str()}))
}

fn put_back(s: &mut Session, v: CallNamed) -> CmdResult {
    if !s.chat.put_back.contains(&v.id) {
        return Err(CmdError::Params(format!("`{}` changed nothing that may be put back now", v.id)));
    }
    s.chat.requests.push(Request::PutBack(v.id.clone()));
    Ok(json!({"id": v.id}))
}

fn history(s: &mut Session, v: Conversation) -> CmdResult {
    let kept = s.conversations();
    let Some(id) = v.id else {
        if kept.is_empty() {
            return Err(CmdError::Disabled("no conversation is kept in this vault".into()));
        }
        let ids: Vec<&str> = kept.iter().map(|k| k.id.as_str()).collect();
        let labels: Vec<String> = kept.iter().map(|k| format!("{} · {}", k.title, k.began)).collect();
        return Ok(json!({"conversations": ids, "labels": labels}));
    };
    if !kept.iter().any(|k| k.id == id) {
        return Err(CmdError::Params(format!("no conversation `{id}` is kept in this vault")));
    }
    s.chat.requests.push(Request::Resume(id.clone()));
    Ok(json!({"id": id}))
}

fn answering(s: &Session) -> Option<&'static str> {
    available(s).or((!s.chat.busy).then_some("the assistant isn't answering"))
}

fn can_send(s: &Session) -> Option<&'static str> {
    available(s)
        .or(s.vault_root.is_none().then_some("open a vault first"))
        .or(s.chat.model().is_none().then_some("choose a model first"))
        .or(s.chat.busy.then_some("the assistant is already answering"))
}

fn send(s: &mut Session, v: Message) -> CmdResult {
    let text = v.text.trim();
    if text.is_empty() || text.chars().count() > MAX_MESSAGE {
        return Err(CmdError::Params(format!("`text` has 1 to {MAX_MESSAGE} characters")));
    }
    let request = match s.typed_in_chat(text) {
        Typed::Run(id, params) => return s.run(id, &params),
        Typed::Say(prompt) => Request::Send { text: prompt, typed: Some(text.to_string()) },
        Typed::Text => Request::Send { text: text.to_string(), typed: None },
    };
    s.chat.requests.push(request);
    s.chat.busy = true;
    Ok(json!({"sent": true}))
}

fn commands(s: &mut Session, v: TypedName) -> CmdResult {
    let typed = v.typed.unwrap_or_default();
    Ok(json!({"commands": s.slash_commands(typed.trim_start_matches('/'))}))
}

fn stop(s: &mut Session, _: NoParams) -> CmdResult {
    s.chat.requests.push(Request::Stop);
    Ok(json!({"stopped": true}))
}

fn new_conversation(s: &mut Session, _: NoParams) -> CmdResult {
    s.chat.requests.push(Request::New);
    s.chat.begin_again();
    Ok(json!({"new": true}))
}

/// `text` is something to write on one line.
fn right(text: &str, max: usize) -> bool {
    !text.is_empty() && text.chars().count() <= max && !text.chars().any(char::is_control)
}

/// A connector's address without its scheme, its port and what follows.
fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split(['/', ':']).next().unwrap_or(rest)
}

fn set_connector(s: &mut Session, v: SetConnector) -> CmdResult {
    // Nothing said: which there are (the window opens the settings).
    if v.name.is_none() && v.address.is_none() && v.apikey.is_none() {
        return Ok(json!({"connectors": s.chat.connectors()}));
    }
    let name = v.name.as_deref().unwrap_or_default().trim();
    let there = s.chat.server(name).map(|server| server.address);
    let address = v.address.or(there).unwrap_or_default();
    let address = address.trim().trim_end_matches('/');
    let web = address.starts_with("http://") || address.starts_with("https://");
    if !web || !right(address, MAX_NAME) || address.contains(char::is_whitespace) || host(address).is_empty() {
        return Err(CmdError::Params("`address` starts with http:// or https://".into()));
    }
    let name = if name.is_empty() { host(address) } else { name };
    if !right(name, MAX_CONNECTOR) || name.contains('/') {
        return Err(CmdError::Params(format!("`name` has 1 to {MAX_CONNECTOR} characters, and no /")));
    }
    let key = v.apikey.as_deref().map(str::trim);
    // It goes in a header: visible ASCII.
    if key.is_some_and(|k| k.len() > MAX_NAME || !k.bytes().all(|b| b.is_ascii_graphic())) {
        return Err(CmdError::Params("`apikey` isn't a key".into()));
    }
    s.chat.set_connector(name, address, key.map(Key::new))?;
    Ok(json!({"connectors": s.chat.connectors()}))
}

fn remove_connector(s: &mut Session, v: ConnectorNamed) -> CmdResult {
    if s.chat.server(&v.name).is_none() {
        return Err(no_connector(&v.name));
    }
    s.chat.remove_connector(&v.name)?;
    Ok(json!({"connectors": s.chat.connectors()}))
}

fn no_connector(name: &str) -> CmdError {
    CmdError::Params(format!("no connector is named `{name}`"))
}

fn add_model(s: &mut Session, v: NewModel) -> CmdResult {
    if let Some(model) = v.model.as_deref().map(str::trim) {
        let (connector, name) = model.split_once('/').unwrap_or_default();
        if s.chat.server(connector).is_none() {
            return Err(no_connector(connector));
        }
        if !right(name, MAX_NAME) {
            return Err(CmdError::Params("`model` is a connector and a name: Ollama/gemma4:12b".into()));
        }
        s.chat.add_model(model)?;
    }
    Ok(json!({"models": s.chat.models()}))
}

/// `model`, which must be one of the chat's.
fn known(s: &Session, model: &str) -> Result<(), CmdError> {
    let there = s.chat.models().iter().any(|m| m.model == model);
    there.then_some(()).ok_or_else(|| CmdError::Params(format!("`{model}` isn't one of the chat's models")))
}

fn remove_model(s: &mut Session, v: ModelNamed) -> CmdResult {
    known(s, &v.model)?;
    s.chat.remove_model(&v.model)?;
    Ok(json!({"models": s.chat.models()}))
}

/// The models to choose from, when the command doesn't say which.
fn choices(s: &Session) -> CmdResult {
    let models: Vec<String> = s.chat.models().into_iter().map(|m| m.model).collect();
    if models.is_empty() {
        return Err(CmdError::Disabled("add a model first".into()));
    }
    Ok(json!({"models": models}))
}

fn set_model(s: &mut Session, v: MaybeModel) -> CmdResult {
    let Some(model) = v.model else { return choices(s) };
    known(s, &model)?;
    s.chat.choose(&model);
    Ok(json!({"model": model}))
}

fn set_default(s: &mut Session, v: DefaultModel) -> CmdResult {
    let Some(model) = v.model else { return choices(s) };
    if model.is_empty() {
        s.chat.set_default(None)?;
    } else {
        known(s, &model)?;
        s.chat.set_default(Some(&model))?;
    }
    Ok(json!({"default": model}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    use crate::sample::sample_document;

    fn session() -> Session {
        let mut s = Session::new(sample_document());
        s.chat.available = true;
        s
    }

    #[test]
    fn a_window_without_an_assistant_refuses_the_chat() {
        let mut s = Session::new(sample_document());
        for (id, params) in [
            ("chat.send", json!({"text": "hello"})),
            ("chat.stop", json!({})),
            ("chat.new", json!({})),
            ("chat.setModel", json!({"model": "a/b"})),
            ("chat.setDefaultModel", json!({"model": "a/b"})),
            ("chat.setConnector", json!({"address": "http://127.0.0.1:1"})),
            ("chat.addModel", json!({"model": "a/b"})),
            ("workspace.showChat", json!({})),
        ] {
            assert!(matches!(s.run(id, &params), Err(CmdError::Disabled(_))), "{id}");
        }
        assert!(s.take_chat_requests().is_empty());
    }

    #[test]
    fn a_message_waits_for_the_windows_assistant() {
        let mut s = session();
        let hello = json!({"text": " hello "});
        assert!(s.run("chat.send", &hello).is_err(), "no vault, no model");
        s.vault_root = Some("/nowhere".into());
        assert!(s.run("chat.send", &hello).is_err(), "no model");
        s.run("chat.setConnector", &json!({"name": " Home ", "address": "http://127.0.0.1:11434/v1/"})).unwrap();
        s.run("chat.addModel", &json!({"model": "Home/m"})).unwrap();
        assert!(s.run("chat.send", &json!({"text": "  "})).is_err(), "nothing said");
        s.run("chat.send", &hello).unwrap();
        assert!(s.run("chat.send", &hello).is_err(), "one at a time");
        s.run("chat.stop", &json!({})).unwrap();
        assert_eq!(s.take_chat_requests(), [Request::Send { text: "hello".into(), typed: None }, Request::Stop]);
        let model = s.chat.model().unwrap();
        assert_eq!((model.server.address.as_str(), model.name.as_str()), ("http://127.0.0.1:11434/v1", "m"));
    }

    #[test]
    fn what_is_wrong_changes_nothing() {
        let mut s = session();
        let refused = |s: &mut Session, id: &str, params: Value| {
            let r = s.run(id, &params);
            assert!(matches!(r, Err(CmdError::Params(_))), "{id} {params}: {r:?}");
        };
        for address in ["", "localhost:11434", "file:///etc/passwd", "http://a b", "ftp://x", "http://"] {
            refused(&mut s, "chat.setConnector", json!({"address": address}));
        }
        refused(&mut s, "chat.setConnector", json!({"address": "http://x", "name": "a/b"}));
        refused(&mut s, "chat.setConnector", json!({"address": "http://x", "apikey": "two words"}));
        refused(&mut s, "chat.addModel", json!({"model": "x/m"}));
        refused(&mut s, "chat.removeConnector", json!({"name": "x"}));
        assert!(s.chat.connectors().is_empty());
        s.run("chat.setConnector", &json!({"address": "http://x:1/v1"})).unwrap();
        assert_eq!(s.chat.connectors()[0].name, "x", "named after its host");
        refused(&mut s, "chat.addModel", json!({"model": "x/"}));
        refused(&mut s, "chat.setModel", json!({"model": "x/m"}));
        refused(&mut s, "chat.setDefaultModel", json!({"model": "x/m"}));
        assert!(s.run("chat.setModel", &json!({})).is_err(), "no model to choose");
        assert!(s.chat.models().is_empty());
    }

    /// A key given is never said again, by any command.
    #[test]
    fn a_key_is_never_answered() {
        let mut s = session();
        let set = json!({"name": "Cloud", "address": "https://x/v1", "apikey": "sk-secret"});
        let mut said = s.run("chat.setConnector", &set).unwrap().to_string();
        s.run("chat.setConnector", &json!({"name": "Cloud"})).unwrap();
        assert!(s.chat.connectors()[0].key, "kept, the address being the same");
        said += &s.run("workspace.openSettings", &json!({})).unwrap().to_string();
        said += &s.run("chat.setConnector", &json!({})).unwrap().to_string();
        assert!(!said.contains("sk-secret"), "{said}");
        s.run("chat.setConnector", &json!({"name": "Cloud", "apikey": ""})).unwrap();
        assert!(!s.chat.connectors()[0].key);
    }

    /// The mode goes round with no parameter and is kept for the user; an answer must be to a
    /// question there is; only a change the window offers may be put back.
    #[test]
    fn the_mode_questions_and_changes() {
        let mut s = session();
        let mode = |s: &mut Session, params| s.run("chat.setMode", &params).unwrap()["mode"].clone();
        assert_eq!(s.chat.mode(), ChatMode::Ask, "asks first by default");
        assert_eq!(mode(&mut s, json!({})), "auto");
        assert_eq!(mode(&mut s, json!({})), "plan");
        assert_eq!(mode(&mut s, json!({"mode": "ask"})), "ask");
        assert!(s.run("chat.answer", &json!({"answer": "allow"})).is_err(), "nothing asked");
        s.chat.questions =
            vec![crate::chat::Question { id: "c1".into(), tool: "edit_note".into(), path: None, shown: Value::Null }];
        assert!(s.run("chat.answer", &json!({"answer": "allow", "id": "c2"})).is_err());
        assert_eq!(s.run("chat.answer", &json!({"answer": "refuse"})).unwrap()["id"], "c1");
        assert!(s.chat.questions.is_empty());
        assert!(s.run("chat.putBack", &json!({"id": "c1"})).is_err(), "not offered");
        s.chat.put_back = vec!["c1".into()];
        s.run("chat.putBack", &json!({"id": "c1"})).unwrap();
        let requests = s.take_chat_requests();
        assert_eq!(requests, vec![Request::Answer(Some("c1".into()), Answer::Refuse), Request::PutBack("c1".into())]);
        assert!(s.run("chat.history", &json!({})).is_err(), "no vault");
    }
}
