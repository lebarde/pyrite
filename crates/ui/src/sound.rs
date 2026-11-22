//! Sounds played (`embed.audio`): the bar that plays one, in a note under its `![[x.mp3]]` line
//! and in the sound's tab (a button to play or pause, the time, a track to click to move
//! through it), and the window's [`Player`], which the desktop app gives (the system's sound
//! output): each frame, what the engine asked of it is done, and what it hears goes back to the
//! engine ([`pyrite_engine::sound`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Align2, Pos2, Rect, Stroke, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::sound::{Heard, Request, Sound};
use pyrite_engine::style::{ComputedStyle, Node};
use serde_json::{Value, json};

use crate::App;
use crate::look::{Look, tint};

/// A bar's height, in points.
pub const HEIGHT: f32 = 40.0;
/// A bar's widest, in points.
pub const MAX_WIDTH: f32 = 520.0;
/// How often the bar moves while a sound plays, in seconds.
const TICK: f64 = 0.25;

/// What plays sounds on the system's sound output.
pub trait Player {
    /// Play `file` from `from` seconds (in place of what played).
    fn play(&mut self, file: &Path, from: f64) -> Result<(), String>;
    fn pause(&mut self);
    fn resume(&mut self);
    fn seek(&mut self, at: f64) -> Result<(), String>;
    fn stop(&mut self);
    /// What it hears now.
    fn heard(&mut self) -> Heard;
}

/// A sound's bar, laid out.
pub struct Bar {
    /// The sound file (as the engine names it: checked, absolute).
    pub file: PathBuf,
    pub style: Arc<ComputedStyle>,
    font: egui::FontId,
}

impl Bar {
    pub fn new(look: &mut Look, file: PathBuf) -> Bar {
        let style = look.style(&[crate::editor::EDITOR, Node::with("figure", &["audio"])]);
        let font = look.font(&style);
        Bar { file, style, font }
    }

    /// Its size within `width`.
    pub fn size(width: f32) -> egui::Vec2 {
        vec2(width.min(MAX_WIDTH), HEIGHT)
    }

    /// Its parts in `r`: the button, where the time is written, the track.
    fn parts(&self, r: Rect) -> (Rect, Pos2, Rect) {
        let pad = self.style.padding.left.max(4.0);
        let side = (r.height() - 12.0).max(12.0);
        let button = Rect::from_center_size(pos2(r.left() + pad + side / 2.0, r.center().y), vec2(side, side));
        let time = pos2(button.right() + pad, r.center().y);
        let time_width = self.font.size * 6.0;
        let track = Rect::from_x_y_ranges(
            (time.x + time_width)..=(r.right() - pad - side / 2.0).max(time.x + time_width + 1.0),
            (r.center().y - 2.0)..=(r.center().y + 2.0),
        );
        (button, time, track)
    }

    pub fn paint(&self, painter: &egui::Painter, r: Rect, sound: &Sound) {
        let st = &self.style;
        crate::look::paint_box(painter, r, st);
        let ink = tint(st.color, st);
        let accent = tint(st.caret(), st);
        let (button, time, track) = self.parts(r);
        let here = sound.is(&self.file);
        let playing = here && sound.playing;
        crate::icons::paint(if playing { "pause" } else { "play" }, painter, button, ink);
        let (at, duration) = if here { (sound.at, sound.duration) } else { (0.0, None) };
        let text = match (here.then_some(sound.error.as_deref()).flatten(), duration) {
            (Some(e), _) => e.to_string(),
            (None, Some(d)) => format!("{} / {}", clock(at), clock(d)),
            (None, None) => clock(at),
        };
        painter.text(time, Align2::LEFT_CENTER, text, self.font.clone(), ink);
        let radius = track.height() / 2.0;
        painter.rect_filled(track, radius, ink.gamma_multiply(0.25));
        let done = duration.filter(|d| *d > 0.0).map_or(0.0, |d| (at / d).clamp(0.0, 1.0) as f32);
        let x = track.left() + track.width() * done;
        painter.rect_filled(Rect::from_x_y_ranges(track.left()..=x, track.y_range()), radius, accent);
        painter.circle_filled(pos2(x, track.center().y), radius * 2.0, accent);
        painter.circle_stroke(pos2(x, track.center().y), radius * 2.0, Stroke::new(1.0, ink.gamma_multiply(0.3)));
    }

    /// What a click at `p` asks (the parameters of `embed.audio`), if it touches the bar.
    pub fn click(&self, r: Rect, sound: &Sound, p: Pos2, relative: &str) -> Option<Value> {
        let (button, _, track) = self.parts(r);
        if button.expand(4.0).contains(p) {
            return Some(json!({"path": relative, "action": "toggle"}));
        }
        if track.expand2(vec2(6.0, 8.0)).contains(p) {
            let frac = f64::from(((p.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0));
            return match sound.duration.filter(|_| sound.is(&self.file)) {
                Some(d) => Some(json!({"path": relative, "action": "seek", "at": frac * d})),
                None => Some(json!({"path": relative, "action": "play"})),
            };
        }
        None
    }
}

/// A time as minutes and seconds (`3:07`), with hours past one (`1:02:07`).
pub fn clock(seconds: f64) -> String {
    let t = if seconds.is_finite() { seconds.max(0.0) as u64 } else { 0 };
    let (h, m, s) = (t / 3600, (t / 60) % 60, t % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// The name an embed asks `embed.audio` for: the file relative to the vault, or as it is.
pub fn relative(s: &Session, file: &Path) -> String {
    s.vault_root
        .as_ref()
        .and_then(|root| file.strip_prefix(root).ok())
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

impl App {
    /// The engine's requests to the player, done; what it hears, told back. A window without a
    /// player says so on the bar.
    pub(crate) fn follow_sound(&mut self, ctx: &egui::Context) {
        let requests = self.session.take_sound_requests();
        let Some(player) = self.player.as_mut() else {
            if !requests.is_empty() {
                self.session.hear(Heard {
                    error: Some(pyrite_i18n::tr("This window can't play sounds").to_string()),
                    ..Heard::default()
                });
            }
            return;
        };
        for r in requests {
            let done = match r {
                Request::Play { file, from } => player.play(&file, from),
                Request::Seek { at } => player.seek(at),
                Request::Pause => {
                    player.pause();
                    Ok(())
                }
                Request::Resume => {
                    player.resume();
                    Ok(())
                }
                Request::Stop => {
                    player.stop();
                    Ok(())
                }
            };
            if let Err(e) = done {
                self.session.hear(Heard { error: Some(e), ..Heard::default() });
            }
        }
        if self.session.sound.playing {
            let heard = player.heard();
            self.session.hear(heard);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(TICK));
        }
    }
}
