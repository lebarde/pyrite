//! The window's audio recorder (`audio.toggleRecording`): the system's default microphone
//! through `cpal` (ALSA on Linux, as for playback: the owner's decision of 2026-11-22), written
//! as it is heard into a WAV file, 16-bit, mono (a voice memo: the channels are mixed down),
//! at the microphone's rate. Pure Rust: no encoder to bring. The file is made at once, its
//! sizes are filled in when it stops; one that stops short (a crash) still plays in most
//! programs.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use pyrite_engine::recorder::Captured;
use pyrite_ui::record::Recorder;
use rodio::cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rodio::cpal::{self, SampleFormat};

/// The largest WAV file: its sizes are 32-bit.
const MAX_BYTES: u64 = u32::MAX as u64 - 64;

/// A recording under way.
struct Take {
    stream: cpal::Stream,
    writer: Option<JoinHandle<Result<(), String>>>,
    rate: u32,
    /// Samples written.
    samples: Arc<AtomicU64>,
    /// What went wrong while recording (the microphone gone, the disk full).
    error: Arc<Mutex<Option<String>>>,
}

#[derive(Default)]
pub struct MicIn {
    take: Option<Take>,
}

fn header(rate: u32, data_bytes: u32) -> [u8; 44] {
    let mut h = [0u8; 44];
    let mut put = |at: usize, bytes: &[u8]| {
        if let Some(slot) = h.get_mut(at..at + bytes.len()) {
            slot.copy_from_slice(bytes);
        }
    };
    put(0, b"RIFF");
    put(4, &data_bytes.saturating_add(36).to_le_bytes());
    put(8, b"WAVEfmt ");
    put(16, &16u32.to_le_bytes());
    put(20, &1u16.to_le_bytes()); // PCM
    put(22, &1u16.to_le_bytes()); // mono
    put(24, &rate.to_le_bytes());
    put(28, &rate.saturating_mul(2).to_le_bytes());
    put(32, &2u16.to_le_bytes());
    put(34, &16u16.to_le_bytes());
    put(36, b"data");
    put(40, &data_bytes.to_le_bytes());
    h
}

/// Write what the microphone sends into `file`, then fill in the sizes.
fn write_all(file: File, rate: u32, rx: Receiver<Vec<i16>>, samples: Arc<AtomicU64>) -> Result<(), String> {
    let mut out = BufWriter::new(file);
    let err = |e: std::io::Error| e.to_string();
    out.write_all(&header(rate, 0)).map_err(err)?;
    let mut bytes = 0u64;
    for chunk in rx {
        if bytes + 2 * chunk.len() as u64 > MAX_BYTES {
            break;
        }
        let raw: Vec<u8> = chunk.iter().flat_map(|s| s.to_le_bytes()).collect();
        out.write_all(&raw).map_err(err)?;
        bytes += raw.len() as u64;
        samples.fetch_add(chunk.len() as u64, Ordering::Relaxed);
    }
    let size = u32::try_from(bytes).unwrap_or(u32::MAX);
    out.seek(SeekFrom::Start(0)).map_err(err)?;
    out.write_all(&header(rate, size)).map_err(err)?;
    out.flush().map_err(err)
}

/// Mix `frames` (interleaved, `channels` per frame) down to mono 16-bit samples.
fn mono<T: Copy>(data: &[T], channels: usize, to_f32: impl Fn(T) -> f32) -> Vec<i16> {
    data.chunks(channels.max(1))
        .map(|frame| {
            let sum: f32 = frame.iter().map(|s| to_f32(*s)).sum();
            let v = (sum / frame.len().max(1) as f32).clamp(-1.0, 1.0);
            (v * f32::from(i16::MAX)) as i16
        })
        .collect()
}

fn build(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    format: SampleFormat,
    tx: Sender<Vec<i16>>,
    error: Arc<Mutex<Option<String>>>,
) -> Result<cpal::Stream, String> {
    let channels = usize::from(config.channels);
    let on_error = move |e: cpal::Error| {
        if let Ok(mut slot) = error.lock() {
            slot.get_or_insert_with(|| format!("the microphone stopped: {e}"));
        }
    };
    macro_rules! stream {
        ($t:ty, $f:expr) => {
            device.build_input_stream::<$t, _, _>(
                config,
                move |data: &[$t], _: &cpal::InputCallbackInfo| {
                    let _ = tx.send(mono(data, channels, $f));
                },
                on_error,
                None,
            )
        };
    }
    let built = match format {
        SampleFormat::F32 => stream!(f32, |s: f32| s),
        SampleFormat::F64 => stream!(f64, |s: f64| s as f32),
        SampleFormat::I16 => stream!(i16, |s: i16| f32::from(s) / 32_768.0),
        SampleFormat::I32 => stream!(i32, |s: i32| s as f32 / 2_147_483_648.0),
        SampleFormat::I8 => stream!(i8, |s: i8| f32::from(s) / 128.0),
        SampleFormat::U16 => stream!(u16, |s: u16| (f32::from(s) - 32_768.0) / 32_768.0),
        SampleFormat::U8 => stream!(u8, |s: u8| (f32::from(s) - 128.0) / 128.0),
        other => return Err(format!("this microphone's sample format isn't supported ({other})")),
    };
    built.map_err(|e| format!("the microphone can't be opened: {e}"))
}

impl Recorder for MicIn {
    fn start(&mut self, file: &Path) -> Result<(), String> {
        let _ = self.stop();
        let host = cpal::default_host();
        let device = host.default_input_device().ok_or_else(|| "no microphone".to_string())?;
        let supported = device.default_input_config().map_err(|e| format!("no microphone: {e}"))?;
        let (format, config) = (supported.sample_format(), supported.config());
        let rate = config.sample_rate;
        let out = File::create_new(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let (tx, rx) = channel();
        let error = Arc::new(Mutex::new(None));
        let samples = Arc::new(AtomicU64::new(0));
        let stream = match build(&device, config, format, tx, error.clone()) {
            Ok(s) => s,
            Err(e) => {
                drop(out);
                let _ = std::fs::remove_file(file);
                return Err(e);
            }
        };
        let counted = samples.clone();
        let writer = std::thread::spawn(move || write_all(out, rate, rx, counted));
        stream.play().map_err(|e| format!("the microphone can't be started: {e}"))?;
        self.take = Some(Take { stream, writer: Some(writer), rate, samples, error });
        Ok(())
    }

    fn stop(&mut self) -> Result<(), String> {
        let Some(mut take) = self.take.take() else { return Ok(()) };
        let _ = take.stream.pause();
        // The stream holds the sender: dropped, the writer finishes.
        drop(take.stream);
        match take.writer.take().map(JoinHandle::join) {
            Some(Ok(done)) => done,
            Some(Err(_)) => Err("the recording couldn't be finished".to_string()),
            None => Ok(()),
        }
    }

    fn captured(&mut self) -> Captured {
        let Some(take) = &self.take else { return Captured::default() };
        let error = take.error.lock().ok().and_then(|e| e.clone());
        let seconds = take.samples.load(Ordering::Relaxed) as f64 / f64::from(take.rate.max(1));
        Captured { seconds, error }
    }
}

impl Drop for MicIn {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_is_written_and_finished() {
        let dir = std::env::temp_dir().join(format!("pyrite-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.wav");
        let (tx, rx) = channel();
        tx.send(mono(&[0.5f32, 0.5, -1.0, -1.0], 2, |s| s)).unwrap();
        drop(tx);
        let n = Arc::new(AtomicU64::new(0));
        write_all(File::create(&path).unwrap(), 8000, rx, n.clone()).unwrap();
        let b = std::fs::read(&path).unwrap();
        assert_eq!(n.load(Ordering::Relaxed), 2);
        assert_eq!(b.len(), 48);
        assert_eq!(&b[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(b[40..44].try_into().unwrap()), 4);
        assert_eq!(i16::from_le_bytes([b[44], b[45]]), 16383);
        assert_eq!(i16::from_le_bytes([b[46], b[47]]), -32767);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
