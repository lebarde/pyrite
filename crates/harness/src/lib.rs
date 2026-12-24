//! L4: an assistant that talks with a language model and uses what the application lets it.
//! It knows neither Pyrite nor the engine that runs the model.
//!
//! - [`Agent`] is the **port**: what an engine must do. `pyrite-harness-rig` is one, on Rig; the
//!   dependency goes from the engine to here, so that changing engines changes nothing here.
//! - [`Assistant`] is the conversation: permissions, the tools run over the application's state,
//!   and the [`Record`]s, in a form of ours that outlives an engine. A long one is summed up for
//!   the model (`context`); one that runs while nobody is there proposes its changes
//!   (`proposals`).
//!
//! Only the binaries choose the engine (`cargo xtask layers` checks it).

mod agent;
mod assistant;
mod context;
mod proposals;
mod record;
#[cfg(feature = "testing")]
pub mod testing;

pub use agent::{Agent, Event, MAX_STEPS, ToolSpec, Turn};
pub use assistant::{Answer, Assistant, Done, Effect, Mode, Question, Tool};
pub use context::transcript;
pub use proposals::{MAX_PROPOSALS, proposals};
pub use record::{Call, Decision, Failure, Outcome, Record, Returned, Spent};

#[cfg(test)]
mod tests;
