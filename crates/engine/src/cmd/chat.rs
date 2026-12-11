//! The chat with the assistant ([`crate::chat`]): `chat.*`.

use serde_json::json;

use crate::chat::{Model, Request};
use crate::params::NoParams;
use crate::shows::{Dialog, Shows};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// Characters of one message.
const MAX_MESSAGE: usize = 100_000;
/// Characters of an address, or of a model's name.
const MAX_NAME: usize = 1_000;

params! {
    pub struct Message {
        /// what to say to the assistant
        text: String,
    }
}

params! {
    pub struct SetModel {
        /// where the model speaks OpenAI's format: `http://127.0.0.1:11434/v1`
        address: String,
        /// its name there: `gemma4:12b`
        model: String,
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("chat.send", "Send a Message", "Agents", send)
            .note("to the window's assistant, which reads the vault's notes to answer, and sends what it reads to the model's server")
            .example(r#"{"text": "What did I write about the concert?"}"#)
            .when(can_send)
            .not_in_palette()
            .keeps_document(),
        CommandSpec::new("chat.stop", "Stop the Answer", "Agents", stop).when(answering).keeps_document(),
        CommandSpec::new("chat.new", "New Conversation", "Agents", new_conversation)
            .note("the window's conversation with the assistant is forgotten")
            .when(available)
            .keeps_document(),
        CommandSpec::new("chat.setModel", "Set the Chat's Model", "Agents", set_model)
            .note("the conversation goes on with it")
            .example(r#"{"address": "http://127.0.0.1:11434/v1", "model": "gemma4:12b"}"#)
            .when(available)
            .shows(Shows::Asks(&["address", "model"], Dialog::ChatModel))
            .keeps_document(),
    ]
}

/// The window has an assistant.
pub(crate) fn available(s: &Session) -> Option<&'static str> {
    (!s.chat.available).then_some("this window has no assistant")
}

fn answering(s: &Session) -> Option<&'static str> {
    available(s).or((!s.chat.busy).then_some("the assistant isn't answering"))
}

fn can_send(s: &Session) -> Option<&'static str> {
    available(s)
        .or(s.vault_root.is_none().then_some("open a vault first"))
        .or(s.chat.model.is_none().then_some("choose a model first"))
        .or(s.chat.busy.then_some("the assistant is already answering"))
}

fn send(s: &mut Session, v: Message) -> CmdResult {
    let text = v.text.trim();
    if text.is_empty() || text.chars().count() > MAX_MESSAGE {
        return Err(CmdError::Params(format!("`text` has 1 to {MAX_MESSAGE} characters")));
    }
    s.chat.requests.push(Request::Send(text.to_string()));
    s.chat.busy = true;
    Ok(json!({"sent": true}))
}

fn stop(s: &mut Session, _: NoParams) -> CmdResult {
    s.chat.requests.push(Request::Stop);
    Ok(json!({"stopped": true}))
}

fn new_conversation(s: &mut Session, _: NoParams) -> CmdResult {
    s.chat.requests.push(Request::New);
    Ok(json!({"new": true}))
}

fn set_model(s: &mut Session, v: SetModel) -> CmdResult {
    let (address, model) = (v.address.trim().trim_end_matches('/'), v.model.trim());
    let right = |t: &str| !t.is_empty() && t.chars().count() <= MAX_NAME && !t.chars().any(char::is_control);
    let web = address.starts_with("http://") || address.starts_with("https://");
    if !web || !right(address) || address.contains(char::is_whitespace) {
        return Err(CmdError::Params("`address` starts with http:// or https://".into()));
    }
    if !right(model) {
        return Err(CmdError::Params(format!("`model` has 1 to {MAX_NAME} characters")));
    }
    s.chat.choose(Model { address: address.to_string(), model: model.to_string() })?;
    Ok(json!({"model": s.chat.model}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::sample_document;

    #[test]
    fn a_window_without_an_assistant_refuses_the_chat() {
        let mut s = Session::new(sample_document());
        for (id, params) in [
            ("chat.send", json!({"text": "hello"})),
            ("chat.stop", json!({})),
            ("chat.new", json!({})),
            ("chat.setModel", json!({"address": "http://127.0.0.1:1", "model": "m"})),
            ("workspace.showChat", json!({})),
        ] {
            assert!(matches!(s.run(id, &params), Err(CmdError::Disabled(_))), "{id}");
        }
        assert!(s.take_chat_requests().is_empty());
    }

    #[test]
    fn a_message_waits_for_the_windows_assistant() {
        let mut s = Session::new(sample_document());
        s.chat.available = true;
        let hello = json!({"text": " hello "});
        assert!(s.run("chat.send", &hello).is_err(), "no vault, no model");
        s.vault_root = Some("/nowhere".into());
        assert!(s.run("chat.send", &hello).is_err(), "no model");
        s.run("chat.setModel", &json!({"address": "http://127.0.0.1:11434/v1/", "model": " m "})).unwrap();
        assert!(s.run("chat.send", &json!({"text": "  "})).is_err(), "nothing said");
        s.run("chat.send", &hello).unwrap();
        assert!(s.run("chat.send", &hello).is_err(), "one at a time");
        s.run("chat.stop", &json!({})).unwrap();
        assert_eq!(s.take_chat_requests(), [Request::Send("hello".into()), Request::Stop]);
        let model = s.chat.model.unwrap();
        assert_eq!((model.address.as_str(), model.model.as_str()), ("http://127.0.0.1:11434/v1", "m"));
    }

    #[test]
    fn a_wrong_address_changes_nothing() {
        let mut s = Session::new(sample_document());
        s.chat.available = true;
        for address in ["", "localhost:11434", "file:///etc/passwd", "http://a b", "ftp://x"] {
            let r = s.run("chat.setModel", &json!({"address": address, "model": "m"}));
            assert!(matches!(r, Err(CmdError::Params(_))), "{address}: {r:?}");
        }
        assert!(s.run("chat.setModel", &json!({"address": "http://x", "model": ""})).is_err());
        assert_eq!(s.chat.model, None);
    }
}
