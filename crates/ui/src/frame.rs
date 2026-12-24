//! One frame of the window, top to bottom: get ready ([`App::ready`]), take the keyboard, place
//! the bars and the side panels around the panes, draw the panes, then what floats over them.
//!
//! The order matters. egui places panels as they are declared, so the outer ones come first;
//! what a panel asks for runs after the panels are drawn, never in the middle of a frame that
//! still reads the session; the title bar is drawn last of the bars, once the panes said where
//! their tabs go. Each step is short enough to read in one go; the frame itself is the list.

use egui::Color32;
use pyrite_engine::appearance::FontRole;
use pyrite_engine::render::Mode;
use pyrite_engine::style::transition::Animated;
use pyrite_engine::style::{ComputedStyle, Node};
use pyrite_engine::{LeftView, RightView};
use pyrite_i18n::tr;
use serde_json::json;

use crate::look::{self, color};
use crate::mirror;
use crate::panes::PaneAsks;
use crate::shell::{self, Ask};
use crate::{App, TabAsk, dock, graph, lightbox, panels, tabs, titlebar};

/// The width a side panel opens with, and the least it can be dragged to.
const LEFT_PANEL: f32 = 230.0;
const RIGHT_PANEL: f32 = 220.0;
const PANEL_MIN: f32 = 140.0;
/// A window narrower than this (a phone's: 360 to 430 points) shows the side panels as
/// drawers over the panes, as Obsidian does on a phone.
pub(crate) const COMPACT: f32 = 600.0;
/// Largest side of a picture copied to the clipboard, in pixels.
const COPIED_SIDE: u32 = 8192;
/// The widest a drawer opens in a window wider than high (a phone turned sideways, or a split
/// screen), and its share of such a window's width (Obsidian's 83 % on a phone): the note shows
/// beside it, dimmed, and a touch on it closes the drawer.
const DRAWER: f32 = 400.0;
/// How far the note scrolls in a frame, down or up, before a narrow window's bars hide or
/// show again, in points (a finger's tremble doesn't).
const SCROLL_TURN: f32 = 4.0;
/// How much pinch or Ctrl+wheel (a factor) makes the text a pixel larger (its inverse smaller).
const FONT_PINCH_STEP: f32 = 1.1;
/// How long a notice shows, in seconds (the time to press Back again, too).
const NOTICE_TIME: f64 = 2.0;
/// How long the status bar keeps its message, in seconds: an error goes by itself, as a toast.
const STATUS_TIME: f64 = 10.0;
/// How far under the top of the window a notice shows, in points (under the title).
const NOTICE_TOP: f32 = 48.0;
const DRAWER_SHARE: f32 = 0.83;

/// A drawer's size, all the height of the room the system leaves: a phone held upright, all
/// its width (the owner's request, 2026-11-24: long names show); in a wider window, its share of
/// the width, up to `DRAWER`.
pub(crate) fn drawer_size(ctx: &egui::Context) -> egui::Vec2 {
    let room = ctx.content_rect();
    let width = if room.height() > room.width() { room.width() } else { (room.width() * DRAWER_SHARE).min(DRAWER) };
    egui::vec2(width, room.height())
}

/// What the panes asked for while they were drawn.
#[derive(Default)]
pub(crate) struct Asks {
    pub(crate) tab: Option<TabAsk>,
    pub(crate) empty: Option<&'static str>,
    pub(crate) graph: Option<graph::GraphAsk>,
}

/// A panel's borders, painted over it once it is placed (egui frames have one stroke for all
/// sides).
fn borders(ctx: &egui::Context, r: &egui::Response, s: &ComputedStyle) {
    look::paint_borders(&ctx.layer_painter(r.layer_id), r.rect, s);
}

/// What panels have in common: no line of egui's own. `display: none` in the theme removes a
/// panel: callers check `hidden` first.
pub(crate) fn panel(p: egui::Panel) -> egui::Panel {
    p.show_separator_line(false)
}

/// The largest side of a custom app icon, in pixels.
const ICON_SIDE: u32 = 256;

/// The right panel's id, at its usual width.
const RIGHT: &str = "backlinks";

impl App {
    /// Draw the whole window, in the room the system leaves it (a phone's status and
    /// navigation bars take some: egui's `content_rect`; the whole window on a computer).
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let (room, whole) = ui.ctx().input(|i| (i.content_rect(), i.viewport_rect()));
        if room == whole {
            self.window(ui);
            return;
        }
        // Under the bars, the note's background rather than nothing.
        ui.painter().rect_filled(ui.max_rect(), 0.0, color(self.look.style(&[]).background));
        ui.scope_builder(egui::UiBuilder::new().max_rect(room).id_salt("window"), |ui| self.window(ui));
    }

    fn window(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Which terminals this frame will paint is settled when it ends, once the panes and the
        // windows besides this one have drawn theirs.
        self.terminals_begin_frame();
        self.ready(&ctx);
        self.input(&ctx);
        self.keyboard_owner(&ctx);
        let asks = self.places(ui, &ctx);
        // (Read for the next frame: the modules' own draw what they have meanwhile.)
        self.editor.drawings.follow(&ctx, &mut self.session);
        self.refresh_suggestions();
        self.suggestions(&ctx);
        self.answer(asks);
        self.tab_drop(&ctx);
        if let Some((target, new_tab)) = self.preview.frame(&ctx, &mut self.look, &mut self.session, self.now) {
            self.run("link.followLink", json!({"target": target, "newTab": new_tab}));
        }
        self.title_left(&ctx, false);
        self.notice(&ctx);
        self.windows(&ctx);
        self.separate_windows(&ctx);
        // Every pane and separate window has painted its terminals: the ones it painted keep
        // asking for frames, the other started terminals stop until their tab shows again.
        self.terminals_end_frame();
        self.hand_over(&ctx);
        self.look.atlas_used(&ctx);
        self.follow_typing(&ctx);
        self.look.end_frame(&ctx);
        // Last, once every widget (egui's own included) chose the pointer's shape.
        ctx.output_mut(|o| o.cursor_icon = look::portable_cursor(o.cursor_icon));
    }

    /// The keys, the fingers and the window's own events, before anything is drawn.
    fn input(&mut self, ctx: &egui::Context) {
        self.back_button(ctx);
        self.ask_before_quitting(ctx);
        self.settle_row();
        if self.keyboard_is_free(ctx) && self.session.tab.terminal.is_some() {
            self.terminal_keyboard(ctx);
        } else if self.keyboard_is_free(ctx) {
            self.keyboard(ctx);
        } else if !self.dialog_open() {
            self.field_shortcuts(ctx);
        }
        self.window_request(ctx);
        self.draw_map(ctx);
        self.resize_edges(ctx);
        self.swipe(ctx);
        self.quick_font_size(ctx);
        // The first frame: starting took this long (Settings › General › Slow startup alert).
        if !std::mem::replace(&mut self.started, true) {
            self.startup_alert(pyrite_engine::log::since_start());
        }
    }

    /// Whose the keyboard is: the note's, or a field's or a dialog's; and when a phone's soft
    /// keyboard waits for a touch.
    fn keyboard_owner(&mut self, ctx: &egui::Context) {
        // Focus on Editor: a field that has the keyboard lets it go, and the note takes it.
        if std::mem::take(&mut self.focus_editor) {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
            self.editor.take_keyboard();
        }
        // After the swipe, which may have opened the palette (the quick action).
        self.editor.keyboard_taken = !self.keyboard_is_free(ctx);
        // A field or a dialog that takes the keys releases the phone's keyboard: it comes back
        // only on a touch of the note, not when they close.
        if self.editor.keyboard_taken {
            self.editor.touched = false;
        }
        // Another tab's note (opened, switched to, a terminal's closed) waits for a touch too.
        if self.shown_tab != Some(self.session.tab.id) {
            self.shown_tab = Some(self.session.tab.id);
            self.editor.touched = false;
        }
    }

    /// Each thing at its place: the bars, the side panels, the panes in the room left; what
    /// they ask for.
    fn places(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> Asks {
        let focus = self.session.focus_mode();
        self.top_strips.clear();
        self.drops = tabs::Drops::default();
        self.title_room = None;
        self.title_rect = None;
        if !focus && !(self.compact && self.bars_hidden) {
            self.title_bar_place(ui, ctx);
            self.status_bar(ui, ctx);
            self.docked_navbar(ui);
        }
        self.side_room = ui.available_rect_before_wrap();
        if !focus && !self.compact {
            self.ribbon(ui, ctx);
            self.side_panels(ui, ctx);
        }
        let asks = self.panes(ui, ctx, focus);
        self.follow_the_scroll(ctx);
        if !focus && self.compact {
            self.drawers(ctx);
            let room = self.note_room.take();
            self.floating_navbar(ctx, room);
        }
        if let Some(rect) = self.title_rect {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt("titlebar"), |ui| self.titlebar(ui));
        }
        asks
    }

    /// What the commands run in this frame leave to the system: a folder to choose, an address
    /// to open, a text or a picture to copy.
    fn hand_over(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.session.choose_vault) {
            self.browse(None);
        }
        if let Some(url) = self.session.pending_url.take() {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        if let Some((text, html)) = self.copied.take() {
            // With its HTML where the app can put both; else the text alone.
            let both = html.zip(self.copy_html).is_some_and(|(html, copy)| copy(&text, &html));
            if !both {
                ctx.copy_text(text);
            }
        }
        if let Some(path) = self.copy_picture.take() {
            match lightbox::picture(&self.session, &path, COPIED_SIDE) {
                Ok(image) => ctx.copy_image(image),
                Err(e) => self.session.status = e,
            }
        }
    }

    /// Before anything is drawn: the fonts, the outside world (files changed, the autosave's
    /// time, files dropped), the theme, what the session wants of the window.
    fn ready(&mut self, ctx: &egui::Context) {
        self.ready_fonts(ctx);
        self.now = ctx.input(|i| i.time);
        self.status_clock(ctx);
        self.check_outside_changes(ctx);
        self.autosave(ctx);
        self.attach_dropped_files(ctx);
        self.follow_frame_style(ctx);
        self.follow_app_icon(ctx);
        self.follow_sound(ctx);
        self.follow_recording(ctx);
        self.follow_chat(ctx);
        self.follow_system_scheme(ctx);
        self.look.start_frame(ctx);
        self.look.sync(self.session.appearance.theme());
        self.look.apply_visuals(ctx);
        self.follow_the_width(ctx);
        // Full screen follows the session (F11, `workspace.toggleFullscreen`).
        if self.session.workspace.fullscreen != self.fullscreen {
            self.fullscreen = self.session.workspace.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        // Above the other windows (`window.toggleAlwaysOnTop`).
        if self.session.workspace.on_top != self.on_top {
            self.on_top = self.session.workspace.on_top;
            let level = if self.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
        }
        // The whole window's zoom (`app.zoomIn`, `app.zoomOut`, `app.zoomReset`).
        let zoom = self.session.appearance.zoom;
        if (ctx.zoom_factor() - zoom).abs() > 0.001 {
            ctx.set_zoom_factor(zoom);
        }
        let focus = self.session.focus_mode();
        self.editor.dim = focus && self.session.options.focus_dim;
        self.editor.typewriter = focus && self.session.options.focus_typewriter;
        self.session.keys.view_rows = self.editor.rows_in_view();
        self.tell_the_keymap_the_screen();
        self.editor.block_caret = self.session.options.keymap != pyrite_engine::keymap::Keymap::Default
            && self.session.keys.mode == pyrite_engine::keymap::Mode::Normal;
    }

    /// A keymap's screen motions (`H`, `gj`) need what the window shows: the lines in view,
    /// and the rows on screen around the caret (from the last frame's layout).
    fn tell_the_keymap_the_screen(&mut self) {
        if self.session.options.keymap == pyrite_engine::keymap::Keymap::Default || self.session.keys.mode.types() {
            return;
        }
        // Found again at each frame (two lookups in the caret's laid-out line): an edit that
        // leaves the caret where it was can still change how its line wraps.
        let from = self.session.tab.sel.focus;
        let (row_down, row_up) = self.editor.rows_around(&self.session.tab.doc, from);
        self.session.keys.screen =
            pyrite_engine::keymap::Screen { lines: self.editor.lines_in_view(), from, row_down, row_up };
    }

    /// Fonts installed now are usable from the next frame on; a system font the settings name
    /// is read when first asked for.
    fn ready_fonts(&mut self, ctx: &egui::Context) {
        if self.fonts_installed {
            self.look.fonts_ready = true;
        } else {
            look::install_fonts(ctx);
            // The window's zoom is the session's (`app.zoomIn`, its keys and setting), not egui's own.
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
            self.fonts_installed = true;
            ctx.request_repaint();
        }
        if self.look.fonts_ready {
            let settings = &self.session.appearance.settings;
            // Every family the roles list: the first the system has is the one drawn.
            let wanted: Vec<&str> = FontRole::ALL
                .iter()
                .flat_map(|r| settings.fonts(*r))
                // The terminals' too.
                .chain(&self.session.terminals.settings.fonts)
                .map(String::as_str)
                .filter(|f| !pyrite_engine::system_fonts::BUNDLED.contains(f))
                .collect();
            self.look.sync_fonts(ctx, &wanted);
        }
        self.look.watch_atlas(ctx);
    }

    /// The window's frame follows Settings › Appearance › Window frame style: Pyrite's own
    /// title bar where the window can do without the system's (the desktop app), else the
    /// system's.
    fn follow_frame_style(&mut self, ctx: &egui::Context) {
        if !self.own_frame {
            return;
        }
        let frameless = !self.session.appearance.native_frame;
        if frameless != self.frameless {
            self.frameless = frameless;
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(!frameless));
        }
    }

    /// The window's icon follows Settings › Appearance › Custom app icon: the vault's picture
    /// chosen, else Pyrite's (the desktop app's windows only).
    fn follow_app_icon(&mut self, ctx: &egui::Context) {
        if !self.own_frame {
            return;
        }
        let wanted = self.session.appearance.app_icon.clone();
        if self.icon_shown.as_ref() == Some(&wanted) {
            return;
        }
        self.icon_shown = Some(wanted.clone());
        let picture = wanted.and_then(|path| lightbox::picture(&self.session, &path, ICON_SIDE).ok());
        let icon = picture.map(|img| {
            let rgba = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
            let [width, height] = img.size.map(|side| u32::try_from(side).unwrap_or(0));
            std::sync::Arc::new(egui::IconData { rgba, width, height })
        });
        if let Some(icon) = icon.or_else(|| self.default_icon.clone()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(icon)));
        }
    }

    /// Files dropped on the window become attachments, embedded at the caret.
    fn attach_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect()
        });
        for path in dropped {
            if self.session.vault_root.is_some() && !self.shows_empty_tab() && self.session.tab.graph_view.is_none() {
                self.run("file.addAttachment", json!({"source": path}));
                self.editor.reveal = true;
            }
        }
    }

    /// Whether keys are the note's: no dialog is open, and no text field of a panel (search,
    /// properties) has them.
    fn keyboard_is_free(&self, ctx: &egui::Context) -> bool {
        !self.dialog_open() && !ctx.egui_wants_keyboard_input()
    }

    /// Whether one of the window's dialogs is open (the palette, the settings, a question…).
    pub(crate) fn dialog_open(&self) -> bool {
        !(self.palette.is_none()
            && self.settings.is_none()
            && self.confirm_delete.is_none()
            && self.confirm_merge.is_none()
            && self.confirm_split.is_none()
            && self.confirm_replace.is_none()
            && self.question.is_none()
            && self.download.is_none()
            && self.export_pdf.is_none()
            && self.rename.is_none()
            && !self.files_access_asking()
            && self.session.disk.conflict.is_none()
            && self.picker.is_none()
            && self.help.is_none()
            && self.release_notes.is_none()
            && self.lightbox.is_none()
            && self.session.presentation.is_none()
            && !self.editor.caret_menu.is_open()
            && self.table_picker.is_none()
            && self.confirm_close.is_none()
            && self.history.is_none()
            && !self.agent_window)
    }

    /// The system's Back button (a phone's), as in Obsidian on a phone: it closes what is open
    /// over the note (a drawer, a menu, a dialog) as Escape does; then, on a phone, the text
    /// bar's ⋮ list and the selection; else it goes back in the tab; else, on a touch screen, it
    /// leaves the app (on a computer, a keyboard's Back key stops there).
    fn back_button(&mut self, ctx: &egui::Context) {
        if !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::BrowserBack)) {
            return;
        }
        let over = self.dialog_open()
            || self.drawers_open != (false, false)
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some());
        if over {
            ctx.input_mut(|i| {
                let modifiers = egui::Modifiers::NONE;
                i.events.push(egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                });
            });
            return;
        }
        // On a phone, the text bar's ⋮ list, then the selection under it, go before the tab.
        if self.editor.keyboard_on_touch {
            if self.editor.close_text_bar_menu(self.session.tab.sel) {
                return;
            }
            let sel = self.session.tab.sel;
            if !sel.is_collapsed() {
                self.run("select.set", json!({"anchor": sel.focus, "focus": sel.focus}));
                return;
            }
        }
        let can_go_back = self.session.registry().get("nav.back").is_some_and(|c| (c.enabled)(&self.session).is_none());
        if can_go_back {
            self.run("nav.back", json!({}));
        } else if self.editor.keyboard_on_touch {
            // Twice to leave, as Obsidian on a phone (#35, M6): the first press says so.
            let again = tr("Press Back again to exit").to_string();
            if self.notice.as_ref().is_some_and(|(text, until)| *text == again && self.now < *until) {
                self.notice = None;
                self.run("window.close", json!({}));
            } else {
                self.notice = Some((again, self.now + NOTICE_TIME));
            }
        }
    }

    /// The status bar's message goes after [`STATUS_TIME`] seconds, counted from when it was
    /// first shown: a message set again after it went starts its time anew.
    fn status_clock(&mut self, ctx: &egui::Context) {
        if self.session.status.trim().is_empty() {
            self.status_seen = (String::new(), self.now);
            return;
        }
        if self.status_seen.0 != self.session.status {
            self.status_seen = (self.session.status.clone(), self.now);
        }
        let until = self.status_seen.1 + STATUS_TIME;
        if self.now >= until {
            self.session.status.clear();
            self.status_seen = (String::new(), self.now);
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - self.now));
        }
    }

    /// The notice, over the top of the window (a phone's toast: a pill, as Obsidian's), until
    /// its time is up.
    fn notice(&mut self, ctx: &egui::Context) {
        let Some((text, until)) = &self.notice else { return };
        if self.now >= *until {
            self.notice = None;
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - self.now));
        let style = self.look.style(&[Node::new("notice")]);
        if style.hidden {
            return;
        }
        let (font, ink) = (self.look.font(&style), color(style.color));
        egui::Area::new(egui::Id::new("notice"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, NOTICE_TOP))
            .interactable(false)
            .show(ctx, |ui| {
                look::frame(&style).show(ui, |ui| ui.label(egui::RichText::new(text.as_str()).font(font).color(ink)))
            });
    }

    /// The title bar's place, across the window; it is drawn once the panes are, so that the
    /// tabs of those along the top go in it, over them.
    fn title_bar_place(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let style = self.look.style(&[titlebar::TITLEBAR]);
        if style.hidden {
            return;
        }
        let r = panel(egui::Panel::top("titlebar"))
            .resizable(false)
            .exact_size(self.titlebar_height())
            .frame(egui::Frame::NONE.fill(color(style.background)))
            .show(ui, |ui| ui.max_rect());
        borders(ctx, &r.response, &style);
        self.title_room = Some(self.title_room(r.inner));
        self.title_rect = Some(r.inner);
    }

    fn status_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let style = self.look.style(&[Node::new("statusbar")]);
        if style.hidden {
            return;
        }
        let r = panel(egui::Panel::bottom("status")).frame(look::frame(&style)).show(ui, |ui| {
            let rtl = mirror::window();
            mirror::from_right(ui, rtl, |ui| {
                ui.horizontal(|ui| {
                    let (c, f) = (color(style.color), self.look.font(&style));
                    self.recording_status(ui, f.clone());
                    let mode = crate::mode_label(self.session.appearance.mode);
                    let mut mode_shown = false;
                    for (i, part) in self.status_parts().into_iter().enumerate() {
                        if i > 0 {
                            ui.separator();
                        }
                        let label = egui::Label::new(egui::RichText::new(&part).color(c).font(f.clone()));
                        // The view's name, once (as Obsidian's editing status): a click picks another.
                        if part == mode && !mode_shown {
                            mode_shown = true;
                            let r = ui.add(label.selectable(false).sense(egui::Sense::click()));
                            self.mode_menu(&r.on_hover_text(tr("Change the view")));
                        } else {
                            ui.label(egui::RichText::new(part).color(c).font(f.clone()));
                        }
                    }
                    // A touch screen has no keyboard to teach.
                    if self.session.appearance.hints && !self.look.finger {
                        self.hints(ui);
                    }
                })
            });
        });
        borders(ctx, &r.response, &style);
    }

    /// The status bar's view menu: Live Preview, Source, Reading, the one shown checked.
    fn mode_menu(&mut self, r: &egui::Response) {
        let now = self.session.appearance.mode;
        let mut chosen = None;
        crate::menu::show(egui::Popup::menu(r), |ui| {
            for (mode, name, icon) in [
                (Mode::LivePreview, "livePreview", "edit"),
                (Mode::Source, "source", "code"),
                (Mode::Reading, "reading", "read"),
            ] {
                let hint = if mode == now { "✓" } else { "" };
                if crate::menu::item(ui, &mut self.look, icon, crate::mode_label(mode), hint, &[], true).clicked() {
                    chosen = Some(name);
                }
            }
        });
        if let Some(name) = chosen {
            self.run("workspace.setViewMode", json!({"mode": name}));
        }
    }

    /// The ribbon, under the left panel's toggle; it stays when the panel is collapsed.
    fn ribbon(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let style = self.look.style(&[Node::new("toolbar")]);
        if style.hidden || !self.session.appearance.ribbon {
            return;
        }
        let r = panel(mirror::side("toolbar", true))
            .resizable(false)
            .exact_size(self.ribbon_width())
            .frame(look::frame(&style))
            .show(ui, |ui| mirror::from_right(ui, mirror::window(), |ui| self.toolbar(ui)));
        borders(ctx, &r.response, &style);
    }

    /// The left and right panels, and what they ask for.
    fn side_panels(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let layout = self.session.workspace;
        let left = self.left_panel(ui, ctx, layout.left_sidebar);
        let mut graph_ask = None;
        let right = self.right_panel(ui, ctx, layout.right_sidebar, &mut graph_ask);
        self.slide_commands();
        if let Some(ask) = left.or(right) {
            self.panel_ask(ask);
        }
        if let Some(ask) = graph_ask {
            self.graph_ask(ask);
        }
        self.chat_ask();
    }

    /// The left panel, `open` or not: it slides in and out, the panes following its edge.
    fn left_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, mut open: bool) -> Option<Ask> {
        let style = self.look.style(&[shell::EXPLORER]);
        if style.hidden {
            return None;
        }
        let r = panel(mirror::side("files", true))
            .resizable(true)
            .default_size(LEFT_PANEL)
            .min_size(PANEL_MIN)
            .drag_to_open(false)
            .frame(look::frame(&style))
            .show_collapsible(ui, &mut open, |ui| self.left_contents(ui))?;
        borders(ctx, &r.response, &style);
        r.inner
    }

    /// What the left panel shows, docked or as a drawer.
    fn left_contents(&mut self, ui: &mut egui::Ui) -> Option<Ask> {
        mirror::from_right(ui, mirror::window(), |ui| {
            // At the bottom: the vault switcher, Help, Settings.
            let room = ui.clip_rect();
            panel(egui::Panel::bottom("files-footer"))
                .frame(egui::Frame::NONE.inner_margin(egui::Margin { top: 6, ..Default::default() }))
                .show(ui, |ui| {
                    // While the panel slides, a panel within it would show past its edge.
                    ui.shrink_clip_rect(room);
                    mirror::from_right(ui, mirror::window(), |ui| self.left_footer(ui));
                });
            let switch = panels::left_switcher(ui, &mut self.look, &self.session);
            let (look, s) = (&mut self.look, &mut self.session);
            let view = match s.workspace.left_view {
                LeftView::Files => self.explorer.show(ui, look, s),
                LeftView::Search => self.search.show(ui, look, s),
                LeftView::Tags => self.tags_pane.show(ui, look, s),
                LeftView::Bookmarks => self.bookmarks.show(ui, look, s),
                LeftView::Extension(id) => {
                    panels::extension(ui, look, s, &mut self.editor.drawings, shell::EXPLORER, id.0)
                }
            };
            switch.or(view)
        })
    }

    /// `graph_ask`: what the local graph asks for, which isn't a panel's kind of ask.
    /// The right panel, `open` or not: it slides in and out, and from one width to the other.
    fn right_panel(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        open: bool,
        graph_ask: &mut Option<graph::GraphAsk>,
    ) -> Option<Ask> {
        let style = self.look.style(&[shell::BACKLINKS]);
        if style.hidden {
            return None;
        }
        let wide = self.chat_is_wide();
        // Closed, of its usual width, wide: what moves is the way from one to the next, not the
        // width, which a drag of its edge changes at once.
        let stage = if !open {
            0.0
        } else if wide {
            2.0
        } else {
            1.0
        };
        let id = egui::Id::new(("right-stage", self.side_jumps));
        let moved = self.look.moved(id, Animated::Width, stage, &style);
        if moved.moving {
            return self.right_panel_moving(ui, ctx, moved.value, stage, graph_ask);
        }
        if !open {
            return None;
        }
        let (id, width) = if wide { (dock::WIDE, self.wide_width(ctx)) } else { (RIGHT, RIGHT_PANEL) };
        let r = panel(mirror::side(id, false))
            .resizable(true)
            .default_size(width)
            .min_size(PANEL_MIN)
            .frame(look::frame(&style))
            .show(ui, |ui| self.right_contents(ui, graph_ask));
        borders(ctx, &r.response, &style);
        r.inner
    }

    /// The right panel on its way to `stage`, being at `at`. What it shows is laid out once, as
    /// wide as it will be, and cut at the panel's edge.
    fn right_panel_moving(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        at: f32,
        stage: f32,
        graph_ask: &mut Option<graph::GraphAsk>,
    ) -> Option<Ask> {
        let style = self.look.style(&[shell::BACKLINKS]);
        let frame = look::frame(&style);
        let usual = egui::PanelState::load(ctx, egui::Id::new(RIGHT)).map_or(RIGHT_PANEL, |p| p.outer_rect.width());
        let wide = self.wide_width(ctx);
        let width = |stage: f32| if stage < 1.0 { usual * stage } else { usual + (wide - usual) * (stage - 1.0) };
        let margins = frame.total_margin().sum().x;
        let inside = width(stage.max(at).max(1.0)) - margins;
        // An id of its own: egui keeps the width each id last had.
        let r = panel(mirror::side("right-moving", false))
            .resizable(false)
            .exact_size(width(at).max(margins + 1.0))
            .frame(frame)
            .show(ui, |ui| {
                let mut room = ui.max_rect();
                let edge = ui.clip_rect().intersect(room);
                ui.allocate_rect(room, egui::Sense::hover());
                if mirror::window() {
                    room.min.x = room.max.x - inside;
                } else {
                    room.max.x = room.min.x + inside;
                }
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(room));
                ui.set_clip_rect(edge);
                self.right_contents(&mut ui, graph_ask)
            });
        borders(ctx, &r.response, &style);
        r.inner
    }

    /// What the right panel shows, docked or as a drawer.
    fn right_contents(&mut self, ui: &mut egui::Ui, graph_ask: &mut Option<graph::GraphAsk>) -> Option<Ask> {
        let current = self.explorer.current().map(str::to_string);
        mirror::from_right(ui, mirror::window(), |ui| {
            let switch = panels::right_switcher(ui, &mut self.look, &self.session);
            let (look, s) = (&mut self.look, &mut self.session);
            let view = match s.workspace.right_view {
                RightView::Backlinks => self.backlinks.show(ui, look, s, current.as_deref()),
                // A PDF's outline and thumbnails, else the note's headings.
                RightView::Outline => match self.media_view.outline(ui, look, s) {
                    Some(asks) => asks.into_iter().next().map(|crate::media::MediaAsk::Run(id, p)| Ask::Run(id, p)),
                    None => panels::outline(ui, look, s),
                },
                RightView::Properties => self.properties.show(ui, look, s),
                RightView::Outgoing => self.outgoing.show(ui, look, s, current.as_deref()),
                RightView::Related => self.related.show(ui, look, s, current.as_deref()),
                RightView::Footnotes => panels::footnotes(ui, look, s),
                RightView::Chat => self.chat.show(ui, look, s),
                RightView::Extension(id) => {
                    panels::extension(ui, look, s, &mut self.editor.drawings, shell::BACKLINKS, id.0)
                }
                RightView::LocalGraph => {
                    *graph_ask = self.side_graph.show_side(ui, look, s);
                    None
                }
            };
            switch.or(view)
        })
    }

    /// A window that becomes narrow (a phone's, from its first frame) closes its side panels:
    /// they would hide the note; they open again as drawers. On a touch screen the shorter
    /// side of the whole window decides, as Obsidian tells a phone from a tablet: a phone
    /// turned sideways keeps a phone's window, and the keyboard (which takes from the room,
    /// not the window) changes nothing.
    fn follow_the_width(&mut self, ctx: &egui::Context) {
        let side = if self.look.finger {
            let whole = ctx.input(|i| i.viewport_rect());
            whole.width().min(whole.height())
        } else {
            ctx.content_rect().width()
        };
        let compact = side < COMPACT;
        if compact && !self.compact {
            self.run("workspace.toggleLeftSidebar", json!({"value": false}));
            self.run("workspace.toggleRightSidebar", json!({"value": false}));
            self.drawers_open = (false, false);
        }
        self.compact = compact;
        crate::menu::set_sheets(ctx, compact);
    }

    /// On a narrow window, the open side panel as a drawer over the panes, along its edge:
    /// the ribbon at the left one's side; one drawer at a time (the one just opened); touching
    /// the note beside it, or Escape, closes it, and so does opening a note from it.
    fn drawers(&mut self, ctx: &egui::Context) {
        let w = self.session.workspace;
        // A window opened (Help or Settings from the drawer's foot, a question about a file):
        // the drawer, over everything, would hide it, and the swipes wait for it to close
        // (owner's bug on a phone, 2026-11-26). It goes, as in Obsidian.
        if self.dialog_open() && (w.left_sidebar || w.right_sidebar) {
            for (open, id) in
                [(w.left_sidebar, "workspace.toggleLeftSidebar"), (w.right_sidebar, "workspace.toggleRightSidebar")]
            {
                if open {
                    self.run(id, json!({"value": false}));
                }
            }
            self.drawers_open = (false, false);
        }
        let w = self.session.workspace;
        if w.left_sidebar && w.right_sidebar {
            // The one open before gives way.
            let close =
                if self.drawers_open.0 { "workspace.toggleLeftSidebar" } else { "workspace.toggleRightSidebar" };
            self.run(close, json!({"value": false}));
        }
        let w = self.session.workspace;
        self.drawers_open = (w.left_sidebar, w.right_sidebar);
        // Each slides in or out (a finger holds it, or it moves where it goes); one shows.
        let shown = (self.drawer_slides.0.frame(ctx, w.left_sidebar), self.drawer_slides.1.frame(ctx, w.right_sidebar));
        let (left, share) = match shown {
            (l, _) if l > 0.0 => (true, l),
            (_, r) if r > 0.0 => (false, r),
            _ => return,
        };
        let open = if left { w.left_sidebar } else { w.right_sidebar };
        let style = self.look.style(&[if left { shell::EXPLORER } else { shell::BACKLINKS }]);
        if style.hidden {
            return;
        }
        let room = ctx.content_rect();
        // A finger swiped back, over the drawer or beside it, closes it, even from a file row.
        self.swipe.rooms.push(room);
        let size = drawer_size(ctx);
        // Anchored to the edge of the room the system leaves (egui's areas place themselves
        // in it), the part not shown yet beyond it.
        let (anchor, away) = if left {
            (egui::Align2::LEFT_TOP, -(1.0 - share) * size.x)
        } else {
            (egui::Align2::RIGHT_TOP, (1.0 - share) * size.x)
        };
        let id = egui::Id::new(("drawer", left));
        let area = egui::Modal::default_area(id).anchor(anchor, egui::vec2(away, 0.0)).fade_in(false).constrain(false);
        let frame = look::frame(&style).corner_radius(0);
        let inside = size - frame.total_margin().sum();
        let mut graph_ask = None;
        // The note behind dims as the drawer comes.
        let dim = egui::Color32::from_black_alpha((100.0 * share) as u8);
        let shown = egui::Modal::new(id).area(area).frame(frame).backdrop_color(dim).show(ctx, |ui| {
            ui.set_min_size(inside);
            ui.set_max_size(inside);
            if left {
                let ribbon = self.look.style(&[Node::new("toolbar")]);
                if !ribbon.hidden && self.session.appearance.ribbon {
                    panel(egui::Panel::left("drawer-ribbon"))
                        .resizable(false)
                        .exact_size(self.ribbon_width())
                        .frame(egui::Frame::NONE)
                        .show(ui, |ui| self.toolbar(ui));
                }
                self.left_contents(ui)
            } else {
                self.right_contents(ui, &mut graph_ask)
            }
        });
        // Touched beside it, or Escape: it goes (unless it is going already).
        let close = shown.should_close() && open;
        let ask = shown.inner;
        // Opening a note (or making one, which opens it) closes the drawer: the note is wanted.
        let opens =
            matches!(ask, Some(Ask::Open(_) | Ask::OpenInNewTab(_) | Ask::NewNote(_) | Ask::Find(..) | Ask::Caret(_)))
                || matches!(&ask, Some(Ask::Widget(act, _)) if act.opens(&self.session));
        if opens {
            // A note opened shows itself; the keyboard waits for it to be touched.
            self.editor.touched = false;
        }
        if let Some(ask) = ask {
            self.panel_ask(ask);
        }
        if let Some(ask) = graph_ask {
            self.graph_ask(ask);
        }
        // The chat's own asks: the commands (which close the drawer), back to the note.
        self.chat_ask();
        if close || opens {
            let id = if left { "workspace.toggleLeftSidebar" } else { "workspace.toggleRightSidebar" };
            self.run(id, json!({"value": false}));
            self.drawers_open = (false, false);
        }
    }

    /// A finger swiped sideways (#35, M42): toward the right it pushes the right side panel
    /// away, else pulls the left one out; toward the left, the other way round. Pulled down
    /// over a note at its top, it runs the quick action (M3). Read before
    /// anything is drawn, where it started at the last frame (`Swipe::rooms`, filled again
    /// while drawing: notes, and an open drawer; not a docked panel, whose files a finger drags
    /// sideways into a note). Not in Focus Mode, or over a dialog.
    fn swipe(&mut self, ctx: &egui::Context) {
        let time = ctx.input(|i| i.time);
        self.swipe.see_claims(ctx);
        let gesture = ctx.input(|i| self.swipe.read(&i.events, time));
        self.swipe.rooms.clear();
        self.swipe.bars.clear();
        self.swipe.pull_room = None;
        self.editor.finger_down = self.swipe.finger_down();
        let gesture = gesture.filter(|_| !self.session.focus_mode() && !self.dialog_open());
        match gesture {
            // Checked again as the finger pulls: what covers the note now, not at the last
            // frame drawn, decides.
            Some(crate::swipe::Gesture::Down) if self.note_alone(ctx) => {
                // The quick action (#35, M3): what the user chose, the palette at first.
                let id = self.session.appearance.quick_action.clone();
                self.run(&id, json!({}));
            }
            Some(crate::swipe::Gesture::Side { toward, dx, released }) => {
                // A drawer's file row the finger started to drag, sideways: it was a swipe.
                egui::DragAndDrop::clear_payload(ctx);
                if self.compact {
                    self.drawer_follows(ctx, toward, dx, released);
                } else if let Some(_speed) = released {
                    self.docked_swipe(toward, dx);
                }
            }
            Some(crate::swipe::Gesture::Down) | None => {}
        }
        if !matches!(gesture, Some(crate::swipe::Gesture::Side { released: None, .. })) {
            self.drawer_slides.0.free();
            self.drawer_slides.1.free();
        }
    }

    /// Whether the note is all a finger touches over it: no drawer shows over it (open,
    /// or on its way in or out), no menu or sheet (the list of tabs), no dialog. Only then may a
    /// finger pulled down run the quick action (owner's bugs on a phone, 2026-12-16: over a
    /// drawer or the tabs it opened the palette, where the finger only scrolled them).
    pub(crate) fn note_alone(&self, ctx: &egui::Context) -> bool {
        let w = self.session.workspace;
        let drawer = self.compact
            && (w.left_sidebar
                || w.right_sidebar
                || self.drawers_open != (false, false)
                || self.drawer_slides.0.showing()
                || self.drawer_slides.1.showing());
        !drawer
            && !egui::Popup::is_any_open(ctx)
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && !self.dialog_open()
    }

    /// On a narrow window (#35, the owner's request of 2026-11-24), as in Obsidian on a phone:
    /// the drawer a sideways finger pulls out or pushes away follows it; let go, it ends open
    /// or closed as the finger flung it, else the nearer, and goes there by itself.
    fn drawer_follows(&mut self, ctx: &egui::Context, toward: crate::swipe::Toward, dx: f32, released: Option<f32>) {
        let w = self.session.workspace;
        let Some((left, opens)) = crate::swipe::panels(toward, (w.left_sidebar, w.right_sidebar)) else { return };
        let width = drawer_size(ctx).x.max(1.0);
        // The left drawer shows as the finger goes right; the right one, left.
        let way = if left { 1.0 } else { -1.0 };
        let from = if opens { 0.0 } else { 1.0 };
        let slide = if left { &mut self.drawer_slides.0 } else { &mut self.drawer_slides.1 };
        slide.hold(from + way * dx / width);
        let Some(speed) = released else { return };
        let open = slide.let_go(way * speed / width);
        let id = if left { "workspace.toggleLeftSidebar" } else { "workspace.toggleRightSidebar" };
        self.run(id, json!({"value": open}));
        if !open {
            self.drawers_open = (false, false);
        }
    }

    /// A computer's touch screen: a docked panel, which doesn't follow the finger, changes
    /// once the finger let go far enough the way it went.
    fn docked_swipe(&mut self, toward: crate::swipe::Toward, dx: f32) {
        let far = match toward {
            crate::swipe::Toward::Right => dx >= crate::swipe::DISTANCE,
            crate::swipe::Toward::Left => dx <= -crate::swipe::DISTANCE,
        };
        if !far {
            return;
        }
        // Docked, the panels change sides with a right-to-left interface.
        let flipped = mirror::window();
        let w = self.session.workspace;
        let on_screen = if flipped { (w.right_sidebar, w.left_sidebar) } else { (w.left_sidebar, w.right_sidebar) };
        let Some((left_on_screen, open)) = crate::swipe::panels(toward, on_screen) else { return };
        let id = if left_on_screen != flipped { "workspace.toggleLeftSidebar" } else { "workspace.toggleRightSidebar" };
        self.run(id, json!({"value": open}));
    }

    /// Full screen on scroll (#35, M5), as Obsidian's on a phone: a narrow window's bars hide
    /// while the note scrolls down a few points, and come back when it scrolls up, reaches its
    /// top, or the setting is off. They hide only once the note has scrolled by the room they
    /// take above it: the note then grows up into that room with its text kept under the
    /// finger (`kinetic`), where nearer its top the text would jump by a bar's height (owner's
    /// bug, 2026-12-17: the finger seemed not to grip).
    fn follow_the_scroll(&mut self, ctx: &egui::Context) {
        let on = self.compact && self.session.appearance.hide_bars_on_scroll;
        let scrolled = self.editor.scrolled;
        let above = self.editor.view_rect.map_or(0.0, |r| r.top() - ctx.content_rect().top());
        let room = self.editor.last_offset.is_some_and(|(_, offset, _)| offset >= above);
        if !on || self.editor.at_top || scrolled < -SCROLL_TURN {
            self.bars_hidden = false;
        } else if scrolled > SCROLL_TURN && room {
            self.bars_hidden = true;
        }
    }

    /// Quick font size adjustment (#35, M28), as Obsidian's: on, Ctrl+wheel or a pinch over the
    /// note changes its text's size a pixel for each tenth gathered (`appearance.stepFontSize`).
    fn quick_font_size(&mut self, ctx: &egui::Context) {
        let over = ctx.input(|i| i.pointer.hover_pos()).zip(self.editor.view_rect).is_some_and(|(p, r)| r.contains(p));
        if !self.session.appearance.quick_font_size || !over || self.dialog_open() {
            self.font_pinch = 1.0;
            return;
        }
        self.font_pinch *= ctx.input(|i| i.zoom_delta());
        let step = if self.font_pinch >= FONT_PINCH_STEP {
            "larger"
        } else if self.font_pinch <= 1.0 / FONT_PINCH_STEP {
            "smaller"
        } else {
            return;
        };
        self.font_pinch = 1.0;
        self.run("appearance.stepFontSize", json!({"step": step}));
    }

    /// The note, the graph or the board, in their panes; in Focus Mode only the note, no tabs.
    fn panes(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, focus: bool) -> Asks {
        let background: Color32 = color(self.look.style(&[]).background);
        let mut asks = Asks::default();
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(background)).show(ui, |ui| {
            if focus {
                (asks.graph, asks.empty) = self.active_pane(ui, ctx);
                return;
            }
            let layout = self.main_panes();
            let mut pane = PaneAsks::default();
            self.pane_node(ui, ctx, &layout, &layout.root, &[], true, &mut pane);
            // A pane's own editor, while it shows a tab that is not the active one (in any window).
            let active = self.session.tab_id();
            let kept: Vec<u64> = self
                .session
                .window_layouts()
                .iter()
                .flat_map(|(_, l)| l.panes())
                .filter(|p| p.shown != active)
                .map(|p| p.id)
                .collect();
            self.pane_editors.retain(|id, _| kept.contains(id));
            (asks.tab, asks.graph, asks.empty) = (pane.tab, pane.graph, pane.empty);
            if let Some((split, sizes)) = pane.resize
                && self.session.active_window() == pyrite_engine::windows::MAIN
            {
                self.run("workspace.resizeSplit", json!({"split": split, "sizes": sizes}));
            }
            if let Some(i) = pane.focus.and_then(|tab| self.session.tab_index(tab)) {
                self.run("workspace.goToTab", json!({"index": i}));
            }
        });
        asks
    }

    /// Do what the panes asked for.
    pub(crate) fn answer(&mut self, asks: Asks) {
        if let Some(ask) = asks.tab {
            self.tab_ask(ask);
        }
        if let Some(id) = asks.empty {
            self.run(id, json!({}));
        }
        if let Some(ask) = asks.graph {
            self.graph_ask(ask);
        }
    }

    /// A note presented, over everything: its keys and buttons turn the pages.
    fn slides_window(&mut self, ctx: &egui::Context) {
        if self.session.presentation.is_none() {
            return;
        }
        let mut asked = crate::slides::keys(ctx, &self.session);
        asked.extend(self.slides.show(ctx, &mut self.look, &self.session));
        for (id, params) in asked {
            self.run(id, params);
        }
    }

    /// The system's file dialog answered: its command runs with the file chosen.
    fn file_dialog_answer(&mut self, ctx: &egui::Context) {
        let Some((id, rx)) = &self.picking_file else { return };
        match rx.try_recv() {
            Ok(chosen) => {
                let id = *id;
                self.picking_file = None;
                if let Some(path) = chosen {
                    self.run(id, json!({"path": path}));
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100))
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.picking_file = None,
        }
    }

    /// What floats over the window.
    fn windows(&mut self, ctx: &egui::Context) {
        self.palette(ctx);
        self.settings_window(ctx);
        self.help_window(ctx);
        self.release_notes_window(ctx);
        if let Some(lightbox) = self.lightbox.as_mut()
            && !lightbox.show(ctx, &self.session)
        {
            self.lightbox = None;
        }
        self.slides_window(ctx);
        self.file_dialog_answer(ctx);
        self.confirm_delete(ctx);
        self.confirm_merge(ctx);
        self.confirm_split(ctx);
        self.confirm_close(ctx);
        self.confirm_replace(ctx);
        self.question(ctx);
        self.files_access_dialog(ctx);
        self.download_dialog(ctx);
        self.export_pdf_dialog(ctx);
        self.rename_dialog(ctx);
        self.conflict(ctx);
        self.picker(ctx);
        self.agent_control(ctx);
        self.local_history(ctx);
        self.table_picker(ctx);
    }
}
