//! What agents do with this session: the control channel it is reachable on (if any) and the
//! last requests they made, for `tools.agentControl` ("Inspect Agent Control"). The agent crate
//! records each request; the app or the CLI says which channel it opened. Nothing leaves the
//! machine: this is a local log, kept in memory, bounded.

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
    /// Whether it was done.
    pub ok: bool,
    /// The error, cut short, when it failed.
    pub error: Option<String>,
}

/// What agents asked of this session, so that the person can see it ([`cmd::tools`](crate::cmd::tools)).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AgentLog {
    /// The way agents come in, when the window opened one.
    pub channel: Option<Channel>,
    /// Requests since the session started.
    pub count: u64,
    /// Those that failed.
    pub failed: u64,
    /// The last requests, most recent last.
    pub recent: VecDeque<Request>,
}

impl AgentLog {
    /// Note a request, and why it failed if it did. Its parameters are not kept: they hold the person's text.
    pub fn record(&mut self, command: &str, error: Option<&str>) {
        self.count = self.count.saturating_add(1);
        if error.is_some() {
            self.failed = self.failed.saturating_add(1);
        }
        let at = crate::clock::system_now()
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
