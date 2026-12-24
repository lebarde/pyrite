//! A conversation about a vault, kept in it as it goes: what the window's chat, an editor that
//! speaks the Agent Client Protocol and a dream have in common. Whoever shows it turns it
//! ([`Talk::tick`]) and draws its records.
//!
//! It is one conversation: beginning another, or opening a kept one, makes another [`Talk`], as a
//! dream isn't given the same tools ([`crate::dream`]).

use pyrite_engine::Session;
use pyrite_engine::chat::ChatMode;
use pyrite_engine::conversations::is_dream;
use pyrite_harness::{Agent, Answer, Assistant, Record};

use crate::{changes, dream, instructions, kept_lines, mode_of, records_of};

/// A conversation, and where it is kept.
pub struct Talk {
    assistant: Assistant<Session>,
    /// Its file's name once something was said.
    id: Option<String>,
    /// What was kept of it last: its records' count, and whether a turn was under way.
    kept: (usize, bool),
    /// It proposes its changes, whatever the chat's mode.
    dream: bool,
}

impl Talk {
    /// A conversation about to begin.
    pub fn new(agent: Box<dyn Agent>, mode: ChatMode) -> Talk {
        Talk { assistant: crate::assistant(agent, mode), id: None, kept: (0, false), dream: false }
    }

    /// A dream about to begin.
    pub fn dream(agent: Box<dyn Agent>) -> Talk {
        Talk { assistant: dream::assistant(agent), id: None, kept: (0, false), dream: true }
    }

    /// An empty conversation of the same kind as another.
    fn like(dream: bool, agent: Box<dyn Agent>, mode: ChatMode) -> Talk {
        if dream { Talk::dream(agent) } else { Talk::new(agent, mode) }
    }

    /// A kept conversation, to go on with; a question left open is asked again.
    pub fn open(s: &Session, agent: Box<dyn Agent>, mode: ChatMode, id: &str) -> Result<Talk, String> {
        let records = records_of(&s.read_conversation(id).map_err(|e| e.to_string())?);
        let mut talk = Talk::like(is_dream(id), agent, mode);
        (talk.id, talk.kept) = (Some(id.to_string()), (records.len(), false));
        talk.assistant.restore(records);
        Ok(talk)
    }

    /// A conversation about to begin, whose file will have this name.
    pub fn named(id: &str, agent: Box<dyn Agent>, mode: ChatMode) -> Talk {
        Talk { id: Some(id.to_string()), ..Talk::new(agent, mode) }
    }

    /// Another model goes on with the conversation.
    pub fn go_on_with(&mut self, agent: Box<dyn Agent>, mode: ChatMode) {
        self.assistant.stop();
        let mut talk = Talk::like(self.dream, agent, mode);
        (talk.id, talk.kept) = (self.id.take(), self.kept);
        talk.assistant.restore(self.assistant.records().to_vec());
        *self = talk;
    }

    /// The conversation itself.
    pub fn assistant(&self) -> &Assistant<Session> {
        &self.assistant
    }

    /// What was said and done.
    pub fn records(&self) -> &[Record] {
        self.assistant.records()
    }

    /// Its file's name, once something was said.
    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    /// Whether it is a dream.
    pub fn is_dream(&self) -> bool {
        self.dream
    }

    /// Follow the chat's mode; a dream keeps to its own.
    pub fn set_mode(&mut self, mode: ChatMode) {
        if !self.dream {
            self.assistant.mode = mode_of(mode);
        }
    }

    /// How many tokens the model can hold, if the person said.
    pub fn set_context(&mut self, tokens: Option<u64>) {
        self.assistant.set_context(tokens);
    }

    /// The person says `text`; `typed`: the command of theirs it stands for, which is what the
    /// conversation shows. Ignored while a turn is under way.
    pub fn send(&mut self, s: &Session, text: &str, typed: Option<&str>) {
        if self.id.is_none() {
            self.id = Some(s.new_conversation_id(self.dream, |_| false));
        }
        let told = if self.dream { dream::instructions(s) } else { instructions(s).0 };
        self.assistant.instruct(told);
        match typed {
            Some(typed) => self.assistant.send_command(typed, text),
            None => self.assistant.send(text),
        }
    }

    /// The person answers the question of the call `id`.
    pub fn answer(&mut self, id: &str, answer: Answer) {
        self.assistant.answer(id, answer);
    }

    /// Stop the turn under way.
    pub fn stop(&mut self) {
        self.assistant.stop();
    }

    /// Sum up what was said, minding above all `focus`, if anything; `false`: there is nothing to.
    pub fn sum_up(&mut self, focus: &str) -> bool {
        self.assistant.sum_up(focus)
    }

    /// Whether what the call `id` changed may be put back now.
    pub fn may_put_back(&self, id: &str) -> bool {
        self.assistant.may_put_back(id).is_some_and(|(call, returned)| changes::can_put_back(call, &returned))
    }

    /// Put back what the call `id` changed, if it may be: noted in the conversation when done.
    pub fn put_back(&mut self, s: &mut Session, id: &str) -> Result<(), String> {
        let (call, returned) = self.assistant.may_put_back(id).ok_or("nothing to put back")?;
        changes::put_back(s, &call.clone(), &returned)?;
        self.assistant.put_back(id);
        Ok(())
    }

    /// The person accepts the change proposed by the call `id` (it is made), or refuses it and may
    /// say why.
    pub fn decide(&mut self, s: &mut Session, id: &str, accept: bool, why: Option<String>) -> Result<(), String> {
        if accept { self.assistant.accept(id, s) } else { self.assistant.refuse(id, why) }?;
        self.keep(s);
        Ok(())
    }

    /// Do what can be done now, and keep it. Call it at each frame, or each time something comes.
    pub fn tick(&mut self, s: &mut Session) {
        self.assistant.tick(s);
        self.keep(s);
    }

    /// Keep the conversation in the vault when it has more to keep: at each record, and when
    /// a turn ends (the last one grows while the model speaks).
    fn keep(&mut self, s: &Session) {
        let records = self.assistant.records();
        let now = (records.len(), self.assistant.busy());
        let Some(id) = self.id.as_deref().filter(|_| now != self.kept && !records.is_empty()) else { return };
        let title = records.iter().find_map(said).unwrap_or_default();
        if let Err(e) = s.keep_conversation(id, title, &kept_lines(records)) {
            pyrite_engine::log::debug(&format!("the conversation isn't kept: {e}"));
        }
        self.kept = now;
    }
}

/// What the person typed, if this is it.
pub fn said(record: &Record) -> Option<&str> {
    match record {
        Record::User(text) | Record::Command { typed: text, .. } => Some(text),
        _ => None,
    }
}
