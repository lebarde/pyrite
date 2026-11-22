//! The audio recorder (`audio.toggleRecording`): the window's [`Recorder`], which the desktop
//! app gives (the system's microphone), does what the engine asks of it each frame and says
//! how long it has recorded ([`pyrite_engine::recorder`]); while it records, the status bar
//! says so, with the time, and a click there stops it.

use std::path::Path;

use pyrite_engine::recorder::{Captured, Request};
use pyrite_engine::style::Node;
use pyrite_i18n::{fill, tr};
use serde_json::json;

use crate::App;
use crate::look::color;

/// How often the time moves while recording, in seconds.
const TICK: f64 = 0.5;

/// What records the system's microphone into a file.
pub trait Recorder {
    /// Record into `file`, a new file, made at once.
    fn start(&mut self, file: &Path) -> Result<(), String>;
    /// Stop, and finish the file.
    fn stop(&mut self) -> Result<(), String>;
    /// What it has recorded so far.
    fn captured(&mut self) -> Captured;
}

impl App {
    /// The engine's requests to the recorder, done; what it records, told back. A window
    /// without a recorder says so.
    pub(crate) fn follow_recording(&mut self, ctx: &egui::Context) {
        let requests = self.session.take_recorder_requests();
        let Some(recorder) = self.recorder.as_mut() else {
            if requests.iter().any(|r| matches!(r, Request::Start { .. })) {
                self.recording_failed(tr("This window can't record sound").to_string());
            }
            return;
        };
        let mut failed = None;
        for r in requests {
            let done = match r {
                Request::Start { file } => recorder.start(&file),
                Request::Stop => recorder.stop(),
            };
            if let Err(e) = done {
                failed = Some(e);
            }
        }
        if self.session.recorder.recording {
            let c = recorder.captured();
            failed = failed.or(c.error.clone());
            self.session.captured(c);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(TICK));
        }
        if let Some(e) = failed {
            if self.session.recorder.recording
                && let Some(recorder) = self.recorder.as_mut()
            {
                let _ = recorder.stop();
            }
            self.recording_failed(e);
        }
    }

    fn recording_failed(&mut self, e: String) {
        self.session.status = e.clone();
        self.session.captured(Captured { error: Some(e), ..Captured::default() });
    }

    /// While recording: a red dot and the time, in the status bar; a click stops.
    pub(crate) fn recording_status(&mut self, ui: &mut egui::Ui, font: egui::FontId) {
        if !self.session.recorder.recording {
            return;
        }
        let style = self.look.style(&[Node::new("statusbar"), Node::with("span", &["recording"])]);
        if style.hidden {
            return;
        }
        let time = crate::sound::clock(self.session.recorder.seconds);
        let text = fill(tr("Recording {time}"), &[("time", &time)]);
        let r = ui
            .horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, color(style.caret()));
                ui.add(
                    egui::Label::new(egui::RichText::new(text).color(color(style.color)).font(font)).selectable(false),
                )
            })
            .response
            .interact(egui::Sense::click())
            .on_hover_text(tr("Stop recording"));
        if r.clicked() {
            self.run("audio.toggleRecording", json!({"action": "stop"}));
        }
        ui.separator();
    }
}
