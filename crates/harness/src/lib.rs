//! L4: an assistant that talks with a language model and uses what the application lets it.
//! It knows neither Pyrite nor the engine that runs the model.
//!
//! - [`Agent`] is the **port**: what an engine must do. `pyrite-harness-rig` is one, on Rig; the
//!   dependency goes from the engine to here, so that changing engines changes nothing here.
//! - [`Assistant`] is the conversation: permissions, the tools run over the application's state,
//!   and the [`Record`]s, in a form of ours that outlives an engine.
//!
//! Only the binaries choose the engine (`cargo xtask layers` checks it).

mod agent;
mod assistant;
mod record;
#[cfg(feature = "testing")]
pub mod testing;

pub use agent::{Agent, Event, MAX_STEPS, ToolSpec, Turn};
pub use assistant::{Answer, Assistant, Done, Effect, Mode, Question, Tool};
pub use record::{Call, Failure, Outcome, Record, Returned, Spent};

#[cfg(test)]
mod tests;
