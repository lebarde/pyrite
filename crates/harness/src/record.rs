//! A conversation as it is shown, kept, and given to an engine: one list, only added to.
//!
//! One list and not three, so that what the person reads, what is on the disk and what the model is
//! told can't differ. Only added to, because a model is given all of it at each call: a past that
//! changed would be answers to questions nobody asked. The form is ours, not an engine's: a
//! conversation outlives the engine it began with (`a_saved_conversation_keeps_its_form`).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One thing that happened, in order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Record {
    /// The person spoke.
    User(String),
    /// The person called a command of theirs: what they typed, and the prompt it stands for,
    /// which the model is given.
    #[allow(missing_docs)] // The variant's doc tells both.
    Command { typed: String, prompt: String },
    /// The model spoke (the last one grows while it speaks).
    Assistant(String),
    /// The model thought, before it spoke or called (it grows the same way). Never given back
    /// to a model.
    Thought(String),
    /// The model wants a tool run.
    Called(Call),
    /// How that ended. Every call gets one, or the models refuse what follows.
    Returned(Returned),
    /// The turn failed.
    Failed(Failure),
    /// What the turn cost, at its end. Never given to a model.
    Spent(Spent),
    /// The person put back what this call (its id) changed, between two turns. The model is
    /// told with the person's next message.
    PutBack(String),
    /// What came before was summed up, for the model only: it is told this, and no longer the
    /// records before the `tail` ones just before this one.
    #[allow(missing_docs)] // The variant's doc tells both.
    Compacted { summary: String, tail: usize },
    /// What the person decided of the change this call proposed ([`Outcome::Proposed`]). The model
    /// is told with their next message.
    #[allow(missing_docs)] // The variant's doc tells both.
    Decided { id: String, decision: Decision },
}

/// The person's answer to a change proposed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Decision {
    /// Made, at their word: what the tool did, and what puts it back ([`Returned::back`]).
    #[allow(missing_docs)] // The variant's doc tells both.
    Accepted {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        back: Option<Value>,
    },
    /// No, and why if they said it.
    Refused(Option<String>),
}

/// A tool the model asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Call {
    /// The engine's, one for each call: its result, and a change put back, find it by this.
    pub id: String,
    /// The tool's name; it may not exist (a model invents some).
    pub tool: String,
    /// What the model passes it: input from a stranger, checked by the tool.
    pub parameters: Value,
}

/// What became of a [`Call`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Returned {
    /// The call's.
    pub id: String,
    /// How it ended.
    pub outcome: Outcome,
    /// What the application needs to put the change back, when it can. Never told to a model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<Value>,
}

impl Returned {
    /// A call's end, with nothing to put back.
    pub fn new(id: impl Into<String>, outcome: Outcome) -> Returned {
        Returned { id: id.into(), outcome, back: None }
    }
}

/// How a call ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// It ran; what it found or did, for the model to read.
    Done(String),
    /// The tool's error, a sentence for the model.
    Failed(String),
    /// The person, or the mode, said no.
    Refused,
    /// Not done: noted for the person, who decides later ([`Record::Decided`]).
    Proposed,
    /// The turn was stopped before it ran.
    Cancelled,
}

impl Outcome {
    /// What the model is told.
    pub fn for_model(&self) -> &str {
        match self {
            Outcome::Done(text) | Outcome::Failed(text) => text,
            Outcome::Refused => "The person, or the mode, doesn't allow this. Don't look for another way to do it.",
            Outcome::Proposed => {
                // Said so that a small model goes on: told only that it was noted, one proposed the same
                // thing seventeen times.
                "This proposal is noted for the person, who will decide later: don't send it again. Now propose a different change, about something else, or stop calling tools and answer."
            }
            Outcome::Cancelled => "Cancelled before it ran.",
        }
    }

    /// Whether the tool ran and did what it was asked.
    pub fn is_done(&self) -> bool {
        matches!(self, Outcome::Done(_))
    }
}

/// What calls to the model cost: the engine measures the time, the server counts the tokens.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spent {
    /// The model, as the engine names it.
    pub model: String,
    /// Calls to the model: one for each answer, and one more after each round of results.
    pub calls: u32,
    /// Tokens the model read (each call reads the whole conversation) and wrote, thoughts
    /// included; `None` when the server didn't count them all.
    pub read: Option<u64>,
    /// See [`Spent::read`].
    pub written: Option<u64>,
    /// Before its first word: the queue, loading the model, reading what it is given.
    pub waited: Duration,
    /// From its first word to its last.
    pub wrote: Duration,
    /// Tokens the conversation takes since the last of these calls: what it read, and wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<u64>,
}

impl Spent {
    /// This, then `more`.
    pub fn and(&self, more: &Spent) -> Spent {
        let sum = |a: Option<u64>, b: Option<u64>| a.zip(b).map(|(a, b)| a.saturating_add(b));
        Spent {
            model: more.model.clone(),
            calls: self.calls.saturating_add(more.calls),
            read: sum(self.read, more.read),
            written: sum(self.written, more.written),
            waited: self.waited.saturating_add(more.waited),
            wrote: self.wrote.saturating_add(more.wrote),
            held: more.held.or(self.held),
        }
    }
}

/// Why a turn failed. The application says it, in the person's language.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Failure {
    /// The model, or the way to it: what it said.
    Model(String),
    /// The model called too many times in one turn.
    TooManyCalls,
    /// The model's answer was too long.
    TooLong,
}
