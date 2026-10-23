//! L5: drive a [`Session`](`pyrite_engine::Session`) from outside: the keyed local control
//! channel ([`control`]) and the MCP server ([`mcp`]), both over [`protocol::handle`].

pub mod control;
pub mod mcp;
pub mod protocol;
