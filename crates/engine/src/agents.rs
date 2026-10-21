//! What agents do with this session: the control channel it is reachable on (if any) and the
//! last requests they made, for `tools.agentControl` ("Inspect Agent Control"). The agent crate
//! records each request; the app or the CLI says which channel it opened. Nothing leaves the
//! machine: this is a local log, kept in memory, bounded.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use std::collections::VecDeque;

use serde::Serialize;

/// Requests remembered.
pub const MAX_LOG: usize = 100;

/// A channel agents can reach this session on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    /// `control` (TCP, JSON lines) or `mcp` (stdio).
    pub kind: String,
    /// The loopback port of a control channel.
    pub port: Option<u16>,
    /// Where its key is (never the key itself).
    pub key_file: Option<String>,
}

/// One request an agent made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Request {
    /// Seconds since 1970 (UTC).
    pub at: i64,
    /// The command (or protocol method) asked for.
    pub command: String,
    pub ok: bool,
    /// The error, cut short, when it failed.
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AgentLog {
    pub channel: Option<Channel>,
    /// Requests since the session started.
    pub count: u64,
    pub failed: u64,
    /// The last requests, most recent last.
    pub recent: VecDeque<Request>,
}

impl AgentLog {
    pub fn record(&mut self, command: &str, error: Option<&str>) {
        self.count = self.count.saturating_add(1);
        if error.is_some() {
            self.failed = self.failed.saturating_add(1);
        }
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        self.recent.push_back(Request {
            at,
            command: command.chars().take(80).collect(),
            ok: error.is_none(),
            error: error.map(|e| e.chars().take(200).collect()),
        });
        while self.recent.len() > MAX_LOG {
            self.recent.pop_front();
        }
    }
}
