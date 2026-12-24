//! The vault's map drawn beside the window ([`pyrite_engine::vault_map`]): a big vault takes seconds, and
//! the window must go on. One drawing at a time, begun only when something shows the map (the graph
//! laid out by subject, the related notes) or a command asked for it; a vault nobody looks at this way costs
//! nothing. When a note changes meanwhile, another follows, and it is short.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use pyrite_engine::RightView;
use pyrite_engine::graph_view::settings::GraphLayout;
use pyrite_engine::vault_map::{self, Done, Work};

use crate::App;

/// A map being drawn on a thread of its own.
pub(crate) struct Drawing {
    done: Receiver<Option<Done>>,
    /// Thousandths of the work done.
    along: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    /// The vault it is of.
    root: Option<PathBuf>,
}

impl Drop for Drawing {
    /// Nobody waits for it any more (another vault, the window closed): the thread stops at its next step.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drawing {
    fn begin(work: Work, root: Option<PathBuf>, ctx: &egui::Context) -> Drawing {
        let (send, done) = channel();
        let (along, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        let (told, stopped, ctx) = (Arc::clone(&along), Arc::clone(&stop), ctx.clone());
        let job = move || {
            let go = |at: f32| {
                let now = (at * 1000.0) as u32;
                // (A frame for each hundredth: the window sleeps between.)
                if told.swap(now, Ordering::Relaxed) / 10 != now / 10 {
                    ctx.request_repaint();
                }
                !stopped.load(Ordering::Relaxed)
            };
            let _ = send.send(work.run(&go));
            ctx.request_repaint();
        };
        if cfg!(target_arch = "wasm32") {
            job();
        } else if std::thread::Builder::new().name("map".into()).spawn(job).is_err() {
            pyrite_engine::log::debug("the vault's map: no thread to draw it on");
        }
        Drawing { done, along, stop, root }
    }
}

impl App {
    /// Whether something in the window shows the map.
    fn map_is_looked_at(&self) -> bool {
        let s = &self.session;
        let graph = s.tab.graph_view.is_some() && s.options.graph.layout == GraphLayout::Subjects;
        let related = s.workspace.right_sidebar && s.workspace.right_view == RightView::Related;
        graph || related || s.vault_map.wanted
    }

    /// Take a map that is ready, begin the next one if it is needed.
    pub(crate) fn draw_map(&mut self, ctx: &egui::Context) {
        if let Some(drawing) = &self.drawing {
            if drawing.root != self.session.vault_root {
                self.drawing = None;
            } else {
                match drawing.done.try_recv() {
                    Ok(done) => {
                        self.drawing = None;
                        if let Some(done) = done {
                            vault_map::take(&mut self.session, done);
                        }
                    }
                    // Its thread died: not again for the same notes.
                    Err(TryRecvError::Disconnected) => {
                        self.drawing = None;
                        self.map_given_up = Some(self.session.graph.version());
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }
        }
        let given_up = self.map_given_up == Some(self.session.graph.version());
        if self.drawing.is_none()
            && !given_up
            && self.map_is_looked_at()
            && let Some(work) = vault_map::work(&mut self.session)
        {
            self.drawing = Some(Drawing::begin(work, self.session.vault_root.clone(), ctx));
        }
        self.graph.drawing = self.drawing.as_ref().map(|d| d.along.load(Ordering::Relaxed) as f32 / 1000.0);
    }
}
