//! Long work done beside the window, on a thread of its own: how far it is, its result when it comes, and an end to it
//! when nobody waits any more. The map, the notes a model reads, a model on its way all go by it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Told how much is done and how much there is; `false`: stop.
pub(crate) type Go<'a> = &'a (dyn Fn(u64, u64) -> bool + Sync);

/// How far a work is, told by its thread and read by the window.
#[derive(Default)]
struct Along {
    done: AtomicU64,
    all: AtomicU64,
    stop: AtomicBool,
}

/// A work going on, that gives a `T`.
pub(crate) struct Beside<T> {
    result: Receiver<T>,
    along: Arc<Along>,
}

impl<T> Drop for Beside<T> {
    /// Nobody waits for it any more (another vault, the window closed): the thread stops at its next step.
    fn drop(&mut self) {
        self.along.stop.store(true, Ordering::Relaxed);
    }
}

impl<T: Send + 'static> Beside<T> {
    /// Begin `work`. The window is asked for a frame at each hundredth of it, and at its end: it sleeps between.
    pub(crate) fn begin(name: &str, ctx: &egui::Context, work: impl FnOnce(Go) -> T + Send + 'static) -> Beside<T> {
        let (send, result) = channel();
        let along = Arc::new(Along::default());
        let (told, ctx) = (Arc::clone(&along), ctx.clone());
        let job = move || {
            let go = |done: u64, all: u64| {
                let hundredth = |done: u64| done.saturating_mul(100) / all.max(1);
                told.all.store(all, Ordering::Relaxed);
                if hundredth(told.done.swap(done, Ordering::Relaxed)) != hundredth(done) {
                    ctx.request_repaint();
                }
                !told.stop.load(Ordering::Relaxed)
            };
            let _ = send.send(work(&go));
            ctx.request_repaint();
        };
        if cfg!(target_arch = "wasm32") {
            job();
        } else if std::thread::Builder::new().name(name.into()).spawn(job).is_err() {
            pyrite_engine::log::debug(&format!("{name}: no thread for it"));
        }
        Beside { result, along }
    }

    /// Its result, if it came; `Err(Disconnected)`: its thread died.
    pub(crate) fn poll(&self) -> Result<T, TryRecvError> {
        self.result.try_recv()
    }

    /// How much is done, of how much.
    pub(crate) fn along(&self) -> (u64, u64) {
        (self.along.done.load(Ordering::Relaxed), self.along.all.load(Ordering::Relaxed))
    }
}
