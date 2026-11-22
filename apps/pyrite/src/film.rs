//! Videos played (`embed.video`): the system's FFmpeg programs (`ffprobe` measures the file,
//! `ffmpeg` decodes it), run as separate processes and read through pipes: the pictures as raw
//! RGBA at the video's rate (60 a second at most, 1280 points wide at most), the sound as
//! 16-bit stereo samples played on the same output as sounds. The owner agreed on 2026-11-22
//! to FFmpeg from the system: running its programs keeps Pyrite free of its libraries at build
//! time (nothing to link, nothing to package); without them, the video says so and opens in the
//! system's program. Pausing stops reading the pipes (FFmpeg waits); moving through the video
//! starts FFmpeg again from there.

use std::io::Read;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rodio::Source;

/// The widest picture decoded, in pixels.
const MAX_WIDTH: u32 = 1280;
/// The most pictures a second.
const MAX_FPS: f64 = 60.0;
/// The sound's rate and channels.
const RATE: u32 = 48_000;
const CHANNELS: u16 = 2;

/// What `ffprobe` says of a video.
#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: Option<f64>,
}

/// Read `ffprobe`'s `key=value` lines.
pub fn parse_probe(text: &str) -> Option<Probe> {
    let mut width = None;
    let mut height = None;
    let mut fps = None;
    let mut duration = None;
    let mut rotation = 0i64;
    for line in text.lines() {
        let Some((k, v)) = line.trim().split_once('=') else { continue };
        match k {
            "width" => width = width.or(v.parse::<u32>().ok()),
            "height" => height = height.or(v.parse::<u32>().ok()),
            "r_frame_rate" | "avg_frame_rate" if fps.is_none() => {
                let rate = match v.split_once('/') {
                    Some((n, d)) => n.parse::<f64>().ok().zip(d.parse::<f64>().ok()).map(|(n, d)| n / d),
                    None => v.parse::<f64>().ok(),
                };
                fps = rate.filter(|r| r.is_finite() && *r > 0.0);
            }
            "duration" => duration = duration.or(v.parse::<f64>().ok().filter(|d| d.is_finite() && *d > 0.0)),
            "rotation" => rotation = v.parse::<f64>().map_or(0, |r| r.round() as i64),
            _ => {}
        }
    }
    let (mut width, mut height) = (width.filter(|w| *w > 0)?, height.filter(|h| *h > 0)?);
    if rotation.rem_euclid(180) == 90 {
        std::mem::swap(&mut width, &mut height);
    }
    Some(Probe { width, height, fps: fps.unwrap_or(30.0).clamp(1.0, MAX_FPS), duration })
}

/// The size pictures are decoded at: at most [`MAX_WIDTH`] wide, even sides.
pub fn decoded_size(p: &Probe) -> (u32, u32) {
    let w = p.width.clamp(2, MAX_WIDTH) & !1;
    let h = ((f64::from(p.height) * f64::from(w) / f64::from(p.width)).round() as u32).max(2) & !1;
    (w, h)
}

fn probe(file: &Path) -> Result<Probe, String> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
        .arg("stream=width,height,r_frame_rate:stream_side_data=rotation:format=duration")
        .args(["-of", "default=nw=1"])
        .arg(file)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| pyrite_ui::sound::no_ffmpeg())?;
    let text = String::from_utf8_lossy(&out.stdout);
    parse_probe(&text).ok_or_else(pyrite_ui::sound::unreadable_video)
}

/// The video's clock: where it is, stopped while paused.
struct Clock {
    started: Instant,
    from: f64,
    paused: Option<f64>,
}

impl Clock {
    fn at(&self) -> f64 {
        self.paused.unwrap_or_else(|| self.from + self.started.elapsed().as_secs_f64())
    }
}

/// A video under way.
pub struct Film {
    clock: Arc<Mutex<Clock>>,
    picture: Arc<Mutex<Option<egui::ColorImage>>>,
    done: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    children: Vec<Arc<Mutex<Child>>>,
    pub duration: Option<f64>,
    probe: Probe,
    file: PathBuf,
}

fn ffmpeg(file: &Path, from: f64, output: &[&str]) -> Result<Child, String> {
    Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-ss", &format!("{from:.3}"), "-i"])
        .arg(file)
        .args(output)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| pyrite_ui::sound::no_ffmpeg())
}

impl Film {
    /// Play `file` from `from` seconds, its sound into `mixer`'s player (made by the caller).
    pub fn start(file: &Path, from: f64, sound: Option<&rodio::Player>) -> Result<Film, String> {
        let probe = probe(file)?;
        Film::start_probed(file, from, sound, probe)
    }

    fn start_probed(file: &Path, from: f64, sound: Option<&rodio::Player>, probe: Probe) -> Result<Film, String> {
        let (w, h) = decoded_size(&probe);
        let filter = format!("fps={:.3},scale={w}:{h}", probe.fps);
        let mut video =
            ffmpeg(file, from, &["-an", "-sn", "-vf", &filter, "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])?;
        let rate = RATE.to_string();
        let channels = CHANNELS.to_string();
        // No sound output: the pictures alone.
        let audio = match sound {
            Some(_) => ffmpeg(file, from, &["-vn", "-sn", "-ac", &channels, "-ar", &rate, "-f", "s16le", "pipe:1"]),
            None => Err(String::new()),
        };
        let clock = Arc::new(Mutex::new(Clock { started: Instant::now(), from, paused: None }));
        let picture = Arc::new(Mutex::new(None));
        let done = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let frames = video.stdout.take().ok_or_else(|| "FFmpeg gave no pictures".to_string())?;
        let mut children = vec![Arc::new(Mutex::new(video))];
        {
            let (clock, picture, done, stop) = (clock.clone(), picture.clone(), done.clone(), stop.clone());
            let fps = probe.fps;
            std::thread::spawn(move || show_frames(frames, (w, h), fps, from, &clock, &picture, &stop, &done));
        }
        if let (Ok(mut audio), Some(sound)) = (audio, sound)
            && let Some(samples) = audio.stdout.take()
        {
            let (tx, rx) = sync_channel(8);
            let stop = stop.clone();
            std::thread::spawn(move || read_sound(samples, &tx, &stop));
            sound.append(Pipe { rx, ended: false, chunk: Vec::new(), at: 0 });
            sound.play();
            children.push(Arc::new(Mutex::new(audio)));
        }
        Ok(Film { clock, picture, done, stop, children, duration: probe.duration, probe, file: file.to_path_buf() })
    }

    /// Where it is, in seconds.
    pub fn at(&self) -> f64 {
        self.clock.lock().map_or(0.0, |c| c.at())
    }

    pub fn ended(&self) -> bool {
        self.done.load(Ordering::Relaxed)
    }

    pub fn pause(&self) {
        if let Ok(mut c) = self.clock.lock()
            && c.paused.is_none()
        {
            c.paused = Some(c.at());
        }
    }

    pub fn resume(&self) {
        if let Ok(mut c) = self.clock.lock()
            && let Some(at) = c.paused.take()
        {
            c.from = at;
            c.started = Instant::now();
        }
    }

    pub fn paused(&self) -> bool {
        self.clock.lock().is_ok_and(|c| c.paused.is_some())
    }

    /// The same video from `at`, paused if this one is.
    pub fn moved(&self, at: f64, sound: Option<&rodio::Player>) -> Result<Film, String> {
        let film = Film::start_probed(&self.file, at, sound, self.probe.clone())?;
        if self.paused() {
            film.pause();
            if let Some(sound) = sound {
                sound.pause();
            }
        }
        Ok(film)
    }

    /// The newest picture, taken.
    pub fn picture(&self) -> Option<egui::ColorImage> {
        self.picture.lock().ok().and_then(|mut p| p.take())
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for c in &self.children {
            if let Ok(mut c) = c.lock() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}

/// Read the pictures as they come, each shown at its time (a late one is skipped).
#[allow(clippy::too_many_arguments)]
fn show_frames(
    mut frames: impl Read,
    (w, h): (u32, u32),
    fps: f64,
    from: f64,
    clock: &Mutex<Clock>,
    picture: &Mutex<Option<egui::ColorImage>>,
    stop: &AtomicBool,
    done: &AtomicBool,
) {
    let len = (w as usize) * (h as usize) * 4;
    let mut buf = vec![0u8; len];
    let mut n = 0u64;
    while !stop.load(Ordering::Relaxed) {
        if frames.read_exact(&mut buf).is_err() {
            break;
        }
        let due = from + n as f64 / fps;
        n += 1;
        // Wait for its time (while paused, the clock stands still: so does FFmpeg).
        loop {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let now = clock.lock().map_or(due, |c| c.at());
            if now >= due {
                break;
            }
            std::thread::sleep(Duration::from_secs_f64((due - now).min(0.02)));
        }
        let now = clock.lock().map_or(due, |c| c.at());
        if now - due > 1.5 / fps {
            continue;
        }
        let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &buf);
        if let Ok(mut p) = picture.lock() {
            *p = Some(image);
        }
    }
    done.store(true, Ordering::Relaxed);
}

fn read_sound(mut samples: impl Read, tx: &SyncSender<Vec<f32>>, stop: &AtomicBool) {
    let mut buf = vec![0u8; 8192];
    // A byte left over from a read that ended within a sample.
    let mut carry: Option<u8> = None;
    while !stop.load(Ordering::Relaxed) {
        let Ok(n) = samples.read(&mut buf) else { break };
        if n == 0 {
            break;
        }
        let read = buf.get(..n).unwrap_or(&[]);
        let mut bytes: Vec<u8> = carry.take().into_iter().chain(read.iter().copied()).collect();
        if bytes.len() % 2 == 1 {
            carry = bytes.pop();
        }
        let (pairs, _) = bytes.as_chunks::<2>();
        let chunk: Vec<f32> = pairs.iter().map(|p| f32::from(i16::from_le_bytes(*p)) / 32_768.0).collect();
        if tx.send(chunk).is_err() {
            break;
        }
    }
}

/// The video's sound, from its pipe: silence while FFmpeg hasn't caught up.
struct Pipe {
    rx: Receiver<Vec<f32>>,
    ended: bool,
    chunk: Vec<f32>,
    at: usize,
}

impl Iterator for Pipe {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        loop {
            if let Some(s) = self.chunk.get(self.at) {
                self.at += 1;
                return Some(*s);
            }
            if self.ended {
                return None;
            }
            match self.rx.try_recv() {
                Ok(c) => {
                    self.chunk = c;
                    self.at = 0;
                }
                Err(TryRecvError::Empty) => return Some(0.0),
                Err(TryRecvError::Disconnected) => self.ended = true,
            }
        }
    }
}

impl Source for Pipe {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        NonZero::new(CHANNELS).unwrap_or(NonZero::<u16>::MIN)
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        NonZero::new(RATE).unwrap_or(NonZero::<u32>::MIN)
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffprobe_is_read() {
        let p = parse_probe("width=1920\nheight=1080\nr_frame_rate=30000/1001\nduration=12.5\n").unwrap();
        assert_eq!((p.width, p.height, p.duration), (1920, 1080, Some(12.5)));
        assert!((p.fps - 29.97).abs() < 0.01);
        assert_eq!(decoded_size(&p), (1280, 720));
        // A phone held upright.
        let p = parse_probe("width=1920\nheight=1080\nr_frame_rate=120/1\nrotation=-90\nduration=N/A\n").unwrap();
        assert_eq!((p.width, p.height, p.fps, p.duration), (1080, 1920, 60.0, None));
        assert_eq!(decoded_size(&p), (1080, 1920));
        assert!(parse_probe("").is_none());
    }
}
