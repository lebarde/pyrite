//! The settings' models that read the notes for the map (`kind: "embeddings"`, [`pyrite_engine::embeddings`]): a row for
//! each, chosen by a click; under them, another by its name on Hugging Face, from a folder, or from a server.
//!
//! What goes on the network says so first, in its place in the list: a download, who sees it; a server, that it gets
//! the notes' text. Nothing is sent before the button under these words is pressed.

use egui::Key;
use pyrite_engine::chat::ConnectorRow;
use pyrite_engine::embeddings::PRIVACY_STATEMENT;
use pyrite_i18n::{fill, tr};
use serde_json::{Value, json};

use crate::at;
use crate::models::{Offers, Picked, button, pick};

/// The servers of this computer people use: a click makes their connector.
const LOCAL: [(&str, &str); 2] = [("Ollama", "http://127.0.0.1:11434/v1"), ("LM Studio", "http://127.0.0.1:1234/v1")];
/// The field of a name.
const FIELD_WIDTH: f32 = 320.0;
/// How wide the words of a question go.
const TEXT_WIDTH: f32 = 520.0;

/// What waits for a yes.
#[derive(Clone, Debug, PartialEq)]
enum Asking {
    Download(String),
    /// A server's model: its id, the server's address.
    Server(String, String),
}

/// What is being typed and asked there.
#[derive(Default)]
pub(crate) struct Editor {
    asking: Option<Asking>,
    /// A name on Hugging Face being typed.
    named: Option<String>,
    /// The connector a model is chosen from, and what is typed of its name.
    served: Option<(String, String)>,
    /// The field just opened takes the keyboard.
    focus: bool,
}

/// What the page asks for.
pub(crate) enum Act {
    /// A command.
    Run(&'static str, Value),
    /// Give up the download.
    Stop,
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    at(v, key).as_str().unwrap_or("")
}

fn number(v: &Value, key: &str) -> u64 {
    at(v, key).as_u64().unwrap_or(0)
}

impl Editor {
    /// The connector whose models are asked for.
    pub(crate) fn connector(&self) -> Option<&str> {
        self.served.as_ref().map(|(connector, _)| connector.as_str())
    }

    /// The models, and the ways to have others.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, set: &Value, offers: &Offers) -> Option<Act> {
        let mut act = None;
        let current = at(set, "current").as_str();
        let words = ui.radio(current.is_none(), tr("None: the notes' own words"));
        if words.clicked() && current.is_some() {
            act = Some(Act::Run("embeddings.use", json!({"model": ""})));
        }
        for model in at(set, "models").as_array().into_iter().flatten() {
            act = self.model(ui, set, model).or(act);
        }
        ui.add_space(6.0);
        act = progress(ui, set).or(act);
        act.or(self.others(ui, set, offers))
    }

    /// One model: chosen by a click when it is here, downloaded first when it isn't.
    fn model(&mut self, ui: &mut egui::Ui, set: &Value, model: &Value) -> Option<Act> {
        let mut act = None;
        let id = text(model, "model");
        let (here, current) = (at(model, "here").as_bool() == Some(true), at(model, "current").as_bool() == Some(true));
        let (kind, name) = (text(model, "kind"), at(model, "name").as_str().unwrap_or(id));
        let coming = !at(set, "coming").is_null();
        ui.horizontal(|ui| {
            let radio = ui.radio(current, name);
            if radio.clicked() && !current {
                match here {
                    true => act = Some(Act::Run("embeddings.use", json!({"model": id}))),
                    false if !coming => self.asking = Some(Asking::Download(id.to_string())),
                    false => {}
                }
            }
            ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| {
                let label = |verb: &str| format!("{verb}: {name}");
                if !here && kind == "offered" {
                    let press = ui.add_enabled_ui(!coming, |ui| button(ui, tr("Download…"))).inner;
                    named(&press, label(tr("Download…")));
                    if press.clicked() {
                        self.asking = Some(Asking::Download(id.to_string()));
                    }
                } else if kind != "server" {
                    let press = button(ui, tr("Remove"));
                    named(&press, label(tr("Remove")));
                    if press.clicked() {
                        act = Some(Act::Run("embeddings.remove", json!({"model": id})));
                    }
                }
                if kind == "offered" {
                    let size = fill(tr("{n} MB"), &[("n", &number(model, "megabytes"))]);
                    ui.hyperlink_to(text(model, "licence"), text(model, "page"));
                    ui.weak(size);
                }
            });
        });
        ui.indent(("model", id), |ui| match kind {
            "offered" => ui.weak(tr(text(model, "why"))),
            "server" if !here => ui.weak(tr("Its connector is gone: the notes' words are used")),
            _ => ui.weak(text(model, "place")),
        });
        if self.asking == Some(Asking::Download(id.to_string())) {
            act = self.ask(ui).or(act);
        }
        act
    }

    /// The question that waits, its words and its two buttons.
    fn ask(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        let asking = self.asking.clone()?;
        let mut act = None;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_max_width(TEXT_WIDTH.min(ui.available_width()));
            let yes = match &asking {
                Asking::Download(_) => {
                    ui.strong(tr("This goes out on the network"));
                    ui.label(tr("The model comes from Hugging Face, which sees your IP address and the time of the request, and may keep them. Pyrite sends nothing else. Your notes stay on this computer."));
                    ui.hyperlink_to(tr("Hugging Face's privacy statement"), PRIVACY_STATEMENT);
                    tr("Download")
                }
                Asking::Server(model, address) => {
                    ui.strong(tr("Your notes will be sent to this server"));
                    ui.label(fill(tr("The text of every note of this vault goes to {address}, again when a note changes. If it isn't on this computer, whoever runs it can read them. This vault only."), &[("address", address)]));
                    ui.label(tr("What you search for by meaning goes there too."));
                    ui.weak(model);
                    tr("Send the notes")
                }
            };
            ui.horizontal(|ui| {
                if button(ui, tr("Cancel")).clicked() {
                    self.asking = None;
                }
                if button(ui, yes).clicked() {
                    self.asking = None;
                    act = Some(match asking {
                        Asking::Download(model) => {
                            Act::Run("embeddings.download", json!({"model": model, "acceptNetwork": true}))
                        }
                        Asking::Server(model, _) => {
                            Act::Run("embeddings.use", json!({"model": model, "acceptSending": true}))
                        }
                    });
                }
            });
        });
        act
    }

    /// Another model: by its name, from a folder, from a server.
    fn others(&mut self, ui: &mut egui::Ui, set: &Value, offers: &Offers) -> Option<Act> {
        let mut act = None;
        ui.horizontal_wrapped(|ui| {
            if button(ui, tr("From Hugging Face…")).clicked() {
                (self.named, self.served, self.focus) = (Some(String::new()), None, true);
            }
            if button(ui, tr("From a folder…")).clicked() {
                act = Some(Act::Run("embeddings.addFolder", json!({})));
            }
            if button(ui, tr("From a server…")).clicked() {
                (self.named, self.served) = (None, Some(Default::default()));
            }
        });
        if self.named.is_some() {
            self.by_name(ui);
        } else if self.served.is_some() {
            act = self.by_server(ui, set, offers).or(act);
        }
        // (That of a model of the list is under it.)
        let listed =
            |id: &String| at(set, "models").as_array().is_some_and(|m| m.iter().any(|m| text(m, "model") == id));
        if !matches!(&self.asking, Some(Asking::Download(id)) if listed(id)) {
            act = self.ask(ui).or(act);
        }
        act
    }

    fn by_name(&mut self, ui: &mut egui::Ui) {
        let Some(typed) = &mut self.named else { return };
        ui.weak(tr(
            "Its name at the top of its page: BERT, RoBERTa, XLM-RoBERTa, ModernBERT or Model2Vec, up to 2 GB.",
        ));
        let edit = egui::TextEdit::singleline(typed)
            .id(egui::Id::new("model-on-the-hub"))
            .hint_text("intfloat/multilingual-e5-small")
            .desired_width(FIELD_WIDTH);
        let field = ui.add(crate::mirror::field(edit));
        if std::mem::take(&mut self.focus) {
            field.request_focus();
        }
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let mut close = false;
        ui.horizontal(|ui| {
            let ready = !typed.trim().is_empty();
            if (ui.add_enabled_ui(ready, |ui| button(ui, tr("Download…"))).inner.clicked() || enter) && ready {
                self.asking = Some(Asking::Download(typed.trim().to_string()));
                close = true;
            }
            close |= button(ui, tr("Close")).clicked();
        });
        if close {
            self.named = None;
        }
    }

    fn by_server(&mut self, ui: &mut egui::Ui, set: &Value, offers: &Offers) -> Option<Act> {
        let mut act = None;
        let connectors: Vec<ConnectorRow> = serde_json::from_value(at(set, "connectors").clone()).unwrap_or_default();
        let (connector, typed) = self.served.as_mut()?;
        ui.weak(tr("A server of the assistant's connectors that gives embeddings, as Ollama does."));
        ui.horizontal_wrapped(|ui| {
            for c in &connectors {
                if ui.selectable_label(*connector == c.name, &c.name).clicked() {
                    (*connector, self.focus) = (c.name.clone(), true);
                }
            }
            // A phone runs no server of its own.
            let missing = |address: &str| !connectors.iter().any(|c| c.address == address);
            for (name, address) in LOCAL.iter().filter(|(_, a)| !cfg!(target_os = "android") && missing(a)) {
                if button(ui, &format!("+ {name}")).clicked() {
                    act = Some(Act::Run("chat.setConnector", json!({"name": name, "address": address})));
                    (*connector, self.focus) = ((*name).to_string(), true);
                }
            }
        });
        if let Some(server) = connectors.iter().find(|c| c.name == *connector) {
            match pick(ui, typed, offers.of(connector), |_| false, std::mem::take(&mut self.focus)) {
                Some(Picked::Model(name)) => {
                    self.asking = Some(Asking::Server(format!("{connector}/{name}"), server.address.clone()));
                    self.served = None;
                }
                Some(Picked::Nothing) => self.served = None,
                None => {}
            }
        }
        act
    }
}

/// A button among others of the same words, told apart for who hears the window rather than sees it.
fn named(button: &egui::Response, label: String) {
    button.widget_info(move || egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
}

/// How far the model on its way is, how far the notes are read, what went wrong.
fn progress(ui: &mut egui::Ui, set: &Value) -> Option<Act> {
    let mut act = None;
    let coming = at(set, "coming");
    if !coming.is_null() {
        let (done, all) = (number(coming, "done"), number(coming, "all"));
        ui.horizontal(|ui| {
            ui.spinner();
            let name = text(coming, "model");
            // The small files first, whose size says nothing; then the model is tried.
            ui.label(name);
            if all > 0 && done < all {
                let count = format!("{} / {}", done / 1_000_000, all / 1_000_000);
                ui.weak(fill(tr("{n} MB"), &[("n", &count)]));
            }
            if button(ui, tr("Cancel")).clicked() {
                act = Some(Act::Stop);
            }
        });
    }
    let reading = at(set, "reading");
    if number(reading, "all") > 0 {
        let count = [("n", number(reading, "done")), ("all", number(reading, "all"))];
        ui.label(fill(tr("The model reads the notes: {n} of {all}"), &count.each_ref().map(|(k, v)| (*k, v as _))));
    }
    if let Some(problem) = at(set, "problem").as_str() {
        ui.colored_label(ui.visuals().error_fg_color, problem);
    }
    act
}
