//! A conversation as it is shown, kept, and given to an engine: one list, only added to.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One thing that happened, in order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Record {
    /// The person spoke.
    User(String),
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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub id: String,
    pub tool: String,
    pub parameters: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Returned {
    /// The call's.
    pub id: String,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Done(String),
    /// The tool's error, a sentence for the model.
    Failed(String),
    /// The person, or the mode, said no.
    Refused,
    /// The turn was stopped before it ran.
    Cancelled,
}

impl Outcome {
    /// What the model is told.
    pub fn for_model(&self) -> &str {
        match self {
            Outcome::Done(text) | Outcome::Failed(text) => text,
            Outcome::Refused => "The person, or the mode, doesn't allow this. Don't look for another way to do it.",
            Outcome::Cancelled => "Cancelled before it ran.",
        }
    }

    pub fn is_done(&self) -> bool {
        matches!(self, Outcome::Done(_))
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
