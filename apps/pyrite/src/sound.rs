//! The window's sound output (`embed.audio`, and a video's sound: `embed.video`, see
//! [`crate::film`]): `rodio` decodes with `symphonia` (MP3, FLAC,
//! Ogg Vorbis, WAV, AAC and MP4 sound) and plays on the system's default output through `cpal`
//! (ALSA on Linux: the owner's decision of 2026-11-22). The output opens when a first sound
//! plays, not at start (a computer without one starts as well).

use std::io::BufReader;
use std::path::Path;
use std::time::Duration;

use pyrite_engine::sound::Heard;
use pyrite_ui::sound::Player;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Source};

use crate::film::Film;

#[derive(Default)]
pub struct SoundOut {
    output: Option<MixerDeviceSink>,
    player: Option<rodio::Player>,
    duration: Option<f64>,
    /// The video playing, if it is one.
    film: Option<Film>,
}

impl SoundOut {
    fn output(&mut self) -> Result<&MixerDeviceSink, String> {
        if self.output.is_none() {
            let mut out = DeviceSinkBuilder::open_default_sink().map_err(|e| format!("no sound output: {e}"))?;
            out.log_on_drop(false);
            self.output = Some(out);
        }
        self.output.as_ref().ok_or_else(|| "no sound output".to_string())
    }
}

impl Player for SoundOut {
    fn play(&mut self, file: &Path, from: f64) -> Result<(), String> {
        self.stop();
        if pyrite_engine::media::kind_of(file) == Some(pyrite_engine::media::MediaKind::Video) {
            // Without a sound output, the pictures alone.
            let player = self.output().ok().map(|o| rodio::Player::connect_new(o.mixer()));
            let film = Film::start(file, from.max(0.0), player.as_ref())?;
            self.duration = film.duration;
            self.film = Some(film);
            self.player = player;
            return Ok(());
        }
        let f = std::fs::File::open(file).map_err(|e| e.to_string())?;
        let len = f.metadata().map_err(|e| e.to_string())?.len();
        let mut builder = Decoder::builder().with_data(BufReader::new(f)).with_byte_len(len).with_seekable(true);
        if let Some(ext) = file.extension().and_then(|e| e.to_str()) {
            builder = builder.with_hint(ext);
        }
        let source = builder.build().map_err(|e| format!("this sound can't be read: {e}"))?;
        self.duration = source.total_duration().map(|d| d.as_secs_f64());
        let player = rodio::Player::connect_new(self.output()?.mixer());
        player.append(source);
        if from > 0.0 {
            // A file that can't be moved through plays from its start.
            let _ = player.try_seek(Duration::from_secs_f64(from));
        }
        player.play();
        self.player = Some(player);
        Ok(())
    }

    fn pause(&mut self) {
        if let Some(p) = &self.player {
            p.pause();
        }
        if let Some(f) = &self.film {
            f.pause();
        }
    }

    fn resume(&mut self) {
        if let Some(p) = &self.player {
            p.play();
        }
        if let Some(f) = &self.film {
            f.resume();
        }
    }

    fn seek(&mut self, at: f64) -> Result<(), String> {
        if let Some(film) = self.film.take() {
            // From there: FFmpeg again, the sound in a new player.
            if let Some(p) = self.player.take() {
                p.stop();
            }
            let player = self.output().ok().map(|o| rodio::Player::connect_new(o.mixer()));
            let moved = film.moved(at.max(0.0), player.as_ref());
            drop(film);
            self.film = Some(moved?);
            self.player = player;
            return Ok(());
        }
        let Some(p) = &self.player else { return Ok(()) };
        p.try_seek(Duration::from_secs_f64(at.max(0.0))).map_err(|e| format!("can't move through this sound: {e}"))
    }

    fn stop(&mut self) {
        self.film = None;
        if let Some(p) = self.player.take() {
            p.stop();
        }
        self.duration = None;
    }

    fn heard(&mut self) -> Heard {
        if let Some(f) = &self.film {
            return Heard { at: f.at(), duration: self.duration, ended: f.ended(), error: None };
        }
        let Some(p) = &self.player else { return Heard { ended: true, ..Heard::default() } };
        Heard { at: p.get_pos().as_secs_f64(), duration: self.duration, ended: p.empty(), error: None }
    }

    fn picture(&mut self) -> Option<egui::ColorImage> {
        self.film.as_ref().and_then(Film::picture)
    }
}
