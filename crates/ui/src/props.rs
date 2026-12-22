//! A note's properties, in the side panel and on top of the note: each row shows the name's
//! type, its name and the field of that type (a text, a checkbox, a date with its calendar, a
//! list as pills). Every change is a `props.*` command. Their style is `properties` in the
//! style tree.

use egui::{Rect, Sense, vec2};
use pyrite_engine::Session;
use pyrite_engine::clock;
use pyrite_engine::model::PropValue;
use pyrite_engine::properties::{PropType, Property};
use pyrite_engine::style::Node;
use pyrite_i18n::{fill, tr};
use serde_json::{Value, json};

use crate::look::{Look, color, paint_box};

/// A command to run, with its parameters.
pub type Asked = (&'static str, Value);

/// Most names suggested while naming a new property.
const MAX_SUGGESTIONS: usize = 6;
/// A value's field in a narrow panel never gets smaller than this.
const MIN_VALUE: f32 = 60.0;
/// The room for ×.
const REMOVE: f32 = 26.0;
const BLOCK: Node<'static> = Node::new("properties");

/// What is being edited: the fields keep their text between frames.
#[derive(Default)]
pub struct Editing {
    /// A value being typed: its property and text.
    value: Option<(String, String)>,
    /// A property being renamed, and the name typed.
    name: Option<(String, String)>,
    /// The name field takes the keyboard at its first frame only: asked at every frame, it
    /// took it back from the note or the title the user clicked (owner's bug, 2026-11-12).
    focus_name: bool,
    /// A new property: its name and value.
    adding: Option<(String, String)>,
    /// A list's new item being typed.
    item: Option<(String, String)>,
    /// The YAML being edited.
    yaml: Option<String>,
    /// The open calendar: its property, year and month.
    month: Option<(String, i64, u32)>,
    /// The tab all this belongs to: what was being typed never lands in another note.
    tab: u64,
}

/// What a line's field said when it was left: `Some` with the text to keep.
fn left_field(ui: &egui::Ui, resp: &egui::Response) -> bool {
    resp.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape))
}

fn set_value(key: &str, value: &str) -> Asked {
    ("props.editProperty", json!({"key": key, "value": value}))
}

fn set_items(key: &str, items: &[String]) -> Asked {
    ("props.editProperty", json!({"key": key, "items": items}))
}

/// The value as it is written back when a date is chosen: a date and time keeps its time.
fn with_day(kind: PropType, old: &str, year: i64, month: u32, day: u32) -> String {
    let date = format!("{year:04}-{month:02}-{day:02}");
    match kind {
        PropType::Datetime => {
            let time = old.get(10..).filter(|t| t.len() > 1).map_or("T00:00".to_string(), str::to_string);
            format!("{date}{time}")
        }
        _ => date,
    }
}

/// How many days a month has.
fn month_days(year: i64, month: u32) -> u32 {
    let (y, m) = if month >= 12 { (year.saturating_add(1), 1) } else { (year, month.saturating_add(1)) };
    let days = clock::days_from_civil(y, m, 1).saturating_sub(clock::days_from_civil(year, month, 1));
    u32::try_from(days).unwrap_or(30)
}

/// The month before (`-1`) or after (`1`).
fn shift_month(year: i64, month: u32, by: i32) -> (i64, u32) {
    match (by, month) {
        (-1, 1) => (year.saturating_sub(1), 12),
        (1, 12) => (year.saturating_add(1), 1),
        (-1, m) => (year, m.saturating_sub(1)),
        (_, m) => (year, m.saturating_add(1)),
    }
}

impl Editing {
    /// Forget what was being typed in another tab.
    fn follow(&mut self, tab: u64) {
        if self.tab != tab {
            *self = Editing { tab, ..Editing::default() };
        }
    }

    /// Nothing is being typed in the block.
    pub fn is_idle(&self) -> bool {
        self.adding.is_none() && self.yaml.is_none()
    }

    /// A field for one value; the text to write when it was left changed.
    fn field(&mut self, ui: &mut egui::Ui, key: &str, shown: &str, width: f32, hint: &str) -> Option<String> {
        let mut text = match &self.value {
            Some((k, t)) if k == key => t.clone(),
            _ => shown.to_string(),
        };
        let edit = crate::mirror::field(egui::TextEdit::singleline(&mut text))
            .id_salt(("value", key))
            .desired_width(width)
            .hint_text(hint)
            .horizontal_align(if ui.layout().prefer_right_to_left() { egui::Align::Max } else { egui::Align::Min })
            .frame(egui::Frame::NONE);
        let resp = ui.add(edit);
        outline(ui, &resp);
        if resp.changed() || resp.has_focus() {
            self.value = Some((key.to_string(), text.clone()));
        }
        if resp.lost_focus() && self.value.as_ref().is_some_and(|(k, _)| k == key) {
            self.value = None;
            if left_field(ui, &resp) && text != shown {
                return Some(text);
            }
        }
        None
    }

    /// The month grid under a date's field; the day chosen.
    fn calendar(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        key: &str,
        shown: &str,
        button: &egui::Response,
    ) -> Option<(i64, u32, u32)> {
        let (year, month) = self.month.as_ref().filter(|(k, ..)| k == key).map(|(_, y, m)| (*y, *m))?;
        let today = clock::now();
        let picked = clock::DateTime::parse(shown);
        let mut chosen = None;
        let mut moved = None;
        let area = egui::Area::new(ui.id().with(("calendar", key)))
            .order(egui::Order::Foreground)
            .fixed_pos(button.rect.left_bottom())
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui.small_button("‹").clicked() {
                            moved = Some(shift_month(year, month, -1));
                        }
                        ui.label(format!("{year:04}-{month:02}"));
                        if ui.small_button("›").clicked() {
                            moved = Some(shift_month(year, month, 1));
                        }
                    });
                    // Monday first; 1970-01-01 was a Thursday.
                    let first = clock::days_from_civil(year, month, 1);
                    let lead = usize::try_from(first.saturating_add(3).rem_euclid(7)).unwrap_or(0);
                    let cell = look.style(&[BLOCK, Node::new("pill")]).font_size * 2.0;
                    egui::Grid::new(("calendar-days", key)).spacing(vec2(2.0, 2.0)).show(ui, |ui| {
                        for _ in 0..lead {
                            ui.label("");
                        }
                        let mut column = lead;
                        for day in 1..=month_days(year, month) {
                            let on = picked.as_ref().is_some_and(|p| (p.year, p.month, p.day) == (year, month, day));
                            let now = (today.year, today.month, today.day) == (year, month, day);
                            let text = egui::RichText::new(day.to_string());
                            let text = if now { text.strong() } else { text };
                            let b = egui::Button::selectable(on, text).min_size(vec2(cell, 0.0));
                            if ui.add(b).clicked() {
                                chosen = Some((year, month, day));
                            }
                            column = column.saturating_add(1);
                            if column % 7 == 0 {
                                ui.end_row();
                            }
                        }
                    });
                });
            });
        if let Some((y, m)) = moved {
            self.month = Some((key.to_string(), y, m));
        } else if chosen.is_some() || (area.response.clicked_elsewhere() && !button.clicked()) {
            self.month = None;
        }
        chosen
    }

    /// A date's field and its calendar button.
    fn date(&mut self, ui: &mut egui::Ui, look: &mut Look, p: &Property, shown: &str, width: f32) -> Option<Asked> {
        let side = ui.spacing().interact_size.y;
        let hint = if p.kind == PropType::Datetime { "YYYY-MM-DDTHH:MM" } else { "YYYY-MM-DD" };
        let gap = ui.spacing().item_spacing.x;
        let typed = self.field(ui, &p.key, shown, (width - side - gap).max(MIN_VALUE), hint);
        let (rect, button) = ui.allocate_exact_size(vec2(side, side), Sense::click());
        let label = tr("Open calendar");
        button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        let tint = ui.visuals().widgets.inactive.fg_stroke.color;
        crate::icons::paint("calendar", ui.painter(), rect.shrink(3.0), tint);
        if button.clicked() {
            let open = self.month.as_ref().is_some_and(|(k, ..)| *k == p.key);
            let start = clock::DateTime::parse(shown).unwrap_or_else(clock::now);
            self.month = (!open).then(|| (p.key.clone(), start.year, start.month));
        }
        if let Some((y, m, d)) = self.calendar(ui, look, &p.key, shown, &button) {
            return Some(set_value(&p.key, &with_day(p.kind, shown, y, m, d)));
        }
        typed.map(|t| set_value(&p.key, &t))
    }

    /// A list: its items as pills, a field to add one.
    fn list(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, p: &Property, width: f32) -> Option<Asked> {
        let items = p.value.items();
        let style = look.style(&[BLOCK, Node::new("pill")]);
        let mut asked = None;
        ui.allocate_ui(vec2(width, 0.0), |ui| {
            ui.horizontal_wrapped(|ui| {
                for item in &items {
                    let (open, remove) = pill(ui, look, &style, item);
                    if remove {
                        let left: Vec<String> = items.iter().filter(|x| *x != item).cloned().collect();
                        asked = Some(set_items(&p.key, &left));
                    } else if open.is_some() && p.kind == PropType::Tags {
                        asked = Some(("workspace.showSearch", json!({"query": format!("tag:#{item}")})));
                    } else if let Some(new_tab) = open
                        && let Some(path) = linked_note(s, item)
                    {
                        asked = Some(("file.open", json!({"path": path, "newTab": new_tab})));
                    }
                }
                let mut text = match &self.item {
                    Some((k, t)) if *k == p.key => t.clone(),
                    _ => String::new(),
                };
                let edit = crate::mirror::field(egui::TextEdit::singleline(&mut text))
                    .id_salt(("item", &p.key))
                    .desired_width(70.0)
                    .hint_text(tr("Add"))
                    .frame(egui::Frame::NONE);
                let resp = ui.add(edit);
                outline(ui, &resp);
                if resp.changed() {
                    self.item = Some((p.key.clone(), text.clone()));
                }
                if resp.lost_focus() {
                    self.item = None;
                    if left_field(ui, &resp) && !text.trim().is_empty() {
                        let mut more = items.clone();
                        more.push(text.trim().to_string());
                        asked = Some(set_items(&p.key, &more));
                    }
                }
            });
        });
        asked
    }

    /// A property's value, with the field of its type.
    fn value(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, p: &Property, width: f32) -> Option<Asked> {
        if let PropValue::Other { raw } = &p.value {
            let mut lines = raw.lines();
            let first = lines.next().unwrap_or("");
            let shown = if lines.next().is_some() { format!("{first} …") } else { first.to_string() };
            ui.add(egui::Label::new(egui::RichText::new(shown).monospace().weak()).truncate())
                .on_hover_text(tr("Nested values are edited in the note's YAML"));
            return None;
        }
        let shown = p.value.text();
        if !p.fits {
            return self.field(ui, &p.key, &shown, width, "").map(|t| set_value(&p.key, &t));
        }
        match p.kind {
            PropType::Multitext | PropType::Tags | PropType::Aliases => self.list(ui, look, s, p, width),
            PropType::Checkbox => {
                let mut on = shown == "true";
                let resp = ui.add(egui::Checkbox::without_text(&mut on));
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, &p.key));
                resp.changed().then(|| set_value(&p.key, if on { "true" } else { "false" }))
            }
            PropType::Date | PropType::Datetime => self.date(ui, look, p, &shown, width),
            PropType::Text | PropType::Number => {
                let Some(path) = linked_note(s, &shown) else {
                    return self.field(ui, &p.key, &shown, width, "").map(|t| set_value(&p.key, &t));
                };
                // A value that is a link opens its note.
                let side = ui.spacing().interact_size.y;
                let gap = ui.spacing().item_spacing.x;
                let typed = self.field(ui, &p.key, &shown, (width - side - gap).max(MIN_VALUE), "");
                let (rect, button) = ui.allocate_exact_size(vec2(side, side), Sense::click());
                let label = tr("Open link");
                button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
                let tint = ui.visuals().widgets.inactive.fg_stroke.color;
                crate::icons::paint("link", ui.painter(), rect.shrink(3.0), tint);
                if let Some(new_tab) = crate::shell::opens(&button.on_hover_text(label)) {
                    return Some(("file.open", json!({"path": path, "newTab": new_tab})));
                }
                typed.map(|t| set_value(&p.key, &t))
            }
        }
    }

    /// The button with the type's icon, and its menu.
    fn type_button(ui: &mut egui::Ui, p: &Property) -> Option<Asked> {
        let side = ui.spacing().interact_size.y;
        let fixed = pyrite_engine::properties::fixed_type(&p.key).is_some();
        let sense = if fixed { Sense::hover() } else { Sense::click() };
        let (rect, resp) = ui.allocate_exact_size(vec2(side, side), sense);
        let name = tr(p.kind.label());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, !fixed, format!("{name}: {}", p.key)));
        let tint = ui.visuals().weak_text_color();
        crate::icons::paint(p.kind.icon(), ui.painter(), rect.shrink(4.0), tint);
        let mut asked = None;
        let resp = resp.on_hover_text(name);
        crate::menu::show(egui::Popup::menu(&resp), |ui| {
            for t in PropType::CHOICES {
                if ui.selectable_label(t == p.kind && p.assigned, tr(t.label())).clicked() {
                    asked = Some(("props.setType", json!({"key": p.key, "kind": t.name()})));
                }
            }
        });
        asked
    }

    /// A property's name: a click renames it.
    fn name(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        p: &Property,
        base: &[Node<'_>],
        width: f32,
    ) -> Option<Asked> {
        let mut path = base.to_vec();
        path.push(BLOCK);
        path.push(Node::with("span", &["property-key"]));
        let style = look.style(&path);
        if let Some((_, text)) = self.name.as_mut().filter(|(k, _)| *k == p.key) {
            let resp = ui.add(
                crate::mirror::field(egui::TextEdit::singleline(text))
                    .id_salt(("name", &p.key))
                    .desired_width(width - 8.0),
            );
            if std::mem::take(&mut self.focus_name) {
                resp.request_focus();
            }
            if resp.lost_focus() {
                let new = text.trim().to_string();
                let keep = left_field(ui, &resp) && !new.is_empty() && new != p.key;
                self.name = None;
                return keep.then(|| ("props.renameProperty", json!({"key": p.key, "name": new})));
            }
            return None;
        }
        let side = ui.spacing().interact_size.y;
        let (r, resp) = ui.allocate_exact_size(vec2(width, side), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &p.key));
        let painter = ui.painter_at(r);
        let font = look.font(&style);
        painter.text(r.left_center(), egui::Align2::LEFT_CENTER, &p.key, font, color(style.color));
        if resp.on_hover_text(&p.key).clicked() {
            self.name = Some((p.key.clone(), p.key.clone()));
            self.focus_name = true;
        }
        None
    }

    /// One property on its line.
    fn row(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        p: &Property,
        base: &[Node<'_>],
        width: f32,
    ) -> Option<Asked> {
        let mut asked = None;
        let side = ui.spacing().interact_size.y;
        let name_w = if width < 320.0 { 76.0 } else { 120.0 };
        let spacing = ui.spacing().item_spacing.x;
        let wrong = !p.fits && !matches!(p.value, PropValue::Other { .. });
        let warn = if wrong { side + spacing } else { 0.0 };
        let value_w = (width - name_w - side - REMOVE - 3.0 * spacing - warn).max(MIN_VALUE);
        ui.horizontal_top(|ui| {
            asked = Self::type_button(ui, p).or(asked.take());
            asked = self.name(ui, look, p, base, name_w).or(asked.take());
            let start = crate::mirror::along(ui);
            asked = self.value(ui, look, s, p, value_w).or(asked.take());
            if wrong {
                let warning = fill(tr("This value isn't of type {type}"), &[("type", &tr(p.kind.label()))]);
                ui.colored_label(ui.visuals().warn_fg_color, "⚠").on_hover_text(warning);
            }
            // Every × at the same place, whatever the field took.
            ui.add_space((start + value_w + warn + spacing - crate::mirror::along(ui)).max(0.0));
            let remove = ui.small_button("×").on_hover_text(tr("Remove Property"));
            if remove.clicked() {
                asked = Some(("props.removeProperty", json!({"key": p.key})));
            }
            // A right click: from every note that has it (each keeps its former text in File Recovery).
            crate::menu::show(egui::Popup::context_menu(&remove), |ui| {
                let notes = s.graph.notes_with_property(&p.key).len().max(1);
                let label = fill(tr("Remove from All {notes} Notes"), &[("notes", &notes)]);
                if ui.button(label).clicked() {
                    asked = Some(("props.deleteEverywhere", json!({"key": p.key})));
                    ui.close();
                }
            });
        });
        asked
    }

    /// The line naming a new property, under it the names the vault already uses.
    fn adder(&mut self, ui: &mut egui::Ui, s: &Session, taken: &[Property], width: f32) -> Option<Asked> {
        let Some((mut name, mut value)) = self.adding.take() else {
            if ui.add(egui::Button::new(tr("Add property")).frame(false)).clicked() {
                self.adding = Some((String::new(), String::new()));
            }
            return None;
        };
        let mut asked = None;
        let mut keep = true;
        ui.horizontal(|ui| {
            let name_w = (width * 0.35).max(70.0);
            let value_w = (width - name_w - 40.0).max(MIN_VALUE);
            let a = ui.add(
                crate::mirror::field(egui::TextEdit::singleline(&mut name)).hint_text(tr("name")).desired_width(name_w),
            );
            let b = ui.add(
                crate::mirror::field(egui::TextEdit::singleline(&mut value))
                    .hint_text(tr("value"))
                    .desired_width(value_w),
            );
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter)) && (a.lost_focus() || b.lost_focus());
            if ui.small_button("✓").clicked() || enter {
                if !name.trim().is_empty() {
                    asked = Some(("props.addProperty", json!({"key": name.trim(), "value": value})));
                }
                keep = false;
            }
        });
        let typed = name.trim().to_lowercase();
        let free = |n: &&String| n.to_lowercase().contains(&typed) && !taken.iter().any(|p| p.key == **n);
        let names: Vec<&String> =
            s.graph.properties.keys().filter(free).filter(|n| **n != name).take(MAX_SUGGESTIONS).collect();
        ui.horizontal_wrapped(|ui| {
            for n in names {
                if ui.add(egui::Button::new(n.as_str()).small().frame(false)).clicked() {
                    name.clone_from(n);
                }
            }
        });
        if keep {
            self.adding = Some((name, value));
        }
        asked
    }

    /// The properties with their fields, and the line to add one.
    pub fn rows(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        tab: u64,
        props: &[Property],
        base: &[Node<'_>],
    ) -> Option<Asked> {
        self.follow(tab);
        let width = ui.available_width();
        let mut asked = None;
        for p in props {
            asked = self.row(ui, look, s, p, base, width).or(asked.take());
        }
        self.adder(ui, s, props, width).or(asked)
    }

    /// The frontmatter as YAML (Source mode, or the setting); leaving the field writes it.
    pub fn source(&mut self, ui: &mut egui::Ui, tab: u64, yaml: &str, width: f32) -> Option<Asked> {
        self.follow(tab);
        let mut text = self.yaml.clone().unwrap_or_else(|| yaml.to_string());
        let edit = crate::mirror::field(egui::TextEdit::multiline(&mut text))
            .id_salt("properties-yaml")
            .code_editor()
            .desired_rows(yaml.lines().count().max(1))
            .desired_width(width);
        let resp = ui.add(edit);
        if resp.has_focus() || resp.changed() {
            self.yaml = Some(text.clone());
        }
        if resp.lost_focus() {
            self.yaml = None;
            if left_field(ui, &resp) && text != yaml {
                return Some(("props.setSource", json!({"yaml": text})));
            }
        }
        None
    }
}

/// A field without a frame shows where it is under the pointer and while it's being typed in.
fn outline(ui: &egui::Ui, resp: &egui::Response) {
    if resp.hovered() || resp.has_focus() {
        let stroke = ui.visuals().widgets.hovered.bg_stroke;
        ui.painter().rect_stroke(resp.rect.expand(1.0), 3.0, stroke, egui::StrokeKind::Outside);
    }
}

/// The note a value links to, `[[Note]]` or `[text](Note.md)` alone in the value, read from
/// the open note's folder.
fn linked_note(s: &Session, value: &str) -> Option<String> {
    let from = s.tab.path.as_ref().and_then(|p| pyrite_engine::vault::note_path(s, p));
    pyrite_engine::properties::linked_note(s, from.as_ref(), value).map(|p| p.as_str().to_string())
}

/// One item of a list: the pill and its ×. Answers whether it is to open (in a new tab or not,
/// see [`crate::shell::opens`]) and whether its × was clicked.
fn pill(
    ui: &mut egui::Ui,
    look: &mut Look,
    style: &pyrite_engine::style::ComputedStyle,
    text: &str,
) -> (Option<bool>, bool) {
    let font = look.font(style);
    let ink = color(style.color);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), ink);
    let cross = ui.painter().layout_no_wrap("×".to_string(), font, ink);
    let pad = style.padding;
    let size = vec2(
        galley.size().x + cross.size().x + pad.left + pad.right + 4.0,
        galley.size().y.max(cross.size().y) + pad.top + pad.bottom,
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    paint_box(ui.painter(), rect, style);
    let at = rect.min + vec2(pad.left, pad.top);
    ui.painter().galley(at, galley.clone(), ink);
    let x = Rect::from_min_max(egui::pos2(rect.right() - cross.size().x - pad.right, rect.top()), rect.max);
    let close = ui.interact(x, resp.id.with("remove"), Sense::click());
    close.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("× {text}")));
    ui.painter().galley(egui::pos2(x.left(), at.y), cross, ink);
    (crate::shell::opens(&resp), close.clicked())
}

/// The properties' heading, which folds them (a click: `props.toggleFold`).
fn heading(ui: &mut egui::Ui, look: &mut Look, folded: bool) -> Option<Asked> {
    let resp = crate::shell::row(ui, look, BLOCK, &["section"], 0.0, tr("Properties"), "", Some(!folded));
    resp.clicked().then(|| ("props.toggleFold", json!({})))
}

/// The note's properties on top of it, as YAML or with their fields; what they asked for.
pub fn in_note(
    state: &mut Editing,
    ui: &mut egui::Ui,
    look: &mut Look,
    s: &Session,
    view: crate::editor::View<'_>,
    as_yaml: bool,
) -> Option<Asked> {
    let doc = view.doc;
    let style = look.style(&[crate::editor::EDITOR, BLOCK]);
    let props = s.properties_of(doc);
    let mut asked = None;
    ui.add_enabled_ui(view.active, |ui| {
        let frame = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, style.padding.top as i8));
        frame.show(ui, |ui| {
            ui.style_mut().override_font_id = Some(look.font(&style));
            asked = if as_yaml {
                state.source(ui, view.tab, &pyrite_engine::formats::frontmatter_source(doc), ui.available_width())
            } else {
                // From the right with the editor's setting, or in a right-to-left window.
                let rtl = s.options.rtl || crate::mirror::window();
                crate::mirror::from_right(ui, rtl, |ui| {
                    let folded = s.props_folded(view.tab);
                    let heading = heading(ui, look, folded);
                    if folded {
                        heading
                    } else {
                        state.rows(ui, look, s, view.tab, &props, &[crate::editor::EDITOR]).or(heading)
                    }
                })
            };
        });
    });
    ui.add_space(style.margin.bottom);
    asked
}
