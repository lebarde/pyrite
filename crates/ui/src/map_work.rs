//! The vault's map drawn beside the window ([`pyrite_engine::vault_map`]): a big vault takes seconds, and
//! the window must go on. One drawing at a time, begun only when something shows the map (the graph
//! laid out by subject, the related notes) or a command asked for it; a vault nobody looks at this way costs
//! nothing. When a note changes meanwhile, another follows, and it is short.
//!
//! When the person chose a language model ([`pyrite_engine::embeddings`]), it reads the notes the same way, on a
//! thread of its own: the map goes by the words until it has, minutes the first time for a big vault. A model
//! downloaded or tried is a third work, which goes on whatever the window shows.

use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;

use pyrite_engine::embeddings::{self, Errand};
use pyrite_engine::graph_view::settings::GraphLayout;
use pyrite_engine::vault_map;
use pyrite_engine::{CmdError, RightView};

use crate::App;
use crate::beside::Beside;

/// What the drawing's progress is counted in.
const STEPS: f32 = 1000.0;

/// The works under way.
#[derive(Default)]
pub(crate) struct MapWork {
    drawing: Option<(PathBuf, Beside<Option<vault_map::Done>>)>,
    reading: Option<(PathBuf, Beside<embeddings::Done>)>,
    errand: Option<(Errand, Beside<Result<String, CmdError>>)>,
    /// The links' version for which drawing the map, or reading the notes, failed: not tried again until they change.
    given_up: Option<u64>,
}

/// The result of a work, if it came; it is over then. `died` is told when its thread is gone without one.
fn over<K, T: Send + 'static>(work: &mut Option<(K, Beside<T>)>, died: &mut bool) -> Option<(K, T)> {
    let result = work.as_ref()?.1.poll();
    match result {
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => {
            *died = true;
            *work = None;
            None
        }
        Ok(result) => work.take().map(|(of, _)| (of, result)),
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

    /// Take what is ready of the map, begin what it needs next.
    pub(crate) fn draw_map(&mut self, ctx: &egui::Context) {
        let work = &mut self.map_work;
        let root = self.session.vault_root.clone();
        // A work of another vault: nobody waits for it.
        work.drawing.take_if(|(of, _)| Some(&*of) != root.as_ref());
        work.reading.take_if(|(of, _)| Some(&*of) != root.as_ref());
        let mut died = false;
        if let Some((_, Some(done))) = over(&mut work.drawing, &mut died) {
            vault_map::take(&mut self.session, done);
        }
        if let Some((_, done)) = over(&mut work.reading, &mut died) {
            embeddings::take(&mut self.session, done);
        }
        let now = self.session.graph.version();
        if died {
            work.given_up = Some(now);
        }
        if work.given_up != Some(now)
            && let Some(root) = root
        {
            let map = self.map_is_looked_at();
            // A search by meaning needs the notes read, not the map.
            if map || self.session.embeddings.is_sought() {
                self.begin_map(ctx, root, map);
            }
        }
        // A model that rests leaves the memory. (Asked at each frame: one drawn meanwhile forgets the wait.)
        if let Some(left) = self.session.embeddings.let_rest() {
            ctx.request_repaint_after(left);
        }
        let work = &self.map_work;
        self.graph.drawing = work.drawing.as_ref().map(|(_, w)| w.along().0 as f32 / STEPS);
        self.session.embeddings.reading = work.reading.as_ref().map(|(_, w)| {
            let (done, all) = w.along();
            (done as usize, all as usize)
        });
        self.fetch_model(ctx);
    }

    fn begin_map(&mut self, ctx: &egui::Context, root: PathBuf, map: bool) {
        let work = &mut self.map_work;
        if map
            && work.drawing.is_none()
            && let Some(drawing) = vault_map::work(&mut self.session)
        {
            let draw = move |go: crate::beside::Go| drawing.run(&|at| go((at * STEPS) as u64, STEPS as u64));
            work.drawing = Some((root.clone(), Beside::begin("map", ctx, draw)));
        }
        if work.reading.is_none()
            && let Some(reading) = embeddings::work(&mut self.session)
        {
            let read = move |go: crate::beside::Go| reading.run(&|done, all| go(done as u64, all as u64));
            work.reading = Some((root, Beside::begin("notes", ctx, read)));
        }
    }

    /// Follow the model being downloaded or tried, begin the one asked for.
    fn fetch_model(&mut self, ctx: &egui::Context) {
        let work = &mut self.map_work;
        let mut died = false;
        if let Some((errand, result)) = over(&mut work.errand, &mut died) {
            // What went wrong is told where the model was asked for (`Embeddings::problem`).
            let _ = embeddings::settle(&mut self.session, errand, result);
        }
        let own = &mut self.session.embeddings;
        if let (None, Some(errand), Some(home)) = (&work.errand, &own.errand, own.home()) {
            let (errand, home) = (errand.clone(), home.to_path_buf());
            let job = errand.clone();
            let run = move |go: crate::beside::Go| job.run(&home, &|done, all| go(done, all));
            work.errand = Some((errand, Beside::begin("model", ctx, run)));
            own.errand = None;
        }
        own.doing = work.errand.as_ref().map(|(errand, w)| (errand.model(), w.along().0, w.along().1));
    }

    /// Give up the model being downloaded.
    pub(crate) fn stop_fetching(&mut self) {
        self.map_work.errand = None;
    }
}
