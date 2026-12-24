//! What the modules draw, on the screen. A module answers a tree that says what things are
//! ([`pyrite_engine::extend::Widget`]); here it becomes boxes and texts in the theme's styles
//! (`layout`), painted in a note like an embed, or hosted in a panel or a tab (`host`).
//!
//! **Why nothing here waits.** A block may ask a question of twenty thousand notes. The vault is
//! read, and a long drawing made, on another thread ([`Drawings`]); the window shows the last answer
//! until the next one is there, and is asleep again once it is. A frame costs a look at what is kept
//! (`a_block_s_frame_asks_nothing_twice`), and a long table is laid out some rows a frame
//! (`layout::Laid::go_on`).

mod controls;
mod host;
mod layout;

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use pyrite_engine::Session;
use pyrite_engine::extend::Widget;
use pyrite_engine::model::Document;
use pyrite_engine::plugins::{Drawing, Ready, Subject};
use pyrite_engine::style::Node;
use pyrite_i18n::tr;

pub use host::Asked;
pub use layout::{Act, Laid, Shot};

use crate::editor::Editor;
use crate::look::Look;

/// Trees kept: those of a long note full of queries, and the panels'.
const MAX_TREES: usize = 128;
/// Trees laid out that are kept (at a width, in a theme).
const MAX_LAID: usize = 64;

/// A tree, and what it was drawn from.
struct Tree {
    widget: Arc<Widget>,
    from: (u64, u64, i64),
    /// Its next version, being drawn.
    next: Option<Receiver<Widget>>,
    used: u64,
}

impl Tree {
    /// Take its next version, if it is there.
    fn catch_up(&mut self) {
        let Some(rx) = &self.next else { return };
        match rx.try_recv() {
            Ok(widget) => (self.widget, self.next) = (Arc::new(widget), None),
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.next = None,
        }
    }
}

/// What the modules drew, kept until what it was drawn from changes.
#[derive(Default)]
pub struct Drawings {
    trees: HashMap<u64, Tree>,
    laid: HashMap<u64, (Laid, u64)>,
    clock: u64,
    /// The vault being read for the modules.
    reading: Option<Receiver<Ready>>,
    /// The editor that lays the Markdown out, made when there is some.
    pages: Option<Box<Editor>>,
    /// The parts folded by a click, or unfolded: a callout's, by its place in its tree.
    folds: std::collections::HashSet<u64>,
    /// A board's lanes' cards, laid out, by the lane's place: what they were made from, and them.
    lanes: HashMap<usize, (u64, Arc<Vec<layout::Piece>>)>,
    /// How many trees were drawn (tests).
    pub drawn: usize,
}

/// `work` done on another thread, the window awake when it is there. On the web, which has none, it
/// is done here.
fn apart<T: Send + 'static>(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    let work = move || {
        let _ = tx.send(work());
        ctx.request_repaint();
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(work);
    #[cfg(target_arch = "wasm32")]
    work();
    rx
}

impl Drawings {
    /// Read the vault for the modules when one asked for it and it changed; take it once read. Asked
    /// at each frame: without a module on the screen, it is a question answered by no.
    pub fn follow(&mut self, ctx: &egui::Context, s: &mut Session) {
        // Those that scrolled out of sight while they were drawn too.
        self.trees.values_mut().for_each(Tree::catch_up);
        if let Some(rx) = &self.reading {
            match rx.try_recv() {
                Ok(ready) => {
                    s.vault_read(ready);
                    self.reading = None;
                    ctx.request_repaint();
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.reading = None,
            }
        }
        if let Some(job) = s.vault_job() {
            if job.is_short() {
                s.vault_read(job.run());
                ctx.request_repaint();
            } else {
                self.reading = Some(apart(ctx, move || job.run()));
            }
        }
    }

    /// The tree of `subject` for the note `note`: the one kept if nothing changed, else drawn here
    /// when that is short, on another thread when it is long (the last one shows meanwhile). `None`:
    /// no module that is on draws it.
    pub fn tree(
        &mut self,
        ctx: &egui::Context,
        s: &Session,
        subject: Subject,
        note: Option<Arc<str>>,
    ) -> Option<Arc<Widget>> {
        self.clock = self.clock.wrapping_add(1);
        let key = hash_of(&(&subject, &note, pyrite_i18n::language().code()));
        let from = s.drawn_from();
        let clock = self.clock;
        if let Some(tree) = self.trees.get_mut(&key) {
            tree.used = clock;
            tree.catch_up();
            if tree.next.is_some() || tree.from == from {
                return Some(Arc::clone(&tree.widget));
            }
        }
        let drawing = s.drawing(subject, note)?;
        self.drawn = self.drawn.wrapping_add(1);
        if drawing.waiting {
            // The vault is being read: nothing to say of it yet.
            return Some(Arc::new(Widget::faint(tr("Reading the vault…"))));
        }
        Some(self.draw(ctx, key, from, drawing))
    }

    fn draw(&mut self, ctx: &egui::Context, key: u64, from: (u64, u64, i64), drawing: Drawing) -> Arc<Widget> {
        let used = self.clock;
        let long = drawing.is_long() && cfg!(not(target_arch = "wasm32"));
        let (widget, next) = if long {
            let last = self.trees.get(&key).map(|t| Arc::clone(&t.widget));
            let widget = last.unwrap_or_else(|| Arc::new(Widget::faint(tr("Asking the vault…"))));
            // The texts it writes are in the window's language, which each thread has its own of.
            let lang = pyrite_i18n::language();
            let work = move || {
                pyrite_i18n::set_language(lang);
                drawing.draw()
            };
            (widget, Some(apart(ctx, work)))
        } else {
            (Arc::new(drawing.draw()), None)
        };
        if self.trees.len() >= MAX_TREES
            && let Some(old) = self.trees.iter().min_by_key(|(_, t)| t.used).map(|(k, _)| *k)
        {
            self.trees.remove(&old);
        }
        self.trees.insert(key, Tree { widget: Arc::clone(&widget), from, next, used });
        widget
    }

    /// `widget` laid out `width` wide (`live`: with controls to set things with) under the theme's node `root` (a note's, a panel's), kept until
    /// one of them changes. Call `go_on` on what it gives: it isn't all laid out at once.
    pub fn laid(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        root: Node<'static>,
        widget: &Arc<Widget>,
        (width, live): (f32, bool),
    ) -> &Laid {
        self.clock = self.clock.wrapping_add(1);
        let at = Arc::as_ptr(widget) as usize;
        let key =
            hash_of(&(at, live, root.tag, root.classes, width.round() as i64, look.theme.version(), look.fonts_key()));
        // Another tree may come where a dropped one was.
        if self.laid.get(&key).is_some_and(|(l, _)| !Arc::ptr_eq(l.widget(), widget)) {
            self.laid.remove(&key);
        }
        if !self.laid.contains_key(&key)
            && self.laid.len() >= MAX_LAID
            && let Some(old) = self.laid.iter().min_by_key(|(_, (_, used))| *used).map(|(k, _)| *k)
        {
            self.laid.remove(&old);
        }
        let entry = self.laid.entry(key).or_insert_with(|| (Laid::new(Arc::clone(widget), width), 0));
        entry.1 = self.clock;
        let pages = self.pages.get_or_insert_with(|| Box::new(Editor::for_pages()));
        if entry.0.go_on(&mut layout::Maker { ui, look, s, pages, folds: &self.folds, root, tree: at as u64, live }) {
            ui.ctx().request_repaint();
        }
        &entry.0
    }

    /// Fold the part `id`, or unfold it.
    pub fn flip(&mut self, id: u64) {
        if !self.folds.remove(&id) {
            self.folds.insert(id);
        }
        self.laid.clear();
    }

    /// The pictures from the internet it asked for.
    #[cfg(test)]
    pub fn pictures_fetched(&self) -> usize {
        self.pages.as_ref().map_or(0, |p| p.pictures_fetched())
    }

    /// Whether something is being read or drawn for the window (tests wait for it).
    pub fn at_work(&self) -> bool {
        self.reading.is_some() || self.trees.values().any(|t| t.next.is_some())
    }
}

/// A note's whole text, written again only when the note changed.
#[derive(Default)]
pub struct NoteText {
    doc: Option<Document>,
    text: Arc<str>,
}

impl NoteText {
    /// The text of `doc`.
    pub fn get(&mut self, doc: &Document) -> Arc<str> {
        let same = self.doc.as_ref().is_some_and(|d| {
            d.blocks.len() == doc.blocks.len()
                && d.blocks.iter().zip(&doc.blocks).all(|(a, b)| Arc::ptr_eq(a, b))
                && d.frontmatter == doc.frontmatter
        });
        if !same {
            let bytes =
                pyrite_engine::formats::write(pyrite_engine::formats::Format::Markdown, doc).unwrap_or_default();
            self.text = String::from_utf8_lossy(&bytes).into();
            self.doc = Some(doc.clone());
        }
        Arc::clone(&self.text)
    }
}

/// A hash to know a thing by.
fn hash_of(thing: &impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    thing.hash(&mut h);
    h.finish()
}
