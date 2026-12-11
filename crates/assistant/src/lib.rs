//! L5, a trial: an assistant for Pyrite on [Rig](https://github.com/0xPlaygrounds/rig)'s agent
//! loop (`rig_agent::run::AgentRun`), a state machine that does nothing by itself.
//!
//! [`Assistant`] is the loop, for any application; [`tools`] is Pyrite's side (the vault);
//! [`http`] reaches a model. Nothing else in Pyrite knows Rig.

pub mod assistant;
#[cfg(not(target_arch = "wasm32"))]
pub mod http;
pub mod tools;

pub use assistant::{Answer, Assistant, Entry, Heard, Mode, Model, Tool};

#[cfg(test)]
mod tests;
