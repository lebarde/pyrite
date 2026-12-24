//! The tests of the assistant's door to editors (`crates/assistant/src/acp/tests.rs`), each message
//! read with the types the Agent Client Protocol publishes.

mod acp {
    pub use pyrite_assistant::acp::*;

    mod reads;
    #[path = "../../../crates/assistant/src/acp/tests.rs"]
    mod tests;
}
