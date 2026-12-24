//! Markdown laid out once and painted anywhere, as Reading view shows it: what the modules'
//! widgets hold ([`crate::widgets`]). Its lines are a note's lines, laid out by the same code, so a
//! table, a formula, code or a callout looks the same there as in the note around it.

use std::ops::Range;
use std::sync::Arc;

use egui::{Painter, Pos2, Rect, Vec2, vec2};
use pyrite_engine::Session;
use pyrite_engine::model::Document;
use pyrite_engine::render::Mode;
use pyrite_engine::sound::Sound;

use super::layout::Line;
use super::place::{Geometry, Note};
use super::{Editor, View, paint};
use crate::look::Look;

/// Markdown laid out from the origin.
pub struct Written {
    doc: Arc<Document>,
    lines: Vec<Line>,
    /// The room it takes.
    pub size: Vec2,
}

impl Editor {
    /// `doc` laid out `width` wide, as Reading view shows it. This editor keeps nothing of it: it is
    /// one made for pages ([`Editor::for_pages`]).
    pub(crate) fn page_of(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        doc: Document,
        width: f32,
    ) -> Written {
        let doc = Arc::new(doc);
        let mode = Mode::Reading;
        self.structure = None;
        self.heights = Default::default();
        self.ways = Default::default();
        let (st, _) = self.structure_of(s, &doc, mode);
        let view = View {
            doc: &doc,
            sel: Default::default(),
            others: &[],
            tab: 0,
            active: false,
            title: None,
            path: s.tab.path.as_deref(),
            preview: true,
            links: true,
        };
        let note = Note { s, st: &st, view, mode };
        let style = look.style(&[super::EDITOR]);
        let rule = self.measure(look, &style, &note, true, width);
        let at = Geometry { left: 0.0, wrap: width, first_top: 0.0, room_left: 0.0, room: width };
        let runs: Vec<Range<usize>> = std::iter::once(0..st.entries.len()).collect();
        let (lines, _) = self.place(ui, look, &note, &at, runs, rule.as_ref());
        self.add_up_heights(&st, rule.as_ref());
        let size = vec2(width, self.heights.total());
        self.cache.clear();
        self.measured.clear();
        Written { doc, lines, size }
    }

    /// An editor that only lays pages out. The modules draw nothing in what a module drew: a block
    /// that held itself would never end. Nor does it load a picture from the internet: its address
    /// could say to a stranger what the module read (`what_a_module_draws_loads_nothing_from_afar`).
    pub(crate) fn for_pages() -> Editor {
        let mut editor = Editor { nested: true, ..Editor::default() };
        editor.keep_offline();
        editor
    }
}

impl Written {
    /// Its lines, moved to `at`.
    fn placed(&self, at: Pos2) -> impl Iterator<Item = Line> + '_ {
        let by = at.to_vec2();
        self.lines.iter().map(move |l| {
            let mut l = l.clone();
            l.origin += by;
            l.frame = l.frame.translate(by);
            l.embeds.iter_mut().for_each(|(r, _)| *r = r.translate(by));
            l
        })
    }

    /// Paint it with its corner at `at`.
    pub fn paint(&self, painter: &Painter, at: Pos2, sound: &Sound) {
        let clip = painter.clip_rect();
        for line in self.placed(at).filter(|l| l.frame.intersects(clip)) {
            paint::paint_plain(painter, &line, &self.doc, sound);
        }
    }

    /// How wide its text is: less than [`Written::size`] when its lines are short.
    pub fn text_width(&self) -> f32 {
        self.lines.iter().map(|l| l.rect().right()).fold(0.0, f32::max)
    }

    /// The middle of its first row, from its top: what a box beside it is centred on.
    pub fn first_row(&self) -> f32 {
        let Some(line) = self.lines.first() else { return 0.0 };
        let em = line.layout.style.font_size;
        let row = || line.galley().rows.first().map_or(0.0, |r| r.rect().center().y);
        line.origin.y + paint::text_middle(line.galley(), 0, em).unwrap_or_else(row)
    }

    /// Where a click folds the callout whose title is line `line`, or unfolds it (`None`: it can't be
    /// folded, or isn't there).
    pub fn fold_of(&self, line: usize) -> Option<Rect> {
        let line = self.lines.iter().find(|l| l.block == line)?;
        line.layout.icons.iter().any(|i| i.role == super::pieces::IconRole::Fold).then_some(line.frame)
    }

    /// How wide its boxes are: a code block's or a callout's goes all the way (0: it has none).
    pub fn boxed_width(&self) -> f32 {
        let boxed = |l: &&Line| {
            let st = &l.layout.style;
            st.background.a > 0 || st.border_width.left > 0.0 || !l.embeds.is_empty()
        };
        self.lines.iter().filter(boxed).map(|l| l.frame.right()).fold(0.0, f32::max)
    }

    /// The text it shows (tests).
    #[cfg(test)]
    pub fn shown_text(&self) -> String {
        self.lines.iter().map(|l| l.shown_text().to_string()).collect::<Vec<_>>().join("\n")
    }

    /// Its links on the screen, the page's corner at `at`: where each shows, and what it says.
    pub fn links(&self, at: Pos2) -> Vec<(Rect, String, String)> {
        let mut out = Vec::new();
        for line in &self.lines {
            let text = self.doc.block(line.block).map_or("", |b| b.text.as_str());
            for link in &line.layout.links {
                let (a, b) = (line.cursor_of(text, link.range.start), line.cursor_of(text, link.range.end));
                let rows = crate::bidi::selection(line.galley(), line.layout.bidi.as_deref(), a, b, false);
                let shown: String = line.galley().text().chars().skip(a).take(b.saturating_sub(a)).collect();
                let whole = rows.into_iter().reduce(|x, y| x.union(y));
                if let Some(r) = whole.filter(|_| !shown.trim().is_empty()) {
                    out.push((r.translate(line.origin.to_vec2() + at.to_vec2()), shown, link.target.clone()));
                }
            }
        }
        out
    }
}
