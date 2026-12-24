//! The note editor: each block laid out from its render runs and the CSS theme, the caret and
//! the selection painted over it, and the geometry the keyboard and the mouse need (visual
//! rows, click to position). It holds no document logic: every change it asks for is a
//! command (`select.set`, `text.insert`…), run by the app.
//!
//! What is shown is not always the source (Live Preview hides `**`, `[[…|`, `## `…): each line
//! keeps a map from shown characters to source bytes, so positions go both ways.

mod around;
mod caret;
mod cells;
mod handles;
mod heights;
mod hit;
mod layout;
mod page;
mod paint;
mod pieces;
mod place;
mod pointer;
#[cfg(test)]
mod probe;
mod resize;
mod run;
mod spelling;
mod structure;
mod touch;
mod ways;

pub use page::Written;
pub use paint::{markdown_job, snippet_job};

use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::text::cursor::CCursor;
use egui::{Pos2, Rect, Sense, pos2, vec2};
use pyrite_engine::model::{Document, Pos};
use pyrite_engine::render::Mode;
use pyrite_engine::style::{ComputedStyle, Node, Sides};
use pyrite_engine::{Selection, Session};

use crate::look::{Look, paint_box, tint};
use around::{FOOTER_GAP, TypedTitle, backlinks_at_foot};
use handles::handles;
use heights::Heights;
use hit::icon_rect;
use layout::{Cached, Line, Measured};
use place::{Geometry, Note};
use pointer::Jump;
use structure::Structure;

/// A document to paint: the active tab's, or another pane's.
#[derive(Clone, Copy)]
pub struct View<'a> {
    /// The text.
    pub doc: &'a Document,
    /// The selection painted in it.
    pub sel: Selection,
    /// The other cursors of the active tab.
    pub others: &'a [Selection],
    /// The tab's id (its scroll position is kept by it).
    pub tab: u64,
    /// The active tab: it has the caret and takes the mouse.
    pub active: bool,
    /// The note's name, shown on top as its title (editing it renames the file).
    pub title: Option<&'a str>,
    /// Its file: its Markdown links start from its folder.
    pub path: Option<&'a std::path::Path>,
    /// A page preview: in Reading view, whatever the note's mode, without the page's margins.
    pub preview: bool,
    /// A click on a link follows it, and one on a callout's title folds it, though the tab isn't
    /// the active one.
    pub links: bool,
}

impl View<'_> {
    /// How it is shown: a preview in Reading view, whatever the note's own.
    fn mode(&self, s: &Session) -> Mode {
        if self.preview { Mode::Reading } else { s.appearance.mode }
    }
}

/// Where a frame's page goes: the text's column and what stands over its first line.
struct Page {
    /// The top of the scrolled content.
    top: f32,
    at: Geometry,
    /// The page's margin under the text.
    under: f32,
    /// The room above and below for typewriter scrolling (else 0).
    half_view: f32,
    /// The line numbers' style and font, when they show.
    numbers: Option<(Arc<ComputedStyle>, egui::FontId)>,
    /// The title's place and style.
    title: Option<(Rect, Arc<ComputedStyle>)>,
    /// The properties' top, and whether they show as YAML.
    properties: Option<(f32, bool)>,
}

/// The note's foot, under its last line: the notes linking to it, if they show there.
struct Foot {
    top: f32,
    backlinks: Option<Vec<String>>,
}

/// What the mouse asks the app to do (each is a command).
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A click in another pane: make its tab active.
    Focus,
    /// Move the caret, or select.
    Select(Selection),
    /// Tick the task of this line, or untick it.
    ToggleTask(usize),
    /// Follow the link at a position; `true`: in a new tab (Mod+click).
    FollowLink(Pos, bool),
    /// Open a note of the vault (an embedded search's result); `true`: in a new tab.
    OpenNote(String, bool),
    /// A command chosen in the editor's context menu, with its parameters.
    Run(&'static str, serde_json::Value),
    /// What a module drew was clicked: what that does; `true`: in a new tab.
    Widget(crate::widgets::Act, bool),
    /// A misspelled word chosen in the menu: put this one in its place.
    ReplaceWord(Selection, String),
}

/// The context menu opened at the caret from the keyboard.
#[derive(Default)]
pub struct CaretMenu {
    /// Asked for: it opens at the next frame, where the caret shows.
    pub open: bool,
    /// Where it shows, while it is open.
    at: Option<Pos2>,
}

impl CaretMenu {
    /// Whether it is showing.
    pub fn is_open(&self) -> bool {
        self.at.is_some()
    }
}

/// Editor state kept between frames.
#[derive(Default)]
pub struct Editor {
    /// Lines placed in the last frame, in document order (folded ones skipped).
    pub lines: Vec<Line>,
    /// The x the caret keeps while moving up and down (screen coordinates).
    goal_x: Option<f32>,
    /// Where Up or Down put the caret at the start of a row the line wraps to: it shows there,
    /// not at the end of the row before (the same place in the text). Only while it stays.
    ahead: Option<Pos>,
    /// The note's properties being edited on top of it.
    properties: crate::props::Editing,
    /// The height they took at the last frame.
    properties_height: f32,
    /// The height the backlinks at the note's foot took at the last frame.
    footer_height: f32,
    /// Bring the caret into view at the next frame.
    pub reveal: bool,
    /// The context menu opened from the keyboard, at the caret (`editor.contextMenu`).
    pub caret_menu: CaretMenu,
    /// Focus Mode: paragraphs other than the caret's are dimmed (`--focus-dim`, an opacity).
    pub dim: bool,
    /// Focus Mode: the caret's line is kept in the middle of the view (typewriter scrolling).
    pub typewriter: bool,
    /// A keymap's normal mode: the caret is a block on the character it is on, as in Vim.
    pub block_caret: bool,
    /// Spelling: what lines have misspelled, the menu's words.
    spelling: spelling::Spelling,
    /// The selection is being dragged somewhere.
    dragging_text: bool,
    /// The end stays in view as the text grows, unless it was scrolled away.
    pub follows_end: bool,
    /// The visible height (for Page Up / Page Down).
    viewport_h: f32,
    /// The note shows from its top (not scrolled): pulled down there, it runs the quick action.
    pub at_top: bool,
    /// How far the note scrolled down since the last frame (up: below zero); 0 when another
    /// tab is shown.
    pub scrolled: f32,
    /// The tab, scroll offset and view's top on the screen at the last frame.
    pub(crate) last_offset: Option<(u64, f32, f32)>,
    /// The caret's row's height at the last frame (how many rows the view holds).
    row_h: f32,
    /// Where the note's view is on screen, at the last frame.
    pub(crate) view_rect: Option<Rect>,
    /// The height of all the text, at the last frame.
    content_h: f32,
    /// Layouts by block address (see [`Cached`]).
    cache: HashMap<usize, Cached>,
    /// Table cell widths by block address.
    measured: HashMap<usize, Measured>,
    /// What each line of the note is ([`Structure`]), kept while the note doesn't change.
    structure: Option<Structure>,
    /// The way each line of the note goes ([`ways::Ways`]).
    ways: ways::Ways,
    /// Where each line sits ([`Heights`]).
    heights: Heights,
    /// The height of a plain one-row line, learnt from those laid out: the guess for the
    /// others.
    typical_row: f32,
    /// Blocks laid out in the last frame (the rest came from the cache), for tests.
    pub laid_out: usize,
    /// Pictures and notes shown by embeds.
    embeds: crate::embeds::Embeds,
    /// Mermaid diagrams, laid out.
    diagrams: crate::mermaid::Diagrams,
    /// Embedded searches, laid out.
    queries: crate::query_block::Queries,
    /// What the modules draw, in the notes and beside them.
    pub drawings: crate::widgets::Drawings,
    /// It lays out what a module drew ([`Editor::for_pages`]).
    nested: bool,
    /// The inline title being edited: its field, its text.
    title: (Option<egui::Id>, String),
    /// Why a character typed in the title was left out (shown under it while it has the focus).
    title_notice: Option<String>,
    /// The inline title takes the focus at the next frame, its name selected (a new note:
    /// typing replaces "Untitled").
    pub edit_title: bool,
    /// Where the inline title was placed last (tests click it).
    pub title_rect: Option<Rect>,
    /// A name typed in the inline title, until the field lets the keyboard go: then the note
    /// it was typed for is renamed ([`Editor::title_left`]).
    title_typed: Option<TypedTitle>,
    /// The last footnote jump (tests).
    jumped: Option<Jump>,
    /// A touch screen's (a phone's): the soft keyboard waits for the note to be touched, not
    /// for the caret to show (opening the app or a note shows the note, not a keyboard
    /// over half of it).
    pub keyboard_on_touch: bool,
    /// A finger is on the screen (a computer's touch screen too): dragged, it scrolls the note.
    pub finger_down: bool,
    /// The note was touched since it was opened: the soft keyboard may show.
    pub touched: bool,
    /// A tap in this frame fell on the text (not on a box, a link…): the caret's handle shows.
    tapped_text: bool,
    /// It was touched in this frame: the keyboard shows again, even if the system's Back
    /// button hid it.
    touched_now: bool,
    /// The system says its soft keyboard shows: a touch leaves it be.
    pub keyboard_shown: bool,
    /// The keys aren't the note's (a dialog, a field of a panel has them): it doesn't ask the
    /// system for the keyboard. Asked by both the note and the palette, the phone's keyboard
    /// came and went at every frame.
    pub keyboard_taken: bool,
    /// The handles and the text bar of a touch screen.
    touch: touch::Touch,
}

/// The editor's node in the style tree.
pub const EDITOR: Node<'static> = Node::new("editor");

impl Editor {
    /// Where line `block` was placed at the last frame, on screen; `None` out of view.
    pub(crate) fn line_frame(&self, block: usize) -> Option<Rect> {
        self.lines.iter().find(|l| l.block == block).map(|l| l.frame)
    }

    /// The lines placed at the last frame, those in view: each one's block and box.
    pub(crate) fn frames(&self) -> impl Iterator<Item = (usize, Rect)> + '_ {
        self.lines.iter().map(|l| (l.block, l.frame))
    }

    /// The note takes the keyboard, as a touch on it would: on a phone, the system's keyboard
    /// shows (again, if Back hid it); the caret comes into view.
    pub fn take_keyboard(&mut self) {
        self.touched = true;
        self.touched_now = true;
        self.reveal = true;
    }

    /// The system's keyboard on the screen (a phone's) shows for the note: Toggle Keyboard
    /// hides it. Hidden (never asked, or Back hid it), the toggle shows it.
    pub fn keyboard_asked(&self) -> bool {
        self.keyboard_on_touch && self.touched && self.keyboard_shown && !self.keyboard_taken
    }

    /// The note gives the keyboard up: a phone's keyboard hides until the note is touched.
    pub fn release_keyboard(&mut self) {
        self.touched = false;
    }
}

impl Editor {
    /// The height of all the text, at the last frame.
    pub fn content_height(&self) -> f32 {
        self.content_h
    }

    /// Forget the column Up and Down aim at: the caret went elsewhere by another way.
    pub fn reset_goal(&mut self) {
        self.goal_x = None;
        self.ahead = None;
    }

    /// Where a block's checkbox is drawn (tests click it).
    pub fn checkbox_center(&self, block: usize) -> Option<Pos2> {
        let line = self.lines.iter().find(|l| l.block == block)?;
        let b = line.layout.boxes.first()?;
        let r = line.galley().pos_from_cursor(CCursor::new(b.shown.start));
        Some(pos2(r.left() + b.style.font_size * 0.4, r.center().y) + line.origin.to_vec2())
    }

    /// Where line `block`'s icons are painted, with their names (tests click them).
    pub fn icons_of(&self, block: usize) -> Vec<(&'static str, Pos2)> {
        let Some(line) = self.lines.iter().find(|l| l.block == block) else { return Vec::new() };
        line.layout.icons.iter().map(|ic| (ic.name, icon_rect(line, ic).center())).collect()
    }

    /// Where the caret at `p` is drawn on screen (tests).
    pub fn caret_on_screen(&self, doc: &Document, p: Pos) -> Option<Rect> {
        let line = self.lines.iter().find(|l| l.block == p.block)?;
        let r = line.caret_rect_ahead(doc.block(p.block).map_or("", |b| b.text.as_str()), p.off, self.ahead == Some(p));
        Some(r.translate(line.origin.to_vec2()))
    }

    /// A rendered table row's cells on screen, and its frame (tests).
    pub fn table_cells(&self, block: usize) -> Option<(Vec<Rect>, Rect)> {
        let line = self.lines.iter().find(|l| l.block == block)?;
        let (top, bottom) = (line.frame.top(), line.frame.bottom());
        let cells = line
            .layout
            .cells
            .iter()
            .map(|(x, w, _)| Rect::from_min_max(pos2(line.origin.x + x, top), pos2(line.origin.x + x + w, bottom)))
            .collect();
        Some((cells, line.frame))
    }

    /// The line the last footnote click went to (tests).
    pub fn jumped_to(&self) -> Option<usize> {
        self.jumped.map(|j| j.to)
    }

    /// Where a source position is shown (tests click links).
    pub fn point_of(&self, doc: &Document, at: Pos) -> Option<Pos2> {
        let line = self.lines.iter().find(|l| l.block == at.block)?;
        let text = doc.block(at.block).map_or("", |b| b.text.as_str());
        Some(line.caret_rect(text, at.off).center())
    }

    /// Never load a picture from the internet, even if the vault's setting lets them.
    pub fn keep_offline(&mut self) {
        self.embeds.offline = true;
    }

    /// The pictures from the internet it asked for.
    #[cfg(test)]
    pub fn pictures_fetched(&self) -> usize {
        self.embeds.fetched()
    }

    /// Paint the document (only the visible lines); returns what the mouse asks for, if any.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Action> {
        // The title on top: the note's file name, without `.md` (Settings › Show inline title).
        let title = s.tab.path.as_deref().filter(|_| s.appearance.inline_title).and_then(|p| p.file_stem()?.to_str());
        let path = s.tab.path.as_deref();
        let others = s.tab.others.as_slice();
        let view = View {
            doc: &s.tab.doc,
            sel: s.tab.sel,
            others,
            tab: s.tab_id(),
            active: true,
            title,
            path,
            preview: false,
            links: false,
        };
        self.show_view(ui, look, s, view)
    }

    /// Paint a document: the active tab's (`view.active`: caret, editing) or another pane's
    /// (no caret; a click asks to focus it).
    ///
    /// Only the lines in view are laid out and painted, with those around the caret (the
    /// keyboard moves through them): the note's `Structure` says what each line is, the
    /// `Heights` where it sits. A frame costs the same on a page and on 200,000 lines.
    pub fn show_view(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, view: View<'_>) -> Option<Action> {
        let mode = view.mode(s);
        self.laid_out = 0;
        self.cache.values_mut().for_each(|c| c.used = false);
        self.measured.values_mut().for_each(|m| m.used = false);
        let (st, rebuilt) = self.structure_of(s, view.doc, mode);
        self.ways.follow(view.doc);
        let note = Note { s, st: &st, view, mode };
        // Each tab keeps its own scroll position; a finger scrolls it as a phone's lists.
        let area = egui::ScrollArea::vertical().stick_to_bottom(self.follows_end).auto_shrink([false, false]);
        let scroll = crate::kinetic::show_viewport_salted(ui, area, view.tab, |ui, viewport| {
            self.show_note(ui, look, &note, rebuilt, viewport)
        });
        self.structure = Some(st);
        self.scrolled_to(ui.ctx(), view.tab, &scroll);
        if scroll.inner.is_some() {
            self.reset_goal();
        }
        scroll.inner
    }

    /// The note in its scrolled content, `viewport` of it in view: the lines placed, what
    /// stands around them, all of it painted, then the pointer. What it asks for: the last
    /// that asks has it.
    fn show_note(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        note: &Note<'_>,
        rebuilt: bool,
        viewport: Rect,
    ) -> Option<Action> {
        let Note { s, st, view, mode } = *note;
        let editor_style = look.style(&[EDITOR]);
        let page = self.page(ui, look, note, &editor_style);
        let at = &page.at;
        let rule = self.measure(look, &editor_style, note, rebuilt, at.wrap);
        let runs = self.runs(note, viewport, at.first_top - page.top);
        let (lines, rule_rect) = self.place(ui, look, note, at, runs, rule.as_ref());
        self.add_up_heights(st, rule.as_ref());
        self.cache.retain(|_, c| c.used);
        self.measured.retain(|_, m| m.used);

        let foot = Foot { top: at.first_top + self.heights.total(), backlinks: backlinks_at_foot(s, view) };
        let content = self.content(ui, &page, &foot, viewport);
        // On a touch screen, a finger dragged scrolls the note (the scroll area gets the drag):
        // it doesn't select.
        let finger = self.keyboard_on_touch || self.finger_down;
        let resp = ui.allocate_rect(content, if finger { Sense::click() } else { Sense::click_and_drag() });
        let mut asked = self.around(ui, look, note, &page, &foot);

        if let Some((r, rule)) = rule_rect.zip(rule.as_ref()) {
            paint_box(ui.painter(), r, &rule.style);
        }
        self.paint_marked(ui, look, s, &lines, view, &editor_style);
        // A picture's corner, over the text's area (it gets its drag first) and over the picture.
        asked = self.picture_handles(ui, &lines, view, mode).or(asked);
        self.paint_margin(ui, look, note, &lines, &page);
        asked = handles(ui, look, note, &lines).or(asked);
        if mode != Mode::Reading && view.active {
            self.caret(ui, &lines, view, content, &editor_style);
        }

        self.mouse(ui, look, note, &resp, &lines, at, &mut asked);
        let menu = egui::Popup::default_response_id(&resp);
        let tapped_text = std::mem::take(&mut self.tapped_text);
        asked = self.touch(ui, note, &lines, tapped_text, menu).or(asked);
        if view.active {
            self.caret_menu(ui, look, s, &lines, view, &mut asked);
        }
        self.lines = lines;
        asked
    }

    /// Where things go on the page: the text's column, the line numbers' gutter, the title and
    /// the properties over the first line.
    fn page(&self, ui: &egui::Ui, look: &mut Look, note: &Note<'_>, editor_style: &ComputedStyle) -> Page {
        let Note { s, view, mode, .. } = *note;
        let full = ui.available_width();
        let readable = !view.preview && s.options.readable_length;
        let width = editor_style.max_width.filter(|_| readable).map_or(full, |m| m.min(full));
        let pad = if view.preview { Sides::default() } else { editor_style.padding };
        let numbers = (s.options.line_numbers && !view.preview && mode != Mode::Reading).then(|| {
            let style = look.style(&[EDITOR, Node::with("span", &["line-number"])]);
            let font = look.font(&style);
            (style, font)
        });
        let gutter = numbers.as_ref().map_or(0.0, |(_, f)| paint::gutter_width(ui, f, view.doc.blocks.len()));
        let (top, edge) = (ui.max_rect().top(), ui.max_rect().left());
        let left = edge + ((full - width) / 2.0).max(0.0) + pad.left + gutter;
        let wrap = (width - pad.left - pad.right - gutter).max(80.0);
        // Typewriter scrolling: half a view of room above and below, so the first and last
        // lines can sit in the middle too.
        let half_view = if self.typewriter { self.viewport_h * 0.5 } else { 0.0 };
        let mut y = top + pad.top + half_view;
        // The inline title takes its room above the first line; its field is placed after the
        // text's own area, so it gets the clicks.
        let title_style = look.style(&[EDITOR, Node::with("h1", &["inline-title"])]);
        let title = view.title.map(|_| {
            let h = title_style.font_size * title_style.line_height.max(1.0);
            let r = Rect::from_min_size(pos2(left, y + title_style.margin.top), vec2(wrap, h));
            y = r.bottom() + title_style.margin.bottom.max(8.0);
            (r, title_style)
        });
        // The properties take the room they took at the last frame, and are placed after the
        // text's own area too; a height that changed sets the frame again.
        let properties = self.properties_block(s, view, mode).map(|as_yaml| (y, as_yaml));
        if properties.is_some() {
            y += self.properties_height;
        }
        let room = (full - pad.left - pad.right - gutter).max(wrap);
        let at = Geometry { left, wrap, first_top: y, room_left: edge + pad.left + gutter, room };
        Page { top, at, under: pad.bottom, half_view, numbers, title, properties }
    }

    /// All the note's area: its text, what is at its foot, and at least the view's height (the
    /// blank room under a short note is the note's too, a touch there writes at its end, as in
    /// Obsidian).
    fn content(&self, ui: &egui::Ui, page: &Page, foot: &Foot, viewport: Rect) -> Rect {
        // The backlinks take the room they took at the last frame.
        let backlinks = if foot.backlinks.is_some() { FOOTER_GAP + self.footer_height } else { 0.0 };
        let end = (foot.top + backlinks + page.under + page.half_view).max(page.top + viewport.height());
        let across = ui.max_rect();
        Rect::from_min_max(pos2(across.left(), page.top), pos2(across.right(), end))
    }

    /// The indent guides and the line numbers beside the text.
    fn paint_margin(&self, ui: &egui::Ui, look: &mut Look, note: &Note<'_>, lines: &[Line], page: &Page) {
        let Note { s, view, mode, .. } = *note;
        if s.options.indent_guides && mode != Mode::Reading {
            let guide = look.style(&[EDITOR, Node::with("span", &["indent-guide"])]);
            paint::paint_indent_guides(ui, lines, view.doc, s.options.indent_width, tint(guide.color, &guide));
        }
        if let Some((style, font)) = &page.numbers {
            paint::paint_line_numbers(ui, lines, page.at.left, font.clone(), tint(style.color, style));
        }
    }

    /// Keep where the view scrolled to, for the next frame and for the keys (Page Down).
    fn scrolled_to<R>(&mut self, ctx: &egui::Context, tab: u64, scroll: &egui::scroll_area::ScrollAreaOutput<R>) {
        self.viewport_h = scroll.inner_rect.height();
        self.at_top = scroll.state.offset.y <= 0.5;
        // How far the text moved up the screen: the scroll, less the view's own move (a phone's
        // bars hiding move the view, and the scroll takes it back: the text stays). A frame to
        // be drawn again counts only once, drawn.
        if !ctx.will_discard() {
            let (offset, top) = (scroll.state.offset.y, scroll.inner_rect.top());
            self.scrolled = match self.last_offset {
                Some((last, y, last_top)) if last == tab => (offset - y) - (top - last_top),
                _ => 0.0,
            };
            self.last_offset = Some((tab, offset, top));
        }
        self.view_rect = Some(scroll.inner_rect);
        self.content_h = scroll.content_size.y;
    }
}
