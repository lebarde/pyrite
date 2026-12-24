//! The pointer over the note: its shape, what a click acts on (a box, a fold, a link…), the
//! caret placed and the text selected or dragged, and the menus a right click, a long touch or
//! the keyboard opens.

use egui::{Pos2, Rect, Stroke, pos2, vec2};
use pyrite_engine::model::Pos;
use pyrite_engine::render::Mode;
use pyrite_engine::{Selection, Session};

use super::hit::{Target, hit_lines, target_at};
use super::layout::Line;
use super::place::{Geometry, Note};
use super::{Action, Editor, View};
use crate::look::{Look, tint};

/// Where the view goes on a click: a footnote's reference and its gathered definition lead
/// to each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Jump {
    pub(super) to: usize,
}

/// What a pointer's gesture over the note is read against: the note, its lines laid out and
/// the keys held.
struct Under<'a> {
    note: &'a Note<'a>,
    lines: &'a [Line],
    mods: egui::Modifiers,
}

impl Under<'_> {
    /// What is under `p` (a link is followed with `follow`, Mod held).
    fn target(&self, p: Pos2, follow: bool) -> Option<Target> {
        target_at(self.lines, self.note.view.doc, p, follow, self.note.mode, self.note.st.notes.as_ref())
    }

    /// The pointer over the note: a link's preview while writing (on demand), and the cursor
    /// a hand over what a click acts on.
    fn hover(&self, ui: &egui::Ui, p: Pos2) {
        let Note { s, view, mode, .. } = *self.note;
        let target = self.target(p, self.mods.command);
        if let Some(Target::Link(at)) = &target
            && !view.preview
            && let Some(block) = view.doc.block(at.block)
            && let Some((link, false)) = pyrite_engine::cmd::links::link_in(s, block, at.off, view.path)
        {
            let around = Rect::from_center_size(p, vec2(16.0, 16.0));
            let place = if mode == Mode::Reading { "reading" } else { "editor" };
            crate::preview::hovering(ui.ctx(), link, around, place);
        }
        ui.ctx().set_cursor_icon(match target {
            Some(
                Target::Box(_)
                | Target::Link(..)
                | Target::Fold(_)
                | Target::Jump(_)
                | Target::Note(_)
                | Target::Widget(_)
                | Target::Sound(..)
                | Target::Picture(..),
            ) => egui::CursorIcon::PointingHand,
            _ => egui::CursorIcon::Text,
        });
    }

    /// A press on the text, not on anything it shows: Alt+click adds a cursor; a press places
    /// the caret (Shift extends); a drag selects.
    fn pressed_text(&self, resp: &egui::Response, pos: Pos) -> Option<Action> {
        let sel = self.note.view.sel;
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
    /// The mouse: the pointer's shape over what it points at; in another pane, a click asks to
    /// focus it; in the active one, a click on a box toggles it, on a link follows it, on a
    /// footnote jumps; otherwise a press places the caret (Shift extends), a drag selects,
    /// and a right click outside the selection moves the caret before the menu opens.
    pub(super) fn mouse(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        note: &Note<'_>,
        resp: &egui::Response,
        lines: &[Line],
        at: &Geometry,
        asked: &mut Option<Action>,
    ) {
        let Note { s, view, .. } = *note;
        let under = Under { note, lines, mods: ui.input(|i| i.modifiers) };
        if let Some(p) = resp.hover_pos() {
            under.hover(ui, p);
        }
        // The middle button opens a link, or a note listed, in a new tab, as in a web browser
        // (the owner's request, 2026-12-21), in any view and any pane.
        if (view.active || view.links) && resp.middle_clicked() {
            let at = ui.input(|i| i.pointer.interact_pos());
            match at.and_then(|p| under.target(p, true)) {
                Some(Target::Link(at)) => *asked = Some(Action::FollowLink(at, true)),
                Some(Target::Note(path)) => *asked = Some(Action::OpenNote(path, true)),
                Some(Target::Widget(act)) => *asked = Some(Action::Widget(act, true)),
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
                    None => under.note.st.entry_of(to).map(|k| {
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
            Target::Widget(act) => Some(Action::Widget(act, command)),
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
        let (lines, doc, sel) = (under.lines, under.note.view.doc, under.note.view.sel);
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
    pub(super) fn caret_menu(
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
}
