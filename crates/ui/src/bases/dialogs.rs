//! A base's dialogs: a name or a number typed in, the filters, a formula. Each is a struct
//! with its `show`, which says what comes next (`Then`); their buttons are one function.

use egui::{Align2, vec2};
use pyrite_engine::Session;
use pyrite_engine::bases::value::file_basename;
use pyrite_engine::bases::{BaseView, Layout};
use pyrite_i18n::tr;
use serde_json::{Value, json};

use super::BaseAsk;

/// A dialog the view shows over itself.
#[derive(Clone, Debug)]
pub(super) enum Dialog {
    Filter(FilterDialog),
    Formula(FormulaDialog),
    Prompt(PromptDialog),
}

/// The filters: the base's (`global`) or the view's; all or any of the conditions.
#[derive(Clone, Debug)]
pub(super) struct FilterDialog {
    global: bool,
    any: bool,
    items: Vec<String>,
    nested: bool,
}

/// A formula: its name (and the one it had), its expression, the engine's check.
#[derive(Clone, Debug)]
pub(super) struct FormulaDialog {
    old: Option<String>,
    name: String,
    text: String,
    check: Option<Value>,
}

/// A name or a number typed in: what it is for, and the text.
#[derive(Clone, Debug)]
pub(super) struct PromptDialog {
    what: Prompt,
    text: String,
    focused: bool,
}

impl FilterDialog {
    /// The filters of the base (`global`) or of the view: all or `any` of the conditions
    /// `items`; `nested`, groups of conditions that saving here replaces.
    pub(super) fn open(global: bool, any: bool, items: Vec<String>, nested: bool) -> Dialog {
        Dialog::Filter(FilterDialog { global, any, items, nested })
    }
}

impl PromptDialog {
    /// The dialog asking for `what`, `text` in its field.
    pub(super) fn asking(what: Prompt, text: String) -> Dialog {
        Dialog::Prompt(PromptDialog { what, text, focused: false })
    }
}

impl FormulaDialog {
    /// The dialog on a formula: a new one (`old` none) or the one named `old`.
    pub(super) fn editing(old: Option<String>, name: String, text: String) -> Dialog {
        Dialog::Formula(FormulaDialog { old, name, text, check: None })
    }
}

/// What a dialog's frame leaves: it stays, it closes, or it gives way to the filters of the
/// base (`true`) or of the view.
pub(super) enum Then {
    Stay,
    Close,
    Filters(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Prompt {
    RenameView,
    AddView(Layout),
    DisplayName(String),
    Limit,
}

/// A dialog's buttons.
#[derive(Clone, Copy, PartialEq)]
enum Chosen {
    Ok,
    Delete,
    Cancel,
}

/// `ok` (OK, Save), Delete when `delete`, then Cancel (or Escape): the one chosen.
fn buttons(ui: &mut egui::Ui, ok: &str, delete: bool) -> Option<Chosen> {
    ui.horizontal(|ui| {
        let mut chosen = ui.button(ok).clicked().then_some(Chosen::Ok);
        if delete && ui.button(tr("Delete")).clicked() {
            chosen = Some(Chosen::Delete);
        }
        if ui.button(tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            chosen = chosen.or(Some(Chosen::Cancel));
        }
        chosen
    })
    .inner
}

/// A dialog's window, under the top of the base's.
fn window(ctx: &egui::Context, title: &str, top: f32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_TOP, vec2(0.0, top))
        .show(ctx, |ui| crate::mirror::from_right(ui, crate::mirror::window(), add));
}

impl PromptDialog {
    pub(super) fn show(&mut self, ctx: &egui::Context, asks: &mut Vec<BaseAsk>) -> Then {
        let title = match self.what {
            Prompt::RenameView => tr("Rename View"),
            Prompt::AddView(_) => tr("Add View"),
            Prompt::DisplayName(_) => tr("Rename Property"),
            Prompt::Limit => tr("Limit Results"),
        };
        let mut then = Then::Stay;
        window(ctx, title, 80.0, |ui| {
            if self.what == Prompt::Limit {
                ui.label(tr("Most rows shown; empty for all."));
            }
            let resp = ui.text_edit_singleline(&mut self.text);
            if !self.focused {
                resp.request_focus();
                self.focused = true;
            }
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            match buttons(ui, tr("OK"), false) {
                Some(Chosen::Ok) => asks.push(self.ask()),
                _ if enter => asks.push(self.ask()),
                Some(_) => {}
                None => return,
            }
            then = Then::Close;
        });
        then
    }

    /// The command the text typed runs.
    fn ask(&self) -> BaseAsk {
        let t = self.text.trim().to_string();
        match &self.what {
            Prompt::RenameView => BaseAsk::Run("bases.renameView", json!({"name": t})),
            Prompt::AddView(l) => BaseAsk::Run("bases.addView", json!({"layout": l.name(), "name": t})),
            Prompt::DisplayName(k) => BaseAsk::Run("bases.setDisplayName", json!({"property": k, "name": t})),
            Prompt::Limit => BaseAsk::Run("bases.setLimit", json!({"limit": t.parse::<u64>().unwrap_or(0)})),
        }
    }
}

impl FilterDialog {
    pub(super) fn show(&mut self, ctx: &egui::Context, asks: &mut Vec<BaseAsk>) -> Then {
        let mut then = Then::Stay;
        egui::Window::new(tr("Filter")).collapsible(false).anchor(Align2::CENTER_TOP, vec2(0.0, 60.0)).show(
            ctx,
            |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(!self.global, tr("This view")).clicked() && self.global {
                            then = Then::Filters(false);
                        }
                        if ui.selectable_label(self.global, tr("All views")).clicked() && !self.global {
                            then = Then::Filters(true);
                        }
                    });
                    if self.nested {
                        ui.label(tr("This filter nests groups of conditions: it is replaced if you save it here."));
                    }
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.any, false, tr("All of these are true"));
                        ui.radio_value(&mut self.any, true, tr("Any of these is true"));
                    });
                    self.conditions(ui);
                    ui.label(
                        egui::RichText::new(tr("Examples: status != 'done' · file.inFolder('Books') · price > 10"))
                            .small(),
                    );
                    if let Some(chosen) = buttons(ui, tr("Save"), false) {
                        if chosen == Chosen::Ok {
                            asks.push(BaseAsk::Run(
                                "bases.setFilter",
                                json!({"filter": self.filter(), "global": self.global}),
                            ));
                        }
                        then = Then::Close;
                    }
                })
            },
        );
        then
    }

    /// Each condition in its field, checked as it is typed, with its ×; then Add Condition.
    fn conditions(&mut self, ui: &mut egui::Ui) {
        let mut remove = None;
        for (i, item) in self.items.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(
                    crate::mirror::field(egui::TextEdit::singleline(item))
                        .desired_width(380.0)
                        .font(egui::TextStyle::Monospace),
                );
                if let Err(e) = pyrite_engine::bases::expr::parse(item) {
                    ui.colored_label(ui.visuals().error_fg_color, "!").on_hover_text(e);
                }
                if ui.small_button("×").on_hover_text(tr("Remove")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.items.remove(i);
        }
        if ui.button(tr("Add Condition")).clicked() {
            self.items.push("file.hasTag(\"\")".into());
        }
    }

    /// The filter saved: the conditions written, all or any of them; none, no filter.
    fn filter(&self) -> Value {
        let list: Vec<Value> = self.items.iter().filter(|i| !i.trim().is_empty()).map(|i| json!(i.trim())).collect();
        match (list.is_empty(), self.any) {
            (true, _) => Value::Null,
            (false, true) => json!({"or": list}),
            (false, false) => json!({"and": list}),
        }
    }
}

impl FormulaDialog {
    /// What the engine says of the formula: its error, or its value for the first rows; then
    /// the names and functions it may use, a click writing one in.
    fn checked(&mut self, ui: &mut egui::Ui) {
        let Some(c) = self.check.as_ref() else { return };
        match c.get("error").and_then(Value::as_str) {
            Some(e) => {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            None => {
                for p in c.get("preview").and_then(Value::as_array).into_iter().flatten() {
                    let path = p.get("path").and_then(Value::as_str).unwrap_or("");
                    let v = p
                        .get("value")
                        .and_then(Value::as_str)
                        .or_else(|| p.get("error").and_then(Value::as_str))
                        .unwrap_or("");
                    ui.label(egui::RichText::new(format!("{} → {v}", file_basename(path))).small());
                }
            }
        }
        let words = |key: &str| -> Vec<String> {
            c.get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        };
        let (names, funcs) = (words("names"), words("functions"));
        egui::CollapsingHeader::new(tr("Names and functions")).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for n in names.iter().chain(funcs.iter()) {
                    if ui.small_button(n).clicked() {
                        self.text.push_str(n);
                    }
                }
            });
        });
    }

    /// Save the formula (renamed if its name changed); a new one gets its column.
    fn save(&self, b: &BaseView, asks: &mut Vec<BaseAsk>) {
        let name = self.name.trim();
        let key = self.old.clone().unwrap_or_else(|| name.to_string());
        let mut p = json!({"name": key, "formula": self.text.trim()});
        if let (Some(_), Some(o)) = (self.old.as_ref().filter(|o| **o != name), p.as_object_mut()) {
            o.insert("rename".into(), json!(name));
        }
        asks.push(BaseAsk::Run("bases.setFormula", p));
        if self.old.is_none() {
            let mut cols = b.current().map(|v| v.order.clone()).unwrap_or_default();
            cols.push(format!("formula.{name}"));
            asks.push(BaseAsk::Run("bases.setColumns", json!({"columns": cols})));
        }
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, s: &Session, b: &BaseView, asks: &mut Vec<BaseAsk>) -> Then {
        let mut then = Then::Stay;
        egui::Window::new(tr("Formula")).collapsible(false).anchor(Align2::CENTER_TOP, vec2(0.0, 60.0)).show(
            ctx,
            |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tr("Name"));
                        ui.text_edit_singleline(&mut self.name);
                    });
                    let resp = ui.add(
                        crate::mirror::field(egui::TextEdit::multiline(&mut self.text))
                            .desired_rows(3)
                            .desired_width(460.0)
                            .font(egui::TextStyle::Monospace),
                    );
                    if resp.changed() || self.check.is_none() {
                        self.check = pyrite_engine::cmd::bases::formula_check(s, None, &self.text).ok();
                    }
                    self.checked(ui);
                    let Some(chosen) = buttons(ui, tr("Save"), self.old.is_some()) else { return };
                    match chosen {
                        Chosen::Ok => self.save(b, asks),
                        Chosen::Delete => asks.push(BaseAsk::Run(
                            "bases.setFormula",
                            json!({"name": self.old.clone().unwrap_or_default(), "formula": ""}),
                        )),
                        Chosen::Cancel => {}
                    }
                    then = Then::Close;
                })
            },
        );
        then
    }
}
