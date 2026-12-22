//! What stands around a note's text: its title and its properties on top, the notes linking to
//! it at its foot. Each keeps the room it took at the last frame; a height that changed lays
//! the frame out again.

use egui::{Rect, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::render::Mode;
use pyrite_engine::style::ComputedStyle;

use super::place::Note;
use super::{Action, Editor, Foot, Page, View};
use crate::look::Look;

/// A name typed in a note's title: its field, the note's file and name, the text typed.
#[derive(Clone, Debug)]
pub(super) struct TypedTitle {
    id: egui::Id,
    path: Option<std::path::PathBuf>,
    name: String,
    typed: String,
}

/// Room between a note's last line and the backlinks at its foot.
pub(super) const FOOTER_GAP: f32 = 32.0;

/// The notes linking to the one shown, by their paths in the vault, when they show at its foot
/// (`link.setBacklinksInDocument`; never in a page preview).
pub(super) fn backlinks_at_foot(s: &Session, view: View<'_>) -> Option<Vec<String>> {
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

impl Editor {
    /// What stands around the text, over its own area so that it gets the clicks; what a click
    /// there asks for.
    pub(super) fn around(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        note: &Note<'_>,
        page: &Page,
        foot: &Foot,
    ) -> Option<Action> {
        let Note { s, view, .. } = *note;
        let column = |top: f32| Rect::from_min_size(pos2(page.at.left, top), vec2(page.at.wrap, f32::INFINITY));
        if let (Some(name), Some((rect, style))) = (view.title, &page.title) {
            self.title_field(ui, look, style, *rect, &view, name);
        }
        let mut asked = None;
        if let Some((top, as_yaml)) = page.properties {
            asked = self.properties_in_note(ui, look, s, view, column(top), as_yaml);
        }
        if let Some(sources) = &foot.backlinks {
            asked = self.footer_in_note(ui, column(foot.top + FOOTER_GAP), sources).or(asked);
        }
        asked
    }

    /// The note's title on top, editable: Enter or leaving the field renames the note (Escape
    /// gives up); while it isn't being edited it follows the file's name.
    fn title_field(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        style: &ComputedStyle,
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

    /// How the note shows its properties on top: `Some(true)` as YAML, `Some(false)` with
    /// their fields, `None`: not there.
    pub(super) fn properties_block(&self, s: &Session, view: View<'_>, mode: Mode) -> Option<bool> {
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
}
