//! The command palette (Mod+Shift+P) and the Quick Switcher (Mod+O) in one window: fuzzy
//! rows of commands or notes, the form of a command that needs parameters, and lists a command
//! answered with (templates, folders to move a note into, the vault's media for a canvas).

use egui::{Align2, Color32, FontId, Key, Modifiers, Sense, vec2};
use pyrite_engine::style::{Node, State};
use pyrite_i18n::tr;
use serde_json::{Value, json};

use crate::look::{Look, color};
use crate::{App, icons, look, params};

/// Rows Page Up / Page Down move in the command palette.
pub(crate) const PALETTE_PAGE: usize = 8;

/// The command palette's state while it is open.
#[derive(Default)]
pub(crate) struct Palette {
    /// The Quick Switcher (notes) instead of the commands.
    pub(crate) notes: bool,
    /// The notes matching `query`, read once per query.
    pub(crate) found: Option<(String, Vec<String>)>,
    pub(crate) query: String,
    pub(crate) selected: usize,
    /// Scroll the selected row into view at the next frame.
    pub(crate) reveal: bool,
    /// A command that needs parameters: its id and the form being filled.
    pub(crate) params: Option<(&'static str, Vec<params::Field>)>,
    /// The form's first field took the keyboard.
    pub(crate) form_focused: bool,
    pub(crate) error: Option<String>,
    /// A list to choose from instead of the commands (the templates of Insert Template).
    pub(crate) choices: Option<Choices>,
}
/// What a command answered with a list: choosing an item runs `command` with `{param: item}`
/// added to `base`.
pub(crate) struct Choices {
    pub(crate) command: &'static str,
    pub(crate) param: &'static str,
    pub(crate) hint: &'static str,
    pub(crate) items: Vec<String>,
    pub(crate) base: Value,
    /// Items are folders: show each whole (`""` is the vault's root), not as a name in a folder.
    pub(crate) folders: bool,
}
/// The files of `canvas.addMedia`'s answer.
pub(crate) fn media_list(r: &Value) -> Vec<String> {
    r.get("media")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.as_str().map(String::from))
        .collect()
}
/// The locations of commands made for keys and agents (moving the caret, deleting, setting
/// the selection): the palette lists them when they are searched for.
const SEARCHED_ONLY: &[&str] = &["Keyboard", "Agents"];
/// How many recently run commands the palette lists first.
const RECENT_COMMANDS: usize = 5;

impl App {
    /// Open the palette as the Quick Switcher, or asking for a command's parameters.
    pub(crate) fn open_switcher(&mut self) {
        self.palette = Some(Palette { notes: true, ..Palette::default() });
    }

    pub(crate) fn ask_params(&mut self, id: &'static str, json: &str) {
        let form = self.form(id, json);
        self.palette = Some(Palette { params: Some((id, form)), ..Palette::default() });
    }

    /// The parameter form of a command, filled from `json`.
    pub(crate) fn form(&self, id: &str, json: &str) -> Vec<params::Field> {
        let shape = self.session.registry().get(id).and_then(|s| s.shape.clone()).unwrap_or_default();
        params::form(&shape, &serde_json::from_str(json).unwrap_or(Value::Null))
    }

    /// Choose a folder of the vault to move a note into (`vault.moveFile`).
    pub(crate) fn ask_move(&mut self, path: String) {
        let items = self
            .session
            .run("vault.folders", &json!({}))
            .ok()
            .and_then(|r| r.get("folders").and_then(Value::as_array).cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|f| f.as_str().map(String::from))
            .collect();
        let choices = Choices {
            command: "vault.moveFile",
            param: "folder",
            hint: "Move to a folder…",
            items,
            base: json!({"from": path}),
            folders: true,
        };
        self.palette = Some(Palette { choices: Some(choices), ..Palette::default() });
    }

    /// Choose a medium of the vault to put on the canvas (`canvas.addMedia`), at `base`'s place.
    pub(crate) fn choose_media(&mut self, items: Vec<String>, base: Value) {
        let choices = Choices {
            command: "canvas.addMedia",
            param: "file",
            hint: "Choose a picture, PDF, sound or video of the vault…",
            items,
            base,
            folders: false,
        };
        self.palette = Some(Palette { choices: Some(choices), ..Palette::default() });
    }

    pub(crate) fn palette(&mut self, ctx: &egui::Context) {
        let Some(mut pal) = self.palette.take() else { return };
        let mut open = true;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if pal.params.take().is_none() {
                open = false;
            }
            pal.error = None;
        }
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));

        if let Some((id, mut form)) = pal.params.take() {
            open = self.palette_params(ctx, &mut pal, id, &mut form, enter);
            if open && pal.params.is_none() {
                pal.params = Some((id, form));
            }
        } else {
            open &= self.palette_list(ctx, &mut pal, enter);
        }
        if open {
            self.palette = Some(pal);
        }
    }

    /// The command list. Returns `false` when a command ran (the palette closes).
    /// The palette's commands for query `q` (lowercase): the best fuzzy match of the label in
    /// the user's language, the English one or the id first. Nothing typed: the commands last
    /// run from the palette first, then the others but those made for keys and agents (Move
    /// Left, Delete Backward, Set Selection…), which a search still finds.
    pub(crate) fn palette_commands(&self, q: &str) -> Vec<&pyrite_engine::CommandSpec> {
        let mut ranked: Vec<(i32, &pyrite_engine::CommandSpec)> = self
            .session
            .registry()
            .all()
            .iter()
            .filter_map(|spec| {
                // The label in the user's language first, then the English one and the id.
                let label = pyrite_engine::fuzzy::score(q, tr(spec.label)).map(|m| m.score.saturating_add(10));
                let english = pyrite_engine::fuzzy::score(q, spec.label).map(|m| m.score.saturating_add(5));
                label.max(english).max(pyrite_engine::fuzzy::score(q, spec.id).map(|m| m.score)).map(|sc| (sc, spec))
            })
            .collect();
        if q.is_empty() {
            let recent = &self.recent_commands;
            ranked.retain(|(_, spec)| !SEARCHED_ONLY.contains(&spec.location) || recent.contains(&spec.id));
            ranked.sort_by_key(|(_, spec)| recent.iter().position(|r| *r == spec.id).unwrap_or(usize::MAX));
        } else {
            ranked.sort_by_key(|a| std::cmp::Reverse(a.0));
        }
        ranked.into_iter().map(|(_, spec)| spec).collect()
    }

    pub(crate) fn palette_list(&mut self, ctx: &egui::Context, pal: &mut Palette, enter: bool) -> bool {
        enum Pick {
            Command(&'static str),
            Note(String),
            Choice(String),
        }
        struct Item {
            pick: Pick,
            icon: &'static str,
            label: String,
            location: String,
            shortcut: &'static str,
            example: &'static str,
            params: bool,
            enabled: bool,
        }
        let q = pal.query.to_lowercase();
        let items: Vec<Item> = if let Some(c) = &pal.choices {
            let icon = if c.folders { "folder" } else { "template" };
            let mut ranked: Vec<(i32, &String)> =
                c.items.iter().filter_map(|t| pyrite_engine::fuzzy::score(&q, t).map(|m| (m.score, t))).collect();
            if !q.is_empty() {
                ranked.sort_by_key(|a| std::cmp::Reverse(a.0));
            }
            ranked
                .into_iter()
                .map(|(_, t)| {
                    let (folder, name) = if c.folders {
                        ("", if t.is_empty() { "/" } else { t.as_str() })
                    } else {
                        t.rsplit_once('/').unwrap_or(("", t))
                    };
                    Item {
                        icon,
                        label: name.to_string(),
                        location: folder.to_string(),
                        pick: Pick::Choice(t.clone()),
                        shortcut: "",
                        example: "",
                        params: false,
                        enabled: true,
                    }
                })
                .collect()
        } else if pal.notes {
            // The Quick Switcher: the vault's notes, asked once per query.
            if pal.found.as_ref().is_none_or(|(fq, _)| *fq != q) {
                let found = if self.session.vault_root.is_some() {
                    self.session
                        .run("nav.quickSwitcher", &json!({"query": q}))
                        .ok()
                        .and_then(|v| v.get("notes").and_then(|n| n.as_array()).cloned())
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                } else {
                    Vec::new()
                };
                pal.found = Some((q.clone(), found));
            }
            pal.found
                .as_ref()
                .map_or(&[][..], |(_, f)| f.as_slice())
                .iter()
                .map(|path| {
                    let path = path.clone();
                    let (folder, name) = match path.rsplit_once('/') {
                        Some((f, n)) => (f.to_string(), n.to_string()),
                        None => (String::new(), path.clone()),
                    };
                    Item {
                        icon: "file-text",
                        label: name.strip_suffix(".md").unwrap_or(&name).to_string(),
                        location: folder,
                        pick: Pick::Note(path),
                        shortcut: "",
                        example: "",
                        params: false,
                        enabled: true,
                    }
                })
                .collect()
        } else {
            self.palette_commands(&q)
                .into_iter()
                .map(|spec| Item {
                    icon: spec.icon,
                    pick: Pick::Command(spec.id),
                    label: tr(spec.label).to_string(),
                    location: tr(spec.location).to_string(),
                    shortcut: spec.shortcut,
                    example: spec.example,
                    params: params::needs_params(spec.shape.as_ref()),
                    enabled: (spec.enabled)(&self.session).is_none(),
                })
                .collect()
        };
        let last = items.len().saturating_sub(1);
        let moves = ctx.input_mut(|i| {
            [
                (i.consume_key(Modifiers::NONE, Key::ArrowDown), 1isize),
                (i.consume_key(Modifiers::NONE, Key::ArrowUp), -1),
                (i.consume_key(Modifiers::NONE, Key::PageDown), PALETTE_PAGE as isize),
                (i.consume_key(Modifiers::NONE, Key::PageUp), -(PALETTE_PAGE as isize)),
            ]
        });
        for (pressed, by) in moves {
            if pressed {
                pal.selected = pal.selected.saturating_add_signed(by).min(last);
                pal.reveal = true;
            }
        }
        pal.selected = pal.selected.min(last);

        let mut chosen: Option<usize> = if enter { Some(pal.selected) } else { None };
        let item_style = |look: &mut Look, selected: bool, hovered: bool, enabled: bool| {
            let classes: &[&str] = if selected { &["is-selected"] } else { &[] };
            let state = if !enabled {
                State::DISABLED
            } else if hovered {
                State::HOVER
            } else {
                0
            };
            look.style(&[Node::new("palette"), Node::with("item", classes).state(state)])
        };
        let kbd = self.look.style(&[Node::new("palette"), Node::new("item"), Node::new("kbd")]);
        let loc = self.look.style(&[Node::new("palette"), Node::new("item"), Node::with("span", &["location"])]);

        egui::Window::new(tr("Commands"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .min_width(560.0)
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                let input = self.look.style(&[Node::new("palette"), Node::new("input")]);
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut pal.query)
                        .font(self.look.font(&input))
                        .margin(look::inset(&input))
                        .hint_text(match &pal.choices {
                            Some(c) => tr(c.hint),
                            None if pal.notes => tr("Type a note name…"),
                            None => tr("Type a command…"),
                        })
                        .desired_width(f32::INFINITY),
                );
                edit.request_focus();
                if edit.changed() {
                    pal.selected = 0;
                    pal.reveal = true;
                }
                // Only the rows in view are drawn (the Quick Switcher lists every note: 20,000
                // rows took 90 ms a frame); the others are skipped over by the height of the
                // rows drawn, and the selected row is always drawn so it can be scrolled to.
                let mut pitch: Option<f32> = None;
                egui::ScrollArea::vertical().max_height(360.0).show_viewport(ui, |ui, view| {
                    let mut skipped = 0.0f32;
                    let mut y = 0.0f32;
                    for (idx, item) in items.iter().enumerate() {
                        if let Some(p) = pitch
                            && (y + p < view.min.y || y > view.max.y)
                            && !(idx == pal.selected && pal.reveal)
                        {
                            y += p;
                            skipped += p;
                            continue;
                        }
                        if skipped > 0.0 {
                            ui.add_space(skipped);
                            skipped = 0.0;
                        }
                        let row_top = ui.cursor().min.y;
                        let w = ui.available_width();
                        let base = item_style(&mut self.look, idx == pal.selected, false, item.enabled);
                        if base.hidden {
                            continue;
                        }
                        let (pad, border) = (base.padding, base.border_width);
                        let h = base.font_size * base.line_height + pad.top + pad.bottom + border.top + border.bottom;
                        let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
                        let style = item_style(&mut self.look, idx == pal.selected, resp.hovered(), item.enabled);
                        look::paint_box(ui.painter(), rect, &style);
                        let mut inner = egui::Rect::from_min_max(
                            rect.min + vec2(style.padding.left + style.border_width.left, 0.0),
                            rect.max - vec2(style.padding.right + style.border_width.right, 0.0),
                        );
                        let side = style.font_size * 1.1;
                        let icon_rect = egui::Rect::from_center_size(
                            egui::pos2(inner.left() + side / 2.0, inner.center().y),
                            vec2(side, side),
                        );
                        icons::paint(item.icon, ui.painter(), icon_rect, look::tint(style.color, &style));
                        inner.min.x += side + 8.0;
                        let galley = ui.painter().layout_no_wrap(
                            item.label.to_string(),
                            self.look.font(&style),
                            color(style.color),
                        );
                        let label_w = galley.size().x;
                        ui.painter().galley(
                            inner.left_center() - vec2(0.0, galley.size().y / 2.0),
                            galley,
                            Color32::PLACEHOLDER,
                        );
                        ui.painter().text(
                            inner.left_center() + vec2(label_w + 12.0, 0.0),
                            Align2::LEFT_CENTER,
                            &item.location,
                            self.look.font(&loc),
                            color(loc.color),
                        );
                        if !item.shortcut.is_empty() {
                            ui.painter().text(
                                inner.right_center(),
                                Align2::RIGHT_CENTER,
                                crate::bars::key_label(item.shortcut),
                                self.look.font(&kbd),
                                color(kbd.color),
                            );
                        }
                        if idx == pal.selected && pal.reveal {
                            resp.scroll_to_me(None);
                        }
                        if resp.clicked() {
                            chosen = Some(idx);
                        }
                        let drawn = ui.cursor().min.y - row_top;
                        pitch.get_or_insert(drawn);
                        y += drawn;
                    }
                    if skipped > 0.0 {
                        ui.add_space(skipped);
                    }
                });
            });
        pal.reveal = false;

        let Some(item) = chosen.and_then(|i| items.get(i)) else { return true };
        if !item.enabled {
            return true;
        }
        let id = match &item.pick {
            Pick::Note(path) => {
                let path = path.clone();
                self.run("file.open", json!({"path": path}));
                self.editor.reveal = true;
                return false;
            }
            Pick::Choice(value) => {
                if let Some(c) = &pal.choices {
                    let mut params = c.base.clone();
                    if let Some(o) = params.as_object_mut() {
                        o.insert(c.param.to_string(), json!(value));
                    }
                    self.run(c.command, params);
                }
                self.editor.reveal = true;
                return false;
            }
            Pick::Command(id) => *id,
        };
        self.recent_commands.retain(|r| *r != id);
        self.recent_commands.insert(0, id);
        self.recent_commands.truncate(RECENT_COMMANDS);
        // Rename has its own dialog (App::run opens it).
        if item.params && id != "file.rename" {
            // Ask for the parameters, starting from the command's example.
            pal.params = Some((id, self.form(id, item.example)));
            pal.error = None;
            return true;
        }
        self.run(id, json!({}));
        self.editor.reveal = true;
        false
    }

    /// The parameters of a command, as a form. Returns `false` once it ran.
    pub(crate) fn palette_params(
        &mut self,
        ctx: &egui::Context,
        pal: &mut Palette,
        id: &'static str,
        form: &mut [params::Field],
        enter: bool,
    ) -> bool {
        let (label, doc) = self.session.registry().get(id).map_or(("", ""), |s| (s.label, s.params.as_str()));
        let faint = self.look.style(&[Node::new("palette"), Node::new("item"), Node::with("span", &["location"])]);
        let mut run = enter;
        egui::Window::new(tr("Command parameters"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_width(480.0)
            .min_width(480.0)
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(label).strong());
                let faint_text =
                    |t: &str| egui::RichText::new(t.to_string()).font(self.look.font(&faint)).color(color(faint.color));
                if form.is_empty() {
                    ui.label(faint_text(doc));
                }
                egui::Grid::new("params").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    for (i, f) in form.iter_mut().enumerate() {
                        let name = params::label(&f.name);
                        ui.label(if f.required { name } else { format!("{name} (optional)") });
                        ui.vertical(|ui| {
                            let resp = match &f.kind {
                                params::Kind::Bool => {
                                    let mut on = f.value == "true";
                                    let r = ui.checkbox(&mut on, "");
                                    if r.changed() {
                                        f.value = on.to_string();
                                    }
                                    r
                                }
                                params::Kind::Choice(options) => {
                                    let shown =
                                        if f.value.is_empty() { "(default)".to_string() } else { f.value.clone() };
                                    egui::ComboBox::from_id_salt(("param", i))
                                        .selected_text(shown)
                                        .show_ui(ui, |ui| {
                                            if !f.required {
                                                ui.selectable_value(&mut f.value, String::new(), "(default)");
                                            }
                                            for o in options {
                                                ui.selectable_value(&mut f.value, o.clone(), o.as_str());
                                            }
                                        })
                                        .response
                                }
                                params::Kind::Text
                                | params::Kind::Path
                                | params::Kind::Integer
                                | params::Kind::Number
                                | params::Kind::Json => {
                                    let mono = matches!(f.kind, params::Kind::Json | params::Kind::Path);
                                    let mut edit = egui::TextEdit::singleline(&mut f.value)
                                        .desired_width(320.0)
                                        .hint_text(f.default.as_str());
                                    if mono {
                                        edit = edit.font(FontId::monospace(13.0));
                                    }
                                    ui.add(edit)
                                }
                            };
                            // The first field takes the keyboard when the form opens.
                            if i == 0 && !pal.form_focused {
                                resp.request_focus();
                                pal.form_focused = true;
                            }
                            if !f.note.is_empty() {
                                ui.label(faint_text(&f.note));
                            }
                        });
                        ui.end_row();
                    }
                });
                if let Some(err) = &pal.error {
                    ui.colored_label(ui.visuals().error_fg_color, err);
                }
                ui.horizontal(|ui| {
                    if ui.button(label).clicked() {
                        run = true;
                    }
                    ui.label(faint_text(tr("Enter runs it · Escape goes back")));
                });
            });
        if !run {
            return true;
        }
        let params = match params::params(form) {
            Ok(v) => v,
            Err(e) => {
                pal.error = Some(e);
                return true;
            }
        };
        match self.session.run(id, &params) {
            Ok(_) => {
                self.editor.reveal = true;
                false
            }
            Err(e) => {
                pal.error = Some(e.to_string());
                true
            }
        }
    }
}
