//! The dream that begins by itself, where the person asked for it (`chat.setDreaming`): once a day, when the window
//! was left alone for a while, beside the conversation shown and never in its place. What it proposes waits with
//! the others; when it is over, the status bar says how many there are.
//!
//! It keeps the window awake no more than it must: a frame when it may begin, then one each time the model says
//! something.

use std::path::PathBuf;
use std::time::Duration;

use pyrite_assistant::{Talk, dream};
use pyrite_engine::Session;
use pyrite_i18n::{fill, tr};

use super::Connect;

/// The dream under way, and when the window was last touched.
#[derive(Default)]
pub(super) struct Night {
    talk: Option<(PathBuf, Talk)>,
    /// The window's time at the last key, click or move.
    touched: f64,
    /// The vault and the window's time where nothing had changed: looked at again after [`AGAIN`].
    idle: Option<(PathBuf, f64)>,
}

/// Seconds between two looks at a vault where nothing had changed since the last dream.
const AGAIN: f64 = 3_600.0;

impl Night {
    /// The window was left alone for as long as it takes.
    #[cfg(test)]
    pub fn leave_alone(&mut self) {
        self.touched -= dream::ALONE as f64 + 1.0;
    }

    /// The conversation of the dream under way.
    pub fn id(&self) -> Option<&str> {
        self.talk.as_ref()?.1.id()
    }

    /// Go on with the dream, or begin the day's if it is time; `speaks`: the person wants the model. Whether one
    /// has just ended.
    pub fn follow(&mut self, ctx: &egui::Context, s: &mut Session, connect: &Connect, speaks: bool) -> bool {
        let now = ctx.input(|i| i.time);
        if ctx.input(|i| !i.events.is_empty() || i.pointer.is_moving()) {
            self.touched = now;
        }
        if let Some((vault, talk)) = &mut self.talk {
            if s.vault_root.as_ref() != Some(vault) {
                talk.stop();
                self.talk = None;
                return true;
            }
            if speaks {
                talk.stop();
            }
            talk.tick(s);
            if talk.assistant().busy() {
                return false;
            }
            let count = pyrite_harness::proposals(talk.records()).count();
            if count > 0 {
                let waits = fill(tr("Proposals to review: {n}"), &[("n", &count)]);
                s.status = format!("{} {waits}", tr("The assistant dreamt."));
            }
            self.talk = None;
            return true;
        }
        if let Some(wait) = self.wait(s, now) {
            ctx.request_repaint_after(Duration::from_secs_f64(wait.max(1.0)));
            return false;
        }
        self.begin(ctx, s, connect, now);
        false
    }

    /// Seconds until a dream may begin; `None`: now, or never.
    fn wait(&self, s: &Session, now: f64) -> Option<f64> {
        // (Before the question of the day, which reads a folder: at most frames, somebody is there.)
        let vault = s.vault_root.as_ref()?;
        s.chat.dreams_about(vault)?;
        let alone = dream::ALONE as f64 - (now - self.touched);
        let again = self.idle.as_ref().filter(|(v, _)| v == vault).map_or(0.0, |(_, at)| AGAIN - (now - at));
        let wait = alone.max(again);
        if wait > 0.0 {
            return Some(wait);
        }
        match dream::due(s)? {
            Err(next) => Some(next as f64),
            // The person's own question is being answered: later.
            Ok(_) if s.chat.busy => Some(dream::ALONE as f64),
            Ok(_) => None,
        }
    }

    fn begin(&mut self, ctx: &egui::Context, s: &mut Session, connect: &Connect, now: f64) {
        let (Some(vault), Some(Ok(model))) = (s.vault_root.clone(), dream::due(s)) else { return };
        let Some(prompt) = dream::prompt(s, "") else {
            self.idle = Some((vault, now));
            return;
        };
        let mut talk = Talk::dream(connect(&model, ctx));
        talk.send(s, &prompt, Some("/dream"));
        talk.tick(s);
        self.talk = Some((vault, talk));
    }
}
