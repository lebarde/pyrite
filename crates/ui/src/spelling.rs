//! The dictionary download's dialog. It goes on the network, so it says so first: where the
//! files come from, what the host sees, and that Hunspell has nothing to do with it. Cancel has
//! the focus: Enter alone goes nowhere. The download runs on its own thread.

use std::sync::mpsc::{Receiver, channel};

use egui::{Align2, Key, Modifiers};
use pyrite_engine::dictionaries::{self, CATALOG, PRIVACY_STATEMENT};
use pyrite_i18n::tr;
use serde_json::json;

use crate::App;

/// The dialog's text column.
const WIDTH: f32 = 460.0;

/// The dialog, while it is open.
pub struct Download {
    /// The dictionary chosen.
    code: &'static str,
    /// The download going on: `Err` says what went wrong.
    running: Option<Receiver<Result<(), String>>>,
    problem: Option<String>,
}

impl Download {
    /// The dictionary for the window's language, else the first one.
    fn new() -> Self {
        let lang = pyrite_i18n::language().code();
        let entry = CATALOG.iter().find(|(c, _)| *c == lang).or(CATALOG.first());
        Download { code: entry.map_or("", |(c, _)| c), running: None, problem: None }
    }
}

/// The name of a dictionary of the catalog.
fn name_of(code: &str) -> &'static str {
    CATALOG.iter().find(|(c, _)| *c == code).map_or("", |(_, n)| n)
}

impl App {
    pub(crate) fn ask_download(&mut self) {
        self.download = Some(Download::new());
    }

    /// Show the dialog, follow the download.
    pub(crate) fn download_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.download.take() else { return };
        let mut done = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if let Some(result) = d.running.as_ref().and_then(|r| r.try_recv().ok()) {
            d.running = None;
            match result {
                Ok(()) => {
                    self.run("spell.toggleLanguage", json!({"language": d.code, "value": true}));
                    done = true;
                }
                Err(e) => d.problem = Some(e),
            }
        }
        let folder = self.session.spell.downloads();
        egui::Window::new(tr("Download Dictionary"))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                ui.set_max_width(WIDTH);
                egui::ComboBox::from_id_salt("dictionary").selected_text(name_of(d.code)).show_ui(ui, |ui| {
                    for (code, name) in CATALOG {
                        ui.selectable_value(&mut d.code, code, *name);
                    }
                });
                ui.add_space(8.0);
                ui.strong(tr("This goes out on the network"));
                ui.label(tr("The dictionary comes from a public collection on GitHub, a Microsoft service outside Pyrite's control. GitHub sees your IP address, your system's details and the time of the request, may keep them and may share them with Microsoft: this can amount to telemetry on their side. Pyrite sends nothing else, and goes online only when you ask here."));
                ui.label(tr("Hunspell, the format of these dictionaries, is a free spell-checking library: it runs no download service and has no part in this."));
                ui.label(tr("Each dictionary has its own licence, saved beside it."));
                ui.hyperlink_to(tr("GitHub's privacy statement"), PRIVACY_STATEMENT);
                if let Some(p) = &d.problem {
                    ui.colored_label(ui.visuals().error_fg_color, p);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let cancel = ui.button(tr("Cancel"));
                    self.dialog_focus.default_button("download", &cancel);
                    if cancel.clicked() {
                        done = true;
                    }
                    let ready = d.running.is_none() && folder.is_some();
                    if ui.add_enabled(ready, egui::Button::new(tr("Download"))).clicked()
                        && let Some(folder) = folder.clone()
                    {
                        let (send, receive) = channel();
                        let (code, ctx) = (d.code, ctx.clone());
                        d.problem = None;
                        d.running = Some(receive);
                        let work = move || {
                            let _ = send.send(dictionaries::download(code, &folder).map_err(|e| e.to_string()));
                            ctx.request_repaint();
                        };
                        #[cfg(not(target_arch = "wasm32"))]
                        std::thread::spawn(work);
                        #[cfg(target_arch = "wasm32")]
                        work();
                    }
                    if d.running.is_some() {
                        ui.spinner();
                        ui.label(tr("Downloading…"));
                    }
                });
            }));
        if done {
            self.dialog_focus.closed("download");
        } else {
            self.download = Some(d);
        }
    }
}
