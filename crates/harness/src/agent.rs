//! The port: what the conversation asks of an engine, and nothing about how it does it.
//!
//! It is made so that an engine can't take liberties: it says what it wants run ([`Event::Call`])
//! and is told what came of it. Whether it may is decided on the other side, once, for every engine
//! there will be. An engine shows it keeps the rules by passing `testing::check`
//! (`rig_keeps_the_rules`).

use serde_json::Value;

use crate::{Call, Failure, Record, Returned, Spent};

/// Calls to the model an engine may make in one turn: a model can turn in circles.
pub const MAX_STEPS: usize = 20;

/// Something that carries a turn out: a loop over a model, or another program's agent.
///
/// It **asks** for tools and never runs them: permissions stay with [`crate::Assistant`]. No
/// function waits; an engine that needs to, does it on a thread of its own.
/// `testing::check` holds these rules.
pub trait Agent {
    /// Begin a turn, forgetting any other.
    fn start(&mut self, turn: Turn<'_>);

    /// What came since the last time; after [`Event::Done`] or [`Event::Failed`], nothing.
    /// The calls of one answer come together, then nothing until each has its result.
    fn poll(&mut self) -> Option<Event>;

    /// How a call ended.
    fn result(&mut self, returned: &Returned);

    /// Drop the turn: nothing more comes from it.
    fn stop(&mut self);
}

/// All an engine needs for one turn.
pub struct Turn<'a> {
    /// What the assistant is, and the rules it follows.
    pub instructions: &'a str,
    /// What the model may ask for. Every tool is told, those the mode refuses too: it is the
    /// permission that says no, with a sentence the model understands.
    pub tools: &'a [ToolSpec],
    /// The conversation so far. It ends on what the person said, or on the results of the calls
    /// a saved conversation had left open; every call in it has its result. It may begin with a
    /// [`Record::Compacted`], which stands for all that came before.
    pub records: &'a [Record],
    /// Whether the model may think first. When not, nobody waits for a long answer either: the
    /// engine asks it to answer at once, and briefly, if its server has a way to say so.
    pub thinks: bool,
}

/// What the model is told of a tool.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolSpec {
    /// What the model calls it by.
    pub name: String,
    /// What it does, for the model to choose.
    pub description: String,
    /// A JSON schema.
    pub parameters: Value,
}

/// What comes from an engine.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// More of what the model is saying.
    Said(String),
    /// More of what the model thinks before it speaks or calls, when the engine hears it: the
    /// person may read it; the model isn't given it back.
    Thought(String),
    /// The model wants a tool run; the engine then waits for [`Agent::result`].
    Call(Call),
    /// What a call to the model cost, once it has answered, when the engine knows.
    Spent(Spent),
    /// How many tokens the model can hold, as its server says, when the engine asks it.
    Holds(u64),
    /// The turn is over.
    Done,
    /// The turn is over, badly.
    Failed(Failure),
}
