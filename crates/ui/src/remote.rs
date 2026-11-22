//! The banner at the top of a note with pictures from the internet, while the vault's setting
//! asks first (`embed.externalImage`): how many there are, and the two answers, for this note
//! or always for the vault. Its count follows the note's edits, recounting only the lines that
//! changed.

use std::sync::Arc;

use pyrite_engine::model::{Block, Document};
use pyrite_engine::remote::{self, RemotePictures};
use pyrite_engine::style::Node;
use pyrite_i18n::tr;
use serde_json::json;

use crate::App;
use crate::look::{self, color};

/// The pictures from the internet of the active note, counted line by line.
#[derive(Default)]
pub struct RemoteCount {
    tab: u64,
    blocks: Vec<Arc<Block>>,
    counts: Vec<usize>,
    total: usize,
}

impl RemoteCount {
    /// How many pictures from the internet `doc`, tab `tab`'s note, embeds.
    pub fn of(&mut self, tab: u64, doc: &Document) -> usize {
        if tab != self.tab {
            *self = RemoteCount { tab, ..RemoteCount::default() };
        }
        let (old, new) = (&self.blocks, &doc.blocks);
        let same = |(a, b): &(&Arc<Block>, &Arc<Block>)| Arc::ptr_eq(a, b);
        let start = old.iter().zip(new).take_while(same).count();
        if start == old.len() && start == new.len() {
            return self.total;
        }
        let room = old.len().min(new.len()) - start;
        let end = old.iter().rev().zip(new.iter().rev()).take(room).take_while(same).count();
        let mut counts = Vec::with_capacity(new.len());
        counts.extend_from_slice(self.counts.get(..start).unwrap_or(&[]));
        counts.extend(new.get(start..new.len() - end).unwrap_or(&[]).iter().map(|b| remote::count_in_line(b)));
        counts.extend_from_slice(self.counts.get(self.counts.len() - end..).unwrap_or(&[]));
        self.total = counts.iter().sum::<usize>().min(remote::MAX_COUNTED);
        self.counts = counts;
        self.blocks = new.clone();
        self.total
    }
}

impl App {
    /// The banner, over the active note when it has pictures from the internet the setting
    /// keeps until asked.
    pub(crate) fn remote_banner(&mut self, ui: &mut egui::Ui, pane: u64) {
        let s = &self.session;
        let note =
            s.tab.graph_view.is_none() && s.tab.canvas.is_none() && s.tab.base.is_none() && s.tab.media.is_none();
        if !note || s.options.remote_pictures != RemotePictures::Ask || s.remote_allowed_here() || s.tab.path.is_none()
        {
            return;
        }
        let n = self.remote_count.of(s.tab.id, &s.tab.doc);
        if n == 0 {
            return;
        }
        let style = self.look.style(&[Node::with("banner", &["remote"])]);
        if style.hidden {
            return;
        }
        let text = if n == 1 {
            tr("This note shows a picture from the internet. Loading it tells its server your address.").to_string()
        } else {
            pyrite_i18n::fill(
                tr(
                    "This note shows {count} pictures from the internet. Loading them tells their servers your address.",
                ),
                &[("count", &n.to_string())],
            )
        };
        let mut asked = None;
        let r = egui::Panel::top(egui::Id::new(("remote-banner", pane)))
            .show_separator_line(false)
            .frame(look::frame(&style))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                    crate::icons::paint("globe", ui.painter(), r, color(style.color));
                    ui.label(egui::RichText::new(text).color(color(style.color)));
                    if ui.button(tr("Show them")).clicked() {
                        asked = Some(json!({}));
                    }
                    if ui.button(tr("Always for this vault")).clicked() {
                        asked = Some(json!({"always": true}));
                    }
                });
            });
        look::paint_borders(&ui.ctx().layer_painter(r.response.layer_id), r.response.rect, &style);
        if let Some(params) = asked {
            self.run("embed.externalImage", params);
        }
    }
}
