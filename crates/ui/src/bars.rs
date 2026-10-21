//! The two bars of buttons: the toolbar at the top (notes, history, the palette, the
//! settings, the view) and the formatting bar under the note (Markdown structure, hidden from
//! Settings › Editor). Buttons are command ids, never closures: everything they do, an agent
//! can do. Their boxes are styled by `toolbar > button` and `formatbar > button`.

use egui::{Sense, Vec2};
use pyrite_engine::render::Mode;
use pyrite_engine::style::{Node, State};
use serde_json::json;

use crate::App;
use crate::icons::{self, Icon};
use crate::look;

/// The toolbar's buttons, left to right; the view toggle sits at its right end.
pub const TOOLBAR: &[(&str, Icon)] = &[
    ("file.new", Icon::New),
    ("edit.undo", Icon::Undo),
    ("edit.redo", Icon::Redo),
    ("graph.openGlobal", Icon::Graph),
    ("workspace.commandPalette", Icon::Commands),
    ("workspace.openSettings", Icon::Settings),
];

/// The formatting bar's buttons, in groups: inline, lines, links.
pub const FORMATBAR: &[&[(&str, Icon)]] = &[
    &[
        ("format.bold", Icon::Bold),
        ("format.italic", Icon::Italic),
        ("format.strikethrough", Icon::Strikethrough),
        ("format.highlight", Icon::Highlight),
        ("format.code", Icon::Code),
    ],
    &[
        ("format.heading", Icon::Heading),
        ("format.blockquote", Icon::Quote),
        ("format.bulletList", Icon::BulletList),
        ("format.numberedList", Icon::NumberedList),
        ("format.taskList", Icon::TaskList),
        ("format.codeBlock", Icon::CodeBlock),
    ],
    &[("link.insertWikilink", Icon::Wikilink)],
];

/// The heading button's menu: `format.heading` levels.
const HEADINGS: &[(&str, u64)] = &[
    ("Heading 1", 1),
    ("Heading 2", 2),
    ("Heading 3", 3),
    ("Heading 4", 4),
    ("Heading 5", 5),
    ("Heading 6", 6),
    ("Normal text", 0),
];

/// Side of a button.
const BUTTON: f32 = 28.0;

impl App {
    /// One command's button in `bar`: its icon in a box styled by `bar > button`. `off` is a
    /// reason it can't run now besides the command's own. The response, and whether it runs.
    fn button(
        &mut self,
        ui: &mut egui::Ui,
        bar: &'static str,
        id: &'static str,
        icon: Icon,
        off: Option<&'static str>,
    ) -> Option<(egui::Response, bool)> {
        let spec = self.session.registry().get(id)?;
        let why = (spec.enabled)(&self.session).or(off);
        let (label, shortcut) = (spec.label, spec.shortcut);
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(BUTTON), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, why.is_none(), label));
        let state = match (why.is_some(), resp.hovered()) {
            (true, _) => State::DISABLED,
            (false, true) => State::HOVER,
            _ => 0,
        };
        let style = self.look.style(&[Node::new(bar), Node::new("button").state(state)]);
        if style.hidden {
            return None;
        }
        look::paint_box(ui.painter(), rect, &style);
        let inset = style.padding.top.max(style.padding.left) + 2.0;
        icons::paint(icon, ui.painter(), rect.shrink(inset.min(BUTTON / 3.0)), look::tint(style.color, &style));
        let tip = match why {
            Some(reason) => format!("{label} — {reason}"),
            None if shortcut.is_empty() => label.to_string(),
            None => format!("{label} ({shortcut})"),
        };
        Some((resp.on_hover_text(tip), why.is_none()))
    }

    pub(crate) fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (id, icon) in TOOLBAR {
                if *id == "graph.openGlobal" {
                    ui.separator();
                }
                // The graph button closes the graph view it opened.
                let id: &'static str =
                    if *id == "graph.openGlobal" && self.session.graph_view.is_some() { "graph.close" } else { id };
                if let Some((resp, on)) = self.button(ui, "toolbar", id, *icon, None)
                    && resp.clicked()
                    && on
                {
                    self.run(id, json!({}));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // The note's view: the book reads it, the pencil edits it again.
                let reading = self.session.appearance.mode == Mode::Reading;
                let icon = if reading { Icon::Edit } else { Icon::Read };
                let id = "workspace.togglePreviewMode";
                if let Some((resp, on)) = self.button(ui, "toolbar", id, icon, None)
                    && resp.clicked()
                    && on
                {
                    self.run(id, json!({}));
                }
            });
        });
    }

    /// The formatting bar: off in Reading view and in an empty tab, where there is nothing to
    /// format.
    pub(crate) fn formatbar(&mut self, ui: &mut egui::Ui) {
        let off = if self.shows_empty_tab() {
            Some("open a note first")
        } else if self.session.appearance.mode == Mode::Reading {
            Some("switch to editing first (Mod+E)")
        } else {
            None
        };
        ui.horizontal(|ui| {
            for (g, group) in FORMATBAR.iter().enumerate() {
                if g > 0 {
                    ui.separator();
                }
                for (id, icon) in *group {
                    // A link needs its target: the selected text.
                    let off = off.or_else(|| {
                        (*id == "link.insertWikilink" && self.session.sel.is_collapsed())
                            .then_some("select the note's name first")
                    });
                    let Some((resp, on)) = self.button(ui, "formatbar", id, *icon, off) else { continue };
                    if *id == "format.heading" {
                        if on {
                            egui::Popup::menu(&resp).show(|ui| {
                                for (label, level) in HEADINGS {
                                    if ui.button(*label).clicked() {
                                        self.run(id, json!({"level": level}));
                                        self.editor.reveal = true;
                                    }
                                }
                            });
                        }
                    } else if resp.clicked() && on {
                        self.run(id, json!({}));
                        self.editor.reveal = true;
                    }
                }
            }
        });
    }
}
