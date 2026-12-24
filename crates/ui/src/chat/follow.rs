//! The conversation followed from one frame to the next: what the person asked of the assistant (the
//! session's mailbox, `chat.*`), done; what the assistant can do now; and what the session is told
//! of it, for the commands and the agents.

use std::path::PathBuf;

use pyrite_assistant::{Talk, dream};
use pyrite_engine::Session;
use pyrite_engine::chat::{Model, Request};
use pyrite_harness::{Agent, Record};
use pyrite_i18n::{fill, tr};
use serde_json::json;

use crate::App;

/// The conversation shown, with the model and the vault it is about.
pub(super) struct Shown {
    pub talk: Talk,
    model: Model,
    vault: Option<PathBuf>,
    /// What the session was told last of it ([`tell`]): its records, the last one's length, and
    /// whether a turn is under way.
    told: Option<(usize, usize, bool)>,
}

/// What the changes proposed that wait, and what is remembered, depend on: the vault, what was said, and
/// the vault's files while the list shows, for a note changed makes a proposal out of date.
pub(super) type Waits = (Option<PathBuf>, usize, u64);

impl App {
    /// What the person asked of the assistant, done; then what it can do now.
    pub(crate) fn follow_chat(&mut self, ctx: &egui::Context) {
        let s = &mut self.session;
        s.chat.available = self.connect.is_some();
        let requests = s.take_chat_requests();
        let Some(connect) = &self.connect else { return };
        // The person comes back to the chat: the model is theirs.
        let speaks = requests.iter().any(|r| matches!(r, Request::Send { .. } | Request::Dream(_)));
        if self.chat.night.follow(ctx, s, connect, speaks) {
            self.chat.waits = None;
        }
        let Some(model) = s.chat.model() else { return };
        let mode = s.chat.mode();
        let pane = &mut self.chat;
        if !pane.shown.as_ref().is_some_and(|t| t.model == model && t.vault == s.vault_root) {
            let agent = connect(&model, ctx);
            // Another model goes on with the conversation; another vault begins one.
            let talk = match pane.shown.take().filter(|t| t.vault == s.vault_root) {
                Some(mut old) => {
                    old.talk.go_on_with(agent, mode);
                    old.talk
                }
                None => Talk::new(agent, mode),
            };
            s.chat.instructed = pyrite_assistant::instructions(s).1;
            pane.shown = Some(Shown { talk, model, vault: s.vault_root.clone(), told: None });
        }
        let Some(Shown { talk, model, told, .. }) = &mut pane.shown else { return };
        if !requests.is_empty() {
            (*told, pane.waits) = (None, None);
        }
        let agent = || connect(model, ctx);
        talk.set_mode(mode);
        for request in requests {
            if let Err(why) = asked(s, talk, request, &agent) {
                s.status = why;
            }
        }
        talk.set_context(s.chat.context());
        talk.tick(s);
        let now = Some((talk.records().len(), last_length(talk.records()), talk.assistant().busy()));
        if *told != now {
            *told = now;
            tell(s, talk);
        }
        s.chat.room = talk.assistant().context();
        // (Also what it remembers, which a call accepted changes: the records say so.)
        let said = talk.records().len();
        let files = if pane.review.is_open() { s.files_version } else { 0 };
        let waits = Some((s.vault_root.clone(), said, files));
        if pane.waits != waits {
            pane.waits = waits;
            // Those of a dream under way wait for its end: its file is still being written.
            let under_way = |p: &dream::Proposal| pane.night.id() == Some(p.dream.as_str());
            let waiting = dream::waiting(s, Some(talk)).into_iter().filter(|p| !under_way(p));
            s.chat.proposals = waiting.map(proposal).collect();
            s.chat.remembers = s.remembered().len();
        }
    }
}

/// Do what the person asked of the conversation `talk`, or make it another one; the error is for
/// them. `agent` reaches the model.
fn asked(s: &mut Session, talk: &mut Talk, request: Request, agent: &dyn Fn() -> Box<dyn Agent>) -> Result<(), String> {
    match request {
        Request::Send { text, typed } => {
            s.chat.instructed = pyrite_assistant::instructions(s).1;
            talk.send(s, &text, typed.as_deref());
        }
        Request::Stop => talk.stop(),
        Request::New => *talk = Talk::new(agent(), s.chat.mode()),
        Request::Answer(Some(id), answer) => talk.answer(&id, harness_answer(answer)),
        Request::Answer(None, _) => {}
        Request::PutBack(id) => {
            talk.put_back(s, &id).map_err(|why| fill(tr("Not put back: {why}"), &[("why", &why)]))?;
        }
        Request::Resume(id) => *talk = Talk::open(s, agent(), s.chat.mode(), &id)?,
        Request::SumUp(focus) => {
            if !talk.sum_up(&focus) {
                return Err(tr("Nothing to sum up since the last time").to_string());
            }
        }
        Request::MakeNote(name) => {
            let path = pyrite_assistant::note::make(s, talk.records(), name.as_deref())?;
            s.run("file.open", &json!({"path": path, "newTab": true})).map_err(|e| e.to_string())?;
        }
        Request::Dream(focus) => {
            let prompt = dream::prompt(s, &focus).ok_or_else(|| tr("Nothing changed since the last dream"))?;
            *talk = Talk::dream(agent());
            talk.send(s, &prompt, Some(format!("/dream {focus}").trim_end()));
        }
        Request::Decide { dream, id, accept, why } => dream::decide(s, Some(talk), &dream, &id, accept, why)?,
    }
    Ok(())
}

/// Where the conversation is, for the commands and the agents.
fn tell(s: &mut Session, talk: &Talk) {
    let assistant = talk.assistant();
    s.chat.busy = assistant.busy();
    s.chat.begun = !talk.records().is_empty();
    s.chat.questions = assistant.questions().map(question).collect();
    let calls =
        talk.records().iter().filter_map(|r| if let Record::Called(c) = r { Some(c.id.as_str()) } else { None });
    s.chat.put_back = calls.filter(|id| talk.may_put_back(id)).map(String::from).collect();
    s.chat.held = assistant.held();
}

/// The length of the last thing said, which grows while the model speaks.
pub(super) fn last_length(records: &[Record]) -> usize {
    match records.last() {
        Some(Record::Assistant(text) | Record::Thought(text)) => text.len(),
        _ => 0,
    }
}

/// The harness's answer for the chat's.
fn harness_answer(answer: pyrite_engine::chat::Answer) -> pyrite_harness::Answer {
    match answer {
        pyrite_engine::chat::Answer::Allow => pyrite_harness::Answer::Allow,
        pyrite_engine::chat::Answer::Always => pyrite_harness::Answer::AllowAlways,
        pyrite_engine::chat::Answer::Refuse => pyrite_harness::Answer::Refuse,
    }
}

/// A call waiting for the person, as the engine shows it to agents.
fn question(asked: pyrite_harness::Question<'_>) -> pyrite_engine::chat::Question {
    let call = asked.call;
    let path = call.parameters.get("path").and_then(serde_json::Value::as_str).map(String::from);
    let shown = asked.shown.cloned().unwrap_or_default();
    pyrite_engine::chat::Question { id: call.id.clone(), tool: call.tool.clone(), path, shown }
}

/// A change proposed, as the engine shows it to the window and to agents.
fn proposal(p: dream::Proposal) -> pyrite_engine::chat::Proposal {
    let (shown, outdated) = match p.shown {
        Ok(shown) => (shown, None),
        Err(why) => (serde_json::Value::Null, Some(why)),
    };
    let pyrite_harness::Call { id, tool, parameters } = p.call;
    pyrite_engine::chat::Proposal { dream: p.dream, id, tool, parameters, shown, outdated }
}
