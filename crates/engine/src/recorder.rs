//! The audio recorder (`audio.toggleRecording`), as Obsidian's: a recording goes into the
//! attachments folder as `Recording 20261122153100.wav` and, once stopped, is embedded at the
//! caret of the open note (or opened in its tab when no note is open). The engine names the
//! file and keeps what is happening; the window's recorder (the desktop app's, on the system's
//! microphone) writes the file as it hears and says how long it has recorded ([`Captured`]).
//! Without a recorder (agents, tests), the window says it can't record.

use std::path::PathBuf;

use serde::Serialize;

use crate::Session;

/// What the window's recorder must do.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "do")]
pub enum Request {
    /// Record into this file (a new one, checked writable).
    #[allow(missing_docs)]
    Start { file: PathBuf },
    /// Stop and finish the file.
    Stop,
}

/// What the recorder says at a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Captured {
    /// How long it has recorded, in seconds.
    pub seconds: f64,
    /// It couldn't record (no microphone, the file can't be written); it stopped.
    pub error: Option<String>,
}

/// The recorder, as the window shows it.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recorder {
    /// Whether it records.
    pub recording: bool,
    /// The file being recorded, or the last one.
    pub file: Option<PathBuf>,
    /// How long it has recorded, in seconds.
    pub seconds: f64,
    /// Why it couldn't record.
    pub error: Option<String>,
    #[serde(skip)]
    pub(crate) requests: Vec<Request>,
}

/// The longest recording believed, in seconds (a day).
const MAX_SECONDS: f64 = 86_400.0;

impl Session {
    /// What the window's recorder must do, oldest first; taken.
    pub fn take_recorder_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.recorder.requests)
    }

    /// What the window's recorder says now.
    pub fn captured(&mut self, c: Captured) {
        let r = &mut self.recorder;
        if let Some(e) = c.error {
            r.error = Some(e);
            r.recording = false;
            return;
        }
        if r.recording && c.seconds.is_finite() {
            r.seconds = c.seconds.clamp(0.0, MAX_SECONDS);
        }
    }
}
