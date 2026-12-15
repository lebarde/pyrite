//! A terminal in a pane ([`pyrite_engine::terminal`]): its screen painted with egui, the keys,
//! the mouse and the clipboard sent to its program. The program starts the first time its tab is
//! drawn (the window knows then how many cells fit); its thread asks for a frame when it wrote
//! something, so a still terminal costs nothing, and one the frame didn't paint asks for none
//! until its tab is drawn again ([`crate::App::terminals_end_frame`]).
//!
//! **Keys.** While a terminal has the keyboard, its program gets every key (Ctrl+C, Ctrl+W,
//! Escape, Tab, the arrows, F1 to F12…) except Pyrite's own that leave notes alone: on macOS,
//! those with ⌘ (⌘C and ⌘V copy and paste); elsewhere, those with Ctrl+Shift (Ctrl+Shift+P, the
//! palette; Ctrl+Shift+C and Ctrl+Shift+V copy and paste), and Ctrl+Tab, Ctrl+Page Up and Page
//! Down (the tabs) and F11 (full screen).
//!
//! **A phone's keyboard.** A terminal asks the system for a keyboard that types raw text
//! ([`egui::IMEPurpose::Terminal`]: no capitals, corrections or suggestions; the app tells its
//! keyboard). Where a keyboard made for terminals is turned on ([`TerminalKeyboard`]), the key row
//! has a key that opens the system's list of keyboards (`workspace.changeKeyboard`); the first
//! time a terminal takes the keyboard while another one types, the list opens by itself, once.
//!
//! Not on the web: a page can't start a program, and `pyrite-terminal` isn't built there.

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use live::*;

/// A keyboard made for terminals among the system's (on Android: Unexpected Keyboard, Hacker's
/// Keyboard…, with Ctrl, Esc, Tab and the arrows on their keys), as the app tells the window
/// ([`crate::App::keyboard_for_terminals`]). An app can't change the keyboard; the user picks one in
/// the system's list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TerminalKeyboard {
    /// None is turned on (a computer's window: always).
    #[default]
    Absent,
    /// One is turned on in the system's settings, but another keyboard types.
    TurnedOn,
    /// One types.
    InUse,
}

/// The packages of the keyboards made for terminals (Unexpected Keyboard, Hacker's Keyboard,
/// CodeBoard): the keys of a phone's keyboard that carry Ctrl, Esc and the arrows.
const MADE_FOR_TERMINALS: [&str; 3] = ["juloo.keyboard2", "org.pocketworkstation.pckeyboard", "com.gazlaws.codeboard"];

impl TerminalKeyboard {
    /// What the system tells, from the packages of the keyboards turned on (`enabled`) and the
    /// package of the one that types (`in_use`, empty when unknown).
    pub fn of_system(enabled: &[String], in_use: &str) -> Self {
        let made_for_terminals = |package: &str| MADE_FOR_TERMINALS.contains(&package);
        if !enabled.iter().any(|package| made_for_terminals(package)) {
            Self::Absent
        } else if made_for_terminals(in_use) {
            Self::InUse
        } else {
            Self::TurnedOn
        }
    }
}

/// The web's: no terminal, so nothing to draw or send.
#[cfg(target_arch = "wasm32")]
mod none {
    use crate::App;

    impl App {
        /// No terminal, so no keyboard for one.
        pub fn keyboard_for_terminals(&mut self, _: super::TerminalKeyboard) {}
        pub(crate) fn terminal_keyboard(&mut self, _: &egui::Context) {}
        pub(crate) fn terminal_pane(&mut self, _: &mut egui::Ui, _: u64, _: bool) -> bool {
            false
        }
        pub(crate) fn terminal_keybar(&mut self, _: &mut egui::Ui) {}
        pub(crate) fn terminals_begin_frame(&mut self) {}
        pub(crate) fn terminals_end_frame(&mut self) {}
        pub(crate) fn forget_closed_terminals(&mut self) {}
        pub(crate) fn terminals_follow_settings(&mut self) {}
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod live {
    use std::collections::HashMap;
    use std::sync::Arc;

    use egui::{Align2, Color32, FontId, Key, Modifiers, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
    use pyrite_engine::style::{ComputedStyle, Node};
    use pyrite_engine::terminal::{Bell, Slot, TerminalTab};
    use pyrite_i18n::{fill, tr, trc};
    use pyrite_terminal as term;
    use serde_json::json;

    use super::TerminalKeyboard;
    use crate::App;
    use crate::keys::{mac_keys, shortcut_name};

    /// The command that opens the system's list of keyboards.
    const CHANGE_KEYBOARD: &str = "workspace.changeKeyboard";
    /// The keys of the phone's row besides the one to the list of keyboards: Esc, Tab, Ctrl,
    /// Alt and the four arrows.
    const ROW_KEYS: usize = 8;
    /// The keyboard drawn on its key, a share of the key's shorter side (the arrows' size).
    const KEY_ICON: f32 = 0.6;
    /// How long a blinking cursor shows, then hides, in seconds.
    const BLINK: f64 = 0.53;
    /// How long the visual bell flashes, in seconds.
    const FLASH: f64 = 0.15;
    /// How much of the text's colour the flash lays over the terminal.
    const FLASH_OPACITY: f32 = 0.18;
    /// Presses closer than this (seconds), on the same cell, count as a double or triple click.
    const MULTI_CLICK: f64 = 0.4;
    /// A bar cursor's and an underline's thickness, in points.
    const CURSOR_LINE: f32 = 2.0;

    /// What the window keeps for its terminals: per tab, what the mouse is doing; the palette,
    /// made from the theme and the settings once; Ctrl and Alt held on the phone's key bar; the
    /// phone's keyboards.
    #[derive(Default)]
    pub(crate) struct TerminalViews {
        views: HashMap<u64, View>,
        pub(crate) palette: Option<(PaletteKey, term::Palette)>,
        /// Ctrl and Alt touched on the key bar: they go with the next key typed.
        sticky: term::Mods,
        /// A keyboard made for terminals, as the app says ([`App::keyboard_for_terminals`]).
        keyboard: TerminalKeyboard,
        /// The system's list of keyboards opened by itself once already ([`App::terminal_ime`]).
        keyboard_offered: bool,
        /// The tabs whose terminal this frame painted ([`App::terminals_end_frame`] tells them).
        drawn: Vec<u64>,
        /// The shapes of the characters drawn by hand, measured for the cells' size.
        glyphs: Glyphs,
    }

    /// The shapes of the box-drawing, block and braille characters ([`term::glyphs`]) for one
    /// size of cell, each made the first time it is painted: a frame of `htop` paints hundreds.
    #[derive(Default)]
    struct Glyphs {
        cell: Vec2,
        marks: HashMap<char, Vec<term::glyphs::Mark>>,
    }

    impl Glyphs {
        fn of(&mut self, c: char, cell: Vec2) -> &[term::glyphs::Mark] {
            if self.cell != cell {
                self.cell = cell;
                self.marks.clear();
            }
            self.marks.entry(c).or_insert_with(|| term::glyphs::marks(c, cell.x, cell.y))
        }

        /// Paint `c`'s shapes in `ink` in the cell whose top left is `at`.
        fn paint(&mut self, painter: &egui::Painter, c: char, at: Pos2, cell: Vec2, ink: Color32) {
            use term::glyphs::Mark;
            let to = |p: &[f32; 2]| at + vec2(p[0], p[1]);
            for mark in self.of(c, cell) {
                match mark {
                    Mark::Rect { min, max, alpha } => {
                        let colour =
                            if *alpha == u8::MAX { ink } else { ink.gamma_multiply(f32::from(*alpha) / 255.0) };
                        painter.rect_filled(Rect::from_min_max(to(min), to(max)), 0.0, colour);
                    }
                    Mark::Polygon(points) => {
                        painter.add(egui::Shape::convex_polygon(points.iter().map(to).collect(), ink, Stroke::NONE));
                    }
                    Mark::Line { points, width } => {
                        painter.add(egui::Shape::line(points.iter().map(to).collect(), Stroke::new(*width, ink)));
                    }
                }
            }
        }
    }

    /// The palette's sources: the theme's root style, and the colours chosen.
    type PaletteKey = (usize, Vec<(String, String)>);

    #[derive(Default)]
    struct View {
        /// A drag is selecting text.
        selecting: bool,
        /// The button pressed and told to a program that asked for the mouse.
        reported: Option<term::Button>,
        /// The last press: when, on which cell, how many in a row.
        last_press: (f64, (usize, usize), u32),
        /// The visual bell shows until then.
        flash_until: f64,
        /// The wheel's movement not yet a whole line, in points.
        wheel: f32,
        /// A finger touched it: a phone's keyboard shows for it.
        touched: bool,
        /// Where its cells were drawn at the last frame, and each one's size.
        drawn: Option<(Rect, Vec2)>,
        /// The last value the frame's end told its terminal ([`term::Terminal::set_shown`],
        /// asked for again only when it changes).
        shown: Option<bool>,
    }

    impl TerminalViews {
        /// Where tab `id`'s cells were drawn at the last frame, and each one's size.
        #[cfg(test)]
        pub(crate) fn drawn(&self, id: u64) -> Option<(Rect, Vec2)> {
            self.views.get(&id).and_then(|v| v.drawn)
        }
    }

    /// How a terminal lays out its cells: their size, the room around them, the fonts.
    struct Metrics {
        cell: Vec2,
        /// Where the glyphs sit in their cell, from its top (the line may be taller than the font).
        glyph_top: f32,
        regular: FontId,
        bold: FontId,
        italic: FontId,
        bold_italic: FontId,
    }

    impl Metrics {
        fn font(&self, look: &term::Look) -> &FontId {
            match (look.bold, look.italic) {
                (false, false) => &self.regular,
                (true, false) => &self.bold,
                (false, true) => &self.italic,
                (true, true) => &self.bold_italic,
            }
        }
    }

    fn rgb(c: term::Rgb) -> Color32 {
        Color32::from_rgb(c[0], c[1], c[2])
    }

    impl App {
        /// Whether a keyboard made for terminals is turned on, and types (a phone's app tells it
        /// at the start and each time it comes back: the user may have turned one on, or picked
        /// another).
        pub fn keyboard_for_terminals(&mut self, keyboard: TerminalKeyboard) {
            self.terminals.keyboard = keyboard;
        }

        /// Whether the active tab's terminal takes the keys typed now.
        fn terminal_takes_keys(&self) -> bool {
            self.session.tab.terminal.as_ref().is_some_and(|t| t.terminal().is_some())
        }

        /// Tab `id`'s terminal in `ui`'s room: started, sized, painted; `active`, it gets the mouse,
        /// the keys and the clipboard. In another pane, whether it was clicked (the pane asks for
        /// the focus).
        pub(crate) fn terminal_pane(&mut self, ui: &mut egui::Ui, id: u64, active: bool) -> bool {
            let Some(tab) = self.session.terminal_of(id).cloned() else { return false };
            let room = ui.available_rect_before_wrap();
            let resp = ui.allocate_rect(room, Sense::click_and_drag());
            let title = tab.title();
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, &title));
            let m = self.terminal_metrics(ui);
            let palette = self.terminal_palette();
            ui.painter().rect_filled(room, 0.0, rgb(palette.background));
            let pad = self.session.terminals.settings.padding as f32;
            let inner = room.shrink(pad);
            let size = cells(inner, &m);
            let terminal = match self.start_terminal(ui.ctx(), &tab, size) {
                Ok(t) => t,
                Err(e) => {
                    self.terminal_note(
                        ui,
                        inner,
                        &palette,
                        fill(tr("The terminal couldn't start: {error}"), &[("error", &e)]),
                    );
                    return resp.clicked();
                }
            };
            terminal.set_palette(palette);
            terminal.resize(size);
            self.terminals.views.entry(id).or_default().drawn = Some((inner, m.cell));
            self.terminals.drawn.push(id);
            let has_keys =
                active && self.terminal_takes_keys() && !self.dialog_open() && !ui.ctx().egui_wants_keyboard_input();
            terminal.set_focused(has_keys);
            self.terminal_events(ui.ctx(), id, terminal);
            if active {
                self.terminal_mouse(ui, &resp, id, terminal, inner, &m);
                self.terminal_menu(&resp, terminal);
            }
            let screen = terminal.screen();
            let blink_on = self.blink_on(ui.ctx(), &screen, has_keys);
            paint(ui.painter(), inner, &screen, &m, &palette, blink_on, &mut self.terminals.glyphs);
            self.terminal_flash(ui, id, room, &palette);
            if !terminal.alive() && terminal.exit_code().is_some() {
                let code = terminal.exit_code().unwrap_or_default();
                let text = if code == 0 {
                    tr("The program ended.").to_string()
                } else {
                    fill(tr("The program ended with code {code}."), &[("code", &code.to_string())])
                };
                self.terminal_note(ui, inner, &palette, text);
            }
            if has_keys {
                self.terminal_ime(ui, id, inner, &screen, &m);
            }
            !active && resp.clicked()
        }

        /// The terminal of `tab`, started now if it wasn't (asking for a frame whenever its
        /// program writes); why it couldn't start.
        fn start_terminal<'t>(
            &self,
            ctx: &egui::Context,
            tab: &'t TerminalTab,
            size: term::Size,
        ) -> Result<&'t term::Terminal, String> {
            if let Some(t) = tab.terminal() {
                return Ok(t);
            }
            if let Some(e) = tab.failed() {
                return Err(e.to_string());
            }
            let options = self.session.terminal_options(&tab.launch);
            let ctx = ctx.clone();
            let wake: term::Wake = Arc::new(move || ctx.request_repaint());
            tab.start(&options, size, wake).map_err(str::to_string)
        }

        /// The cells' size and the fonts: the theme's code (its family and size), or the
        /// settings' family and size, the line as tall as Settings › Terminal says.
        fn terminal_metrics(&mut self, ui: &egui::Ui) -> Metrics {
            let settings = &self.session.terminals.settings;
            let mut style: ComputedStyle = (*self.look.style(&[crate::editor::EDITOR, Node::new("pre")])).clone();
            if !settings.fonts.is_empty() {
                style.font_family = settings.fonts.iter().cloned().chain(["monospace".to_string()]).collect();
            }
            if let Some(size) = settings.font_size {
                style.font_size = size as f32;
            }
            let font = |bold: bool, italic: bool| {
                let mut s = style.clone();
                s.font_weight = if bold { 700 } else { 400 };
                s.italic = italic;
                self.look.font(&s)
            };
            let regular = font(false, false);
            let glyph = ui.painter().layout_no_wrap("M".into(), regular.clone(), Color32::WHITE).size();
            let height = (glyph.y * settings.line_height as f32).max(1.0);
            Metrics {
                cell: vec2(glyph.x.max(1.0), height),
                glyph_top: (height - glyph.y) / 2.0,
                bold: font(true, false),
                italic: font(false, true),
                bold_italic: font(true, true),
                regular,
            }
        }

        /// The palette: each colour the user chose in Settings › Terminal, else the theme's
        /// (`--terminal-red`…), made again only when one of them changes.
        fn terminal_palette(&mut self) -> term::Palette {
            let root = self.look.style(&[]);
            let chosen: Vec<(String, String)> =
                self.session.terminals.settings.colors.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            let key = (Arc::as_ptr(&root) as usize, chosen);
            if let Some((k, p)) = &self.terminals.palette
                && *k == key
            {
                return *p;
            }
            let settings = &self.session.terminals.settings;
            let background = theme_rgb(&root, Slot::Background.var(), None).unwrap_or([0, 0, 0]);
            let slot = |s: Slot| {
                settings
                    .color(s)
                    .and_then(pyrite_engine::terminal::parse_hex)
                    .or_else(|| theme_rgb(&root, s.var(), Some(background)))
            };
            let fallback = term::Palette::default();
            let mut palette = term::Palette {
                foreground: slot(Slot::Foreground).unwrap_or(fallback.foreground),
                background: settings
                    .color(Slot::Background)
                    .and_then(pyrite_engine::terminal::parse_hex)
                    .unwrap_or(background),
                cursor: slot(Slot::Cursor).unwrap_or(fallback.cursor),
                selection: slot(Slot::Selection).unwrap_or(fallback.selection),
                ..fallback
            };
            for (i, s) in Slot::ALL.iter().take(16).enumerate() {
                if let (Some(c), Some(place)) = (slot(*s), palette.ansi.get_mut(i)) {
                    *place = c;
                }
            }
            self.terminals.palette = Some((key, palette));
            palette
        }

        /// What the program asked of the window since the last frame: the bell, a copy.
        fn terminal_events(&mut self, ctx: &egui::Context, id: u64, terminal: &term::Terminal) {
            if terminal.take_bell() && self.session.terminals.settings.bell == Bell::Visual {
                self.terminals.views.entry(id).or_default().flash_until = self.now + FLASH;
                ctx.request_repaint();
            }
            if let Some(text) = terminal.take_clipboard() {
                ctx.copy_text(text);
            }
        }

        /// The visual bell: a light veil over the terminal, a moment.
        fn terminal_flash(&mut self, ui: &egui::Ui, id: u64, room: Rect, palette: &term::Palette) {
            let until = self.terminals.views.get(&id).map_or(0.0, |v| v.flash_until);
            if self.now < until {
                ui.painter().rect_filled(room, 0.0, rgb(palette.foreground).gamma_multiply(FLASH_OPACITY));
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(until - self.now));
            }
        }

        /// A line under the terminal's cells: why it couldn't start, or that its program ended.
        fn terminal_note(&mut self, ui: &egui::Ui, inner: Rect, palette: &term::Palette, text: String) {
            let hint = self.look.style(&[crate::editor::EDITOR, Node::with("span", &["hint"])]);
            let font = self.look.font(&hint);
            let at = pos2(inner.center().x, inner.bottom());
            let galley = ui.painter().layout(text, font, rgb(palette.foreground), inner.width());
            let r = Align2::CENTER_BOTTOM.anchor_size(at, galley.size());
            ui.painter().rect_filled(r.expand(4.0), 4.0, rgb(palette.background));
            ui.painter().galley(r.min, galley, rgb(palette.foreground));
        }

        /// Whether a blinking cursor shows now; the next change is asked for.
        fn blink_on(&self, ctx: &egui::Context, screen: &term::Screen, has_keys: bool) -> bool {
            let blinks = self.session.terminals.settings.blink || screen.cursor.is_some_and(|c| c.blinking);
            if !blinks || !has_keys {
                return true;
            }
            let phase = (self.now / BLINK).floor();
            let next = (phase + 1.0) * BLINK - self.now;
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(next.max(0.01)));
            phase as i64 % 2 == 0
        }

        /// The system's text input (a phone's keyboard, a language's input method) at the
        /// cursor, while the terminal has the keys; on a touch screen, once it was touched. It
        /// asks for raw text: a command typed with a capital, corrected or completed by the
        /// keyboard would be another command.
        fn terminal_ime(&mut self, ui: &egui::Ui, id: u64, inner: Rect, screen: &term::Screen, m: &Metrics) {
            let touched = self.terminals.views.get(&id).is_some_and(|v| v.touched);
            if self.look.finger && !touched {
                return;
            }
            let (line, col) = screen.cursor.map_or((0, 0), |c| (c.line, c.col));
            let cursor = Rect::from_min_size(inner.min + vec2(col as f32 * m.cell.x, line as f32 * m.cell.y), m.cell);
            ui.ctx().output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput {
                    purpose: egui::IMEPurpose::Terminal,
                    rect: inner,
                    cursor_rect: cursor,
                    should_interrupt_composition: false,
                });
            });
            // A keyboard made for terminals is turned on but another types: the system's list
            // of keyboards opens, to pick it (the owner's request, 2026-12-15: a terminal opens
            // a developer's keyboard if there is one; an app can't switch it alone). Once a
            // session: someone who keeps theirs isn't asked again and again.
            if self.terminals.keyboard == TerminalKeyboard::TurnedOn && !self.terminals.keyboard_offered {
                self.terminals.keyboard_offered = true;
                self.run(CHANGE_KEYBOARD, json!({}));
            }
        }
    }

    /// The size of each of the `count` keys of the phone's row: `side` square, as a finger
    /// needs, but narrower when the row would be wider than its room. A phone held upright is
    /// about 410 points wide: nine keys 44 points wide and the room between them would push the
    /// last ones off the screen.
    fn key_size(ui: &egui::Ui, side: f32, count: usize) -> Vec2 {
        let n = count.max(1) as f32;
        let share = (ui.available_width() - ui.spacing().item_spacing.x * (n - 1.0)) / n;
        vec2(share.clamp(1.0, side), side)
    }

    /// How many cells fit in `inner`.
    fn cells(inner: Rect, m: &Metrics) -> term::Size {
        let count = |room: f32, cell: f32| (room / cell).floor().clamp(0.0, f32::from(u16::MAX)) as u16;
        let px = |v: f32| v.round().clamp(1.0, f32::from(u16::MAX)) as u16;
        term::Size::new(count(inner.width(), m.cell.x), count(inner.height(), m.cell.y), px(m.cell.x), px(m.cell.y))
    }

    /// A theme's colour, its variable read; a translucent one (the selection) laid over
    /// `under`, as the window would paint it.
    fn theme_rgb(root: &ComputedStyle, var: String, under: Option<term::Rgb>) -> Option<term::Rgb> {
        let c = pyrite_engine::style::value::parse_color(&root.var(&var)?)?;
        let a = f32::from(c.a) / 255.0;
        let [r, g, b] = under.unwrap_or([0, 0, 0]);
        let mix = |x: u8, y: u8| (f32::from(x) * a + f32::from(y) * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        Some([mix(c.r, r), mix(c.g, g), mix(c.b, b)])
    }

    /// Paint `screen` in `inner`: the backgrounds that aren't the terminal's, each run's text,
    /// its lines, then the cursor.
    fn paint(
        painter: &egui::Painter,
        inner: Rect,
        screen: &term::Screen,
        m: &Metrics,
        palette: &term::Palette,
        blink_on: bool,
        glyphs: &mut Glyphs,
    ) {
        let cell_rect = |line: usize, col: usize, cells: usize| {
            Rect::from_min_size(
                inner.min + vec2(col as f32 * m.cell.x, line as f32 * m.cell.y),
                vec2(cells as f32 * m.cell.x, m.cell.y),
            )
        };
        for (line, runs) in screen.rows.iter().enumerate() {
            for run in runs.iter().filter(|r| r.look.bg != palette.background) {
                painter.rect_filled(cell_rect(line, run.col, run.cells), 0.0, rgb(run.look.bg));
            }
            for run in runs {
                let r = cell_rect(line, run.col, run.cells);
                let ink = rgb(run.look.fg);
                if run.drawn {
                    for (i, c) in run.text.chars().enumerate() {
                        glyphs.paint(painter, c, cell_rect(line, run.col + i, 1).min, m.cell, ink);
                    }
                } else if !run.text.trim().is_empty() {
                    let galley = painter.layout_no_wrap(run.text.clone(), m.font(&run.look).clone(), ink);
                    painter.galley(pos2(r.left(), r.top() + m.glyph_top), galley, ink);
                }
                let stroke = Stroke::new(1.0, ink);
                if run.look.underline {
                    let y = r.bottom() - 1.5;
                    painter.line_segment([pos2(r.left(), y), pos2(r.right(), y)], stroke);
                }
                if run.look.strike {
                    let y = r.center().y;
                    painter.line_segment([pos2(r.left(), y), pos2(r.right(), y)], stroke);
                }
            }
        }
        let Some(c) = screen.cursor.filter(|_| blink_on) else { return };
        let r = cell_rect(c.line, c.col, 1);
        let ink = rgb(c.color);
        match c.shape {
            term::Shape::Block => {
                painter.rect_filled(r, 0.0, ink);
                // The character under it, in the background's colour, still reads.
                if let Some(ch) = char_at(screen, c.line, c.col).filter(|ch| term::glyphs::drawn(*ch)) {
                    glyphs.paint(painter, ch, r.min, m.cell, rgb(palette.background));
                } else if let Some(ch) = char_at(screen, c.line, c.col) {
                    let galley = painter.layout_no_wrap(ch.to_string(), m.regular.clone(), rgb(palette.background));
                    painter.galley(pos2(r.left(), r.top() + m.glyph_top), galley, rgb(palette.background));
                }
            }
            term::Shape::Hollow => {
                painter.rect_stroke(r.shrink(0.5), 0.0, Stroke::new(1.0, ink), egui::StrokeKind::Inside);
            }
            term::Shape::Bar => {
                painter.rect_filled(Rect::from_min_size(r.min, vec2(CURSOR_LINE, r.height())), 0.0, ink);
            }
            term::Shape::Underline => {
                let at = pos2(r.left(), r.bottom() - CURSOR_LINE);
                painter.rect_filled(Rect::from_min_size(at, vec2(r.width(), CURSOR_LINE)), 0.0, ink);
            }
        }
    }

    /// The character at `line`, `col` of the screen, if one is written there.
    fn char_at(screen: &term::Screen, line: usize, col: usize) -> Option<char> {
        let run = screen.rows.get(line)?.iter().find(|r| col >= r.col && col < r.col + r.cells)?;
        run.text.chars().nth(col - run.col).filter(|c| !c.is_whitespace())
    }

    /// The cell under `p` in the cells' room: its line and column, and whether `p` is in its
    /// right half.
    fn cell_at(p: Pos2, inner: Rect, m: &Metrics, size: term::Size) -> (usize, usize, bool) {
        let x = ((p.x - inner.left()) / m.cell.x).max(0.0);
        let y = ((p.y - inner.top()) / m.cell.y).max(0.0);
        let col = (x.floor() as usize).min(usize::from(size.cols).saturating_sub(1));
        let line = (y.floor() as usize).min(usize::from(size.lines).saturating_sub(1));
        (line, col, x.fract() >= 0.5)
    }

    fn mods(m: Modifiers) -> term::Mods {
        term::Mods { shift: m.shift, ctrl: m.ctrl, alt: m.alt }
    }

    impl App {
        /// The mouse over the active terminal: a program that asked for it gets it (Shift held,
        /// it selects instead); else a press begins a selection (two in a row: words; three:
        /// lines), a drag carries it, the wheel scrolls the history (or sends arrows to a
        /// full-screen program, which has none). A touch gives it the phone's keyboard.
        fn terminal_mouse(
            &mut self,
            ui: &egui::Ui,
            resp: &egui::Response,
            id: u64,
            t: &term::Terminal,
            inner: Rect,
            m: &Metrics,
        ) {
            let (held, wheel, pos) =
                ui.ctx().input(|i| (i.modifiers, i.smooth_scroll_delta.y, i.pointer.interact_pos()));
            let Some(pos) = pos.filter(|p| resp.rect.contains(*p) || resp.dragged()) else { return };
            let size = t.size();
            let (line, col, right) = cell_at(pos, inner, m, size);
            let view = self.terminals.views.entry(id).or_default();
            if resp.clicked() || resp.drag_started() {
                view.touched = true;
            }
            if resp.hovered() && wheel != 0.0 {
                view.wheel += wheel;
                let lines = (view.wheel / m.cell.y).trunc();
                view.wheel -= lines * m.cell.y;
                scroll(t, lines as i32, line, col, mods(held));
            }
            let reports = t.wants_mouse() && !held.shift;
            let (pressed, released) = ui.ctx().input(|i| {
                (
                    i.pointer.button_pressed(egui::PointerButton::Primary),
                    i.pointer.button_released(egui::PointerButton::Primary),
                )
            });
            if reports {
                if pressed && resp.hovered() {
                    t.mouse(term::Button::Left, term::MouseAction::Press, line, col, mods(held));
                    view.reported = Some(term::Button::Left);
                } else if resp.dragged() && view.reported.is_some() {
                    t.mouse(term::Button::Left, term::MouseAction::Motion, line, col, mods(held));
                } else if released && view.reported.take().is_some() {
                    t.mouse(term::Button::Left, term::MouseAction::Release, line, col, mods(held));
                }
                return;
            }
            if pressed && resp.hovered() {
                let (at, cell, count) = view.last_press;
                let again = self.now - at < MULTI_CLICK && cell == (line, col);
                let count = if again { count % 3 + 1 } else { 1 };
                view.last_press = (self.now, (line, col), count);
                let kind = match count {
                    2 => term::SelectKind::Words,
                    3 => term::SelectKind::Lines,
                    _ => term::SelectKind::Cells,
                };
                if held.shift && count == 1 && t.selected_text().is_some() {
                    t.extend_selection(line, col, right);
                } else {
                    t.select(kind, line, col, right);
                }
                view.selecting = true;
            } else if resp.dragged() && view.selecting {
                t.extend_selection(line, col, right);
            } else if released && std::mem::take(&mut view.selecting) {
                // A click alone selects nothing; a selection may go to the clipboard at once.
                match t.selected_text() {
                    Some(text) if self.session.terminals.settings.copy_on_select => ui.ctx().copy_text(text),
                    Some(_) => {}
                    None => t.clear_selection(),
                }
            }
        }

        /// A right click's menu: Copy (the selection), Paste.
        fn terminal_menu(&mut self, resp: &egui::Response, t: &term::Terminal) {
            let selected = t.selected_text();
            crate::menu::show(egui::Popup::context_menu(resp), |ui| {
                if ui.add_enabled(selected.is_some(), egui::Button::new(tr("Copy"))).clicked() {
                    if let Some(text) = &selected {
                        ui.ctx().copy_text(text.clone());
                    }
                    ui.close();
                }
                if ui.button(tr("Paste")).clicked() {
                    // The clipboard comes back as a Paste event, which the keyboard sends on.
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                    ui.close();
                }
            });
        }

        /// The keys, typed text and the clipboard's events, to the active tab's terminal (see
        /// the module's documentation for the keys Pyrite keeps).
        pub(crate) fn terminal_keyboard(&mut self, ctx: &egui::Context) {
            let Some(tab) = self.session.tab.terminal.clone() else { return };
            let Some(t) = tab.terminal() else {
                // Not started (or it couldn't): Pyrite's keys alone.
                for e in ctx.input(|i| i.events.clone()) {
                    if let egui::Event::Key { key, pressed: true, modifiers, .. } = e {
                        self.pyrite_keeps(ctx, key, modifiers);
                    }
                }
                return;
            };
            let mac = cfg!(target_os = "macos");
            let meta = mac && self.session.terminals.settings.option_as_meta;
            let (events, held) = ctx.input(|i| (i.events.clone(), i.modifiers));
            for e in events {
                let sticky = self.terminals.sticky;
                match e {
                    egui::Event::Text(text) | egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                        // With Option as Meta, the key itself was sent.
                        if meta && held.alt {
                            continue;
                        }
                        let alt = held.alt && !held.ctrl && !mac || sticky.alt;
                        if sticky.ctrl {
                            for c in text.chars() {
                                t.key(term::Key::Char(c), term::Mods { ctrl: true, alt, shift: false });
                            }
                        } else {
                            t.text(&text, alt);
                        }
                        self.terminals.sticky = term::Mods::default();
                    }
                    // Ctrl+C, Ctrl+X and Ctrl+V are the program's; Ctrl+Shift+C and V (⌘C, ⌘V on a
                    // Mac) the clipboard's.
                    egui::Event::Copy if mac || held.shift => {
                        if let Some(text) = t.selected_text() {
                            ctx.copy_text(text);
                        }
                    }
                    egui::Event::Copy => {
                        t.key(term::Key::Char('c'), mods(held));
                    }
                    egui::Event::Cut if !mac => {
                        t.key(term::Key::Char('x'), mods(held));
                    }
                    egui::Event::Paste(_) if !mac && held.ctrl && !held.shift => {
                        t.key(term::Key::Char('v'), mods(held));
                    }
                    egui::Event::Paste(text) => t.paste(&text),
                    egui::Event::Key { key, pressed: true, modifiers, .. } => {
                        self.terminal_key(ctx, t, key, modifiers, meta);
                    }
                    _ => {}
                }
            }
        }

        /// One key pressed: Pyrite's own, or the program's.
        fn terminal_key(&mut self, ctx: &egui::Context, t: &term::Terminal, key: Key, m: Modifiers, meta: bool) {
            if self.pyrite_keeps(ctx, key, m) {
                return;
            }
            let sticky = self.terminals.sticky;
            let alt = m.alt && (!cfg!(target_os = "macos") || meta);
            let mods = term::Mods { shift: m.shift, ctrl: m.ctrl || sticky.ctrl, alt: alt || sticky.alt };
            if let Some(k) = special(key) {
                t.key(k, mods);
                self.terminals.sticky = term::Mods::default();
            } else if mods.ctrl {
                // Ctrl with a letter or a sign: its control character (the text event doesn't
                // come with Ctrl).
                if let Some(c) = printable(key) {
                    t.key(term::Key::Char(c), mods);
                }
            } else if meta
                && m.alt
                && let Some(c) = printable(key)
            {
                let c = if m.shift { c.to_ascii_uppercase() } else { c };
                t.text(&c.to_string(), true);
            }
        }

        /// Whether the key is one of Pyrite's that a terminal leaves it, and if so, run it.
        fn pyrite_keeps(&mut self, ctx: &egui::Context, key: Key, m: Modifiers) -> bool {
            if m.ctrl && !m.alt && key == Key::Tab {
                self.run(if m.shift { "workspace.prevTab" } else { "workspace.nextTab" }, json!({}));
                return true;
            }
            let candidate = if cfg!(target_os = "macos") {
                m.mac_cmd
            } else {
                m.ctrl && m.shift || m.ctrl && matches!(key, Key::PageUp | Key::PageDown) || key == Key::F11
            };
            if !candidate {
                return false;
            }
            let (key, m) = mac_keys(key, m);
            let name = shortcut_name(key, m.command, m.shift, m.alt);
            if let Some((id, params)) = self.session.bound_key(&name) {
                self.run(id, params);
                return true;
            }
            // Ctrl+Shift is Pyrite's Ctrl in a terminal (Ctrl+Shift+W closes the tab, Ctrl+Shift+O
            // finds a note), unless it has a shortcut of its own. The note's commands (edits, caret
            // moves) would act on a note no one sees.
            let plain = shortcut_name(key, m.command, false, m.alt);
            let usable = |s: &&pyrite_engine::CommandSpec| !s.mutates && !s.moves_caret;
            let found = self.session.by_shortcut(&name).filter(usable).or_else(|| {
                (!cfg!(target_os = "macos") && m.shift)
                    .then(|| self.session.by_shortcut(&plain).filter(usable))
                    .flatten()
            });
            let Some(spec) = found else {
                // ⌘ with a key Pyrite has nothing for: no program reads ⌘.
                return cfg!(target_os = "macos");
            };
            let (id, example, asks) = (spec.id, spec.example, crate::params::needs_params(spec.shape.as_ref()));
            if asks {
                self.ask_params(id, example);
            } else {
                self.run(id, json!({}));
            }
            ctx.request_repaint();
            true
        }

        /// The phone's row of keys over its keyboard, which has none of them: Escape, Tab, Ctrl
        /// and Alt (held for the next key), the arrows; with a keyboard made for terminals turned
        /// on, a last key opens the system's list of keyboards, to pick it (or go back).
        pub(crate) fn terminal_keybar(&mut self, ui: &mut egui::Ui) {
            let Some(tab) = self.session.tab.terminal.clone() else { return };
            let Some(t) = tab.terminal() else { return };
            let chooser = self.offers_keyboard_change();
            let size = key_size(ui, self.look.target(22.0), ROW_KEYS + usize::from(chooser));
            let sticky = self.terminals.sticky;
            ui.horizontal(|ui| {
                let key = |ui: &mut egui::Ui, label: String, on: bool| {
                    ui.add_sized(size, egui::Button::new(label).selected(on)).clicked()
                };
                let plain = term::Mods { ctrl: sticky.ctrl, alt: sticky.alt, shift: false };
                if key(ui, trc("key", "Esc").to_string(), false) {
                    t.key(term::Key::Escape, plain);
                    self.terminals.sticky = term::Mods::default();
                }
                if key(ui, crate::bars::key_label("Tab"), false) {
                    t.key(term::Key::Tab, plain);
                    self.terminals.sticky = term::Mods::default();
                }
                if key(ui, trc("key", "Ctrl").to_string(), sticky.ctrl) {
                    self.terminals.sticky.ctrl = !sticky.ctrl;
                }
                if key(ui, crate::bars::key_label("Alt"), sticky.alt) {
                    self.terminals.sticky.alt = !sticky.alt;
                }
                for (arrow, k) in
                    [("←", term::Key::Left), ("↑", term::Key::Up), ("↓", term::Key::Down), ("→", term::Key::Right)]
                {
                    if key(ui, arrow.to_string(), false) {
                        t.key(k, plain);
                        self.terminals.sticky = term::Mods::default();
                    }
                }
                if chooser && self.keyboard_key(ui, size) {
                    self.run(CHANGE_KEYBOARD, json!({}));
                }
            });
        }

        /// Whether the key row has the key to the system's list of keyboards: one made for
        /// terminals is turned on, and the system has the list.
        fn offers_keyboard_change(&self) -> bool {
            self.terminals.keyboard != TerminalKeyboard::Absent
                && self.session.registry().get(CHANGE_KEYBOARD).is_some_and(|c| crate::menu::offered(&self.session, c))
        }

        /// The key to the system's list of keyboards, `size` big, drawn as the row's other keys
        /// with a keyboard on it, named by its command. Whether it was touched.
        fn keyboard_key(&self, ui: &mut egui::Ui, size: Vec2) -> bool {
            let label = tr(self.session.registry().get(CHANGE_KEYBOARD).map_or("", |c| c.label));
            let resp = ui.add_sized(size, egui::Button::new(""));
            let ink = ui.style().interact(&resp).text_color();
            let icon = Rect::from_center_size(resp.rect.center(), Vec2::splat(size.min_elem() * KEY_ICON));
            crate::icons::paint("keyboard", ui.painter(), icon, ink);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
            resp.on_hover_text(label).clicked()
        }

        /// Settings › Terminal changed: the open terminals take the history's length and the
        /// cursor's shape at once (the rest is read at each frame).
        pub(crate) fn terminals_follow_settings(&mut self) {
            for info in self.session.tabs().iter().filter(|t| t.terminal) {
                if let Some(tab) = self.session.terminal_of(info.id)
                    && let Some(t) = tab.terminal()
                {
                    t.set_options(&self.session.terminal_options(&tab.launch));
                }
            }
        }

        /// A frame begins: which terminals it will draw is decided as its panes go, and told to
        /// them when it ends ([`App::terminals_end_frame`]).
        pub(crate) fn terminals_begin_frame(&mut self) {
            self.terminals.drawn.clear();
        }

        /// A frame is drawn: the terminals it painted ask for a frame whenever their program
        /// writes; the started ones it didn't paint stop asking, so a background `cargo build`
        /// leaves the window asleep until their tab shows again, where one frame shows all that
        /// was written. Only the tabs whose value changed are told, and a window with no terminal
        /// does nothing here: every started terminal has a view (its program starts as its tab is
        /// drawn), and [`App::forget_closed_terminals`] drops the views of the tabs that close.
        pub(crate) fn terminals_end_frame(&mut self) {
            if self.terminals.views.is_empty() {
                return;
            }
            let ids: Vec<u64> = self.terminals.views.keys().copied().collect();
            for id in ids {
                let Some(t) = self.session.terminal_of(id).and_then(|tab| tab.terminal()) else { continue };
                let shown = self.terminals.drawn.contains(&id);
                let Some(view) = self.terminals.views.get_mut(&id) else { continue };
                if view.shown != Some(shown) {
                    view.shown = Some(shown);
                    t.set_shown(shown);
                }
            }
        }

        /// Forget the views of tabs that closed.
        pub(crate) fn forget_closed_terminals(&mut self) {
            if self.terminals.views.is_empty() {
                return;
            }
            let open: Vec<u64> = self.session.tabs().iter().filter(|t| t.terminal).map(|t| t.id).collect();
            self.terminals.views.retain(|id, _| open.contains(id));
        }
    }

    /// The wheel turned `lines` up (down when negative) over cell `line`, `col`: to a program that
    /// asked for the mouse; as arrows to a full-screen program without it; else the history.
    fn scroll(t: &term::Terminal, lines: i32, line: usize, col: usize, held: term::Mods) {
        if lines == 0 {
            return;
        }
        let up = lines > 0;
        for _ in 0..lines.unsigned_abs().min(MAX_WHEEL_LINES) {
            if t.wants_mouse() && !held.shift {
                let button = if up { term::Button::WheelUp } else { term::Button::WheelDown };
                t.mouse(button, term::MouseAction::Press, line, col, held);
            } else if t.alternate_screen() {
                t.key(if up { term::Key::Up } else { term::Key::Down }, term::Mods::default());
            } else {
                t.scroll(if up { 1 } else { -1 });
            }
        }
    }

    /// The most lines one frame's wheel moves (a flung touchpad can't flood a program).
    const MAX_WHEEL_LINES: u32 = 50;

    /// The terminal's key for egui's, when it isn't text.
    fn special(key: Key) -> Option<term::Key> {
        Some(match key {
            Key::Enter => term::Key::Enter,
            Key::Tab => term::Key::Tab,
            Key::Backspace => term::Key::Backspace,
            Key::Escape => term::Key::Escape,
            Key::ArrowUp => term::Key::Up,
            Key::ArrowDown => term::Key::Down,
            Key::ArrowLeft => term::Key::Left,
            Key::ArrowRight => term::Key::Right,
            Key::Home => term::Key::Home,
            Key::End => term::Key::End,
            Key::PageUp => term::Key::PageUp,
            Key::PageDown => term::Key::PageDown,
            Key::Insert => term::Key::Insert,
            Key::Delete => term::Key::Delete,
            _ => return function_key(key),
        })
    }

    /// F1 to F12.
    fn function_key(key: Key) -> Option<term::Key> {
        let n: u8 = key.name().strip_prefix('F')?.parse().ok()?;
        (1..=12).contains(&n).then_some(term::Key::F(n))
    }

    /// The character a key types, lowercase, for Ctrl and Meta: letters, digits, signs.
    fn printable(key: Key) -> Option<char> {
        if key == Key::Space {
            return Some(' ');
        }
        let symbol = match key {
            Key::Minus => "-",
            Key::Quote => "'",
            _ => key.symbol_or_name(),
        };
        let mut chars = symbol.chars();
        let c = chars.next()?;
        (chars.next().is_none() && c.is_ascii_graphic()).then(|| c.to_ascii_lowercase())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn egui_keys_become_the_terminals() {
            assert_eq!(special(Key::ArrowUp), Some(term::Key::Up));
            assert_eq!(special(Key::F12), Some(term::Key::F(12)));
            assert_eq!(special(Key::F13), None);
            assert_eq!(special(Key::A), None);
            assert_eq!(printable(Key::A), Some('a'));
            assert_eq!(printable(Key::OpenBracket), Some('['));
            assert_eq!(printable(Key::Minus), Some('-'));
            assert_eq!(printable(Key::Num2), Some('2'));
            assert_eq!(printable(Key::Space), Some(' '));
            assert_eq!(printable(Key::ArrowLeft), None);
        }
    }
}
