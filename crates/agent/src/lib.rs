//! L5: drive a [`Session`](`pyrite_engine::Session`) from outside: the keyed local control
//! channel ([`control`]) and the MCP server ([`mcp`]), both over [`protocol::handle`].
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

pub mod control;
pub mod mcp;
pub mod protocol;
