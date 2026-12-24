//! The assistant's dream ([`crate::chat`]): it looks back on what changed in the vault and proposes
//! changes to the notes, which the person accepts or refuses one by one, that day or another
//! (`chat.dream`, `chat.review`, `chat.decide`). The dream itself is the window's.

use serde_json::json;

use super::chat::{available, can_send};
use crate::chat::Request;
use crate::params::NoParams;
use crate::shows::Shows;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// Characters of what the person asks of a dream, and of why they refuse.
const MAX_TEXT: usize = 2_000;

params! {
    pub struct Dream {
        /// what it must look at above all
        focus: Option<String>,
    }
}

crate::choice! {
    /// The person's answer to a change proposed.
    pub enum Verdict {
        /// make the change
        Accept = "accept",
        /// no; the next dream is told, with why
        Refuse = "refuse",
    }
}

params! {
    pub struct Decide {
        /// the dream that proposed it (`chat.review`)
        dream: String,
        /// the proposal (`chat.review`)
        id: String,
        answer: Verdict,
        /// why it is refused, for the next dream
        why: Option<String>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("chat.dream", "Dream about What Changed", "Agents", dream)
            .note("a new conversation that looks back on the conversations kept and the notes edited since the last dream (a week, the first time) and proposes a few changes to the notes; none is made before `chat.decide`. What it reads goes to the model's server")
            .example(r#"{"focus": "the spring concert"}"#)
            .when(can_send)
            .shows(Shows::ChatField)
            .keeps_document(),
        CommandSpec::new("chat.review", "Review the Changes Proposed", "Agents", review)
            .note("those that wait for a yes or a no, the last dream's first; `outdated` says why one can't be made any more")
            .when(available)
            .shows(Shows::Proposals)
            .keeps_document(),
        CommandSpec::new("chat.decide", "Decide on a Change Proposed", "Agents", decide)
            .note("accepted, it is made, and can be put back from its conversation; refused, the next dream is told")
            .example(r#"{"dream": "2026-12-24_03-00-00_dream", "id": "call-1", "answer": "refuse", "why": "they are two subjects"}"#)
            .when(available)
            .not_in_palette()
            .keeps_document(),
    ]
}

fn short(text: Option<String>, name: &str) -> Result<Option<String>, CmdError> {
    let text = text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    match &text {
        Some(t) if t.chars().count() > MAX_TEXT => {
            Err(CmdError::Params(format!("`{name}` has at most {MAX_TEXT} characters")))
        }
        _ => Ok(text),
    }
}

fn dream(s: &mut Session, v: Dream) -> CmdResult {
    let focus = short(v.focus, "focus")?.unwrap_or_default();
    s.chat.requests.push(Request::Dream(focus));
    Ok(json!({"dreaming": true}))
}

fn review(s: &mut Session, _: NoParams) -> CmdResult {
    Ok(json!({"proposals": s.chat.proposals}))
}

fn decide(s: &mut Session, v: Decide) -> CmdResult {
    let Some(at) = s.chat.proposals.iter().position(|p| p.dream == v.dream && p.id == v.id) else {
        return Err(CmdError::Params(format!("nothing is proposed under `{}` in `{}`", v.id, v.dream)));
    };
    let why = short(v.why, "why")?;
    s.chat.proposals.remove(at);
    let accept = v.answer == Verdict::Accept;
    s.chat.requests.push(Request::Decide { dream: v.dream, id: v.id.clone(), accept, why });
    Ok(json!({"id": v.id, "answer": v.answer.as_str()}))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::Session;
    use crate::chat::{Proposal, Request};
    use crate::sample::sample_document;

    #[test]
    fn a_proposal_is_decided_once() {
        let mut s = Session::new(sample_document());
        assert!(s.run("chat.review", &json!({})).is_err(), "no assistant");
        s.chat.available = true;
        assert!(s.run("chat.dream", &json!({})).is_err(), "no vault, no model");
        let proposal = Proposal {
            dream: "d".into(),
            id: "1".into(),
            tool: "edit_note".into(),
            parameters: Value::Null,
            shown: Value::Null,
            outdated: None,
        };
        s.chat.proposals = vec![proposal];
        assert_eq!(s.run("chat.review", &json!({})).unwrap()["proposals"][0]["id"], "1");
        let refuse = json!({"dream": "d", "id": "1", "answer": "refuse", "why": " no "});
        assert!(s.run("chat.decide", &json!({"dream": "e", "id": "1", "answer": "accept"})).is_err());
        s.run("chat.decide", &refuse).unwrap();
        assert!(s.run("chat.decide", &refuse).is_err(), "once");
        let expected = Request::Decide { dream: "d".into(), id: "1".into(), accept: false, why: Some("no".into()) };
        assert_eq!(s.take_chat_requests(), [expected]);
    }
}
