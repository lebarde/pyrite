//! L5: drive a [`Session`](`pyrite_engine::Session`) from outside. Two doors, one protocol:
//! the keyed local control channel ([`control`]), which reaches a running window, and the MCP
//! server ([`mcp`]), which runs without one. Both end in [`protocol::handle`], which ends in
//! `Session::run`: an agent gets exactly what a person gets.
//!
//! MCP exposes one `execute` tool whose `command` is an enum of the ids, and `list_commands`
//! for their schemas, rather than a tool per command: some two hundred tools exceed what clients
//! list, and every tool's description costs each turn. The control channel listens on
//! `127.0.0.1` only and asks for a key kept in a file only the user can read.

pub mod control;
pub mod mcp;
pub mod protocol;
