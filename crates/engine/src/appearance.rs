//! How the session looks: light or dark, the editing view (Source, Live Preview, Reading), the
//! theme, CSS snippets and the theme settings (accent colour, fonts, text size). State of the
//! session, not of the document (no undo step), so the CLI, the control channel and MCP see and
//! change it like the desktop does.
//!
//! The sheets are laid one over the other, and a later one wins: Pyrite's own theme, which every
//! node can count on, so that a theme need not say everything; the person's theme; their snippets;
//! then the settings, for a choice made in a window to hold whatever the theme
//! (`theme_settings_override_every_theme`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use pyrite_render::Mode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{CmdError, FileAccess, io};
use pyrite_style::{
    ComputedStyle, DEFAULT_CSS, Diagnostic, Node, Rgba, Scheme, State, Stylesheet, Theme, Variants, parse, parse_linted,
};

/// Most CSS snippets a session keeps.
pub const MAX_SNIPPETS: usize = 64;
/// Most files the snippets folder lists.
const MAX_SNIPPET_FILES: usize = 512;

/// The built-in theme, parsed once.
fn builtin() -> Arc<Stylesheet> {
    static SHEET: OnceLock<Arc<Stylesheet>> = OnceLock::new();
    Arc::clone(SHEET.get_or_init(|| Arc::new(parse(DEFAULT_CSS))))
}

/// A named stylesheet the user added: a theme or a snippet.
#[derive(Clone, Debug)]
pub struct Sheet {
    /// Its name, which is its file's.
    pub name: String,
    /// The text as written: what is saved and shown.
    pub css: String,
    /// The same, parsed once, shared by every rebuild of the theme.
    pub parsed: Arc<Stylesheet>,
    /// One of the themes compiled into Pyrite (`pyrite_style::BUILTIN_THEMES`): saved by name,
    /// never copied into the vault.
    pub builtin: bool,
    /// The schemes it is made for, as a theme ([`Stylesheet::variants`]; a built-in theme's
    /// own).
    pub variants: Variants,
}

impl Sheet {
    /// A sheet of the person's. A faulty one is a sheet all the same: what can't be read is reported,
    /// and the rest applies.
    pub fn new(name: impl Into<String>, css: impl Into<String>) -> Sheet {
        let css = css.into();
        let parsed = Arc::new(parse_linted(&css));
        let variants = parsed.variants();
        Sheet { name: name.into(), css, parsed, builtin: false, variants }
    }

    /// A theme compiled into Pyrite, by name.
    pub fn builtin(name: &str) -> Option<Sheet> {
        let t = pyrite_style::builtin_theme(name)?;
        let variants = Variants { light: t.scheme == Scheme::Light, dark: t.scheme == Scheme::Dark };
        Some(Sheet { builtin: true, variants, ..Sheet::new(t.name, t.css) })
    }
}

crate::choice! {
    /// How the colour scheme is chosen: always light, always dark, or as the system is (Zed's
    /// model: a scheme, and a theme for each).
    pub enum SchemeMode default Dark {
        Light = "light",
        Dark = "dark",
        /// as the system is
        System = "system",
    }
}

impl SchemeMode {
    /// Always this scheme.
    pub const fn fixed(scheme: Scheme) -> SchemeMode {
        match scheme {
            Scheme::Light => SchemeMode::Light,
            Scheme::Dark => SchemeMode::Dark,
        }
    }

    /// The scheme it shows while the system uses `system`.
    pub const fn resolve(self, system: Scheme) -> Scheme {
        match self {
            SchemeMode::Light => Scheme::Light,
            SchemeMode::Dark => Scheme::Dark,
            SchemeMode::System => system,
        }
    }
}

/// The user's theme for each scheme (`None`: the built-in one). One theme made for both may be
/// in both.
#[derive(Clone, Debug, Default)]
pub struct Themes {
    /// For the light scheme.
    pub light: Option<Sheet>,
    /// For the dark scheme.
    pub dark: Option<Sheet>,
}

impl Themes {
    /// The theme of a scheme.
    pub fn get(&self, scheme: Scheme) -> Option<&Sheet> {
        match scheme {
            Scheme::Light => self.light.as_ref(),
            Scheme::Dark => self.dark.as_ref(),
        }
    }

    /// Choose the theme of a scheme; `None`: back to the built-in one.
    pub fn set(&mut self, scheme: Scheme, theme: Option<Sheet>) {
        match scheme {
            Scheme::Light => self.light = theme,
            Scheme::Dark => self.dark = theme,
        }
    }

    /// Each theme once (the same theme in both schemes counts once).
    pub fn distinct(&self) -> impl Iterator<Item = &Sheet> {
        let same = matches!((&self.light, &self.dark), (Some(l), Some(d)) if l.name == d.name && l.css == d.css);
        self.light.iter().chain(self.dark.iter().filter(move |_| !same))
    }
}

/// The interface's zoom levels (`app.zoomIn`, `app.zoomOut`), as a browser's: 1 is none.
pub const ZOOMS: &[f32] = &[0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

/// The zoom level after `zoom` one step `larger` or smaller, the last one staying.
pub fn zoom_step(zoom: f32, larger: bool) -> f32 {
    let next = if larger {
        ZOOMS.iter().copied().find(|z| *z > zoom + 0.001)
    } else {
        ZOOMS.iter().rev().copied().find(|z| *z < zoom - 0.001)
    };
    next.unwrap_or(zoom)
}

/// Smallest and largest note text size (`appearance.setFontSize`), in pixels.
pub const FONT_SIZES: std::ops::RangeInclusive<f32> = 8.0..=48.0;

/// A font role a setting may change, and the variable it sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontRole {
    /// The window's own text.
    Interface,
    /// The notes'.
    Text,
    /// Code's.
    Monospace,
}

impl FontRole {
    /// Every role.
    pub const ALL: [FontRole; 3] = [FontRole::Interface, FontRole::Text, FontRole::Monospace];

    /// The role [`Self::name`] names.
    pub fn parse(s: &str) -> Option<FontRole> {
        FontRole::ALL.into_iter().find(|r| r.name() == s)
    }

    /// Its name in commands and settings.
    pub fn name(self) -> &'static str {
        match self {
            FontRole::Interface => "interface",
            FontRole::Text => "text",
            FontRole::Monospace => "monospace",
        }
    }

    fn var(self) -> &'static str {
        match self {
            FontRole::Interface => "--font-interface",
            FontRole::Text => "--font-text",
            FontRole::Monospace => "--font-monospace",
        }
    }

    fn generic(self) -> &'static str {
        if self == FontRole::Monospace { "monospace" } else { "sans-serif" }
    }
}

/// A font family name a setting may hold: letters, digits, spaces, `-` and `_`, at most 64
/// characters (it is written into CSS, so nothing that could end a string or a rule).
pub fn font_name(name: &str) -> Option<String> {
    let name = name.trim();
    let ok = !name.is_empty()
        && name.chars().count() <= 64
        && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'));
    ok.then(|| name.to_string())
}

/// Most families a font role lists.
pub const MAX_FONTS: usize = 16;

/// A role's families as a setting holds them: valid names ([`font_name`]), each once, at most
/// [`MAX_FONTS`]. `None` when one isn't a name.
pub fn font_list<S: AsRef<str>>(names: &[S]) -> Option<Vec<String>> {
    let mut list: Vec<String> = Vec::new();
    for name in names {
        let name = font_name(name.as_ref())?;
        if !list.iter().any(|f| f.eq_ignore_ascii_case(&name)) {
            list.push(name);
        }
    }
    list.truncate(MAX_FONTS);
    Some(list)
}

/// A font setting as the settings file holds it: a list of families, first come first served
/// (since 2026-11-25, as Obsidian's); one name before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SavedFonts {
    /// A single name, as settings written before that date have it.
    One(String),
    /// A list.
    Many(Vec<String>),
}

impl SavedFonts {
    fn of(list: &[String]) -> Option<SavedFonts> {
        (!list.is_empty()).then(|| SavedFonts::Many(list.to_vec()))
    }

    /// The valid names it holds (the others left out).
    fn names(saved: &Option<SavedFonts>) -> Vec<String> {
        let names: &[String] = match saved {
            None => &[],
            Some(SavedFonts::One(name)) => std::slice::from_ref(name),
            Some(SavedFonts::Many(names)) => names,
        };
        let valid: Vec<&str> = names.iter().filter_map(|n| font_name(n).map(|_| n.as_str())).collect();
        font_list(&valid).unwrap_or_default()
    }
}

/// The settings that change the theme's variables, whatever the theme: they are layered last,
/// as `!important` custom properties on the root.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThemeSettings {
    /// The accent colour.
    pub accent: Option<Rgba>,
    /// The note's text size in pixels.
    pub font_size: Option<f32>,
    /// The families of each role, in the order tried ([`font_list`]); none: the theme's.
    pub font_interface: Vec<String>,
    /// See `font_interface`.
    pub font_text: Vec<String>,
    /// See `font_interface`.
    pub font_monospace: Vec<String>,
}

impl ThemeSettings {
    /// The families a role lists, in the order tried (none: the theme's).
    pub fn fonts(&self, role: FontRole) -> &[String] {
        match role {
            FontRole::Interface => &self.font_interface,
            FontRole::Text => &self.font_text,
            FontRole::Monospace => &self.font_monospace,
        }
    }

    /// Choose the families of a role.
    pub fn set_fonts(&mut self, role: FontRole, families: Vec<String>) {
        let slot = match role {
            FontRole::Interface => &mut self.font_interface,
            FontRole::Text => &mut self.font_text,
            FontRole::Monospace => &mut self.font_monospace,
        };
        *slot = families;
    }

    /// The stylesheet the settings make (empty when none is set).
    pub fn css(&self) -> String {
        let mut decls: Vec<String> = Vec::new();
        if let Some(c) = self.accent {
            decls.push(format!("--accent: {}", c.hex()));
        }
        if let Some(px) = self.font_size {
            decls.push(format!("--font-size: {px}px"));
        }
        for role in FontRole::ALL {
            let names: Vec<String> =
                self.fonts(role).iter().filter_map(|f| font_name(f)).map(|f| format!("\"{f}\"")).collect();
            if !names.is_empty() {
                decls.push(format!("{}: {}, {}", role.var(), names.join(", "), role.generic()));
            }
        }
        if decls.is_empty() {
            return String::new();
        }
        let body: Vec<String> = decls.into_iter().map(|d| format!("  {d} !important;")).collect();
        format!(":root {{\n{}\n}}\n", body.join("\n"))
    }

    /// The settings as `appearance.get` answers them.
    pub fn to_json(&self) -> Value {
        json!({
            "accent": self.accent.map(|c| c.hex()),
            "fontSize": self.font_size,
            "fonts": {
                "interface": self.font_interface,
                "text": self.font_text,
                "monospace": self.font_monospace,
            },
        })
    }
}

/// How the window looks: the theme built from the sheets and the settings, and what chose them. It lives
/// in the engine, not in the window, so that an agent can ask how a heading looks without one.
#[derive(Clone, Debug)]
pub struct Appearance {
    /// How the scheme is chosen (Settings › Appearance).
    pub scheme_mode: SchemeMode,
    /// The scheme the system uses, as the window last told it (`appearance.setSystemScheme`).
    pub system_scheme: Scheme,
    /// The scheme shown: `scheme_mode` resolved against `system_scheme` by [`Self::rebuild`].
    scheme: Scheme,
    /// How much Markdown shows: Source, Live Preview or Reading.
    pub mode: Mode,
    /// The user's theme for each scheme, layered over the built-in one.
    pub themes: Themes,
    /// The snippets turned on, layered over the theme, in order.
    pub snippets: Vec<Sheet>,
    /// The snippets the vault's folder holds, as last looked at ([`Self::scan_snippets`]): the
    /// settings window draws from this at every frame, so it doesn't read the folder.
    pub snippet_files: Vec<String>,
    /// Accent colour, fonts, text size: layered last.
    pub settings: ThemeSettings,
    /// The formatting bar shows in the note's frame (Settings › Editor).
    pub format_bar: bool,
    /// It shows under the note rather than above it (above by default, like a word
    /// processor's: owner's choice, 2026-11-03).
    pub format_bar_bottom: bool,
    /// The note's name shows on top of it, as its title, editable (Settings › Appearance).
    pub inline_title: bool,
    /// The status bar shows the shortcuts useful where the user is ([`crate::hints`]).
    pub hints: bool,
    /// The whole window's zoom, one of [`ZOOMS`] (`app.zoomIn`).
    pub zoom: f32,
    /// The ribbon shows down the left side (Settings › Appearance, `appearance.setRibbon`).
    pub ribbon: bool,
    /// Its buttons, top to bottom: commands of [`RIBBON`], those hidden left out.
    pub ribbon_items: Vec<String>,
    /// The phone's toolbar, over the keyboard, left to right: commands, as Obsidian's mobile
    /// toolbar (Settings › Toolbars, `appearance.setMobileToolbar`).
    pub toolbar_items: Vec<String>,
    /// The commands the palette shows first, in order (Settings › Command palette,
    /// `workspace.setPinnedCommands`).
    pub pinned_commands: Vec<String>,
    /// What pulling the note down from its top runs on a phone, as Obsidian's quick action
    /// (Settings › Toolbars, `appearance.setQuickAction`).
    pub quick_action: String,
    /// What a tap on the phone's ≡ runs, as Obsidian's quick access item: one of the ribbon's
    /// commands, or `""`: it opens the ribbon's menu (a long press always does; Settings ›
    /// Toolbars, `appearance.setRibbonQuickAccess`).
    pub ribbon_quick_access: String,
    /// On a phone, the navigation buttons float over the note (Settings › Toolbars, as
    /// Obsidian's Floating navigation); off, they sit in a bar at the bottom.
    pub floating_nav: bool,
    /// Ctrl+wheel or a pinch over a note changes the text's size (Settings › Appearance, as
    /// Obsidian's Quick font size adjustment, off by default).
    pub quick_font_size: bool,
    /// On a phone, the bars hide while the note scrolls down and come back when it scrolls up
    /// (Settings › Toolbars, as Obsidian's Full screen, on by default).
    pub hide_bars_on_scroll: bool,
    /// The desktop window takes the system's frame and title bar rather than Pyrite's own
    /// (Settings › Appearance › Window frame style, `appearance.setFrame`).
    pub native_frame: bool,
    /// A picture of the vault the window takes as its icon instead of Pyrite's
    /// (`appearance.setAppIcon`).
    pub app_icon: Option<String>,
    /// The side panels let the desktop show through (Settings › Appearance › Translucent
    /// window, `appearance.setTranslucent`).
    pub translucent: bool,
    /// The desktop window was made able to show it (a window is made see-through when it is
    /// created: the desktop app sets this from the choice it kept, [`crate::window`]).
    pub translucent_window: bool,
    /// What the modules add to the theme: their rules, and the classes they give its root.
    modules: (pyrite_extend::Style, Option<Arc<Stylesheet>>),
    built: Arc<Theme>,
}

impl Default for Appearance {
    fn default() -> Self {
        let mut a = Appearance {
            scheme_mode: SchemeMode::Dark,
            system_scheme: Scheme::Light,
            scheme: Scheme::Dark,
            mode: Mode::LivePreview,
            themes: Themes::default(),
            snippets: Vec::new(),
            snippet_files: Vec::new(),
            settings: ThemeSettings::default(),
            format_bar: true,
            format_bar_bottom: false,
            inline_title: true,
            hints: true,
            zoom: 1.0,
            ribbon: true,
            ribbon_items: default_ribbon(),
            toolbar_items: default_toolbar(),
            pinned_commands: Vec::new(),
            quick_action: QUICK_ACTION.to_string(),
            ribbon_quick_access: String::new(),
            floating_nav: true,
            quick_font_size: false,
            hide_bars_on_scroll: true,
            native_frame: false,
            app_icon: None,
            translucent: false,
            translucent_window: false,
            modules: Default::default(),
            // (Made by `rebuild`. `Theme::default()` would read the built-in stylesheet again, 2 ms a session.)
            built: Arc::new(Theme::new(Vec::new(), Scheme::Dark)),
        };
        a.rebuild();
        a
    }
}

impl Appearance {
    /// The theme to paint with (built-in, then the user's theme, the snippets, the settings).
    pub fn theme(&self) -> &Arc<Theme> {
        &self.built
    }

    /// The scheme shown.
    pub fn scheme(&self) -> Scheme {
        self.scheme
    }

    /// The theme shown: the one of the scheme shown (`None`: the built-in one).
    pub fn current_theme(&self) -> Option<&Sheet> {
        self.themes.get(self.scheme)
    }

    /// Rebuild the cascade after a change (a new theme version: caches drop their styles).
    pub fn rebuild(&mut self) {
        self.scheme = self.scheme_mode.resolve(self.system_scheme);
        let mut sheets = vec![("default".to_string(), builtin())];
        if let Some(t) = self.current_theme() {
            sheets.push((format!("theme:{}", t.name), Arc::clone(&t.parsed)));
        }
        for s in &self.snippets {
            sheets.push((format!("snippet:{}", s.name), Arc::clone(&s.parsed)));
        }
        if let Some(sheet) = &self.modules.1 {
            sheets.push(("extensions".to_string(), Arc::clone(sheet)));
        }
        let css = self.settings.css();
        if !css.is_empty() {
            sheets.push(("settings".to_string(), Arc::new(parse(&css))));
        }
        if self.translucent && self.translucent_window {
            sheets.push(("translucent".to_string(), Arc::new(parse(TRANSLUCENT_CSS))));
        }
        self.built = Arc::new(Theme::new(sheets, self.scheme).with_root_classes(&self.modules.0.classes));
    }

    /// The texts of the theme in use and of the snippets.
    pub(crate) fn sheet_texts(&self) -> Vec<&str> {
        self.current_theme().into_iter().chain(&self.snippets).map(|s| s.css.as_str()).collect()
    }

    /// The same, to be kept.
    pub(crate) fn sheets_shared(&self) -> Arc<Vec<Arc<str>>> {
        Arc::new(self.sheet_texts().into_iter().map(Arc::from).collect())
    }

    /// What the modules add to the theme is this now.
    pub(crate) fn set_modules_style(&mut self, style: pyrite_extend::Style) {
        if self.modules.0 != style {
            let sheet = (!style.css.is_empty()).then(|| Arc::new(parse(&style.css)));
            self.modules = (style, sheet);
            self.rebuild();
        }
    }

    /// Diagnostics of the user's stylesheets, labelled with their name.
    pub fn diagnostics(&self) -> Vec<(String, Diagnostic)> {
        self.themes
            .distinct()
            .chain(&self.snippets)
            .flat_map(|s| s.parsed.diagnostics.iter().map(move |d| (s.name.clone(), d.clone())))
            .collect()
    }

    /// The computed style of a path written like a selector: `editor > h1 > strong`,
    /// `palette item.is-selected:hover`, `editor p::selection`. The root (`app` with the scheme's class) is added
    /// when the path doesn't start with `app`.
    pub fn inspect(&self, path: &str) -> Result<ComputedStyle, String> {
        let mut owned: Vec<(String, Vec<String>, u8)> = Vec::new();
        for part in path.split(|c: char| c.is_whitespace() || c == '>').filter(|p| !p.is_empty()).take(32) {
            // `h1::selection`: the pseudo-element is a node under its element.
            let (part, pseudo) = match part.split_once("::") {
                Some((host, pe)) => (host, Some(pe.to_ascii_lowercase())),
                None => (part, None),
            };
            if let Some(pe) = &pseudo
                && !pyrite_style::parse::PSEUDO_ELEMENTS.contains(&pe.as_str())
            {
                return Err(format!("unknown pseudo-element `::{pe}`"));
            }
            let pseudo_node = pseudo.map(|pe| (format!("::{pe}"), Vec::new(), 0u8));
            if part.is_empty() {
                owned.extend(pseudo_node);
                continue;
            }
            let (head, states) = match part.split_once(':') {
                Some((h, st)) => (h, Some(st)),
                None => (part, None),
            };
            let mut bits = 0u8;
            for st in states.into_iter().flat_map(|st| st.split(':')) {
                bits |= State::from_pseudo(st).ok_or_else(|| format!("unknown state `:{st}`"))?;
            }
            let mut pieces = head.split('.');
            let tag = pieces.next().unwrap_or("").to_ascii_lowercase();
            if tag.is_empty() {
                return Err(format!("`{part}` has no tag"));
            }
            owned.push((tag, pieces.filter(|c| !c.is_empty()).map(str::to_string).collect(), bits));
            owned.extend(pseudo_node);
        }
        if owned.first().is_none_or(|(t, _, _)| t != "app") {
            owned.insert(0, ("app".into(), Vec::new(), 0));
        }
        if let Some((_, classes, _)) = owned.first_mut() {
            classes.push(self.built.scheme_class().to_string());
        }
        let class_refs: Vec<Vec<&str>> = owned.iter().map(|(_, c, _)| c.iter().map(String::as_str).collect()).collect();
        let nodes: Vec<Node<'_>> =
            owned.iter().zip(&class_refs).map(|((tag, _, st), classes)| Node::with(tag, classes).state(*st)).collect();
        Ok(self.built.compute(&nodes))
    }
}

/// The vault's settings folder (hidden: the vault scan skips it).
pub const SETTINGS_DIR: &str = ".pyrite";
/// Why a vault's settings aren't saved: no vault, or a temporary one.
pub const NOT_SAVED: &str = "no vault is open, or it is a temporary one";
const SETTINGS_FILE: &str = "appearance.json";
const MAX_SETTINGS_BYTES: usize = 64 * 1024;

/// A theme as `appearance.json` names it: its file in `.pyrite/themes/`, or a theme compiled
/// into Pyrite.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ThemeName {
    /// Its name.
    pub name: String,
    /// It is compiled into Pyrite: no file to look for.
    pub builtin: bool,
}

/// What `appearance.json` holds: the names of the themes and snippets, whose CSS lives in
/// `.pyrite/themes/<name>.css` and `.pyrite/snippets/<name>.css`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// `light`, `dark` or `system` ([`SchemeMode`]).
    pub scheme: Option<String>,
    /// See [`Appearance::mode`].
    pub mode: Option<Mode>,
    /// The theme of the light scheme.
    pub light_theme: Option<ThemeName>,
    /// The theme of the dark scheme.
    pub dark_theme: Option<ThemeName>,
    /// Before 2026-11-04, one theme for both schemes: read, never written (see
    /// [`Appearance::load`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// Whether `theme` was a built-in one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub builtin_theme: bool,
    /// The snippets in use, in the order they are layered.
    pub snippets: Vec<String>,
    /// `#rrggbb(aa)`.
    pub accent: Option<String>,
    /// The text's size.
    pub font_size: Option<f32>,
    /// The window's font.
    pub font_interface: Option<SavedFonts>,
    /// The notes' font.
    pub font_text: Option<SavedFonts>,
    /// Code's font.
    pub font_monospace: Option<SavedFonts>,
    /// Whether the formatting bar shows (`None`: it does).
    pub format_bar: Option<bool>,
    /// Whether it shows under the note (`None`: above it).
    pub format_bar_bottom: Option<bool>,
    /// Whether the inline title shows (`None`: it does).
    pub inline_title: Option<bool>,
    /// Whether the status bar shows shortcut hints (`None`: it does).
    pub hints: Option<bool>,
    /// The interface's zoom (`None`: 1, none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f32>,
    /// Whether the ribbon shows (`None`: it does).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ribbon: Option<bool>,
    /// The ribbon's buttons in order (`None`: all of [`RIBBON`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ribbon_items: Option<Vec<String>>,
    /// The phone's toolbar, in order (`None`: [`MOBILE_TOOLBAR`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toolbar_items: Option<Vec<String>>,
    /// The commands pinned at the top of the palette (`None`: none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned_commands: Option<Vec<String>>,
    /// The quick action's command (`None`: [`QUICK_ACTION`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quick_action: Option<String>,
    /// The ≡ button's quick access command (`None`: it opens the menu).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ribbon_quick_access: Option<String>,
    /// Whether the phone's navigation floats (`None`: it does).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub floating_nav: Option<bool>,
    /// Whether Ctrl+wheel and a pinch change the text's size (`None`: they don't).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quick_font_size: Option<bool>,
    /// Whether a phone's bars hide while scrolling down (`None`: they do).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_bars_on_scroll: Option<bool>,
    /// The system's window frame (`None`: Pyrite's own).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native_frame: Option<bool>,
    /// The window's icon, a picture of the vault (`None`: Pyrite's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_icon: Option<String>,
    /// The side panels let the desktop show through (`None`: they don't).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translucent: Option<bool>,
}

/// What a translucent window changes: the bars and side panels let the desktop show through
/// (the note stays opaque).
const TRANSLUCENT_CSS: &str = "titlebar, toolbar, sidebar, statusbar { background: color-mix(in srgb, var(--background-secondary) 72%, transparent); }";

/// The ribbon's buttons, top to bottom, as they first are: each shows its command's icon and
/// runs it. Settings › Appearance hides and orders them (`appearance.setRibbon`).
pub const RIBBON: &[&str] = &[
    "file.new",
    "edit.undo",
    "edit.redo",
    "graph.open",
    "nav.quickSwitcher",
    "tools.openDailyNote",
    "canvas.new",
    "workspace.commandPalette",
    // The buttons a core plugin adds when it is turned on (Obsidian's): not there at first.
    "bases.new",
    "tools.insertTemplate",
    "nav.openRandomNote",
    "tools.newUniqueNote",
    "audio.toggleRecording",
    "workspaces.load",
    "slides.start",
];

/// How many of [`RIBBON`]'s buttons the ribbon has at first; the others come with their core
/// plugin, turned on ([`crate::plugins::ribbon_button`]).
const RIBBON_AT_FIRST: usize = 8;

fn default_ribbon() -> Vec<String> {
    RIBBON.iter().take(RIBBON_AT_FIRST).map(|id| (*id).to_string()).collect()
}

/// The buttons of `items` that are ribbon buttons, each once, in their order.
pub fn ribbon_items<S: AsRef<str>>(items: &[S]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in items.iter().map(AsRef::as_ref) {
        if RIBBON.contains(&id) && !out.iter().any(|o| o == id) {
            out.push(id.to_string());
        }
    }
    out
}

/// The phone's toolbar as it first is: Obsidian's mobile toolbar (1.15.1), but for Tag
/// (Pyrite has no command that writes a `#`) and Attachment (Add Attachment takes a file of
/// the computer, which the window can't pick yet); the heading's button opens its levels.
pub const MOBILE_TOOLBAR: &[&str] = &[
    "edit.undo",
    "edit.redo",
    "link.insertWikilink",
    "link.insertEmbed",
    "format.heading",
    "format.bold",
    "format.italic",
    "format.strikethrough",
    "format.highlight",
    "format.code",
    "format.blockquote",
    "format.toggleComment",
    "link.insertMarkdownLink",
    "format.bulletList",
    "format.numberedList",
    "format.taskList",
    "edit.indent",
    "edit.unindent",
];

/// The quick action as it first is, as in Obsidian: the command palette.
pub const QUICK_ACTION: &str = "workspace.commandPalette";

fn default_toolbar() -> Vec<String> {
    MOBILE_TOOLBAR.iter().map(|id| (*id).to_string()).collect()
}

/// `items`, each once, in their order.
pub fn distinct<S: AsRef<str>>(items: &[S]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in items.iter().map(AsRef::as_ref) {
        if !out.iter().any(|o| o == id) {
            out.push(id.to_string());
        }
    }
    out
}

/// The folder of the CSS snippets, in the vault's settings folder.
pub const SNIPPETS_DIR: &str = "snippets";

/// A name usable as a file name: letters, digits, space, `-`, `_`, `.`, not starting with a
/// dot, at most 64 characters. Anything else is replaced by `-`.
pub fn file_name(name: &str) -> String {
    let mut out: String = name
        .chars()
        .take(64)
        .map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') { c } else { '-' })
        .collect();
    while out.starts_with('.') {
        out.remove(0);
    }
    let out = out.trim().to_string();
    if out.is_empty() { "untitled".into() } else { out }
}

/// A theme's or snippet's file in a vault's settings folder.
fn sheet_path(settings: &Path, folder: &str, name: &str) -> PathBuf {
    settings.join(folder).join(format!("{}.css", file_name(name)))
}

impl Appearance {
    fn settings(&self) -> Settings {
        let name = |t: &Option<Sheet>| t.as_ref().map(|t| ThemeName { name: file_name(&t.name), builtin: t.builtin });
        Settings {
            scheme: Some(self.scheme_mode.as_str().to_string()),
            mode: Some(self.mode),
            light_theme: name(&self.themes.light),
            dark_theme: name(&self.themes.dark),
            theme: None,
            builtin_theme: false,
            snippets: self.snippets.iter().map(|s| file_name(&s.name)).collect(),
            accent: self.settings.accent.map(|c| c.hex()),
            font_size: self.settings.font_size,
            font_interface: SavedFonts::of(&self.settings.font_interface),
            font_text: SavedFonts::of(&self.settings.font_text),
            font_monospace: SavedFonts::of(&self.settings.font_monospace),
            format_bar: Some(self.format_bar),
            format_bar_bottom: Some(self.format_bar_bottom),
            inline_title: Some(self.inline_title),
            hints: Some(self.hints),
            zoom: Some(self.zoom).filter(|z| *z != 1.0),
            ribbon: Some(self.ribbon).filter(|shown| !shown),
            ribbon_items: Some(self.ribbon_items.clone()).filter(|items| *items != default_ribbon()),
            toolbar_items: Some(self.toolbar_items.clone()).filter(|items| *items != default_toolbar()),
            pinned_commands: Some(self.pinned_commands.clone()).filter(|pinned| !pinned.is_empty()),
            quick_action: Some(self.quick_action.clone()).filter(|id| id != QUICK_ACTION),
            ribbon_quick_access: Some(self.ribbon_quick_access.clone()).filter(|id| !id.is_empty()),
            floating_nav: Some(self.floating_nav).filter(|floats| !floats),
            quick_font_size: Some(self.quick_font_size).filter(|on| *on),
            hide_bars_on_scroll: Some(self.hide_bars_on_scroll).filter(|on| !on),
            native_frame: Some(self.native_frame).filter(|native| *native),
            app_icon: self.app_icon.clone(),
            translucent: Some(self.translucent).filter(|on| *on),
        }
    }

    /// Save the settings and the CSS of the themes into the vault's settings folder
    /// ([`crate::Session::settings_dir`]). A snippet's file isn't written here: it is the
    /// user's to edit, and what is in memory may be older ([`Self::write_snippet`]). Best
    /// effort: the change is made either way; the report says whether it was saved.
    pub fn save(&self, access: &FileAccess, settings: Option<&Path>) -> Value {
        let Some(root) = settings else { return json!({"saved": false, "reason": NOT_SAVED}) };
        let mut themes = self.themes.distinct().filter(|t| !t.builtin);
        let written = themes
            .try_for_each(|t| io::write_text(access, &sheet_path(root, "themes", &t.name), &t.css).map(|_| ()))
            .and_then(|()| {
                io::write_json::<Settings>(access, &root.join(SETTINGS_FILE), MAX_SETTINGS_BYTES, &self.settings())
            });
        match written {
            Ok(_) => json!({"saved": true}),
            Err(e) => json!({"saved": false, "reason": e.to_string()}),
        }
    }

    /// Look again at which snippets the vault's folder holds.
    pub fn scan_snippets(&mut self, access: &FileAccess, settings: Option<&Path>) {
        self.snippet_files = settings
            .map(|root| io::file_stems(access, &root.join(SNIPPETS_DIR), "css", MAX_SNIPPET_FILES))
            .unwrap_or_default();
    }

    /// Every snippet known, by name, with whether it is on: those of the folder, and those
    /// turned on that have no file (no vault is open, or it was deleted).
    pub fn snippet_list(&self) -> Vec<(String, bool)> {
        let on = |file: &str| self.snippets.iter().any(|s| file_name(&s.name) == file);
        let mut list: Vec<(String, bool)> = self.snippet_files.iter().map(|f| (f.clone(), on(f))).collect();
        let without_file = |s: &&Sheet| !self.snippet_files.contains(&file_name(&s.name));
        list.extend(self.snippets.iter().filter(without_file).map(|s| (s.name.clone(), true)));
        list.sort();
        list
    }

    /// The snippet `name` as its file is now.
    pub fn read_snippet(access: &FileAccess, settings: &Path, name: &str) -> Result<Sheet, CmdError> {
        let file = file_name(name);
        let path = sheet_path(settings, SNIPPETS_DIR, &file);
        Ok(Sheet::new(file, io::read_text(access, &path, pyrite_style::parse::MAX_CSS_BYTES)?))
    }

    /// Write a snippet's file, for one that comes from a command rather than from the folder.
    pub fn write_snippet(access: &FileAccess, settings: &Path, name: &str, css: &str) -> Result<(), CmdError> {
        io::write_text(access, &sheet_path(settings, SNIPPETS_DIR, name), css).map(|_| ())
    }

    /// Load the vault's settings from its settings folder, if it has any. Missing or
    /// unreadable pieces are skipped and reported; what loads applies.
    pub fn load(&mut self, access: &FileAccess, root: &Path) -> Value {
        let settings: Settings = match io::read_json(access, &root.join(SETTINGS_FILE), MAX_SETTINGS_BYTES) {
            Ok(Some(s)) => s,
            Ok(None) => return json!({"loaded": false}),
            Err(e) => return json!({"loaded": false, "problems": [e.to_string()]}),
        };
        let mut problems: Vec<String> = Vec::new();
        self.scheme_mode = settings.scheme.as_deref().and_then(SchemeMode::parse).unwrap_or_default();
        if let Some(m) = settings.mode {
            self.mode = m;
        }
        self.format_bar = settings.format_bar.unwrap_or(true);
        self.format_bar_bottom = settings.format_bar_bottom.unwrap_or(false);
        self.inline_title = settings.inline_title.unwrap_or(true);
        self.hints = settings.hints.unwrap_or(true);
        // A zoom that isn't a level (edited by hand) goes back to none rather than to a guess.
        self.zoom = settings.zoom.filter(|z| ZOOMS.contains(z)).unwrap_or(1.0);
        self.ribbon = settings.ribbon.unwrap_or(true);
        self.native_frame = settings.native_frame.unwrap_or(false);
        // A path that isn't a vault's (edited by hand) is left out.
        self.app_icon = settings.app_icon.filter(|p| pyrite_model::VaultPath::new(p).is_ok());
        self.translucent = settings.translucent.unwrap_or(false);
        // A button Pyrite doesn't know (written by hand, or by a later version) is left out.
        self.ribbon_items = settings.ribbon_items.as_deref().map_or_else(default_ribbon, ribbon_items);
        // Commands are checked where they are drawn (the registry knows them, not this).
        self.toolbar_items = settings.toolbar_items.as_deref().map_or_else(default_toolbar, distinct);
        self.pinned_commands = settings.pinned_commands.as_deref().map(distinct).unwrap_or_default();
        self.quick_action = settings.quick_action.clone().unwrap_or_else(|| QUICK_ACTION.to_string());
        self.ribbon_quick_access = settings.ribbon_quick_access.clone().unwrap_or_default();
        self.floating_nav = settings.floating_nav.unwrap_or(true);
        self.quick_font_size = settings.quick_font_size.unwrap_or(false);
        self.hide_bars_on_scroll = settings.hide_bars_on_scroll.unwrap_or(true);
        let mut read = |folder: &str, name: &str| -> Option<Sheet> {
            let path = sheet_path(root, folder, name);
            match io::read_text(access, &path, pyrite_style::parse::MAX_CSS_BYTES) {
                Ok(css) => Some(Sheet::new(name, css)),
                Err(e) => {
                    problems.push(e.to_string());
                    None
                }
            }
        };
        let mut unknown_builtin = Vec::new();
        let mut theme = |t: &ThemeName| -> Option<Sheet> {
            if !t.builtin {
                return read("themes", &t.name);
            }
            let found = Sheet::builtin(&t.name);
            if found.is_none() {
                unknown_builtin
                    .push(format!("no built-in theme named `{}`", t.name.chars().take(40).collect::<String>()));
            }
            found
        };
        self.themes = match (&settings.light_theme, &settings.dark_theme, &settings.theme) {
            // One theme for both schemes (files from before 2026-11-04): in each scheme it is
            // made for.
            (None, None, Some(old)) => {
                let sheet = theme(&ThemeName { name: old.clone(), builtin: settings.builtin_theme });
                let made_for = |s: Scheme| sheet.clone().filter(|t| t.variants.has(s));
                Themes { light: made_for(Scheme::Light), dark: made_for(Scheme::Dark) }
            }
            (light, dark, _) => {
                Themes { light: light.as_ref().and_then(&mut theme), dark: dark.as_ref().and_then(&mut theme) }
            }
        };
        self.snippets = settings.snippets.iter().take(MAX_SNIPPETS).filter_map(|n| read(SNIPPETS_DIR, n)).collect();
        problems.extend(unknown_builtin);
        // Values from the file are checked like a command's parameters; bad ones are dropped.
        let accent = settings.accent.as_deref().map(|c| (c, pyrite_style::value::parse_color(c)));
        if let Some((c, None)) = accent {
            problems.push(format!("accent `{}` is not a colour", c.chars().take(40).collect::<String>()));
        }
        let size = settings.font_size.filter(|s| FONT_SIZES.contains(s));
        if settings.font_size.is_some() && size.is_none() {
            problems.push("fontSize is out of range".into());
        }
        self.settings = ThemeSettings {
            accent: accent.and_then(|(_, c)| c),
            font_size: size,
            font_interface: SavedFonts::names(&settings.font_interface),
            font_text: SavedFonts::names(&settings.font_text),
            font_monospace: SavedFonts::names(&settings.font_monospace),
        };
        self.rebuild();
        json!({"loaded": true, "problems": problems})
    }
}
