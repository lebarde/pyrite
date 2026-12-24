//! The chat's connectors and models, in the settings and in the chat's menu. Both draw a model
//! with the same row (`rows`), from the same list ([`pyrite_engine::chat::Chat::models`]), and
//! run the same commands.

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{Align2, Key, Sense, vec2};
use pyrite_engine::Session;
use pyrite_engine::chat::{ConnectorRow, ModelRow, Server};
use pyrite_engine::style::{Node, State};
use pyrite_i18n::{fill, tr};
use serde_json::{Value, json};

use crate::at;
use crate::look::{Look, color, paint_box, tint};

/// Asks a server which models it has; it asks the window for a frame when the answer comes.
pub type Offered = Box<dyn Fn(&Server, &egui::Context) -> Receiver<Result<Vec<String>, String>>>;

/// Servers people use, with their addresses: the form fills itself with one.
const KNOWN: [(&str, &str); 5] = [
    ("Ollama", "http://127.0.0.1:11434/v1"),
    ("LM Studio", "http://127.0.0.1:1234/v1"),
    ("Mistral", "https://api.mistral.ai/v1"),
    ("OpenAI", "https://api.openai.com/v1"),
    ("OpenRouter", "https://openrouter.ai/api/v1"),
];
/// The most models of a server listed at once.
const OFFERS_SHOWN: usize = 12;
/// The form's fields.
const FIELD_WIDTH: f32 = 320.0;
/// A row's height, at least, and the gap between its parts.
pub(crate) const ROW: f32 = 26.0;
const GAP: f32 = 8.0;
const ICON: f32 = 14.0;

/// What a click in a model's row asks for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Act {
    /// Talk with it now.
    Use(String),
    /// Begin conversations with it, or no longer.
    Default(String, bool),
    Remove(String),
}

impl Act {
    /// The command that does it.
    pub(crate) fn command(self) -> (&'static str, Value) {
        match self {
            Act::Use(model) => ("chat.setModel", json!({"model": model})),
            Act::Default(model, on) => ("chat.setDefaultModel", json!({"model": if on { model.as_str() } else { "" }})),
            Act::Remove(model) => ("chat.removeModel", json!({"model": model})),
        }
    }
}

/// What the screen reader says of a model's *Default* tick.
pub(crate) fn tick_name(model: &str) -> String {
    format!("{}: {model}", tr("Default"))
}

/// The models, a row each under their connector's name.
pub(crate) fn rows(ui: &mut egui::Ui, look: &mut Look, models: &[ModelRow], removable: bool) -> Option<Act> {
    let mut act = None;
    let mut connector = "";
    for model in models {
        if model.connector != connector {
            connector = &model.connector;
            ui.weak(connector);
        }
        act = row(ui, look, model, removable).or(act);
    }
    act
}

/// A model: ✓ when the chat talks with it, its name, then its *Default* tick; a click on the
/// name uses it now, a click on the tick makes it the default one.
fn row(ui: &mut egui::Ui, look: &mut Look, model: &ModelRow, removable: bool) -> Option<Act> {
    let path = |state: u8| [crate::menu::MENU, Node::new("item").state(state)];
    let rest = look.style(&path(0));
    let font = look.font(&rest);
    let height = look.target(ROW).max(rest.font_size * rest.line_height);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    // Its parts, from the row's end: ×, then the tick.
    let rtl = crate::mirror::window();
    let mut room = rect;
    let mut cut = |width: f32| {
        let part = if rtl {
            room.split_left_right_at_x(room.left() + width).0
        } else {
            room.split_left_right_at_x(room.right() - width).1
        };
        if rtl {
            room.min.x = part.right()
        } else {
            room.max.x = part.left()
        }
        part
    };
    let cross = removable.then(|| cut(height));
    let label = ui.painter().layout_no_wrap(tr("Default").to_string(), font.clone(), color(rest.color));
    let box_side = rest.font_size;
    let tick = cut(label.size().x + box_side + 3.0 * GAP);
    let tick_resp = ui.interact(tick, resp.id.with("default"), Sense::click());
    let cross_resp = cross.map(|place| ui.interact(place, resp.id.with("remove"), Sense::click()));

    let over = resp.hovered() && !tick_resp.hovered() && !cross_resp.as_ref().is_some_and(egui::Response::hovered);
    let style = look.style_of(resp.id, &path(if over { State::HOVER } else { 0 }));
    paint_box(ui.painter(), rect, &style);
    let full = tint(style.color, &style);
    let faint = full.gamma_multiply(0.6);
    let (start, way) = if rtl { (room.right(), -1.0) } else { (room.left(), 1.0) };
    let square = |x: f32| egui::Rect::from_center_size(egui::pos2(x, rect.center().y), vec2(ICON, ICON));
    if model.current {
        crate::icons::paint("check", ui.painter(), square(start + way * (GAP + ICON / 2.0)), full);
    }
    let text = room.shrink2(vec2(2.0 * GAP + ICON, 0.0));
    let mut job = egui::text::LayoutJob::simple_singleline(model.name.clone(), font, full);
    job.wrap = egui::text::TextWrapping::truncate_at_width(text.width().max(0.0) + GAP + ICON);
    let name = ui.painter().layout_job(job);
    let left = if rtl { text.right() - name.size().x } else { text.left() };
    ui.painter().galley(egui::pos2(left, rect.center().y - name.size().y / 2.0), name, full);

    // The tick: a box, checked or not, and what it means.
    let ink = if model.default || tick_resp.hovered() { full } else { faint };
    let (box_at, words) = if rtl {
        (tick.right() - GAP - box_side / 2.0, (tick.right() - 2.0 * GAP - box_side, Align2::RIGHT_CENTER))
    } else {
        (tick.left() + GAP + box_side / 2.0, (tick.left() + 2.0 * GAP + box_side, Align2::LEFT_CENTER))
    };
    let square = egui::Rect::from_center_size(egui::pos2(box_at, rect.center().y), vec2(box_side, box_side));
    ui.painter().rect_stroke(square, 3.0, egui::Stroke::new(1.0, ink), egui::StrokeKind::Inside);
    if model.default {
        crate::icons::paint("check", ui.painter(), square.shrink(1.0), ink);
    }
    let at = words.1.anchor_size(egui::pos2(words.0, rect.center().y), label.size()).min;
    ui.painter().galley_with_override_text_color(at, label, ink);
    if let (Some(place), Some(r)) = (cross, &cross_resp) {
        let ink = if r.hovered() { full } else { faint };
        crate::icons::paint("x", ui.painter(), egui::Rect::from_center_size(place.center(), vec2(ICON, ICON)), ink);
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{}: {}", tr("Remove"), model.model))
        });
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, model.current, &model.name)
    });
    tick_resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, model.default, tick_name(&model.model))
    });
    let tick_resp = tick_resp.on_hover_text(tr("Begin conversations with this model"));
    if cross_resp.is_some_and(|r| r.clicked()) {
        return Some(Act::Remove(model.model.clone()));
    }
    if tick_resp.clicked() {
        return Some(Act::Default(model.model.clone(), !model.default));
    }
    resp.clicked().then(|| Act::Use(model.model.clone()))
}

/// The settings' part: what is being typed there, and the models the servers offer.
#[derive(Default)]
pub(crate) struct Editor {
    form: Option<Form>,
    /// The connector a model is being added to, and what is typed of its name.
    adding: Option<(String, String)>,
    /// What each server asked offers.
    pub(crate) offers: Offers,
    /// The field just opened takes the keyboard.
    focus: bool,
}

/// A connector being added, or changed.
#[derive(Default)]
struct Form {
    /// The connector changed; `None`: a new one.
    of: Option<ConnectorRow>,
    name: String,
    address: String,
    key: String,
    /// It was sent to the engine: the form closes if it took it.
    sent: bool,
}

/// The models of the servers asked, by their connector.
#[derive(Default)]
pub(crate) struct Offers(BTreeMap<String, (Server, Offer)>);

impl Offers {
    /// What a connector's server offers, once it was asked.
    pub(crate) fn of(&self, connector: &str) -> Option<&Offer> {
        self.0.get(connector).map(|(_, offer)| offer)
    }

    /// Ask the server of `connector` which models it has, if it wasn't; take the answers that came.
    pub(crate) fn follow(
        &mut self,
        ctx: &egui::Context,
        s: &Session,
        offered: Option<&Offered>,
        connector: Option<&str>,
    ) {
        if let Some(connector) = connector
            && let (Some(server), Some(offered)) = (s.chat.server(connector), offered)
            && self.0.get(connector).is_none_or(|(asked, _)| *asked != server)
        {
            let answer = offered(&server, ctx);
            self.0.insert(connector.to_string(), (server, Offer::Asked(answer)));
        }
        for (_, offer) in self.0.values_mut() {
            let Offer::Asked(answer) = offer else { continue };
            *offer = match answer.try_recv() {
                Ok(Ok(models)) => Offer::Models(models),
                Ok(Err(error)) => Offer::Failed(error),
                Err(TryRecvError::Disconnected) => Offer::Failed(String::new()),
                Err(TryRecvError::Empty) => continue,
            };
        }
    }
}

pub(crate) enum Offer {
    Asked(Receiver<Result<Vec<String>, String>>),
    Models(Vec<String>),
    Failed(String),
}

impl Editor {
    /// Opened at the setting `id`: what is to be filled first is ready for it.
    pub(crate) fn open_at(&mut self, s: &Session, id: &str) {
        let connectors = s.chat.connectors();
        if id == pyrite_engine::cmd::chat::CONNECTORS {
            self.begin(None);
        } else if let (pyrite_engine::cmd::chat::MODELS, [only]) = (id, connectors.as_slice()) {
            self.add_to(&only.name);
        }
    }

    fn begin(&mut self, of: Option<ConnectorRow>) {
        let (name, address) = of.as_ref().map(|c| (c.name.clone(), c.address.clone())).unwrap_or_default();
        self.form = Some(Form { of, name, address, ..Form::default() });
        self.focus = true;
    }

    fn add_to(&mut self, connector: &str) {
        self.adding = Some((connector.to_string(), String::new()));
        self.focus = true;
    }

    /// The connector a model is being added to.
    pub(crate) fn connector(&self) -> Option<&str> {
        self.adding.as_ref().map(|(connector, _)| connector.as_str())
    }

    /// The connectors (`kind: "connectors"`): a row each, to change or remove; then a form for
    /// another.
    pub(crate) fn connectors(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        set: &Value,
        runs: &mut Vec<(String, Value)>,
    ) {
        let connectors = connectors_of(set);
        // The engine took what the form sent: it closes, and a new connector's models come next.
        if let Some(form) = self.form.take_if(|f| f.sent && connectors.iter().any(|c| f.became(c))) {
            let made = connectors.iter().rev().find(|c| form.became(c));
            if let (None, Some(made)) = (form.of, made) {
                self.add_to(&made.name);
            }
        } else if let Some(form) = &mut self.form {
            form.sent = false;
        }
        let side = look.target(22.0);
        let context = Node::new("toolbar");
        for connector in &connectors {
            ui.horizontal(|ui| {
                ui.add_space(GAP);
                ui.label(&connector.name);
                ui.weak(&connector.address);
                if connector.key {
                    ui.weak(format!("· {}", tr("API key")));
                }
                ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| {
                    let icon = |icon, tip| crate::button::IconButton::new(context, icon, tip, side);
                    if icon("x", tr("Remove")).show(ui, look).clicked() {
                        runs.push(("chat.removeConnector".into(), json!({"name": connector.name})));
                        self.form = None;
                    }
                    if icon("edit", tr("Edit")).show(ui, look).clicked() {
                        self.begin(Some(connector.clone()));
                    }
                });
            });
        }
        if self.form.is_none() && connectors.is_empty() {
            self.form = Some(Form::default());
        }
        match &mut self.form {
            None => {
                if button(ui, tr("+ Add a connector…")).clicked() {
                    self.begin(None);
                }
            }
            Some(form) => {
                let first = std::mem::take(&mut self.focus);
                match form.show(ui, first, !connectors.is_empty()) {
                    Some(Pressed::Save) => {
                        form.sent = true;
                        runs.push(("chat.setConnector".into(), form.params()));
                    }
                    Some(Pressed::Forget) => {
                        runs.push(("chat.setConnector".into(), json!({"name": form.name, "apikey": ""})));
                        self.form = None;
                    }
                    Some(Pressed::Cancel) => self.form = None,
                    None => {}
                }
            }
        }
    }

    /// The models (`kind: "models"`): by connector, each with those its server offers to add.
    pub(crate) fn models(&mut self, ui: &mut egui::Ui, look: &mut Look, set: &Value, runs: &mut Vec<(String, Value)>) {
        let connectors = connectors_of(set);
        let models: Vec<ModelRow> = serde_json::from_value(at(set, "models").clone()).unwrap_or_default();
        if connectors.is_empty() {
            ui.weak(tr("Add a connector first."));
        }
        for connector in &connectors {
            let here: Vec<ModelRow> = models.iter().filter(|m| m.connector == connector.name).cloned().collect();
            if let Some(act) = rows(ui, look, &here, true) {
                let (id, params) = act.command();
                runs.push((id.into(), params));
            }
            if here.is_empty() {
                ui.weak(&connector.name);
            }
            match &mut self.adding {
                Some((to, typed)) if *to == connector.name => {
                    let offer = self.offers.of(to);
                    let has = |name: &str| here.iter().any(|m| m.name == name);
                    let first = std::mem::take(&mut self.focus);
                    match pick(ui, typed, offer, has, first) {
                        Some(Picked::Model(name)) => {
                            runs.push(("chat.addModel".into(), json!({"model": format!("{to}/{name}")})));
                            // And the next one, if any.
                            typed.clear();
                            self.focus = true;
                        }
                        Some(Picked::Nothing) => self.adding = None,
                        None => {}
                    }
                }
                _ => {
                    // Each connector's own button, for who hears the window rather than sees it.
                    let add = button(ui, tr("+ Add a model…"));
                    add.widget_info(|| {
                        let label = format!("{} {}", tr("+ Add a model…"), connector.name);
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label)
                    });
                    if add.clicked() {
                        self.adding = Some((connector.name.clone(), String::new()));
                        self.focus = true;
                    }
                }
            }
            ui.add_space(6.0);
        }
    }
}

/// The connectors a setting is described with.
fn connectors_of(set: &Value) -> Vec<ConnectorRow> {
    serde_json::from_value(at(set, "connectors").clone()).unwrap_or_default()
}

/// A button with an edge, as the settings' others.
pub(crate) fn button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(text).stroke(ui.visuals().widgets.noninteractive.bg_stroke))
}

enum Pressed {
    Save,
    Forget,
    Cancel,
}

impl Form {
    /// Whether `c` is what the form asked for.
    fn became(&self, c: &ConnectorRow) -> bool {
        let name = self.name.trim();
        let address = self.address.trim().trim_end_matches('/');
        (name.is_empty() || c.name == name) && c.address == address
    }

    fn params(&self) -> Value {
        let mut params = json!({"name": self.name, "address": self.address});
        if let (false, Some(map)) = (self.key.trim().is_empty(), params.as_object_mut()) {
            map.insert("apikey".into(), json!(self.key));
        }
        params
    }

    fn show(&mut self, ui: &mut egui::Ui, first: bool, cancels: bool) -> Option<Pressed> {
        let mut pressed = None;
        if self.of.is_none() {
            ui.horizontal_wrapped(|ui| {
                for (name, address) in KNOWN {
                    // A phone runs no server of its own.
                    if cfg!(target_os = "android") && address.starts_with("http:") {
                        continue;
                    }
                    if button(ui, name).clicked() {
                        (self.name, self.address) = (name.to_string(), address.to_string());
                    }
                }
            });
        }
        let mut enter = false;
        let mut field = |ui: &mut egui::Ui, id: &str, label: &str, edit: egui::TextEdit<'_>, focus: bool| {
            ui.label(label);
            let edit = edit.id(egui::Id::new(("connector", id))).desired_width(FIELD_WIDTH);
            let r = ui.add(crate::mirror::field(edit));
            let label = label.to_string();
            r.widget_info(move || egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, &label));
            if focus {
                r.request_focus();
            }
            enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        };
        let [known, ..] = KNOWN;
        let new = self.of.is_none();
        if new {
            field(ui, "name", tr("Name"), egui::TextEdit::singleline(&mut self.name).hint_text(known.0), first);
        }
        let address = egui::TextEdit::singleline(&mut self.address).hint_text(known.1);
        field(ui, "address", tr("Server address"), address, first && !new);
        let has_key = self.of.as_ref().is_some_and(|c| c.key);
        // One kept is never shown again: typing replaces it.
        let hint = if has_key { "••••••••" } else { tr("If the server wants one") };
        let key = egui::TextEdit::singleline(&mut self.key).hint_text(hint).password(true);
        field(ui, "key", tr("API key"), key, false);
        if enter {
            pressed = Some(Pressed::Save);
        }
        ui.horizontal(|ui| {
            if button(ui, tr("Save")).clicked() {
                pressed = Some(Pressed::Save);
            }
            if cancels && button(ui, tr("Cancel")).clicked() {
                pressed = Some(Pressed::Cancel);
            }
            if has_key && button(ui, tr("Remove the key")).clicked() {
                pressed = Some(Pressed::Forget);
            }
        });
        pressed
    }
}

pub(crate) enum Picked {
    Model(String),
    Nothing,
}

/// A model to add: found among those the server offers, or named by hand.
pub(crate) fn pick(
    ui: &mut egui::Ui,
    typed: &mut String,
    offer: Option<&Offer>,
    has: impl Fn(&str) -> bool,
    first: bool,
) -> Option<Picked> {
    let edit = egui::TextEdit::singleline(typed)
        .id(egui::Id::new("model-to-add"))
        .hint_text(tr("Find a model…"))
        .desired_width(FIELD_WIDTH);
    let field = ui.add(crate::mirror::field(edit));
    if first {
        field.request_focus();
    }
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let name = typed.trim();
    let wanted = pyrite_engine::query::loose(name);
    let mut found: Vec<&str> = Vec::new();
    match offer {
        None => {}
        Some(Offer::Asked(_)) => drop(ui.weak(tr("Asking the server…"))),
        Some(Offer::Failed(error)) => {
            ui.weak(fill(tr("The server gave no list ({error}): type the model's name."), &[("error", error)]));
        }
        Some(Offer::Models(models)) => {
            let fits = |m: &&str| !has(m) && pyrite_engine::query::loose(m).contains(&wanted);
            found.extend(models.iter().map(String::as_str).filter(fits).take(OFFERS_SHOWN));
        }
    }
    // Last, what is typed, as it is.
    if !name.is_empty() && !has(name) && !found.contains(&name) {
        found.push(name);
    }
    let mut picked = None;
    for model in &found {
        if ui.selectable_label(false, *model).clicked() {
            picked = Some(Picked::Model((*model).to_string()));
        }
    }
    if enter && let Some(model) = found.first() {
        picked = Some(Picked::Model((*model).to_string()));
    }
    if button(ui, tr("Close")).clicked() {
        picked = Some(Picked::Nothing);
    }
    picked
}
