//! The two bars of buttons: the ribbon down the left side (notes, history, the graph, the Quick
//! Switcher, the daily note, a canvas, the palette: `appearance::RIBBON`, as the user keeps
//! them), and the formatting bar
//! in the note's frame (Markdown structure, a table of the size chosen on a grid; placed or
//! hidden from Settings › Editor). Buttons are command ids,
//! never closures: everything they do, an agent can do. Their boxes are styled by
//! `toolbar > button` and `formatbar > button`.

use egui::{Sense, Vec2};
use pyrite_engine::render::Mode;
use pyrite_engine::style::Node;
use pyrite_i18n::{tr, trc};
use serde_json::json;

use crate::App;
use crate::icons;
use crate::look;
use crate::look::{color, paint_box};

/// At the ribbon's foot while the left panel is collapsed (its footer has them otherwise).
pub const TOOLBAR_FOOT: &[&str] = &["workspace.openSettings", "workspace.openHelp"];

/// The formatting bar's buttons, in groups: inline, lines, links.
pub const FORMATBAR: &[&[&str]] = &[
    &["format.bold", "format.italic", "format.strikethrough", "format.highlight", "format.code"],
    &[
        "format.heading",
        "format.blockquote",
        "format.bulletList",
        "format.numberedList",
        "format.taskList",
        "format.codeBlock",
        "table.insert",
        "diagram.insert",
    ],
    &["link.insertWikilink"],
];

/// The heading button's menu: `format.heading` levels.
pub(crate) const HEADINGS: &[(&str, u64)] = &[
    ("Heading 1", 1),
    ("Heading 2", 2),
    ("Heading 3", 3),
    ("Heading 4", 4),
    ("Heading 5", 5),
    ("Heading 6", 6),
    ("Normal text", 0),
];

/// Side of a button.
pub(crate) const BUTTON: f32 = 28.0;

impl App {
    /// One command's button in `bar`: its icon (or `icon`) in a box styled by `bar > button`.
    /// `off` is a reason it can't run now besides the command's own. The response, and whether
    /// it runs.
    pub(crate) fn button(
        &mut self,
        ui: &mut egui::Ui,
        bar: &'static str,
        id: &'static str,
        icon: Option<&'static str>,
        off: Option<&'static str>,
    ) -> Option<(egui::Response, bool)> {
        let spec = self.session.registry().get(id)?;
        let icon = icon.unwrap_or(spec.icon);
        let why = self.session.why_off(spec).or(off);
        let (label, shortcut) = (tr(spec.label), self.session.shortcut(spec).to_string());
        let why = why.map(tr);
        let side = self.look.target(BUTTON);
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, why.is_none(), label));
        let state = look::button_state(&resp, why.is_none());
        let style = self.look.style_of(resp.id, &[Node::new(bar), Node::new("button").state(state)]);
        if style.hidden {
            return None;
        }
        look::paint_box(ui.painter(), rect, &style);
        let inset = style.padding.top.max(style.padding.left) + 2.0;
        // For a finger, the button grows around its icon.
        let inset = inset.min(BUTTON / 3.0) + (side - BUTTON) / 2.0;
        icons::paint_styled(icon, ui.painter(), rect.shrink(inset), &style);
        let tip = match why {
            Some(reason) => format!("{label} — {reason}"),
            None if shortcut.is_empty() => label.to_string(),
            None => format!("{label} ({})", key_label(&shortcut)),
        };
        Some((resp.on_hover_text(tip), why.is_none()))
    }

    /// The ribbon: a column of buttons; at its foot, while the left panel is collapsed,
    /// Settings and Help.
    pub(crate) fn toolbar(&mut self, ui: &mut egui::Ui) {
        // The buttons the user keeps (`appearance.setRibbon`); the registry gives each its
        // `'static` id.
        let registry = self.session.registry();
        let ids: Vec<&'static str> = pyrite_engine::plugins::ribbon(&self.session)
            .iter()
            .filter_map(|id| registry.get(id))
            .map(|spec| spec.id)
            .collect();
        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
            for id in &ids {
                if *id == "graph.open" {
                    self.graph_button(ui);
                    continue;
                }
                if let Some((resp, on)) = self.button(ui, "toolbar", id, None, None)
                    && resp.clicked()
                    && on
                {
                    self.run(id, json!({}));
                }
            }
        });
        if self.session.workspace.left_sidebar {
            return;
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
            for id in TOOLBAR_FOOT {
                if let Some((resp, on)) = self.button(ui, "toolbar", id, None, None)
                    && resp.clicked()
                    && on
                {
                    self.run(id, json!({}));
                }
            }
        });
    }

    /// The graph button: the open note's local graph, else the whole vault's (`graph.open`);
    /// Mod+click opens the whole vault's in a new tab. Over a graph, it closes it.
    fn graph_button(&mut self, ui: &mut egui::Ui) {
        let showing = self.session.tab.graph_view.is_some();
        let id = if showing { "graph.close" } else { "graph.open" };
        let Some((resp, on)) = self.button(ui, "toolbar", id, Some("graph"), None) else { return };
        let resp = resp.on_hover_text(tr("Mod+click: the whole vault in a new tab"));
        if resp.clicked() && on {
            if ui.input(|i| i.modifiers.command) {
                self.run("graph.open", json!({"global": true, "newTab": true}));
            } else {
                self.run(id, json!({}));
            }
        }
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
        if self.compact {
            // A phone's toolbar, as Obsidian's: one row the finger slides sideways, the buttons
            // chosen in Settings › Toolbars, then the button that opens them there.
            let registry = self.session.registry();
            let chosen: Vec<&'static str> = self
                .session
                .appearance
                .toolbar_items
                .iter()
                .filter_map(|id| registry.get(id))
                .map(|spec| spec.id)
                .collect();
            // A finger that slides along it scrolls it, and no drawer opens (the note's room
            // holds the bar, drawn over it).
            self.swipe.bars.push(ui.max_rect());
            egui::ScrollArea::horizontal()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        self.formatbar_groups(ui, [chosen.as_slice()].into_iter(), off);
                        ui.separator();
                        let configure = "appearance.setMobileToolbar";
                        if let Some((resp, on)) = self.button(ui, "formatbar", configure, Some("settings"), None)
                            && resp.clicked()
                            && on
                        {
                            self.run(configure, json!({}));
                        }
                    });
                });
            return;
        }
        // Wrapped: in a narrow pane its last buttons go on a second row, not under the panel.
        ui.horizontal_wrapped(|ui| self.formatbar_groups(ui, FORMATBAR.iter().copied(), off));
    }

    /// The formatting bar's buttons, `groups` of them, a line between two; `off` says why none
    /// can act, if so.
    fn formatbar_groups<'a>(
        &mut self,
        ui: &mut egui::Ui,
        groups: impl Iterator<Item = &'a [&'static str]>,
        off: Option<&'static str>,
    ) {
        for (g, group) in groups.enumerate() {
            if g > 0 {
                ui.separator();
            }
            for id in group {
                let Some((resp, on)) = self.button(ui, "formatbar", id, None, off) else { continue };
                if *id == "format.heading" {
                    if on {
                        crate::menu::show(egui::Popup::menu(&resp), |ui| {
                            for (label, level) in HEADINGS {
                                if ui.button(tr(label)).clicked() {
                                    self.run(id, json!({"level": level}));
                                    self.editor.reveal = true;
                                }
                            }
                        });
                    }
                } else if *id == "diagram.insert" {
                    if on {
                        crate::menu::show(egui::Popup::menu(&resp), |ui| {
                            for (label, kind) in DIAGRAMS {
                                if ui.button(tr(label)).clicked() {
                                    self.run(id, json!({"kind": kind}));
                                    self.editor.reveal = true;
                                }
                            }
                        });
                    }
                } else if *id == "table.insert" {
                    // The size is chosen on a grid, under the button.
                    if resp.clicked() && on {
                        let at = resp.rect.left_bottom() + egui::vec2(0.0, 4.0);
                        self.table_picker = Some(crate::table_picker::TablePicker::new(Some(at)));
                    }
                } else if resp.clicked() && on {
                    self.run(id, json!({}));
                    self.editor.reveal = true;
                }
            }
        }
    }
}

/// The types of diagram offered by `diagram.insert` (formatting bar, editor menu).
pub const DIAGRAMS: &[(&str, &str)] = &[
    ("Flowchart", "flowchart"),
    ("Sequence diagram", "sequence"),
    ("State diagram", "state"),
    ("Class diagram", "class"),
    ("Entity-relationship diagram", "er"),
    ("Gantt chart", "gantt"),
    ("Pie chart", "pie"),
];

/// A shortcut as the keyboard names it here: `Mod` is Ctrl (⌘ on macOS), `Alt` is ⌥ there;
/// the keys' names in the user's language (`Maj`, `Entrée` in French).
pub(crate) fn key_label(keys: &str) -> String {
    let mac = cfg!(target_os = "macos");
    keys.split('+')
        .map(|k| match k {
            "Mod" if mac => "⌘",
            "Mod" => trc("key", "Ctrl"),
            "Alt" if mac => "⌥",
            "Shift" if mac => "⇧",
            "PageDown" => trc("key", "PgDn"),
            "PageUp" => trc("key", "PgUp"),
            "Escape" => trc("key", "Esc"),
            other => trc("key", other),
        })
        .collect::<Vec<_>>()
        .join(if mac { "" } else { "+" })
}

/// The room before each shortcut hint, in points (egui's spacing between widgets included
/// before 2026-12-14, when it was 10 plus that spacing's 8).
const HINT_SPACE: f32 = 18.0;

impl App {
    /// The shortcut hints at the status bar's right end ([`pyrite_engine::hints`]): each key
    /// in its box, what it does after it. A click on one runs its command, which teaches the
    /// key too.
    pub(crate) fn hints(&mut self, ui: &mut egui::Ui) {
        let hints = pyrite_engine::hints::hints(&self.session);
        let kbd = self.look.style(&[Node::new("statusbar"), Node::new("kbd")]);
        let what = self.look.style(&[Node::new("statusbar"), Node::with("span", &["hint"])]);
        let mut run = None;
        // Laid out first: only the hints that fit are shown, the most useful ones (the first).
        let pad = kbd.padding;
        let (gap, space) = (6.0, HINT_SPACE);
        let laid: Vec<_> = hints
            .iter()
            .map(|h| {
                let text = key_label(&h.keys);
                let keys = ui.painter().layout_no_wrap(text.clone(), self.look.font(&kbd), color(kbd.color));
                let does =
                    ui.painter().layout_no_wrap(tr(h.label).to_string(), self.look.font(&what), color(what.color));
                let boxed = keys.size() + egui::vec2(pad.left + pad.right, pad.top + pad.bottom);
                let size = egui::vec2(boxed.x + gap + does.size().x, boxed.y.max(does.size().y));
                (h, text, keys, does, boxed, size)
            })
            .collect();
        let room = ui.available_width() - 16.0;
        let mut used = 0.0;
        let fit = laid
            .iter()
            .take_while(|l| {
                used += l.5.x + space;
                used <= room
            })
            .count();
        ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| {
            // Only `space` between hints, as counted above: egui's own spacing between widgets
            // went uncounted, and the hints ran over the status bar's left end in a narrow window.
            ui.spacing_mut().item_spacing.x = 0.0;
            for (h, text, keys, does, boxed, size) in laid.into_iter().take(fit).rev() {
                ui.add_space(space);
                // One widget per hint: the keys in their box, then what they do.
                let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
                let key_rect =
                    egui::Rect::from_min_size(egui::pos2(rect.left(), rect.center().y - boxed.y / 2.0), boxed);
                paint_box(ui.painter(), key_rect, &kbd);
                ui.painter().galley(key_rect.center() - keys.size() / 2.0, keys, color(kbd.color));
                let at = egui::pos2(key_rect.right() + gap, rect.center().y - does.size().y / 2.0);
                ui.painter().galley(at, does, color(what.color));
                let name = format!("{text} {}", tr(h.label));
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
                let tip = h.command.map_or_else(|| name.clone(), |id| format!("{name} ({id})"));
                if resp.on_hover_text(tip).clicked()
                    && let Some(id) = h.command
                {
                    run = Some(id);
                }
            }
        });
        if let Some(id) = run {
            self.run(id, serde_json::json!({}));
        }
    }
}
