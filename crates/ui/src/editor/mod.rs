//! The note editor: each block laid out from its render runs and the CSS theme, the caret and
//! the selection painted over it, and the geometry the keyboard and the mouse need (visual
//! rows, click to position). It holds no document logic: every change it asks for is a
//! command (`select.set`, `text.insert`…), run by the app.
//!
//! What is shown is not always the source (Live Preview hides `**`, `[[…|`, `## `…): each line
//! keeps a map from shown characters to source bytes, so positions go both ways.

mod cells;
mod heights;
mod hit;
mod layout;
mod paint;
mod pieces;
#[cfg(test)]
mod probe;
mod resize;
mod run;
mod spelling;
mod structure;
mod touch;
mod ways;

pub use paint::{markdown_job, snippet_job};

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use egui::epaint::text::cursor::CCursor;
use egui::{Pos2, Rect, Sense, Stroke, pos2, vec2};
use pyrite_engine::model::line::Direction;
use pyrite_engine::model::{Document, Pos};
use pyrite_engine::render::mermaid::FenceKind;
use pyrite_engine::render::{Mode, table};
use pyrite_engine::style::{ComputedStyle, Node};
use pyrite_engine::{Selection, Session};

use crate::look::{Look, button_state, color, paint_box, tint};
use heights::Heights;
use hit::{Target, hit_lines, icon_rect, target_at};
use layout::{Cached, Columns, Kind, Line, Measured};
use paint::{paint_checkbox, paint_embed, paint_math, paint_selection};
use pieces::Showing;
use run::Room;
use structure::Structure;

/// Where the view goes on a click: a footnote's reference and its gathered definition lead
/// to each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Jump {
    to: usize,
}

/// Where the lines go this frame: the text's left edge, its width, and the first line's top
/// (below the inline title); and the room the pane has across, readable line or not (where a
/// wide table can go: Settings › Editor › Wide tables).
#[derive(Clone, Copy)]
struct Geometry {
    left: f32,
    wrap: f32,
    first_top: f32,
    room_left: f32,
    room: f32,
}

impl Geometry {
    /// The same, `need` wide (no wider than the pane's room), centred on the text where the
    /// pane leaves room for it.
    fn widened(&self, need: f32) -> Geometry {
        let wrap = need.min(self.room).max(self.wrap);
        let centre = self.left + self.wrap / 2.0;
        let left = (centre - wrap / 2.0).clamp(self.room_left, (self.room_left + self.room - wrap).max(self.room_left));
        Geometry { left, wrap, ..*self }
    }
}

/// A line laid out and placed ([`Editor::place_line`]): what a [`Line`] is made of.
struct Placed {
    layout: Arc<layout::Layout>,
    kind: Kind,
    origin: Pos2,
    frame: Rect,
    open: Option<std::ops::Range<usize>>,
    embeds: Vec<(Rect, crate::embeds::Shown)>,
    hide_text: bool,
    code_label: Option<Arc<egui::Galley>>,
    misspelled: spelling::Words,
}

/// A name typed in a note's title: its field, the note's file and name, the text typed.
#[derive(Clone, Debug)]
struct TypedTitle {
    id: egui::Id,
    path: Option<std::path::PathBuf>,
    name: String,
    typed: String,
}

/// What a pointer's gesture over the note is read against: the lines laid out, the note's
/// structure, the view, the mode shown and the keys held.
struct Under<'a> {
    lines: &'a [Line],
    st: &'a Structure,
    view: View<'a>,
    mode: Mode,
    mods: egui::Modifiers,
}

impl Under<'_> {
    /// What is under `p` (a link is followed with `follow`, Mod held).
    fn target(&self, p: Pos2, follow: bool) -> Option<Target> {
        target_at(self.lines, self.view.doc, p, follow, self.mode, self.st.notes.as_ref())
    }

    /// The pointer over the note: a link's preview while writing (on demand), and the cursor
    /// a hand over what a click acts on.
    fn hover(&self, ui: &egui::Ui, s: &Session, p: Pos2) {
        let target = self.target(p, self.mods.command);
        if let Some(Target::Link(at)) = &target
            && !self.view.preview
            && let Some(block) = self.view.doc.block(at.block)
            && let Some((link, false)) = pyrite_engine::cmd::links::link_in(s, block, at.off, self.view.path)
        {
            let around = Rect::from_center_size(p, vec2(16.0, 16.0));
            let place = if self.mode == Mode::Reading { "reading" } else { "editor" };
            crate::preview::hovering(ui.ctx(), link, around, place);
        }
        ui.ctx().set_cursor_icon(match target {
            Some(
                Target::Box(_)
                | Target::Link(..)
                | Target::Fold(_)
                | Target::Jump(_)
                | Target::Note(_)
                | Target::Sound(..)
                | Target::Picture(..),
            ) => egui::CursorIcon::PointingHand,
            _ => egui::CursorIcon::Text,
        });
    }

    /// A press on the text, not on anything it shows: Alt+click adds a cursor; a press places
    /// the caret (Shift extends); a drag selects.
    fn pressed_text(&self, resp: &egui::Response, pos: Pos) -> Option<Action> {
        let sel = self.view.sel;
        if self.mods.alt && resp.clicked() {
            Some(Action::Run("select.addCursor", serde_json::json!({"at": pos})))
        } else if resp.drag_started() || (resp.clicked() && !resp.dragged()) {
            Some(Action::Select(if self.mods.shift {
                Selection { anchor: sel.anchor, focus: pos }
            } else {
                Selection::caret(pos)
            }))
        } else if resp.dragged() {
            Some(Action::Select(Selection { anchor: sel.anchor, focus: pos }))
        } else {
            None
        }
    }
}

/// A document to paint: the active tab's, or another pane's.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub doc: &'a Document,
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

/// What a drawn fence shows.
enum Figure {
    Diagram(Arc<crate::mermaid::Drawn>),
    Query(Arc<crate::query_block::Results>),
}

impl Figure {
    /// It says why it can't be shown.
    fn is_error(&self) -> bool {
        match self {
            Figure::Diagram(d) => d.is_error(),
            Figure::Query(q) => q.is_error(),
        }
    }

    fn shown(self, width: f32) -> crate::embeds::Shown {
        match self {
            Figure::Diagram(d) => crate::embeds::Shown::Diagram(d, width),
            Figure::Query(q) => crate::embeds::Shown::Query(q, width),
        }
    }
}

/// What the mouse asks the app to do (each is a command).
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A click in another pane: make its tab active.
    Focus,
    Select(Selection),
    ToggleTask(usize),
    /// Follow the link at a position; `true`: in a new tab (Mod+click).
    FollowLink(Pos, bool),
    /// Open a note of the vault (an embedded search's result); `true`: in a new tab.
    OpenNote(String, bool),
    /// A command chosen in the editor's context menu, with its parameters.
    Run(&'static str, serde_json::Value),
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

/// How much of the caret's colour a block caret takes: the character under it must still read.
const BLOCK_CARET_OPACITY: f32 = 0.45;

/// The rows for the link under the caret, first in its menu (#35, M12, as Obsidian's: a long
/// touch on a link selects a word of it): its target on top; open it (in this tab, a new one,
/// beside), or create its note when it has none; Edit link selects its target to type over.
fn link_rows(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Action> {
    let at = s.tab.sel.focus;
    let link = pyrite_engine::cmd::links::link_here(s, at)?;
    let mut asked = None;
    crate::menu::title(ui, look, if link.external { "globe" } else { "wikilink" }, &link.written);
    let mut row = |ui: &mut egui::Ui, look: &mut Look, icon: &str, label: &str, action: Action| {
        if crate::menu::item(ui, look, icon, pyrite_i18n::tr(label), "", &[], true).clicked() {
            asked = Some(action);
        }
    };
    if link.exists {
        row(ui, look, "external", "Open link", Action::FollowLink(at, false));
        if !link.external {
            row(ui, look, "tab-plus", "Open in new tab", Action::FollowLink(at, true));
            row(ui, look, "split", "Open to the right", Action::Run("link.openInSplit", serde_json::json!({"at": at})));
        }
    } else {
        row(ui, look, "new", "Create this file", Action::FollowLink(at, false));
    }
    let edit = Selection {
        anchor: Pos { block: link.block, off: link.at.start },
        focus: Pos { block: link.block, off: link.at.end },
    };
    row(ui, look, "edit", "Edit link", Action::Select(edit));
    ui.separator();
    asked
}

impl Editor {
    /// The height of all the text, at the last frame.
    pub fn content_height(&self) -> f32 {
        self.content_h
    }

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
    /// `Heights` where it sits. A frame costs the same on a page and on 200,000 lines. The
    /// steps: the structure (`Editor::structure_of`), the heights (`Editor::measure`), the
    /// lines to place (`Editor::runs`), placing them (`Editor::place`), painting
    /// (`Editor::paint`, `Editor::caret`), and the mouse (`Editor::mouse`).
    pub fn show_view(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, view: View<'_>) -> Option<Action> {
        let editor_style = look.style(&[EDITOR]);
        let mode = view.mode(s);
        self.laid_out = 0;
        for c in self.cache.values_mut() {
            c.used = false;
        }
        for m in self.measured.values_mut() {
            m.used = false;
        }
        let (st, rebuilt) = self.structure_of(view.doc, mode);
        self.ways.follow(view.doc);
        let mut asked = None;
        // Each tab keeps its own scroll position; a finger scrolls it as a phone's lists.
        let area = egui::ScrollArea::vertical().stick_to_bottom(self.follows_end).auto_shrink([false, false]);
        let scroll = crate::kinetic::show_viewport_salted(ui, area, view.tab, |ui, viewport| {
            let full = ui.available_width();
            let readable = !view.preview && s.options.readable_length;
            let width = editor_style.max_width.filter(|_| readable).map_or(full, |m| m.min(full));
            let pad = if view.preview { Default::default() } else { editor_style.padding };
            let top = ui.max_rect().top();
            let numbers = (s.options.line_numbers && !view.preview && mode != Mode::Reading)
                .then(|| look.style(&[EDITOR, Node::with("span", &["line-number"])]));
            let number_font = numbers.as_ref().map(|n| look.font(n));
            let gutter = number_font.as_ref().map_or(0.0, |f| paint::gutter_width(ui, f, view.doc.blocks.len()));
            let left = ui.max_rect().left() + ((full - width) / 2.0).max(0.0) + pad.left + gutter;
            let wrap = (width - pad.left - pad.right - gutter).max(80.0);
            // Typewriter scrolling: half a view of room above and below, so the first and
            // last lines can sit in the middle too.
            let room = if self.typewriter { self.viewport_h * 0.5 } else { 0.0 };
            let mut y = top + pad.top + room;
            // The inline title takes its room above the first line; its field is placed
            // after the text's own area, so it gets the clicks.
            let title_style = look.style(&[EDITOR, Node::with("h1", &["inline-title"])]);
            let title_rect = view.title.map(|_| {
                let h = title_style.font_size * title_style.line_height.max(1.0);
                let r = Rect::from_min_size(pos2(left, y + title_style.margin.top), vec2(wrap, h));
                y = r.bottom() + title_style.margin.bottom.max(8.0);
                r
            });
            // The properties take the room they took at the last frame, and are placed
            // after the text's own area, so they get the clicks; a height that changed
            // sets the frame again.
            let block = self.properties_block(s, view, mode);
            let block_top = y;
            if block.is_some() {
                y += self.properties_height;
            }
            let room_left = ui.max_rect().left() + pad.left + gutter;
            let pane_room = (full - pad.left - pad.right - gutter).max(wrap);
            let at = Geometry { left, wrap, first_top: y, room_left, room: pane_room };
            let rule = self.measure(look, &editor_style, &st, view, mode, rebuilt, wrap);
            let runs = self.runs(&st, view, viewport, at.first_top - top);
            let (lines, rule_rect) = self.place(ui, look, s, &st, view, &at, runs, rule.as_ref());
            // The measures change the heights: the note's end moves with them.
            self.heights.add_up(st.rule_at.zip(rule.as_ref()).map(|(k, (_, room))| (k, *room)));
            let bottom = at.first_top + self.heights.total();
            self.cache.retain(|_, c| c.used);
            self.measured.retain(|_, m| m.used);
            // The backlinks at the note's foot take the room they took at the last frame.
            let footer = backlinks_at_foot(s, view);
            let footer_room = if footer.is_some() { FOOTER_GAP + self.footer_height } else { 0.0 };
            // At least the view's height: the blank room under a short note is the note's
            // too, a touch there writes at its end (as in Obsidian).
            let end = (bottom + footer_room + pad.bottom + room).max(top + viewport.height());
            let content = Rect::from_min_max(pos2(ui.max_rect().left(), top), pos2(ui.max_rect().right(), end));
            // On a touch screen, a finger dragged scrolls the note (the scroll area gets
            // the drag): it doesn't select.
            let sense =
                if self.keyboard_on_touch || self.finger_down { Sense::click() } else { Sense::click_and_drag() };
            let resp = ui.allocate_rect(content, sense);
            if let (Some(name), Some(rect)) = (view.title, title_rect) {
                self.title_field(ui, look, &title_style, rect, &view, name);
            }
            if let Some(as_yaml) = block {
                let room = Rect::from_min_size(pos2(left, block_top), vec2(wrap, f32::INFINITY));
                if let Some(action) = self.properties_in_note(ui, look, s, view, room, as_yaml) {
                    asked = Some(action);
                }
            }
            if let Some(sources) = footer {
                let room = Rect::from_min_size(pos2(left, bottom + FOOTER_GAP), vec2(wrap, f32::INFINITY));
                if let Some(action) = self.footer_in_note(ui, room, &sources) {
                    asked = Some(action);
                }
            }
            if let (Some(r), Some((rs, _))) = (rule_rect, rule.as_ref()) {
                paint_box(ui.painter(), r, rs);
            }
            self.paint_marked(ui, look, s, &lines, view, &editor_style);
            // A picture's corner, over the text's area (it gets its drag first) and over the
            // picture.
            if let Some(action) = self.picture_handles(ui, &lines, view, mode) {
                asked = Some(action);
            }
            if s.options.indent_guides && mode != Mode::Reading {
                let guide = look.style(&[EDITOR, Node::with("span", &["indent-guide"])]);
                paint::paint_indent_guides(ui, &lines, view.doc, s.options.indent_width, tint(guide.color, &guide));
            }
            if let (Some(style), Some(font)) = (&numbers, number_font) {
                paint::paint_line_numbers(ui, &lines, left, font, tint(style.color, style));
            }
            if let Some(a) = handles(ui, look, s, &st, &lines, view, mode) {
                asked = Some(a);
            }
            if mode != Mode::Reading && view.active {
                self.caret(ui, &lines, view, content, &editor_style);
            }
            self.mouse(ui, look, s, &resp, &lines, &st, view, mode, &at, &mut asked);
            let menu = egui::Popup::default_response_id(&resp);
            let tapped_text = std::mem::take(&mut self.tapped_text);
            if let Some(action) = self.touch(ui, s, &lines, view, mode, tapped_text, menu) {
                asked = Some(action);
            }
            if view.active {
                self.caret_menu(ui, look, s, &lines, view, &mut asked);
            }
            self.lines = lines;
        });
        self.structure = Some(st);
        self.viewport_h = scroll.inner_rect.height();
        self.at_top = scroll.state.offset.y <= 0.5;
        // How far the text moved up the screen: the scroll, less the view's own move (a phone's
        // bars hiding move the view, and the scroll takes it back: the text stays). A frame to
        // be drawn again counts only once, drawn.
        if !ui.ctx().will_discard() {
            let now = (view.tab, scroll.state.offset.y, scroll.inner_rect.top());
            self.scrolled = match self.last_offset {
                Some((tab, y, top)) if tab == view.tab => (now.1 - y) - (now.2 - top),
                _ => 0.0,
            };
            self.last_offset = Some(now);
        }
        self.view_rect = Some(scroll.inner_rect);
        self.content_h = scroll.content_size.y;
        if asked.is_some() {
            self.goal_x = None;
            self.ahead = None;
        }
        asked
    }

    /// Paint the placed lines ([`Editor::paint`]) with what is marked over their text: the
    /// misspelled words' wavy line, a search's matches (Vim's).
    fn paint_marked(
        &self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        lines: &[Line],
        view: View<'_>,
        editor_style: &ComputedStyle,
    ) {
        let misspelled = look.style(&[EDITOR, Node::with("span", &["misspelled"])]);
        let found = look.style(&[EDITOR, Node::with("span", &["search-match"])]);
        let marks = Marks {
            misspelled: tint(misspelled.color, &misspelled),
            found: tint(found.background, &found),
            highlighted: &|text| pyrite_engine::keymap::highlighted(s, text),
        };
        self.paint(ui, lines, view, editor_style, marks, &s.sound);
    }

    /// The properties over the note's first line, in `room`: their height, when it changed,
    /// lays out the frame again (the text below them moves).
    fn properties_in_note(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        view: View<'_>,
        room: Rect,
        as_yaml: bool,
    ) -> Option<Action> {
        let inner = ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
            crate::props::in_note(&mut self.properties, ui, look, s, view, as_yaml)
        });
        let height = inner.response.rect.height();
        if (height - self.properties_height).abs() > 0.5 {
            self.properties_height = height;
            ui.ctx().request_discard("the properties changed height");
        }
        inner.inner.map(|(id, params)| Action::Run(id, params))
    }

    /// The backlinks at the note's foot, in `room`: their height, when it changed, lays out
    /// the frame again.
    fn footer_in_note(&mut self, ui: &mut egui::Ui, room: Rect, sources: &[String]) -> Option<Action> {
        let inner = ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| footer_rows(ui, sources));
        let height = inner.response.rect.height();
        if (height - self.footer_height).abs() > 0.5 {
            self.footer_height = height;
            ui.ctx().request_discard("the backlinks at the foot changed height");
        }
        inner.inner
    }

    /// How the note shows its properties on top: `Some(true)` as YAML, `Some(false)` with
    /// their fields, `None`: not there.
    fn properties_block(&self, s: &Session, view: View<'_>, mode: Mode) -> Option<bool> {
        use pyrite_engine::options::PropertiesDisplay as D;
        if view.doc.frontmatter.is_empty() && self.properties.is_idle() {
            return None;
        }
        match (mode, s.options.properties_display) {
            (Mode::Source, _) | (_, D::Source) => Some(true),
            (_, D::Hidden) => None,
            (_, D::Visible) => Some(false),
        }
    }

    /// The note's structure, made again only when the note (or the view mode) changed, and
    /// not even then when only plain lines changed; `true`: it may have changed.
    fn structure_of(&mut self, doc: &Document, mode: Mode) -> (Structure, bool) {
        match self.structure.take() {
            Some(st) if st.current(doc, mode) => (st, false),
            Some(mut st) => {
                if !st.follow(doc, mode) {
                    st = Structure::new(doc, mode);
                }
                (st, true)
            }
            None => (Structure::new(doc, mode), true),
        }
    }

    /// Every line's height: measured, or guessed from its length until it is laid out; then
    /// the tops added up. Returns the style of the rule above the footnotes gathered at the
    /// end (Reading view) and the room it takes, when there is one.
    #[allow(clippy::too_many_arguments)]
    fn measure(
        &mut self,
        look: &mut Look,
        editor_style: &ComputedStyle,
        st: &Structure,
        view: View<'_>,
        mode: Mode,
        rebuilt: bool,
        wrap: f32,
    ) -> Option<(Arc<ComputedStyle>, f32)> {
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (mode as u8, wrap.to_bits(), look.theme.version(), look.fonts_key()).hash(&mut h);
            h.finish()
        };
        // Before any plain line was measured: the editor's font and line height, and a little
        // room.
        let row_h = if self.typical_row > 4.0 {
            self.typical_row
        } else {
            editor_style.font_size.max(4.0) * editor_style.line_height.max(1.2) + 4.0
        };
        let char_w = editor_style.font_size.max(4.0) * 0.5;
        let (doc, sel, live) = (view.doc, view.sel, view.active);
        let guess = |k: usize| {
            let Some(e) = st.entries.get(k) else { return 0.0 };
            if st.line(doc, *e, sel, live).hidden {
                return 0.0;
            }
            let chars = doc.block(e.block).map_or(0, |b| b.text.chars().count()) as f32;
            row_h * (chars * char_w / wrap).ceil().max(1.0)
        };
        self.heights.sync(rebuilt, || st.ids().collect(), key, guess);
        let rule = st.rule_at.map(|_| {
            let rs = look.style(&[EDITOR, Node::with("hr", &["footnotes"])]);
            let room = rs.margin.top
                + rs.border_width.top
                + rs.padding.top
                + rs.padding.bottom
                + rs.border_width.bottom
                + rs.margin.bottom;
            (rs, room)
        });
        self.heights.add_up(st.rule_at.zip(rule.as_ref()).map(|(k, (_, room))| (k, *room)));
        rule
    }

    /// The lines to place: those in view and a view's height around them (scrolling shows them
    /// next), and the same around the caret (the keyboard moves through them), merged into
    /// runs. `above`: from the scrolled content's top to the first line's.
    fn runs(&self, st: &Structure, view: View<'_>, viewport: Rect, above: f32) -> Vec<Range<usize>> {
        let n = st.entries.len();
        let over = viewport.height().max(200.0);
        let around = |a: f32, b: f32| self.heights.at(a)..(self.heights.at(b) + 1).min(n);
        let mut runs = vec![around(viewport.min.y - above - over, viewport.max.y - above + over)];
        if let Some(k) = st.entry_of(view.sel.focus.block).filter(|_| view.active) {
            let at = self.heights.top(k);
            runs.push(around(at - over, at + over));
        }
        runs.sort_by_key(|r| r.start);
        let mut merged: Vec<Range<usize>> = Vec::new();
        for r in runs {
            match merged.last_mut() {
                Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
                _ => merged.push(r),
            }
        }
        merged
    }

    /// Lay out and place the lines of each run, measuring them as they go; and the rule
    /// above the gathered footnotes, if a run reaches it.
    #[allow(clippy::too_many_arguments)]
    fn place(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        st: &Structure,
        view: View<'_>,
        at: &Geometry,
        runs: Vec<Range<usize>>,
        rule: Option<&(Arc<ComputedStyle>, f32)>,
    ) -> (Vec<Line>, Option<Rect>) {
        let mut lines = Vec::new();
        let mut grids: HashMap<usize, Option<Columns>> = HashMap::new();
        let mut rule_rect = None;
        for (run, range) in runs.into_iter().enumerate() {
            let mut y = at.first_top + self.heights.top(range.start);
            if st.rule_at == Some(range.start) {
                y -= rule.map_or(0.0, |(_, room)| *room);
            }
            for k in range {
                let Some(&entry) = st.entries.get(k) else { continue };
                if let Some((rs, _)) = rule.filter(|_| st.rule_at == Some(k)) {
                    y += rs.margin.top;
                    let h = rs.border_width.top + rs.padding.top + rs.padding.bottom + rs.border_width.bottom;
                    let r = Rect::from_min_size(pos2(at.left, y), vec2(at.wrap, h.max(1.0)));
                    y = r.bottom() + rs.margin.bottom;
                    rule_rect = Some(r);
                }
                let line_top = y;
                let joined = self.joins(s, st, view, &lines, run, entry);
                match self.place_line(ui, look, s, st, view, at, &mut grids, entry, joined, &mut y) {
                    Some(p) => {
                        // Plain one-row lines teach the guess for the lines not laid out yet.
                        let plain = p.kind == Kind::Line && p.embeds.is_empty();
                        if plain && p.layout.galley.rows.len() == 1 && !self.heights.known(k) {
                            let h = y - line_top;
                            self.typical_row =
                                if self.typical_row > 4.0 { self.typical_row * 0.9 + h * 0.1 } else { h };
                        }
                        self.heights.measured(k, (y - line_top).max(0.0));
                        lines.push(Line {
                            block: entry.block,
                            seq: k,
                            run,
                            layout: p.layout,
                            origin: p.origin,
                            frame: p.frame,
                            open: p.open,
                            embeds: p.embeds,
                            hide_text: p.hide_text,
                            code_label: p.code_label,
                            misspelled: p.misspelled,
                        });
                    }
                    None => self.heights.measured(k, 0.0),
                }
            }
        }
        (lines, rule_rect)
    }

    /// Strict line breaks in Reading view: where line `entry` goes on with the paragraph of
    /// the line placed just before it (Markdown joins a paragraph's lines): its first row
    /// starts after that line's text, on its last row (`lead`, in the galley), at `top` on
    /// screen; a lead too far right starts it on the next row. `None`: it starts a line.
    fn joins(
        &self,
        s: &Session,
        st: &Structure,
        view: View<'_>,
        lines: &[Line],
        run: usize,
        entry: structure::Entry,
    ) -> Option<(f32, f32)> {
        if !s.options.strict_line_breaks || view.mode(s) != Mode::Reading || entry.at_end {
            return None;
        }
        let prev = lines.last().filter(|l| l.run == run && l.block.checked_add(1) == Some(entry.block))?;
        let joinable = |i: usize| st.line(view.doc, structure::Entry { block: i, at_end: false }, view.sel, false).kind;
        if !prev.embeds.is_empty()
            || prev.hide_text
            || joinable(prev.block) != Kind::Line
            || joinable(entry.block) != Kind::Line
        {
            return None;
        }
        let (a, b) = (view.doc.block(prev.block)?, view.doc.block(entry.block)?);
        // A right-to-left line starts a row of its own: its rows go from the right.
        if prev.layout.bidi.is_some() || crate::bidi::has_rtl(&b.text) {
            return None;
        }
        if !pyrite_engine::render::joins_next(a, b) {
            return None;
        }
        let row = prev.galley().rows.last()?;
        let space = prev.layout.style.font_size.max(4.0) * 0.3;
        let lead = row.rect().max.x + space;
        // The column's width, from the line's text start; a few em must be left on the row.
        let room = prev.frame.right() - prev.origin.x;
        Some(if lead + space * 10.0 < room {
            // (Its rows' places count its half leading above; the line's own is added again.)
            (lead, prev.origin.y + row.rect().min.y - prev.layout.above)
        } else {
            (0.0, prev.origin.y + row.rect().max.y - prev.layout.above)
        })
    }

    /// One line laid out and placed at `y` (moved past it). `None`: the line doesn't show
    /// (hidden by the structure, a rendered table's delimiter row, or the theme's
    /// `display: none` away from the selection).
    #[allow(clippy::too_many_arguments)]
    fn place_line(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        st: &Structure,
        view: View<'_>,
        at: &Geometry,
        grids: &mut HashMap<usize, Option<Columns>>,
        entry: structure::Entry,
        joined: Option<(f32, f32)>,
        y: &mut f32,
    ) -> Option<Placed> {
        let (doc, sel, live) = (view.doc, view.sel, view.active);
        let mode = view.mode(s);
        let (sel_a, sel_b) = sel.ordered();
        let i = entry.block;
        let block = doc.blocks.get(i)?;
        let info = st.line(doc, entry, sel, live);
        if info.hidden {
            return None;
        }
        let wrap = at.wrap;
        let drawn = info.diagram.or(info.diagram_under).and_then(|f| st.drawn_source(f, doc)).map(|(of, src)| {
            let fs = crate::mermaid::frame_style(look, true);
            let w = wrap - fs.padding.left - fs.padding.right - fs.border_width.left - fs.border_width.right;
            let w = w.max(40.0);
            match of {
                FenceKind::Diagram => Figure::Diagram(self.diagrams.get(ui, look, &src, w)),
                FenceKind::Query => Figure::Query(self.queries.get(ui, look, s, &src, w)),
                FenceKind::Base => {
                    Figure::Query(self.queries.base(ui, look, s, crate::query_block::BaseSource::Yaml(&src), None, w))
                }
            }
        });
        // In place of the fence's code, or under it while it is edited.
        let in_place = info.diagram.is_some();
        let kind = match &drawn {
            Some(figure) if in_place => Kind::Diagram(figure.is_error()),
            _ => info.kind,
        };
        // A rendered table gets its column grid (measured over all its rows), in the pane's
        // width when it may go past the readable line (Wide tables).
        let grid_room = if s.options.wide_tables { at.room } else { wrap };
        let cols = match info.table {
            Some(t) if mode != Mode::Source && !info.active => grids
                .entry(t)
                .or_insert_with(|| st.table(t).map(|tb| self.columns(ui, look, doc, tb, mode, grid_room)))
                .as_ref(),
            _ => None,
        };
        // A table wider than the readable line takes the room it needs.
        let widened = cols.map(|c| c.total() + c.inset).filter(|need| *need > wrap + 0.5).map(|need| at.widened(need));
        let at = widened.as_ref().unwrap_or(at);
        let wrap = at.wrap;
        // A rendered table shows no delimiter row.
        if cols.is_some() && kind == Kind::Row(table::Role::Delimiter) {
            return None;
        }
        let active = info.active;
        // Live Preview shows the syntax of what the selection touches in the line.
        let in_sel = live && i >= sel_a.block && i <= sel_b.block;
        let edited = (active && kind == Kind::Line) || (in_sel && matches!(kind, Kind::Row(_)));
        let reveal = (edited && mode == Mode::LivePreview).then(|| {
            let a = if sel_a.block == i { sel_a.off } else { 0 };
            let b = if sel_b.block == i { sel_b.off } else { block.text.len() };
            (a, b)
        });
        let tex = info.math.map_or("", |m| st.tex(m));
        let lead = joined.map_or(0.0, |(lead, _)| lead);
        // A rendered table goes the way of its first header cell; in Reading view a line
        // without a strong character goes left to right, not the way of the line before
        // (Obsidian 1.15.1).
        let dir = match (info.table.and_then(|t| st.table(t)), cols) {
            (Some(t), Some(_)) => table_way(doc, t),
            _ if matches!(kind, Kind::Code { .. }) => Direction::Ltr,
            _ if mode == Mode::Reading => pyrite_engine::model::line::direction(&block.text).unwrap_or(Direction::Ltr),
            _ => self.ways.of(doc, i),
        };
        let line = Showing { block, kind, tex, mode, active, reveal, notes: st.notes.as_ref() };
        let l = self.layout(ui, look, block, &line, &Room { lead, wrap, cols, dir });
        let ls = &l.style;
        // A line the theme hides (`display: none`) still shows while it holds the caret or the
        // selection: what is being edited never disappears.
        if ls.hidden && !(active || (i >= sel_a.block && i <= sel_b.block)) {
            return None;
        }
        let (pad, border) = (ls.padding, ls.border_width);
        // A line going on with the paragraph above sits on that paragraph's last row (or the
        // row under it), without margins between them.
        match joined {
            Some((_, top)) => *y = top - border.top - pad.top,
            None => *y += ls.margin.top,
        }
        let mut origin = pos2(at.left + pad.left + border.left, *y + border.top + pad.top);
        // Embeds show under the line (Source mode shows only the text); a line of nothing but
        // embeds shows them in its place while the caret is elsewhere.
        let rendered = mode != Mode::Source && !active;
        let found = if mode == Mode::Source || matches!(kind, Kind::Row(_)) {
            Vec::new()
        } else {
            crate::embeds::of_line(&block.text, &l.links)
        };
        let hide_text =
            in_place || (rendered && !found.is_empty() && crate::embeds::only_embeds(&block.text, &l.links));
        let inner_w = (wrap - pad.left - pad.right - border.left - border.right).max(40.0);
        let mut placed = Vec::new();
        // A formula previewed under the text is part of it (see `Layout::preview`).
        let text_h = l.galley.size().y + l.preview.as_ref().map_or(0.0, |p| p.height);
        let mut ey = if hide_text { origin.y } else { origin.y + text_h + 4.0 };
        if let Some(figure) = drawn {
            let shown = figure.shown(inner_w);
            let size = shown.size();
            placed.push((Rect::from_min_size(pos2(origin.x, ey), size), shown));
            ey += size.y + 6.0;
        }
        for (_, target) in &found {
            if let Some(shown) = self.embeds.show_in(ui, look, s, target, inner_w, view.path) {
                let size = shown.size();
                placed.push((Rect::from_min_size(pos2(origin.x, ey), size), shown));
                ey += size.y + 6.0;
            }
        }
        let text_h = if hide_text && !placed.is_empty() { 0.0 } else { text_h };
        let embeds_h = if placed.is_empty() { 0.0 } else { ey - origin.y - text_h - 6.0 };
        // A rendered table row is as wide as its columns (its borders close the table there).
        let width = match l.cells.iter().map(|(x, w, _)| x + w).reduce(f32::max) {
            Some(right) => (pad.left + border.left + right + pad.right + border.right).min(wrap),
            None => wrap,
        };
        // A right-to-left table sits at the right.
        let shift = if !l.cells.is_empty() && dir == Direction::Rtl { (wrap - width).max(0.0) } else { 0.0 };
        origin.x += shift;
        let frame = Rect::from_min_size(
            pos2(at.left + shift, *y),
            vec2(width, text_h + embeds_h.max(0.0) + border.top + pad.top + pad.bottom + border.bottom),
        );
        *y = frame.bottom() + ls.margin.bottom;
        let hide_text = hide_text && !placed.is_empty();
        let code_label = info.code_label.as_deref().and_then(|name| paint::code_label(ui, look, name));
        let open = if mode == Mode::Source { Some(pyrite_engine::render::ALL) } else { reveal.map(|(a, b)| a..b) };
        let checked = mode != Mode::Reading && !view.preview;
        let misspelled = self.spelling.of(s, block, checked);
        Some(Placed { layout: l, kind, origin, frame, open, embeds: placed, hide_text, code_label, misspelled })
    }

    /// Paint the placed lines in view: each one's box, the selection under its text, the text,
    /// its checkboxes, icons and formulas, its embeds. In Focus Mode the paragraphs other than
    /// the caret's are dimmed (the theme's `--focus-dim`).
    fn paint(
        &self,
        ui: &egui::Ui,
        lines: &[Line],
        view: View<'_>,
        editor_style: &ComputedStyle,
        marks: Marks<'_>,
        sound: &pyrite_engine::sound::Sound,
    ) {
        let (doc, sel) = (view.doc, view.sel);
        let (sel_a, sel_b) = sel.ordered();
        let painter = ui.painter();
        let clip = ui.clip_rect();
        let fade = editor_style
            .var("--focus-dim")
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|f| f.is_finite())
            .unwrap_or(0.35)
            .clamp(0.05, 1.0);
        let mut faded = painter.clone();
        faded.multiply_opacity(fade);
        for line in lines.iter().filter(|l| l.frame.intersects(clip)) {
            let ls = &line.layout.style;
            let painter =
                if self.dim && (line.block < sel_a.block || line.block > sel_b.block) { &faded } else { painter };
            paint_box(painter, line.frame, ls);
            // A table row's cells: their background, and the border between each and the next
            // (the last one's is the row's own).
            let n = line.layout.cells.len();
            for (k, (x, w, cs)) in line.layout.cells.iter().enumerate() {
                let r = Rect::from_min_max(
                    pos2(line.origin.x + x, line.frame.top()),
                    pos2(line.origin.x + x + w, line.frame.bottom()),
                );
                if k + 1 < n {
                    paint_box(painter, r, cs);
                } else if cs.background.a > 0 {
                    painter.rect_filled(r, 0.0, tint(cs.background, cs));
                }
            }
            // Inline boxes (code, highlights), under the selection and the text.
            if !line.hide_text {
                for (r, st) in &line.layout.backs {
                    paint_box(painter, r.translate(line.origin.to_vec2()), st);
                }
            }
            let text = doc.block(line.block).map_or("", |b| b.text.as_str());
            // A search's matches (Vim's), under the selections.
            if !line.hide_text {
                for (from, to) in (marks.highlighted)(text) {
                    paint_selection(painter, line, text, from, to, false, marks.found);
                }
            }
            // The selections, under the text.
            for c in std::iter::once(&sel).chain(view.others).filter(|c| !c.is_collapsed()) {
                let (a, b) = c.ordered();
                if line.block >= a.block && line.block <= b.block {
                    let from = if line.block == a.block { a.off } else { 0 };
                    let to = if line.block == b.block { b.off } else { text.len() };
                    let fill = tint(line.layout.selection.background, &line.layout.selection);
                    paint_selection(painter, line, text, from, to, line.block < b.block, fill);
                }
            }
            if !line.hide_text {
                painter.galley(line.origin, Arc::clone(line.galley()), color(ls.color));
                // Under each misspelled word, but the one being written.
                let focus = sel.focus;
                let on_line = view.active && focus.block == line.block;
                let writing = |r: &Range<usize>| on_line && r.start <= focus.off && focus.off <= r.end;
                for r in line.misspelled.iter().filter(|r| !writing(r)) {
                    spelling::paint_wave(painter, line, text, r, marks.misspelled);
                }
                for b in &line.layout.boxes {
                    paint_checkbox(painter, line, b);
                }
                for b in &line.layout.bullets {
                    paint::paint_bullet(painter, line, b);
                }
                if let Some(label) = &line.code_label {
                    paint::paint_code_label(painter, line, label);
                }
                for ic in &line.layout.icons {
                    crate::icons::paint(ic.name, painter, icon_rect(line, ic), color(ic.style.color));
                }
                for m in line.layout.maths.iter().chain(line.layout.preview.as_ref().map(|p| &p.formula)) {
                    paint_math(painter, line.origin + m.origin, m);
                }
            }
            for (r, shown) in &line.embeds {
                paint_embed(painter, *r, shown, sound);
            }
        }
    }

    /// The first and last lines of the note in view, at the last frame.
    pub fn lines_in_view(&self) -> Option<(usize, usize)> {
        let view = self.view_rect?;
        let shown = || self.lines.iter().filter(|l| l.screen_rect().intersects(view)).map(|l| l.block);
        Some((shown().min()?, shown().max()?))
    }

    /// Where the rows on screen below and above `at` begin, at its column (a keymap's `gj`
    /// and `gk`): what Down and Up do, without changing the column they keep.
    pub fn rows_around(&mut self, doc: &Document, at: Pos) -> (Option<Pos>, Option<Pos>) {
        let (kept, ahead) = (self.goal_x.take(), self.ahead);
        let down = self.vertical(doc, at, true, false);
        self.goal_x = None;
        self.ahead = ahead;
        let up = self.vertical(doc, at, false, false);
        (self.goal_x, self.ahead) = (kept, ahead);
        (down, up)
    }

    /// About how many rows of the note the view shows (0 before the first frame): a keymap's
    /// `<C-d>` scrolls half of them.
    pub fn rows_in_view(&self) -> usize {
        if self.row_h < 1.0 { 0 } else { (self.viewport_h / self.row_h) as usize }
    }

    /// The caret (the active pane, outside Reading view): painted, brought into view when
    /// asked ([`Editor::reveal`]), and told to the input method (where its window goes).
    fn caret(&mut self, ui: &egui::Ui, lines: &[Line], view: View<'_>, content: Rect, editor_style: &ComputedStyle) {
        let focus = view.sel.focus;
        let Some(line) = lines.iter().find(|l| l.block == focus.block) else { return };
        let caret_width = editor_style.var_length("--caret-width").unwrap_or(2.0).clamp(1.0, 8.0);
        let text = view.doc.block(line.block).map_or("", |b| b.text.as_str());
        // The soft keyboard decides its capitals from the words before the caret (Android keeps
        // no text of its own until the caret is touched).
        crate::set_caret_context(ui.ctx(), crate::text_before_caret(text, focus.off));
        let r = line.caret_rect_ahead(text, focus.off, self.ahead == Some(focus));
        self.row_h = r.height();
        let ls = &line.layout.style;
        if self.block_caret && view.sel.is_collapsed() {
            // Over the character, which shows through: as wide as it is (half the row's height
            // on an empty line or where it wraps to the next row).
            let next = text.get(focus.off..).and_then(|t| t.chars().next()).map(|c| focus.off + c.len_utf8());
            let right = next.map(|n| line.caret_rect(text, n)).filter(|n| (n.top() - r.top()).abs() < 1.0);
            let width = right.map_or(r.height() * 0.5, |n| (n.left() - r.left()).max(1.0));
            let block = Rect::from_min_size(r.left_top(), egui::vec2(width, r.height()));
            ui.painter().rect_filled(block, 0.0, tint(ls.caret(), ls).gamma_multiply(BLOCK_CARET_OPACITY));
        } else {
            ui.painter().line_segment([r.left_top(), r.left_bottom()], Stroke::new(caret_width, tint(ls.caret(), ls)));
        }
        // The other cursors: those whose lines are in view.
        for c in view.others {
            if let Some(line) = lines.iter().find(|l| l.block == c.focus.block) {
                let text = view.doc.block(line.block).map_or("", |b| b.text.as_str());
                let r = line.caret_rect(text, c.focus.off);
                let ls = &line.layout.style;
                ui.painter()
                    .line_segment([r.left_top(), r.left_bottom()], Stroke::new(caret_width, tint(ls.caret(), ls)));
            }
        }
        if self.reveal {
            let align = if self.typewriter { Some(egui::Align::Center) } else { None };
            ui.scroll_to_rect(r.expand(24.0), align);
            self.reveal = false;
        }
        if self.keyboard_on_touch && !self.touched || self.keyboard_taken {
            return;
        }
        // Asked off and on again: the system shows its keyboard, which Back may have hidden
        // (not when it shows: it would hide and show, the window jumping).
        let again = std::mem::take(&mut self.touched_now) && self.keyboard_on_touch && !self.keyboard_shown;
        ui.ctx().output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Normal,
                rect: content,
                cursor_rect: r,
                should_interrupt_composition: again,
            });
        });
    }

    /// The mouse: the pointer's shape over what it points at; in another pane, a click asks to
    /// focus it; in the active one, a click on a box toggles it, on a link follows it, on a
    /// footnote jumps; otherwise a press places the caret (Shift extends), a drag selects,
    /// and a right click outside the selection moves the caret before the menu opens.
    #[allow(clippy::too_many_arguments)]
    fn mouse(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        resp: &egui::Response,
        lines: &[Line],
        st: &Structure,
        view: View<'_>,
        mode: Mode,
        at: &Geometry,
        asked: &mut Option<Action>,
    ) {
        let under = Under { lines, st, view, mode, mods: ui.input(|i| i.modifiers) };
        if let Some(p) = resp.hover_pos() {
            under.hover(ui, s, p);
        }
        // The middle button opens a link, or a note listed, in a new tab, as in a web browser
        // (the owner's request, 2026-12-21), in any view and any pane.
        if (view.active || view.links) && resp.middle_clicked() {
            let at = ui.input(|i| i.pointer.interact_pos());
            match at.and_then(|p| under.target(p, true)) {
                Some(Target::Link(at)) => *asked = Some(Action::FollowLink(at, true)),
                Some(Target::Note(path)) => *asked = Some(Action::OpenNote(path, true)),
                _ => {}
            }
            return;
        }
        // Another pane: a click makes it the active one (a page preview opens its note).
        if view.preview && resp.middle_clicked() {
            *asked = Some(Action::Focus);
            return;
        }
        if !view.active {
            let link = resp.interact_pointer_pos().filter(|_| view.links && resp.clicked()).and_then(|p| {
                match under.target(p, under.mods.command) {
                    Some(Target::Link(at)) => Some(Action::FollowLink(at, under.mods.command)),
                    Some(Target::Fold(block)) => {
                        Some(Action::Run("format.toggleCalloutFold", serde_json::json!({"block": block})))
                    }
                    _ => None,
                }
            });
            if link.is_some() {
                *asked = link;
            } else if resp.clicked() || resp.drag_started() {
                *asked = Some(Action::Focus);
            }
            return;
        }
        // What a line shows that acts when tapped (a box, a fold, a link, a footnote's mark, a
        // listed note, a sound's bar, a picture) is touched to act, not to write: the phone's
        // keyboard doesn't come for it (owner's request, 2026-12-17), nor the caret's handle;
        // up already, it stays.
        let tapped = resp.interact_pointer_pos().filter(|_| resp.clicked());
        // Shift and Alt are for the text: a selection made longer, another cursor, over a link too.
        let writes = under.mods.shift || under.mods.alt;
        let target = tapped
            .and_then(|p| under.target(p, under.mods.command))
            .filter(|t| !(writes && matches!(t, Target::Link(_))));
        if tapped.is_some() && target.is_none() {
            self.touched = true;
            self.touched_now = true;
            self.tapped_text = true;
        }
        if self.drag_text(ui, resp, lines, view, under.mods.command, asked) {
            return;
        }
        if let Some(p) = resp.interact_pointer_pos()
            && let Some(pos) = hit_lines(lines, view.doc, p)
        {
            *asked = match target {
                Some(target) => self.pressed_on(ui, s, &under, at, target),
                None => under.pressed_text(resp, pos),
            };
        }
        self.context(ui, look, s, resp, &under, asked);
    }

    /// A click on what a line shows (a box, a fold, a footnote's mark, a link, a sound's bar, a
    /// picture): what it asks. A footnote's mark scrolls to its note here.
    fn pressed_on(
        &mut self,
        ui: &egui::Ui,
        s: &Session,
        under: &Under<'_>,
        at: &Geometry,
        target: Target,
    ) -> Option<Action> {
        let command = under.mods.command;
        match target {
            Target::Box(block) => Some(Action::ToggleTask(block)),
            Target::Fold(block) => Some(Action::Run("format.toggleCalloutFold", serde_json::json!({"block": block}))),
            Target::Jump(to) => {
                // The line jumped to may be out of view, not laid out: its place is known.
                let r = match under.lines.iter().find(|l| l.block == to) {
                    Some(l) => Some(l.frame),
                    None => under.st.entry_of(to).map(|k| {
                        let y = at.first_top + self.heights.top(k);
                        let h = self.heights.h.get(k).copied().unwrap_or(20.0);
                        Rect::from_min_size(pos2(at.left, y), vec2(at.wrap, h))
                    }),
                };
                if let Some(r) = r {
                    ui.scroll_to_rect(r.expand(24.0), Some(egui::Align::Center));
                }
                self.jumped = Some(Jump { to });
                None
            }
            Target::Link(pos) => Some(Action::FollowLink(pos, command)),
            Target::Note(path) => Some(Action::OpenNote(path, command)),
            Target::Sound(bar, r, p) => {
                let name = crate::sound::relative(s, &bar.file);
                let command = crate::sound::command(&bar.file);
                let params = if command == "embed.video" {
                    crate::sound::click_video(&bar, r, &s.sound, p, &name)
                } else {
                    bar.click(r, &s.sound, p, &name)
                };
                params.map(|params| Action::Run(command, params))
            }
            Target::Picture(line, nth) => {
                Some(Action::Run("embed.lightbox", serde_json::json!({"line": line, "nth": nth})))
            }
        }
    }

    /// The right click, a long touch and the menu they open: a long touch (a phone's right
    /// click) selects the word under it; a right click outside the selection moves the caret
    /// there first (inside, the selection stays for the menu to act on).
    fn context(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        resp: &egui::Response,
        under: &Under<'_>,
        asked: &mut Option<Action>,
    ) {
        let (lines, doc, sel) = (under.lines, under.view.doc, under.view.sel);
        if resp.long_touched()
            && let Some(p) = resp.interact_pointer_pos().or_else(|| resp.hover_pos())
            && let Some(pos) = hit_lines(lines, doc, p)
        {
            let word = pyrite_engine::cmd::cursors::word_at(doc, pos).unwrap_or(Selection::caret(pos));
            *asked = Some(Action::Select(word));
        }
        // egui counts a long touch as a right click too: it selected the word above.
        if resp.secondary_clicked()
            && !resp.long_touched()
            && let Some(p) = resp.interact_pointer_pos()
            && let Some(pos) = hit_lines(lines, doc, p)
        {
            self.spelling.right_click(ui.ctx(), s, lines, doc, pos);
            let (a, b) = sel.ordered();
            if sel.is_collapsed() || pos < a || pos > b {
                *asked = Some(Action::Select(Selection::caret(pos)));
            }
        }
        // On a touch screen, a long touch elsewhere than on a link shows the text bar over the
        // word it selected, not the menu (its ⋮ opens it), as Android's.
        let bar_instead = self.keyboard_on_touch
            && resp.long_touched()
            && !resp
                .interact_pointer_pos()
                .or_else(|| resp.hover_pos())
                .is_some_and(|p| matches!(under.target(p, false), Some(Target::Link(..))));
        let open = if resp.secondary_clicked() && !bar_instead {
            Some(egui::SetOpenCommand::Bool(true))
        } else if resp.clicked() {
            Some(egui::SetOpenCommand::Bool(false))
        } else {
            None
        };
        crate::menu::show(egui::Popup::menu(resp).open_memory(open).at_pointer_fixed(), |ui| {
            if let Some(action) = link_rows(ui, look, s) {
                *asked = Some(action);
                ui.close();
            }
            if let Some(action) = self.spelling.menu_rows(ui, look, s) {
                *asked = Some(action);
                ui.close();
            }
            if let Some((id, params)) = crate::menu::editor(ui, look, s) {
                *asked = Some(Action::Run(id, params));
            }
        });
    }

    /// The context menu opened from the keyboard (`editor.contextMenu`): the right click's menu,
    /// under the caret; a choice, Escape or a click elsewhere closes it.
    fn caret_menu(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        lines: &[Line],
        view: View<'_>,
        asked: &mut Option<Action>,
    ) {
        if std::mem::take(&mut self.caret_menu.open) {
            let focus = view.sel.focus;
            self.caret_menu.at = lines.iter().find(|l| l.block == focus.block).map(|line| {
                let text = view.doc.block(line.block).map_or("", |b| b.text.as_str());
                line.caret_rect(text, focus.off).left_bottom()
            });
        }
        let Some(p) = self.caret_menu.at else { return };
        let ctx = ui.ctx().clone();
        // A menu of egui's, as the right click's, so that its submenus are a menu's (in a plain
        // area, the pointer going to a submenu's row closed it).
        let id = ui.id().with("caret-menu");
        let popup = egui::Popup::new(id, ctx.clone(), egui::PopupAnchor::Position(p), ui.layer_id())
            .kind(egui::PopupKind::Menu)
            .open(true)
            .close_behavior(egui::PopupCloseBehavior::IgnoreClicks);
        let Some(shown) = popup.show(|ui| {
            let link = link_rows(ui, look, s);
            let row = crate::menu::editor(ui, look, s);
            link.or(row.map(|(id, params)| Action::Run(id, params)))
        }) else {
            return;
        };
        if let Some(action) = shown.inner {
            *asked = Some(action);
            self.caret_menu.at = None;
            return;
        }
        // A click let go elsewhere (a submenu's row answers above, on that same frame).
        let elsewhere = ctx.input(|i| {
            i.pointer.any_released() && i.pointer.interact_pos().is_some_and(|q| !shown.response.rect.contains(q))
        });
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if elsewhere || escape {
            self.caret_menu.at = None;
        }
    }

    /// Dragging the selection: a press inside it starts it, the place it would land shows as
    /// a caret, letting go moves the text there (with Mod: copies it). Whether a drag of the
    /// text is going on, so that the mouse doesn't select.
    fn drag_text(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        lines: &[Line],
        view: View<'_>,
        copy: bool,
        asked: &mut Option<Action>,
    ) -> bool {
        let (doc, sel) = (view.doc, view.sel);
        if resp.drag_started() && !sel.is_collapsed() && view.others.is_empty() {
            let origin = ui.input(|i| i.pointer.press_origin());
            let (a, b) = sel.ordered();
            self.dragging_text = origin.and_then(|p| hit_lines(lines, doc, p)).is_some_and(|p| a <= p && p < b);
        }
        if !self.dragging_text {
            return false;
        }
        let over = resp.interact_pointer_pos().and_then(|p| hit_lines(lines, doc, p));
        if resp.drag_stopped() {
            self.dragging_text = false;
            if let Some(to) = over {
                *asked = Some(Action::Run("edit.moveSelection", serde_json::json!({"to": to, "copy": copy})));
            }
            return true;
        }
        ui.ctx().set_cursor_icon(if copy { egui::CursorIcon::Copy } else { egui::CursorIcon::Grabbing });
        if let Some(to) = over
            && let Some(line) = lines.iter().find(|l| l.block == to.block)
        {
            let text = doc.block(to.block).map_or("", |b| b.text.as_str());
            let r = line.caret_rect(text, to.off);
            let ls = &line.layout.style;
            ui.painter().line_segment([r.left_top(), r.left_bottom()], Stroke::new(2.0, tint(ls.caret(), ls)));
        }
        true
    }

    /// The note's title on top, editable: Enter or leaving the field renames the note (Escape
    /// gives up); while it isn't being edited it follows the file's name.
    fn title_field(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        style: &pyrite_engine::style::ComputedStyle,
        rect: Rect,
        view: &View,
        name: &str,
    ) {
        // A field per note: another note shown in the tab gets a field of its own, and the one
        // left loses the keyboard with what was typed in it.
        let id = ui.id().with(("inline-title", view.tab, view.path));
        let editing = ui.memory(|m| m.has_focus(id));
        if !editing || self.title.0 != Some(id) {
            self.title = (Some(id), name.to_string());
        }
        if std::mem::take(&mut self.edit_title) {
            use egui::text::{CCursor, CCursorRange};
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let all = CCursorRange::two(CCursor::new(0), CCursor::new(self.title.1.chars().count()));
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
        }
        let edit = egui::TextEdit::singleline(&mut self.title.1)
            .id(id)
            .font(look.font(style))
            .text_color(crate::look::color(style.color))
            .frame(egui::Frame::NONE)
            .desired_width(rect.width())
            .margin(egui::Margin::ZERO);
        let resp = ui.put(rect, edit);
        self.title_rect = Some(rect);
        // Owner's bug « File name »: a character a name can't hold never enters the field (it used
        // to, and the rename then failed and the title went back to the old name).
        // Only what is typed: a name that already holds one (made elsewhere) shows as it is.
        if resp.changed()
            && let Some(c) = pyrite_engine::model::forbidden_name_char(&self.title.1)
        {
            self.title.1.retain(|c| !pyrite_engine::model::FORBIDDEN_NAME_CHARS.contains(&c) && !c.is_control());
            self.title_notice = Some(pyrite_i18n::fill(
                pyrite_i18n::tr("A name can't contain {c} (nor / \\ : * ? \" < > |)."),
                &[("c", &c)],
            ));
        }
        if let Some(notice) = self.title_notice.as_ref().filter(|_| resp.has_focus()) {
            egui::Area::new(id.with("notice")).order(egui::Order::Tooltip).fixed_pos(rect.left_bottom()).show(
                ui.ctx(),
                |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| ui.colored_label(ui.visuals().error_fg_color, notice));
                },
            );
        }
        // What is typed is kept until the field lets the keyboard go, whatever takes it (a
        // click in the note or the explorer, Enter, another note shown): the field, drawn again,
        // shows the note's name then (owner's bugs, 2026-12-07: the name typed was lost).
        if resp.has_focus() || resp.lost_focus() {
            self.title_typed = Some(TypedTitle {
                id,
                path: view.path.map(std::path::Path::to_path_buf),
                name: name.to_string(),
                typed: self.title.1.clone(),
            });
        }
        if resp.lost_focus() {
            self.title_notice = None;
            self.title = (Some(id), name.to_string());
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.title_typed = None;
            }
        }
    }

    /// The name typed in a note's title, once its field has let the keyboard go (`leave`: let
    /// it go now, a shortcut being run from it): the note's file and its new name, if it
    /// changed. The note may no longer be the one shown (another note was opened).
    pub fn title_left(&mut self, ctx: &egui::Context, leave: bool) -> Option<(std::path::PathBuf, String)> {
        let id = self.title_typed.as_ref()?.id;
        if ctx.memory(|m| m.has_focus(id)) {
            if !leave {
                return None;
            }
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        let t = self.title_typed.take()?;
        self.title_notice = None;
        self.title.1.clone_from(&t.name);
        let new = t.typed.trim();
        (!new.is_empty() && new != t.name).then(|| t.path.map(|p| (p, new.to_string()))).flatten()
    }

    /// The position one visual row up or down from `from` (or a page, `page: true`), keeping
    /// the caret's x. `None` when the layout doesn't know the position yet.
    pub fn vertical(&mut self, doc: &Document, from: Pos, down: bool, page: bool) -> Option<Pos> {
        let li = self.lines.iter().position(|l| l.block == from.block)?;
        let line = self.lines.get(li)?;
        let text = doc.block(from.block).map_or("", |b| b.text.as_str());
        let caret = line.caret_rect_ahead(text, from.off, self.ahead == Some(from));
        let x = *self.goal_x.get_or_insert(caret.left());
        let step = if page { (self.viewport_h - 40.0).max(40.0) } else { caret.height().max(1.0) * 0.5 + 2.0 };
        // A point just past the caret's row, then the row there.
        let mut y = if down {
            caret.bottom() + if page { step } else { 2.0 }
        } else {
            caret.top() - if page { step } else { 2.0 }
        };
        if !page {
            // Within this galley, find the next row's middle (a table row's cells have their
            // rows side by side: the nearest one).
            let row_y = |l: &Line, r: &egui::epaint::text::PlacedRow| l.origin.y + r.pos.y + r.row.size.y / 2.0;
            let rows = line.galley().rows.iter().map(|r| row_y(line, r));
            let next = if down {
                rows.filter(|ry| *ry > caret.bottom()).reduce(f32::min)
            } else {
                rows.filter(|ry| *ry < caret.top()).reduce(f32::max)
            };
            y = match next {
                Some(ry) => ry,
                None => {
                    // The next line placed, if it follows this one (lines are placed in runs).
                    let other = if down {
                        self.lines.get(li.saturating_add(1))
                    } else {
                        li.checked_sub(1).and_then(|j| self.lines.get(j))
                    }
                    .filter(|o| o.run == line.run);
                    let Some(o) = other else {
                        return Some(if down { doc.end() } else { doc.start() });
                    };
                    let r = if down { o.galley().rows.first() } else { o.galley().rows.last() };
                    r.map_or(o.rect().center().y, |r| row_y(o, r))
                }
            };
        }
        // Past the first or the last line of the note (the lines placed may be only some).
        let first = self.lines.first()?;
        let last = self.lines.last()?;
        let shown = self.structure.as_ref().map_or(0, |st| st.entries.len());
        let ends = (0..first.seq).all(|k| self.heights.h.get(k).is_some_and(|h| *h == 0.0));
        if y < first.rect().top() && ends {
            return Some(doc.start());
        }
        let ends = (last.seq + 1..shown).all(|k| self.heights.h.get(k).is_some_and(|h| *h == 0.0));
        if y > last.rect().bottom() && ends {
            return Some(doc.end());
        }
        let to = hit_lines(&self.lines, doc, pos2(x, y))?;
        self.ahead = self.shows_ahead(doc, to, y).then_some(to);
        Some(to)
    }

    /// Whether `to`, where a move to the row at `y` went, is the start of that row, and the end
    /// of the row before in the text (where a line wraps): the caret shows on the row at `y`.
    fn shows_ahead(&self, doc: &Document, to: Pos, y: f32) -> bool {
        let Some(line) = self.lines.iter().find(|l| l.block == to.block) else { return false };
        let text = doc.block(to.block).map_or("", |b| b.text.as_str());
        let (ahead, behind) = (line.caret_rect_ahead(text, to.off, true), line.caret_rect(text, to.off));
        ahead.top() != behind.top() && ahead.y_range().contains(y)
    }

    /// The row on screen the caret at `at` is on, as where it starts and ends in its line
    /// (bytes): Home and End go to its ends (`caret.lineStart`, `caret.lineEnd`). The first
    /// row starts at the line's start and the last ends at its end, whatever marks the view
    /// hides there. `None` if the line isn't laid out.
    pub fn caret_row(&self, doc: &Document, at: Pos) -> Option<std::ops::Range<usize>> {
        let line = self.lines.iter().find(|l| l.block == at.block)?;
        let text = doc.block(at.block)?.text.as_str();
        let galley = line.galley();
        let (start, row) = crate::rows::caret_row(galley, line.cursor_of(text, at.off))?;
        let first = std::ptr::eq(row, galley.rows.first()?);
        let last = std::ptr::eq(row, galley.rows.last()?);
        let from = if first { 0 } else { line.offset_of(text, start) };
        let to = if last { text.len() } else { line.offset_of(text, start.saturating_add(row.row.glyphs.len())) };
        Some(from..to)
    }
}

/// The way a rendered table goes: its first header cell's (its first strong character's; a
/// cell without one left to right), as in Obsidian 1.15.1. Its cells each go their own way.
fn table_way(doc: &Document, t: &table::Table) -> Direction {
    let Some(head) = doc.block(t.blocks.start) else { return Direction::Ltr };
    let first = table::cells(&head.text).into_iter().next().and_then(|r| head.text.get(r));
    first.and_then(pyrite_engine::model::line::direction).unwrap_or(Direction::Ltr)
}

/// The handles beside the active note's lines: the fold arrows in the margin, a table's `+`
/// under it and at its right (Live Preview, the pointer over it). What a click on one asks.
fn handles(
    ui: &mut egui::Ui,
    look: &mut Look,
    s: &Session,
    st: &Structure,
    lines: &[Line],
    view: View<'_>,
    mode: Mode,
) -> Option<Action> {
    if !view.active {
        return None;
    }
    let fold = if view.preview { None } else { fold_arrows(ui, look, s, lines, view) };
    let table = if mode == Mode::LivePreview { table_handles(ui, look, st, lines, view) } else { None };
    table.or(fold)
}

/// What is marked over a note's text, besides the selection: the wavy line's colour under a
/// misspelled word; a search's matches, their background and where they are in a block's text.
struct Marks<'a> {
    misspelled: egui::Color32,
    found: egui::Color32,
    highlighted: &'a dyn Fn(&str) -> Vec<(usize, usize)>,
}

/// The fold arrows in the margin, as Obsidian has them: beside a heading or a list item that
/// folds (Settings › Editor › Fold headings, Fold indent), while the pointer is over its line,
/// and always beside one that is folded; a click folds or unfolds it (`format.toggleFold`).
/// Just before the text (a list item's: before its bullet), on its first row; a right-to-left
/// line's after it.
fn fold_arrows(ui: &mut egui::Ui, look: &mut Look, s: &Session, lines: &[Line], view: View<'_>) -> Option<Action> {
    /// Between the arrow and the text or bullet it stands before, in points.
    const GAP: f32 = 4.0;
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let (clip, room) = (ui.clip_rect(), ui.max_rect());
    let mut asked = None;
    for line in lines.iter().filter(|l| !l.hide_text && l.frame.intersects(clip)) {
        let Some(block) = view.doc.block(line.block) else { continue };
        let over = pointer.is_some_and(|p| line.frame.y_range().contains(p.y) && room.x_range().contains(p.x));
        if !(block.folded || over) || !pyrite_engine::cmd::format::folds(view.doc, &s.options, line.block) {
            continue;
        }
        let Some(row) = line.galley().rows.first().map(|r| r.rect().translate(line.origin.to_vec2())) else {
            continue;
        };
        let size = (row.height() * 0.75).clamp(10.0, 18.0);
        let rtl = view.doc.direction(line.block) == Direction::Rtl;
        // Where the line's text begins: its bullet, else its first character that isn't blank.
        let text_edge = match line.layout.bullets.first() {
            Some(b) => {
                let half = (b.style.font_size * 0.85).max(8.0) / 2.0;
                let c = paint::bullet_center(line, b).x;
                if rtl { c + half } else { c - half }
            }
            None => {
                let g = line.galley();
                let blank = g.job.text.chars().take_while(|c| c.is_whitespace()).count();
                let at = g.pos_from_cursor(CCursor::new(blank)).translate(line.origin.to_vec2());
                if rtl { at.right() } else { at.left() }
            }
        };
        let x = if rtl { text_edge + GAP + size / 2.0 } else { text_edge - GAP - size / 2.0 };
        let r = Rect::from_center_size(pos2(x, row.center().y), vec2(size, size));
        let resp = ui.interact(r, ui.id().with(("fold-arrow", line.block)), Sense::click());
        let label = pyrite_i18n::tr("Toggle Fold");
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        let classes: &[&str] = if block.folded { &["fold", "is-active"] } else { &["fold"] };
        let style = look.style_of(resp.id, &[EDITOR, Node::with("button", classes).state(button_state(&resp, true))]);
        let icon = match (block.folded, rtl) {
            (false, _) => "chevron-down",
            (true, false) => "chevron-right",
            (true, true) => "chevron-left",
        };
        crate::icons::paint_styled(icon, ui.painter(), r, &style);
        if resp.on_hover_text(label).clicked() {
            asked = Some(Action::Run("format.toggleFold", serde_json::json!({"block": line.block})));
        }
    }
    asked
}

/// The `+` of each rendered table in view (owner's request, 2026-11-03): under its last row it
/// adds a row, at its right a column (`table.addRow`, `table.addColumn`). They show while the
/// pointer is over the table or them; their look is `editor button.table-add`.
fn table_handles(ui: &mut egui::Ui, look: &mut Look, st: &Structure, lines: &[Line], view: View<'_>) -> Option<Action> {
    // Each table's box on screen, with one of its lines.
    let mut boxes: Vec<(usize, Rect, usize)> = Vec::new();
    for line in lines {
        let Some(&e) = st.entries.get(line.seq) else { continue };
        let info = st.line(view.doc, e, view.sel, view.active);
        let Some(t) = info.table.filter(|_| !info.active) else { continue };
        match boxes.iter_mut().find(|b| b.0 == t) {
            Some(b) => b.1 = b.1.union(line.frame),
            None => boxes.push((t, line.frame, line.block)),
        }
    }
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mut asked = None;
    for (t, rect, block) in boxes {
        let side = 16.0;
        // A right-to-left table's columns go on at its left.
        let x = match st.table(t).map(|tb| table_way(view.doc, tb)) {
            Some(Direction::Rtl) => rect.left() - 4.0 - side,
            _ => rect.right() + 4.0,
        };
        let right = Rect::from_min_max(pos2(x, rect.top()), pos2(x + side, rect.bottom()));
        let under =
            Rect::from_min_max(pos2(rect.left(), rect.bottom() + 2.0), pos2(rect.right(), rect.bottom() + 2.0 + side));
        let near = rect.union(right).union(under).expand(4.0);
        if !pointer.is_some_and(|p| near.contains(p)) {
            continue;
        }
        for (r, id, label) in [(under, "table.addRow", "Add row"), (right, "table.addColumn", "Add column")] {
            let resp = ui.interact(r, ui.id().with(("table-add", t, id)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
            let state = button_state(&resp, true);
            let style = look.style_of(resp.id, &[EDITOR, Node::with("button", &["table-add"]).state(state)]);
            paint_box(ui.painter(), r, &style);
            let icon = Rect::from_center_size(r.center(), vec2(side - 4.0, side - 4.0));
            crate::icons::paint_styled("plus", ui.painter(), icon, &style);
            if resp.on_hover_text(pyrite_i18n::tr(label)).clicked() {
                asked = Some(Action::Run(id, serde_json::json!({"block": block})));
            }
        }
    }
    asked
}

/// Room between a note's last line and the backlinks at its foot.
const FOOTER_GAP: f32 = 32.0;

/// The notes linking to the one shown, by their paths in the vault, when they show at its foot
/// (`link.setBacklinksInDocument`; never in a page preview).
fn backlinks_at_foot(s: &Session, view: View<'_>) -> Option<Vec<String>> {
    if view.preview || !s.options.backlinks_in_document {
        return None;
    }
    let note = pyrite_engine::vault::note_path(s, view.path?)?;
    Some(s.graph.backlinks(&note).iter().map(|p| p.as_str().to_string()).collect())
}

/// The backlinks at a note's foot: a heading, then each note linking to it (a click opens it,
/// Mod+click in a new tab).
fn footer_rows(ui: &mut egui::Ui, sources: &[String]) -> Option<Action> {
    let mut asked = None;
    ui.separator();
    ui.horizontal(|ui| {
        ui.strong(pyrite_i18n::tr("Linked mentions"));
        ui.weak(sources.len().to_string());
    });
    if sources.is_empty() {
        ui.weak(pyrite_i18n::tr("No backlinks found"));
    }
    for path in sources {
        let name = path.strip_suffix(".md").unwrap_or(path);
        let name = name.rsplit('/').next().unwrap_or(name);
        let r = ui.link(name).on_hover_text(path.as_str());
        if let Some(new_tab) = crate::shell::opens(&r) {
            asked = Some(Action::OpenNote(path.clone(), new_tab));
        }
    }
    asked
}
