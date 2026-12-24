//! The sound or video being played (`embed.audio`, `embed.video`), as one embedded in a note or
//! opened in its tab plays in Obsidian; one at a time (a video takes a sound's place, and the
//! other way round). The engine keeps what should be heard (the file, playing
//! or paused, where) and what the window must do about it ([`Request`]); the window's player
//! (the desktop app's, on the system's sound output) does it and says what it hears
//! ([`Heard`]): where it is, how long the sound lasts, that it ended. Without a player (agents,
//! tests) the state still follows the commands.

use std::path::PathBuf;

use serde::Serialize;

use crate::Session;

/// Most requests kept for the window between two frames (more: the oldest go).
const MAX_REQUESTS: usize = 16;

/// What the window's player must do.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "do")]
pub enum Request {
    /// Play this file (checked readable), from `from` seconds.
    #[allow(missing_docs)]
    Play { file: PathBuf, from: f64 },
    /// Stop where it is.
    Pause,
    /// Go on from where it paused.
    Resume,
    /// Go to `at` seconds.
    #[allow(missing_docs)]
    Seek { at: f64 },
    /// Stop, and let the file go.
    Stop,
}

/// What the player hears at a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    /// Where it is, in seconds.
    pub at: f64,
    /// How long the sound lasts, when the file says.
    pub duration: Option<f64>,
    /// It played to its end.
    pub ended: bool,
    /// It couldn't be played (no sound output, a file it can't decode).
    pub error: Option<String>,
}

/// The sound, as the window shows it.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sound {
    /// The file playing or paused.
    pub file: Option<PathBuf>,
    /// Whether it plays now.
    pub playing: bool,
    /// Where it is, in seconds.
    pub at: f64,
    /// How long it lasts, once the player knows.
    pub duration: Option<f64>,
    /// Why it couldn't be played.
    pub error: Option<String>,
    #[serde(skip)]
    pub(crate) requests: Vec<Request>,
}

impl Sound {
    /// Whether `file` is the sound playing or paused.
    pub fn is(&self, file: &std::path::Path) -> bool {
        self.file.as_deref() == Some(file)
    }

    pub(crate) fn ask(&mut self, r: Request) {
        if self.requests.len() >= MAX_REQUESTS {
            self.requests.remove(0);
        }
        self.requests.push(r);
    }

    /// Play `file` from `from` seconds (from where it paused when it is the sound paused, and
    /// from its start when it ended).
    pub(crate) fn play(&mut self, file: PathBuf, from: Option<f64>) {
        let ended = self.duration.is_some_and(|d| self.at >= d - END_SLACK);
        if self.is(&file) && from.is_none() && !ended && self.error.is_none() {
            if !self.playing {
                self.ask(Request::Resume);
                self.playing = true;
            }
            return;
        }
        let from = from.map_or(0.0, clamp_time);
        if !self.is(&file) {
            self.duration = None;
        }
        self.ask(Request::Play { file: file.clone(), from });
        *self = Sound { file: Some(file), playing: true, at: from, error: None, ..std::mem::take(self) };
    }

    pub(crate) fn pause(&mut self) {
        if self.playing {
            self.ask(Request::Pause);
            self.playing = false;
        }
    }

    pub(crate) fn seek(&mut self, at: f64) {
        let at = clamp_time(at);
        let at = self.duration.map_or(at, |d| at.min(d));
        self.ask(Request::Seek { at });
        self.at = at;
    }

    pub(crate) fn stop(&mut self) {
        if self.file.is_some() {
            self.ask(Request::Stop);
        }
        *self = Sound { requests: std::mem::take(&mut self.requests), ..Sound::default() };
    }
}

/// How near its end a sound counts as ended (a player stops a little short of the duration).
const END_SLACK: f64 = 0.05;
/// The longest time believed, in seconds (a day).
const MAX_TIME: f64 = 86_400.0;

fn clamp_time(t: f64) -> f64 {
    if t.is_finite() { t.clamp(0.0, MAX_TIME) } else { 0.0 }
}

impl Session {
    /// What the window's player must do, oldest first; taken.
    pub fn take_sound_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.sound.requests)
    }

    /// What the window's player hears now.
    pub fn hear(&mut self, h: Heard) {
        let s = &mut self.sound;
        if s.file.is_none() {
            return;
        }
        if let Some(e) = h.error {
            s.error = Some(e);
            s.playing = false;
            return;
        }
        s.at = clamp_time(h.at);
        if let Some(d) = h.duration.filter(|d| d.is_finite() && *d > 0.0) {
            s.duration = Some(d.min(MAX_TIME));
        }
        if h.ended {
            s.playing = false;
            s.at = s.duration.unwrap_or(s.at);
        }
    }
}
