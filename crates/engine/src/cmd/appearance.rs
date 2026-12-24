//! Appearance: light or dark, the editing view, themes and CSS snippets, and how a line
//! renders. None of these change the document; all of them work without a window (CLI,
//! control channel, MCP), so an agent can restyle Pyrite or check a theme.

use crate::shows::Shows;
use std::path::Path;

use pyrite_render::{
    Mode, callout, code, footnote, math, render_callout_line, render_code_line, render_math_line, render_table_row,
    table,
};
use pyrite_style::Scheme;
use serde_json::{Value, json};

use crate::appearance::{
    Appearance, FONT_SIZES, FontRole, MAX_SNIPPETS, RIBBON, SchemeMode, Sheet, file_name, font_list, zoom_step,
};
use crate::params::{FilePath, NoParams, Schema, Toggle};
use crate::{CmdError, CmdResult, CommandSpec, Session, io, params};

params! {
    pub struct SetRibbon {
        /// Whether it shows; default: as it is.
        visible: Option<bool>,
        /// The buttons shown, top to bottom; default: as they are.
        items: Option<Vec<String>>,
        /// One button to show or hide, with `shown` (a button shown again takes its first
        /// place among the others).
        button: Option<String>,
        shown: Option<bool>,
    }
}

params! {
    pub struct SetCommands {
        /// The commands, in order; default: the list as it is (the window opens the settings
        /// at it).
        items: Option<Vec<String>>,
    }
}

params! {
    pub struct SetQuickAction {
        /// The command; default: as it is (the window opens the settings at it).
        command: Option<String>,
    }
}

params! {
    pub struct SetScheme {
        scheme: SchemeMode,
    }
}

// Light or dark: a scheme a theme is for, or the system's.
crate::choice! {
    pub enum LightDark {
        Light = "light",
        Dark = "dark",
    }
}

impl LightDark {
    fn scheme(self) -> Scheme {
        match self {
            LightDark::Light => Scheme::Light,
            LightDark::Dark => Scheme::Dark,
        }
    }
}

params! {
    pub struct SetSystemScheme {
        scheme: LightDark,
    }
}

/// Most pictures listed to choose an icon from.
const MAX_PICTURES_LISTED: usize = 10_000;

params! {
    pub struct SetAppIcon {
        /// A picture of the vault; "" for Pyrite's own; without it, the vault's pictures to
        /// choose from.
        path: Option<String>,
    }
}

crate::choice! {
    /// The desktop window's frame.
    pub enum FrameStyle {
        /// Pyrite's own title bar, its tabs in it
        Pyrite = "pyrite",
        /// the system's frame and title bar
        Native = "native",
    }
}

params! {
    pub struct SetFrame {
        /// Default: the other one.
        style: Option<FrameStyle>,
    }
}

crate::choice! {
    pub enum BarPlace {
        /// above the note
        Top = "top",
        /// under the note
        Bottom = "bottom",
        Hidden = "hidden",
    }
}

params! {
    pub struct SetFormatBar {
        position: BarPlace,
    }
}

crate::choice! {
    pub enum ModeName {
        Source = "source",
        LivePreview = "livePreview",
        Reading = "reading",
    }
}

params! {
    pub struct SetMode {
        mode: ModeName,
    }
}

params! {
    pub struct SetTheme {
        /// See appearance.listThemes.
        builtin: Option<String>,
        css: Option<String>,
        /// A .css file.
        path: Option<FilePath>,
        name: Option<String>,
        /// Default: each scheme the theme is made for.
        scheme: Option<LightDark>,
    }
}

params! {
    pub struct AddSnippet {
        name: String,
        css: Option<String>,
        /// A .css file.
        path: Option<FilePath>,
    }
}

params! {
    pub struct Name {
        name: String,
    }
}

params! {
    pub struct SetSnippet {
        /// A file of the snippets folder, without `.css`.
        name: String,
        value: bool,
    }
}

params! {
    pub struct Accent {
        /// A CSS colour.
        color: Option<String>,
    }
}

crate::choice! {
    pub enum FontStep {
        /// one pixel more
        Larger = "larger",
        /// one pixel less
        Smaller = "smaller",
    }
}

params! {
    pub struct StepFontSize {
        step: FontStep,
    }
}

params! {
    pub struct FontSize {
        /// Pixels, 8 to 48.
        size: Option<f64>,
    }
}

crate::choice! {
    pub enum Role {
        Interface = "interface",
        Text = "text",
        Monospace = "monospace",
    }
}

params! {
    pub struct SetFont {
        /// None: the families of each role, unchanged (the palette opens the settings there).
        role: Option<Role>,
        /// A font name: the role's only family.
        family: Option<String>,
        /// The role's families, in the order tried (the first the system has is used).
        families: Option<Vec<String>>,
    }
}

crate::choice! {
    pub enum Part {
        Nodes = "nodes",
        Variables = "variables",
        Properties = "properties",
    }
}

params! {
    pub struct Vocabulary {
        part: Option<Part>,
    }
}

params! {
    pub struct CheckTheme {
        css: Option<String>,
        /// A .css file.
        path: Option<FilePath>,
    }
}

/// The custom properties `appearance.inspect` answers: `true` (all in scope) or some names.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(untagged)]
pub enum Vars {
    /// All of them, or none.
    All(bool),
    /// Those.
    Names(Vec<String>),
}

impl Schema for Vars {
    fn schema() -> Value {
        json!({"anyOf": [{"type": "boolean"}, {"type": "array", "items": {"type": "string"}}]})
    }
}

params! {
    pub struct Inspect {
        /// Style nodes, e.g. "editor > h1 > strong" or "palette item.is-selected:hover".
        path: String,
        /// The custom properties in scope.
        vars: Option<Vars>,
    }
}

params! {
    pub struct Render {
        /// Default: all, up to 200.
        block: Option<usize>,
        /// Default: the current one.
        mode: Option<ModeName>,
    }
}

/// Why a command that needs the vault's settings folder can't run.
const NO_VAULT: &str = "no vault is open";

/// Largest theme or snippet accepted.
const MAX_CSS: usize = pyrite_style::parse::MAX_CSS_BYTES;

#[allow(clippy::too_many_lines, reason = "a list: one entry per command")]
pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("appearance.setScheme", "Use Light or Dark Mode", "Settings › Appearance", set_scheme)
            .note("system: light or dark as the system is")
            .example(r#"{"scheme": "dark"}"#)
            .keeps_document(),
        CommandSpec::new(
            "appearance.setSystemScheme",
            "Set System Color Scheme",
            "Settings › Appearance",
            set_system_scheme,
        )
        .not_in_palette()
        .note("what the system uses: the window tells it; followed when the scheme is system")
        .example(r#"{"scheme": "dark"}"#)
        .keeps_document(),
        CommandSpec::new("appearance.toggleScheme", "Toggle Light/Dark Mode", "Settings › Appearance", toggle_scheme)
            .keeps_document(),
        CommandSpec::new("workspace.togglePreviewMode", "Toggle Reading View", "View › Modes", toggle_reading)
            .key("Mod+E")
            .keeps_document(),
        CommandSpec::new(
            "workspace.toggleSourceMode",
            "Toggle Live Preview/Source Mode",
            "View › Modes",
            toggle_source,
        )
        .keeps_document(),
        CommandSpec::new("workspace.setViewMode", "Set Editing View", "View › Modes", set_mode)
            .example(r#"{"mode": "source"}"#)
            .keeps_document(),
        CommandSpec::new("appearance.setTheme", "Set Theme", "Settings › Appearance", set_theme)
            .note("a theme for each scheme; none: back to the default theme")
            .example(r#"{"css": ":root { --accent: #8a4fff; }", "name": "violet"}"#)
            .keeps_document(),
        CommandSpec::new("appearance.listThemes", "List Themes", "Settings › Appearance", list_themes).keeps_document(),
        CommandSpec::new("appearance.addSnippet", "Add CSS Snippet", "Settings › Appearance", add_snippet)
            .note("same name: replaced")
            .example(r#"{"name": "big-headings", "css": "h1 { font-size: 2.4em; }"}"#)
            .keeps_document(),
        CommandSpec::new("appearance.removeSnippet", "Remove CSS Snippet", "Settings › Appearance", remove_snippet)
            .not_in_palette()
            .note("turned off: its file stays in the snippets folder")
            .example(r#"{"name": "big-headings"}"#)
            .keeps_document(),
        CommandSpec::new("appearance.setSnippet", "Turn CSS Snippet On or Off", "Settings › Appearance", set_snippet)
            .not_in_palette()
            .note("a file of the snippets folder; see appearance.listSnippets")
            .example(r#"{"name": "big-headings", "value": false}"#)
            .keeps_document(),
        CommandSpec::new("appearance.listSnippets", "List CSS Snippets", "Settings › Appearance", list_snippets)
            .keeps_document(),
        CommandSpec::new("appearance.reloadSnippets", "Reload CSS Snippets", "Settings › Appearance", reload_snippets)
            .note("reads the folder and the files of the snippets turned on again")
            .keeps_document(),
        CommandSpec::new("appearance.snippetsFolder", "Open Snippets Folder", "Settings › Appearance", snippets_folder)
            .shows(Shows::System("path"))
            .when(needs_settings_folder)
            .note("creates the folder and names it; the window opens it in the file manager")
            .keeps_document(),
        CommandSpec::new("appearance.setAccentColor", "Set Accent Color", "Settings › Appearance", set_accent)
            .note("none: the theme's own")
            .example(r##"{"color": "#8a4fff"}"##)
            .keeps_document(),
        CommandSpec::new("appearance.setFontSize", "Set Font Size", "Settings › Appearance", set_font_size)
            .note("none: the theme's own")
            .example(r#"{"size": 18}"#)
            .keeps_document(),
        CommandSpec::new("appearance.stepFontSize", "Change Font Size", "Settings › Appearance", step_font_size)
            .note("one pixel from the size shown, within 8 to 48")
            .example(r#"{"step": "larger"}"#)
            .keeps_document(),
        CommandSpec::new("appearance.toggleQuickFontSize", "Toggle Quick Font Size Adjustment", "Settings › Appearance", toggle_quick_font_size)
            .note("Ctrl+wheel, or two fingers pinched, over a note change its text's size a pixel at a time (`appearance.stepFontSize`)")
            .example(r#"{"value": true}"#)
            .keeps_document(),
        CommandSpec::new("app.zoomIn", "Zoom In", "Settings › Appearance", |s, _: NoParams| {
            zoom(s, zoom_step(s.appearance.zoom, true))
        })
        .note("the whole window, a step larger (up to 300 %)")
        .key("Mod+=")
        .also_keys(&["Mod+Shift+="])
        .keeps_document(),
        CommandSpec::new("app.zoomOut", "Zoom Out", "Settings › Appearance", |s, _: NoParams| {
            zoom(s, zoom_step(s.appearance.zoom, false))
        })
        .note("the whole window, a step smaller (down to 50 %)")
        .key("Mod+-")
        .keeps_document(),
        CommandSpec::new("app.zoomReset", "Reset Zoom", "Settings › Appearance", |s, _: NoParams| zoom(s, 1.0))
            .note("the window at its own size")
            .key("Mod+0")
            .keeps_document(),
        CommandSpec::new("appearance.systemFonts", "System Fonts", "Settings › Appearance", system_fonts)
            .note("the families installed, by name: what `appearance.setFont` can use besides the bundled ones")
            .keeps_document(),
        CommandSpec::new("appearance.setFont", "Set Font", "Settings › Appearance", set_font)
            .shows(Shows::SettingsAt("textFont"))
            .note("`family`: the role's only one; `families`: its list, in the order tried (the first the system has is used, as CSS does); neither: the theme's own")
            .example(r#"{"role": "text", "families": ["Charter", "Libertinus Serif"]}"#)
            .keeps_document(),
        CommandSpec::new(
            "appearance.toggleInlineTitle",
            "Show Inline Title",
            "Settings › Appearance",
            toggle_inline_title,
        )
        .note("the note's name on top of it, editable: editing it renames the note")
        .example(r#"{"value": false}"#)
        .keeps_document(),
        CommandSpec::new("appearance.toggleFormatBar", "Toggle Formatting Bar", "Settings › Editor", toggle_format_bar)
            .example(r#"{"value": false}"#)
            .keeps_document(),
        CommandSpec::new("appearance.toggleHints", "Toggle Shortcut Hints", "Settings › General", toggle_hints)
            .note("the status bar shows the shortcuts useful where you are")
            .example(r#"{"value": false}"#)
            .keeps_document(),
        CommandSpec::new("appearance.setRibbon", "Show or Configure the Ribbon", "Settings › Appearance", set_ribbon)
            .note("`visible`: whether the ribbon shows down the left side; `items`: its buttons, top to bottom, those left out hidden (command ids among `all`, which the answer lists)")
            .example(r#"{"visible": true, "items": ["file.new", "graph.open", "workspace.commandPalette"]}"#)
            .keeps_document(),
        CommandSpec::new("appearance.setMobileToolbar", "Configure Mobile Toolbar", "Settings › Toolbars", set_mobile_toolbar)
            .shows(Shows::SettingsAt("mobileToolbar"))
            .note("the phone's toolbar over the keyboard, left to right (a narrow window's formatting bar): `items`, command ids among `all`, which the answer lists (those with an icon that need nothing more, or ask for it). Without `items`, the answer only; the window opens the settings at the list")
            .example(r#"{"items": ["edit.undo", "edit.redo", "format.bold", "format.italic"]}"#)
            .keeps_document(),
        CommandSpec::new("appearance.toggleFloatingNavigation", "Toggle Floating Navigation", "Settings › Toolbars", toggle_floating_nav)
            .note("on a phone, the navigation buttons (back, forward, Quick Switcher, new tab, the tabs, the ribbon's menu) float over the note, hidden while the keyboard shows; off, they sit in a bar at the bottom")
            .example(r#"{"value": false}"#)
            .keeps_document(),
        CommandSpec::new("appearance.toggleFullScreenOnScroll", "Toggle Full Screen on Scroll", "Settings › Toolbars", toggle_bars_on_scroll)
            .note("on a phone, the title bar, the navigation and the status bar hide while the note scrolls down, and come back when it scrolls up or reaches its top")
            .example(r#"{"value": false}"#)
            .keeps_document(),
        CommandSpec::new("appearance.setQuickAction", "Configure Quick Action", "Settings › Toolbars", set_quick_action)
            .shows(Shows::SettingsAt("quickAction"))
            .note("what pulling the note down from its top runs, on a touch screen (the command palette at first): `command`, a command the palette offers that needs nothing more, or asks for it. Without `command`, the answer only; the window opens the settings at it")
            .example(r#"{"command": "nav.quickSwitcher"}"#)
            .keeps_document(),
        CommandSpec::new("appearance.setRibbonQuickAccess", "Configure Quick Access Item", "Settings › Toolbars", set_ribbon_quick_access)
            .shows(Shows::SettingsAt("quickAccess"))
            .note("what a tap on the phone's ≡ (the ribbon's menu) runs: `command`, one of the ribbon's commands, or `\"\"`: the menu opens (as at first; a long press always opens it). Without `command`, the answer only; the window opens the settings at it")
            .example(r#"{"command": "graph.open"}"#)
            .keeps_document(),
        CommandSpec::new("workspace.setPinnedCommands", "Pinned Commands", "Settings › Command palette", set_pinned_commands)
            .shows(Shows::SettingsAt("pinnedCommands"))
            .note("the commands the palette lists first, in order, before the recent ones: `items`, command ids the palette offers. Without `items`, the answer only; the window opens the settings at the list")
            .example(r#"{"items": ["file.new", "graph.open"]}"#)
            .keeps_document(),
        CommandSpec::new("appearance.setFrame", "Window Frame Style", "Settings › Appearance", set_frame)
            .note("the desktop window's frame: Pyrite's own title bar (`pyrite`, the default), or the system's (`native`)")
            .example(r#"{"style": "native"}"#)
            .keeps_document(),
        CommandSpec::new("appearance.setAppIcon", "Custom App Icon", "Settings › Appearance", set_app_icon)
            .shows(Shows::Picks("path", crate::shows::List::Pictures))
            .note("a picture of the vault becomes the window's icon (the task bar's, Alt+Tab's), saved with the vault; \"\" puts Pyrite's back")
            .example(r#"{"path": ""}"#)
            .keeps_document(),
        CommandSpec::new("appearance.setTranslucent", "Translucent Window", "Settings › Appearance", set_translucent)
            .note("the bars and side panels let the desktop show through (the note stays opaque); the desktop window takes it when Pyrite starts again, on a desktop that composites windows; answers `shown`, whether this window shows it now")
            .example(r#"{"value": true}"#)
            .keeps_document(),
        CommandSpec::new("appearance.setFormatBar", "Formatting Bar Position", "Settings › Editor", set_format_bar)
            .note("in the note's frame: above it (default), under it, or hidden")
            .example(r#"{"position": "bottom"}"#)
            .keeps_document(),
        CommandSpec::new("appearance.vocabulary", "Theme Vocabulary", "Agents", vocabulary)
            .note("default: all")
            .example(r#"{"part": "variables"}"#)
            .keeps_document(),
        CommandSpec::new("appearance.checkTheme", "Check Theme", "Agents", check_theme)
            .note("neither: the current theme and snippets")
            .example(r#"{"css": "h1 { colour: red }"}"#)
            .keeps_document(),
        CommandSpec::new("appearance.inspect", "Inspect Style", "Agents", inspect)
            .not_in_palette()
            .example(r#"{"path": "editor > h1"}"#)
            .keeps_document(),
        CommandSpec::new("appearance.state", "Appearance State", "Agents", state).keeps_document(),
        CommandSpec::new("document.render", "Render Lines", "Agents", render)
            .example(r#"{"block": 0}"#)
            .keeps_document(),
    ]
}

/// The command's result, with whether the vault's settings were saved (see
/// [`crate::appearance::Appearance::save`]).
fn done(s: &Session, mut v: Value) -> CmdResult {
    let report = s.appearance.save(&s.access, s.settings_dir().as_deref());
    if let Some(o) = v.as_object_mut() {
        o.insert("settings".into(), report);
    }
    Ok(v)
}

fn parse_mode(v: ModeName) -> Mode {
    match v {
        ModeName::Source => Mode::Source,
        ModeName::LivePreview => Mode::LivePreview,
        ModeName::Reading => Mode::Reading,
    }
}

fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Source => "source",
        Mode::LivePreview => "livePreview",
        Mode::Reading => "reading",
    }
}

/// The scheme as set, and as shown (`system`: the system's).
fn scheme_report(a: &crate::appearance::Appearance) -> Value {
    json!({"scheme": a.scheme_mode.as_str(), "shows": a.scheme().name()})
}

fn set_scheme(s: &mut Session, v: SetScheme) -> CmdResult {
    s.appearance.scheme_mode = v.scheme;
    s.appearance.rebuild();
    done(s, scheme_report(&s.appearance))
}

/// The other scheme than the one shown, from then on (no longer the system's).
fn toggle_scheme(s: &mut Session, _: NoParams) -> CmdResult {
    s.appearance.scheme_mode = SchemeMode::fixed(s.appearance.scheme().other());
    s.appearance.rebuild();
    done(s, scheme_report(&s.appearance))
}

/// Not a setting (nothing saved): what the system uses, which `system` follows.
fn set_system_scheme(s: &mut Session, v: SetSystemScheme) -> CmdResult {
    s.appearance.system_scheme = v.scheme.scheme();
    s.appearance.rebuild();
    Ok(scheme_report(&s.appearance))
}

/// The bar of Markdown formatting buttons under the note (the window shows it; saved in the
/// vault like the appearance).
fn toggle_hints(s: &mut Session, v: Toggle) -> CmdResult {
    s.appearance.hints = v.value.unwrap_or(!s.appearance.hints);
    done(s, json!({"hints": s.appearance.hints}))
}

fn set_ribbon(s: &mut Session, v: SetRibbon) -> CmdResult {
    let named = v.items.iter().flatten().chain(&v.button);
    if let Some(unknown) = named.into_iter().find(|id| !RIBBON.contains(&id.as_str())) {
        return Err(CmdError::Params(format!("“{unknown}” isn't a ribbon button")));
    }
    if let Some(items) = &v.items {
        s.appearance.ribbon_items = crate::appearance::ribbon_items(items);
    }
    if let Some(button) = &v.button {
        let items = &mut s.appearance.ribbon_items;
        items.retain(|id| id != button);
        if v.shown != Some(false) {
            // Before the first button that comes after it in the ribbon as it first is.
            let first = |id: &str| RIBBON.iter().position(|r| *r == id).unwrap_or(RIBBON.len());
            let place = items.iter().position(|id| first(id) > first(button)).unwrap_or(items.len());
            items.insert(place, button.clone());
        }
    }
    if let Some(visible) = v.visible {
        s.appearance.ribbon = visible;
    }
    let a = &s.appearance;
    let answer = json!({"visible": a.ribbon, "items": a.ribbon_items, "all": RIBBON});
    done(s, answer)
}

/// The buttons that open a menu of their choices in the toolbar (the window draws it), though
/// the command alone needs one.
const TOOLBAR_MENUS: &[&str] = &["format.heading", "diagram.insert", "table.insert"];

/// Whether a command can be a toolbar button: the palette offers it, it has an icon, and a
/// tap is enough (it needs no parameter, or asks for them, or its button has a menu).
pub fn fits_toolbar(spec: &CommandSpec) -> bool {
    spec.palette
        && !spec.icon.is_empty()
        && ((spec.check)(&json!({})).is_ok() || spec.shows.is_some() || TOOLBAR_MENUS.contains(&spec.id))
}

/// The commands of `items` that `fits` refuses, the first one as an error.
fn check_commands(s: &Session, items: &[String], fits: impl Fn(&CommandSpec) -> bool) -> Result<(), CmdError> {
    match items.iter().find(|id| !s.registry().get(id).is_some_and(&fits)) {
        Some(id) => Err(CmdError::Params(format!("“{id}” can't go in this list"))),
        None => Ok(()),
    }
}

fn set_mobile_toolbar(s: &mut Session, v: SetCommands) -> CmdResult {
    if let Some(items) = &v.items {
        check_commands(s, items, fits_toolbar)?;
        s.appearance.toolbar_items = crate::appearance::distinct(items);
    }
    let all: Vec<&str> = s.registry().all().iter().filter(|spec| fits_toolbar(spec)).map(|spec| spec.id).collect();
    let answer = json!({"items": s.appearance.toolbar_items, "all": all});
    if v.items.is_none() { Ok(answer) } else { done(s, answer) }
}

fn toggle_quick_font_size(s: &mut Session, v: Toggle) -> CmdResult {
    s.appearance.quick_font_size = v.value.unwrap_or(!s.appearance.quick_font_size);
    done(s, json!({"quickFontSize": s.appearance.quick_font_size}))
}

fn toggle_bars_on_scroll(s: &mut Session, v: Toggle) -> CmdResult {
    s.appearance.hide_bars_on_scroll = v.value.unwrap_or(!s.appearance.hide_bars_on_scroll);
    done(s, json!({"fullScreenOnScroll": s.appearance.hide_bars_on_scroll}))
}

fn toggle_floating_nav(s: &mut Session, v: Toggle) -> CmdResult {
    s.appearance.floating_nav = v.value.unwrap_or(!s.appearance.floating_nav);
    done(s, json!({"floatingNavigation": s.appearance.floating_nav}))
}

/// Whether a command can be the quick action: the palette offers it, and it needs nothing
/// more (or asks for it).
pub fn fits_quick_action(spec: &CommandSpec) -> bool {
    spec.palette && ((spec.check)(&json!({})).is_ok() || spec.shows.is_some())
}

fn set_quick_action(s: &mut Session, v: SetQuickAction) -> CmdResult {
    let Some(id) = &v.command else { return Ok(json!({"command": s.appearance.quick_action})) };
    check_commands(s, std::slice::from_ref(id), fits_quick_action)?;
    s.appearance.quick_action = id.clone();
    done(s, json!({"command": id}))
}

/// Whether a command can be ≡'s quick access item: one of those the ribbon may show.
pub fn fits_quick_access(spec: &CommandSpec) -> bool {
    crate::appearance::RIBBON.contains(&spec.id)
}

fn set_ribbon_quick_access(s: &mut Session, v: SetQuickAction) -> CmdResult {
    let Some(id) = &v.command else { return Ok(json!({"command": s.appearance.ribbon_quick_access})) };
    if !id.is_empty() {
        check_commands(s, std::slice::from_ref(id), fits_quick_access)?;
    }
    s.appearance.ribbon_quick_access = id.clone();
    done(s, json!({"command": id}))
}

fn set_pinned_commands(s: &mut Session, v: SetCommands) -> CmdResult {
    if let Some(items) = &v.items {
        check_commands(s, items, |spec| spec.palette)?;
        s.appearance.pinned_commands = crate::appearance::distinct(items);
    }
    let answer = json!({"items": s.appearance.pinned_commands});
    if v.items.is_none() { Ok(answer) } else { done(s, answer) }
}

fn set_app_icon(s: &mut Session, v: SetAppIcon) -> CmdResult {
    let is_picture = |p: &str| {
        let ext = pyrite_model::split_extension(p).1.to_ascii_lowercase();
        crate::attachments::IMAGES.contains(&ext.as_str())
    };
    let Some(path) = v.path else {
        let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
        let tree = io::scan_vault(&s.access, &root)?;
        let mut pictures = crate::attachments::media(&tree, MAX_PICTURES_LISTED);
        pictures.retain(|p| is_picture(p));
        return Ok(json!({"pictures": pictures}));
    };
    s.appearance.app_icon = if path.trim().is_empty() {
        None
    } else {
        let note = pyrite_model::VaultPath::new(path.trim().trim_start_matches('/'))?;
        let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
        if !is_picture(note.as_str()) || !io::exists(&s.access, &root.join(note.as_str())) {
            return Err(CmdError::Params(format!("“{}” isn't a picture of the vault", note.as_str())));
        }
        Some(note.as_str().to_string())
    };
    let icon = s.appearance.app_icon.clone();
    done(s, json!({"icon": icon}))
}

fn set_translucent(s: &mut Session, v: Toggle) -> CmdResult {
    let a = &mut s.appearance;
    a.translucent = v.value.unwrap_or(!a.translucent);
    a.rebuild();
    let (on, shown) = (a.translucent, a.translucent && a.translucent_window);
    done(s, json!({"translucent": on, "shown": shown}))
}

fn set_frame(s: &mut Session, v: SetFrame) -> CmdResult {
    let native = v.style.map_or(!s.appearance.native_frame, |style| style == FrameStyle::Native);
    s.appearance.native_frame = native;
    done(s, json!({"style": if native { "native" } else { "pyrite" }}))
}

fn toggle_inline_title(s: &mut Session, v: Toggle) -> CmdResult {
    s.appearance.inline_title = v.value.unwrap_or(!s.appearance.inline_title);
    done(s, json!({"inlineTitle": s.appearance.inline_title}))
}

fn set_format_bar(s: &mut Session, v: SetFormatBar) -> CmdResult {
    let a = &mut s.appearance;
    a.format_bar = v.position != BarPlace::Hidden;
    if v.position != BarPlace::Hidden {
        a.format_bar_bottom = v.position == BarPlace::Bottom;
    }
    let position = format_bar_place(a);
    done(s, json!({"position": position}))
}

/// Where the formatting bar is: `top`, `bottom` or `hidden`.
pub(crate) fn format_bar_place(a: &crate::appearance::Appearance) -> &'static str {
    match (a.format_bar, a.format_bar_bottom) {
        (false, _) => "hidden",
        (true, true) => "bottom",
        (true, false) => "top",
    }
}

fn toggle_format_bar(s: &mut Session, v: Toggle) -> CmdResult {
    s.appearance.format_bar = v.value.unwrap_or(!s.appearance.format_bar);
    done(s, json!({"formatBar": s.appearance.format_bar}))
}

fn set_mode(s: &mut Session, v: SetMode) -> CmdResult {
    s.appearance.mode = parse_mode(v.mode);
    done(s, json!({"mode": mode_name(s.appearance.mode)}))
}

/// Reading view and back to the editing view (Live Preview).
fn toggle_reading(s: &mut Session, _: NoParams) -> CmdResult {
    s.appearance.mode = if s.appearance.mode == Mode::Reading { Mode::LivePreview } else { Mode::Reading };
    Ok(json!({"mode": mode_name(s.appearance.mode)}))
}

/// Source mode and Live Preview (from Reading view: Source).
fn toggle_source(s: &mut Session, _: NoParams) -> CmdResult {
    s.appearance.mode = if s.appearance.mode == Mode::Source { Mode::LivePreview } else { Mode::Source };
    Ok(json!({"mode": mode_name(s.appearance.mode)}))
}

/// The CSS of `css` or of the file at `path` (read through `io`, under the session's access).
fn css_param(s: &Session, css: Option<&str>, path: Option<&str>) -> Result<Option<(String, String)>, CmdError> {
    match (css, path) {
        (Some(_), Some(_)) => Err(CmdError::Params("give `css` or `path`, not both".into())),
        (Some(css), None) => {
            if css.len() > MAX_CSS {
                return Err(CmdError::Params(format!("`css` is larger than {MAX_CSS} bytes")));
            }
            Ok(Some(("custom".into(), css.to_string())))
        }
        (None, Some(path)) => {
            let path = Path::new(path);
            let css = io::read_text(&s.access, path, MAX_CSS)?;
            let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("theme").to_string();
            Ok(Some((name, css)))
        }
        (None, None) => Ok(None),
    }
}

fn diagnostics_json(d: &[pyrite_style::Diagnostic]) -> Vec<Value> {
    d.iter().map(|d| json!({"line": d.line, "level": d.level, "message": d.message})).collect()
}

fn errors(d: &[pyrite_style::Diagnostic]) -> usize {
    d.iter().filter(|d| d.level == pyrite_style::Level::Error).count()
}

fn set_theme(s: &mut Session, v: SetTheme) -> CmdResult {
    let (sheet, mut report) = theme_param(s, &v)?;
    // The schemes it goes to: the one asked, or each it is made for (the default theme: both).
    let made_for = sheet.as_ref().map_or(pyrite_style::Variants::BOTH, |t| t.variants);
    let schemes: Vec<Scheme> = match v.scheme.map(LightDark::scheme) {
        Some(asked) if !made_for.has(asked) => {
            return Err(CmdError::Params(format!("this theme has nothing for the {} scheme", asked.name())));
        }
        Some(asked) => vec![asked],
        None => Scheme::ALL.into_iter().filter(|sc| made_for.has(*sc)).collect(),
    };
    let a = &mut s.appearance;
    for sc in &schemes {
        a.themes.set(*sc, sheet.clone());
    }
    // A theme for the other scheme than the one shown shows at once (a fixed scheme switches to
    // it; following the system, it shows when the system does).
    if let Some(only) = made_for.only().filter(|o| *o != a.scheme() && a.scheme_mode != SchemeMode::System) {
        a.scheme_mode = SchemeMode::fixed(only);
    }
    a.rebuild();
    if let Some(o) = report.as_object_mut() {
        o.insert("schemes".into(), json!(schemes.iter().map(|sc| sc.name()).collect::<Vec<_>>()));
        o.extend(scheme_report(a).as_object().cloned().unwrap_or_default());
    }
    done(s, report)
}

/// The theme `appearance.setTheme` names (`None`: the default one), and what to report of it.
fn theme_param(s: &Session, v: &SetTheme) -> Result<(Option<Sheet>, Value), CmdError> {
    if let Some(name) = v.builtin.as_deref() {
        if v.css.is_some() || v.path.is_some() {
            return Err(CmdError::Params("give `builtin`, `css` or `path`, not several".into()));
        }
        let t = Sheet::builtin(name).ok_or_else(|| {
            let names: Vec<&str> = pyrite_style::BUILTIN_THEMES.iter().map(|t| t.name).collect();
            CmdError::Params(format!(
                "no built-in theme `{}` (there are: {})",
                name.chars().take(40).collect::<String>(),
                names.join(", ")
            ))
        })?;
        let report = json!({"theme": t.name, "builtin": true});
        return Ok((Some(t), report));
    }
    let Some((default_name, css)) = css_param(s, v.css.as_deref(), v.path.as_deref())? else {
        return Ok((None, json!({"theme": "default"})));
    };
    let name: String = v.name.as_deref().unwrap_or(&default_name).chars().take(80).collect();
    let sheet = Sheet::new(name.clone(), css);
    let report = json!({"theme": name, "rules": sheet.parsed.rules.len(), "diagnostics": diagnostics_json(&sheet.parsed.diagnostics)});
    Ok((Some(sheet), report))
}

/// A scheme's theme, as commands report it.
fn theme_json(t: Option<&Sheet>) -> Value {
    t.map_or_else(|| json!({"name": "default", "builtin": true}), |t| json!({"name": t.name, "builtin": t.builtin}))
}

/// The themes Pyrite ships and the one in use for each scheme.
fn list_themes(s: &mut Session, _: NoParams) -> CmdResult {
    let a = &s.appearance;
    let mut out = json!({
        "default": "default",
        "builtin": pyrite_style::BUILTIN_THEMES,
        "light": theme_json(a.themes.light.as_ref()),
        "dark": theme_json(a.themes.dark.as_ref()),
    });
    if let Some(o) = out.as_object_mut() {
        o.extend(scheme_report(a).as_object().cloned().unwrap_or_default());
    }
    Ok(out)
}

fn add_snippet(s: &mut Session, v: AddSnippet) -> CmdResult {
    let name: String = v.name.chars().take(80).collect();
    let Some((_, css)) = css_param(s, v.css.as_deref(), v.path.as_deref())? else {
        return Err(CmdError::Params("give the snippet's `css` or `path`".into()));
    };
    let replaces = s.appearance.snippets.iter().any(|x| x.name == name);
    if !replaces && s.appearance.snippets.len() >= MAX_SNIPPETS {
        return Err(CmdError::Params(format!("at most {MAX_SNIPPETS} snippets")));
    }
    let sheet = Sheet::new(name.clone(), css);
    let mut report = json!({"snippet": name, "replaced": replaces, "rules": sheet.parsed.rules.len(), "diagnostics": diagnostics_json(&sheet.parsed.diagnostics)});
    if let Some(dir) = s.settings_dir()
        && let Err(e) = Appearance::write_snippet(&s.access, &dir, &name, &sheet.css)
        && let Some(o) = report.as_object_mut()
    {
        o.insert("file".into(), json!({"saved": false, "reason": e.to_string()}));
    }
    match s.appearance.snippets.iter_mut().find(|x| x.name == name) {
        Some(old) => *old = sheet,
        None => s.appearance.snippets.push(sheet),
    }
    s.appearance.rebuild();
    s.appearance.scan_snippets(&s.access, s.settings_dir().as_deref());
    done(s, report)
}

fn needs_settings_folder(s: &Session) -> Option<&'static str> {
    s.settings_dir().is_none().then_some(NO_VAULT)
}

fn set_snippet(s: &mut Session, v: SetSnippet) -> CmdResult {
    let file = file_name(&v.name);
    let on = s.appearance.snippets.iter().position(|x| file_name(&x.name) == file);
    let mut report = json!({"snippet": file, "value": v.value});
    match (v.value, on) {
        (true, None) => {
            if s.appearance.snippets.len() >= MAX_SNIPPETS {
                return Err(CmdError::Params(format!("at most {MAX_SNIPPETS} snippets")));
            }
            let dir = s.settings_dir().ok_or_else(|| CmdError::Disabled(NO_VAULT.into()))?;
            let sheet = Appearance::read_snippet(&s.access, &dir, &file)?;
            if let Some(o) = report.as_object_mut() {
                o.insert("diagnostics".into(), Value::Array(diagnostics_json(&sheet.parsed.diagnostics)));
            }
            s.appearance.snippets.push(sheet);
        }
        (false, Some(i)) => {
            s.appearance.snippets.remove(i);
        }
        // Already as asked.
        _ => return Ok(report),
    }
    s.appearance.rebuild();
    done(s, report)
}

/// The snippets, as commands report them.
fn snippets_json(s: &Session) -> Value {
    let list = s.appearance.snippet_list();
    list.iter().map(|(name, on)| json!({"name": name, "on": on})).collect()
}

fn list_snippets(s: &mut Session, _: NoParams) -> CmdResult {
    s.appearance.scan_snippets(&s.access, s.settings_dir().as_deref());
    Ok(json!({"snippets": snippets_json(s)}))
}

/// After the user edited the files: the folder and the snippets turned on, read again. One
/// whose file is gone turns off; one without a vault stays as it is.
fn reload_snippets(s: &mut Session, _: NoParams) -> CmdResult {
    let Some(dir) = s.settings_dir() else { return Ok(json!({"snippets": snippets_json(s), "problems": []})) };
    let mut problems = Vec::new();
    let names: Vec<String> = s.appearance.snippets.iter().map(|x| x.name.clone()).collect();
    s.appearance.snippets = names
        .iter()
        .filter_map(|n| match Appearance::read_snippet(&s.access, &dir, n) {
            Ok(sheet) => Some(sheet),
            Err(e) => {
                problems.push(e.to_string());
                None
            }
        })
        .collect();
    s.appearance.rebuild();
    s.appearance.scan_snippets(&s.access, Some(&dir));
    done(s, json!({"snippets": snippets_json(s), "problems": problems}))
}

fn snippets_folder(s: &mut Session, _: NoParams) -> CmdResult {
    let dir = s.settings_dir().ok_or_else(|| CmdError::Disabled(NO_VAULT.into()))?;
    let folder = io::create_folder(&s.access, &dir.join(crate::appearance::SNIPPETS_DIR))?;
    Ok(json!({"path": folder.to_string_lossy()}))
}

fn remove_snippet(s: &mut Session, v: Name) -> CmdResult {
    let name = v.name.as_str();
    let before = s.appearance.snippets.len();
    s.appearance.snippets.retain(|x| x.name != name);
    if s.appearance.snippets.len() == before {
        return Err(CmdError::Disabled(format!("no snippet named `{}`", name.chars().take(80).collect::<String>())));
    }
    s.appearance.rebuild();
    done(s, json!({"removed": name}))
}

fn check_theme(s: &mut Session, v: CheckTheme) -> CmdResult {
    match css_param(s, v.css.as_deref(), v.path.as_deref())? {
        Some((name, css)) => {
            let sheet = pyrite_style::parse_linted(&css);
            let d = &sheet.diagnostics;
            Ok(json!({
                "name": name,
                "rules": sheet.rules.len(),
                "ok": d.is_empty(),
                "errors": errors(d),
                "warnings": d.len().saturating_sub(errors(d)),
                "diagnostics": diagnostics_json(d),
            }))
        }
        None => {
            let all = s.appearance.diagnostics();
            let only: Vec<pyrite_style::Diagnostic> = all.iter().map(|(_, d)| d.clone()).collect();
            let list: Vec<Value> = all
                .iter()
                .map(|(sheet, d)| json!({"sheet": sheet, "line": d.line, "level": d.level, "message": d.message}))
                .collect();
            Ok(json!({
                "ok": list.is_empty(),
                "errors": errors(&only),
                "warnings": only.len().saturating_sub(errors(&only)),
                "diagnostics": list,
            }))
        }
    }
}

fn inspect(s: &mut Session, v: Inspect) -> CmdResult {
    let path = v.path.as_str();
    let style = s.appearance.inspect(path).map_err(CmdError::Params)?;
    let mut out = serde_json::to_value(&style).map_err(|e| CmdError::Failed(e.to_string()))?;
    // The variables in scope, resolved: what `var()` would give here.
    let wanted: Vec<String> = match v.vars {
        Some(Vars::Names(names)) => names.into_iter().take(64).collect(),
        Some(Vars::All(true)) => style.vars.keys().take(256).cloned().collect(),
        _ => Vec::new(),
    };
    if !wanted.is_empty()
        && let Some(obj) = out.as_object_mut()
    {
        let vars: serde_json::Map<String, Value> =
            wanted.into_iter().map(|n| (n.clone(), style.var(&n).map_or(Value::Null, resolved))).collect();
        obj.insert("vars".into(), Value::Object(vars));
    }
    Ok(out)
}

/// A variable's value as a theme author reads it: a colour as `#rrggbb(aa)` (so
/// `color-mix(…)` shows what it mixes to), anything else as written.
fn resolved(v: String) -> Value {
    match pyrite_style::value::parse_color(&v) {
        Some(c) => Value::String(c.hex()),
        None => Value::String(v.trim().to_string()),
    }
}

fn state(s: &mut Session, _: NoParams) -> CmdResult {
    let a = &s.appearance;
    Ok(json!({
        "scheme": a.scheme_mode.as_str(),
        "shows": a.scheme().name(),
        "mode": mode_name(a.mode),
        // The theme shown, and each scheme's.
        "theme": a.current_theme().map_or("default", |t| t.name.as_str()),
        "builtinTheme": a.current_theme().is_none_or(|t| t.builtin),
        "lightTheme": theme_json(a.themes.light.as_ref()),
        "darkTheme": theme_json(a.themes.dark.as_ref()),
        "snippets": a.snippets.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(),
        "settings": a.settings.to_json(),
        "diagnostics": a.diagnostics().len(),
    }))
}

fn set_accent(s: &mut Session, v: Accent) -> CmdResult {
    let accent = match v.color.as_deref() {
        None => None,
        Some(c) => Some(pyrite_style::value::parse_color(c).ok_or_else(|| {
            CmdError::Params(format!("`{}` is not a CSS colour", c.chars().take(40).collect::<String>()))
        })?),
    };
    s.appearance.settings.accent = accent;
    s.appearance.rebuild();
    done(s, json!({"accent": accent.map(|c| c.hex())}))
}

fn set_font_size(s: &mut Session, v: FontSize) -> CmdResult {
    let size = match v.size {
        None => None,
        Some(n) => {
            let px =
                Some(n).filter(|x| x.is_finite()).map(|x| x as f32).filter(|x| FONT_SIZES.contains(x)).ok_or_else(
                    || {
                        CmdError::Params(format!(
                            "`size` is a number of pixels from {} to {}",
                            FONT_SIZES.start(),
                            FONT_SIZES.end()
                        ))
                    },
                )?;
            Some(px)
        }
    };
    s.appearance.settings.font_size = size;
    s.appearance.rebuild();
    done(s, json!({"fontSize": size}))
}

fn step_font_size(s: &mut Session, v: StepFontSize) -> CmdResult {
    let shown = s.appearance.settings.font_size.unwrap_or_else(|| {
        let root = pyrite_style::Node { tag: "app", classes: &[], state: 0 };
        s.appearance.theme().compute(&[root]).var_length("--font-size").unwrap_or(16.0)
    });
    let delta = match v.step {
        FontStep::Larger => 1.0,
        FontStep::Smaller => -1.0,
    };
    let size = (shown.round() + delta).clamp(*FONT_SIZES.start(), *FONT_SIZES.end());
    s.appearance.settings.font_size = Some(size);
    s.appearance.rebuild();
    done(s, json!({"fontSize": size}))
}

fn zoom(s: &mut Session, level: f32) -> CmdResult {
    s.appearance.zoom = level;
    // As the level is written (1.1, not the f32's 1.100000023841858).
    let shown = (f64::from(level) * 100.0).round() / 100.0;
    done(s, json!({"zoom": shown}))
}

fn system_fonts(_: &mut Session, _: NoParams) -> CmdResult {
    let families: Vec<&str> = crate::system_fonts::families().iter().map(|f| f.name.as_str()).collect();
    Ok(json!({"families": families}))
}

fn set_font(s: &mut Session, v: SetFont) -> CmdResult {
    let Some(role) = v.role else {
        let each: serde_json::Map<String, Value> =
            FontRole::ALL.iter().map(|r| (r.name().to_string(), json!(s.appearance.settings.fonts(*r)))).collect();
        return Ok(json!({"fonts": each}));
    };
    let role = FontRole::parse(role.as_str())
        .ok_or_else(|| CmdError::Params("`role` is \"interface\", \"text\" or \"monospace\"".into()))?;
    let names: Vec<String> = match (v.families, v.family) {
        (Some(list), _) => list,
        (None, family) => family.into_iter().collect(),
    };
    let families = font_list(&names).ok_or_else(|| {
        CmdError::Params("a family is a font name: letters, digits, spaces, `-`, `_`, at most 64".into())
    })?;
    s.appearance.settings.set_fonts(role, families.clone());
    s.appearance.rebuild();
    done(s, json!({"role": role.name(), "families": families, "family": families.first()}))
}

/// What a theme can select and change: the style tree's nodes, the built-in theme's variables,
/// the properties of the subset.
fn vocabulary(_: &mut Session, v: Vocabulary) -> CmdResult {
    use pyrite_style::{State, parse::PSEUDO_ELEMENTS, props::PROPERTIES, vocab};
    let all = json!({
        "nodes": vocab::NODES,
        "variables": vocab::VARIABLES,
        "properties": PROPERTIES,
        "pseudoClasses": State::NAMES.iter().copied().chain(["root", "is()", "where()", "not()"]).collect::<Vec<_>>(),
        "pseudoElements": PSEUDO_ELEMENTS.iter().map(|p| format!("::{p}")).collect::<Vec<_>>(),
    });
    match v.part {
        None => Ok(all),
        Some(part) => Ok(json!({ part.as_str(): all.get(part.as_str()) })),
    }
}

/// What a note is made of, read once to render its lines.
struct Parts {
    mode: Mode,
    tables: Vec<table::Table>,
    callouts: Vec<callout::Callout>,
    code: Vec<Option<code::CodeLine>>,
    maths: Vec<math::MathBlock>,
    /// Reading view numbers the footnotes (and gathers their definitions at the end).
    notes: Option<footnote::Footnotes>,
}

impl Parts {
    fn of(s: &Session, mode: Mode) -> Parts {
        let doc = &s.tab.doc;
        Parts {
            mode,
            tables: table::tables(doc),
            callouts: callout::callouts(doc),
            code: code::lines(doc),
            maths: math::blocks(doc),
            notes: (mode == Mode::Reading).then(|| footnote::footnotes(doc)),
        }
    }

    /// Line `i`, `b`, as the editor shows it. A table and a `$$` block show as source while the
    /// selection touches them.
    fn line(&self, s: &Session, i: usize, b: &pyrite_model::Block) -> pyrite_render::RenderLine {
        let (from, to) = s.tab.sel.ordered();
        let mode = self.mode;
        let touched = |blocks: &std::ops::Range<usize>| {
            mode != Mode::Reading && blocks.start <= to.block && from.block < blocks.end
        };
        let table = self.tables.iter().find(|t| t.blocks.contains(&i));
        if let Some((t, role)) = table.and_then(|t| Some((t, t.role(i)?))) {
            return render_table_row(b, role, mode, touched(&t.blocks));
        }
        let callout = self.callouts.iter().find(|c| c.blocks.contains(&i));
        if let Some(m) = self.maths.iter().find(|m| m.blocks.contains(&i)) {
            let mut line = render_math_line(b, i == m.blocks.start, &m.tex, mode, touched(&m.blocks));
            // In a callout, the formula is in the callout's box.
            if let Some(c) = callout {
                line.elem = pyrite_render::callout_elem(c.kind, false);
            }
            return line;
        }
        if let Some(c) = callout {
            return render_callout_line(b, c.kind, i == c.blocks.start, mode, i == s.tab.sel.focus.block);
        }
        if let Some(c) = self.code.get(i).copied().flatten() {
            return render_code_line(b, c);
        }
        // The syntax of what the selection touches in the line shows.
        let start = if from.block == i { from.off } else { 0 };
        let end = if to.block == i { to.off } else { b.text.len() };
        pyrite_render::render_line_at(b, mode, (from.block <= i && i <= to.block).then_some(start..end))
    }
}

/// How lines render: their element and runs (source range, style nodes, display).
fn render(s: &mut Session, v: Render) -> CmdResult {
    let mode = match v.mode {
        Some(m) => parse_mode(m),
        None => s.appearance.mode,
    };
    let range = match v.block {
        Some(b) if b >= s.tab.doc.blocks.len() => {
            return Err(CmdError::Params(format!("no block {b} (the document has {})", s.tab.doc.blocks.len())));
        }
        Some(b) => b..b.saturating_add(1),
        None => 0..s.tab.doc.blocks.len().min(200),
    };
    let parts = Parts::of(s, mode);
    let lines: Vec<Value> = range
        .filter_map(|i| {
            let b = s.tab.doc.block(i)?;
            let mut line = parts.line(s, i, b);
            if let Some(n) = &parts.notes {
                footnote::renumber(&mut line, &b.text, n);
            }
            let (shown, _) = line.shown(&b.text);
            let mut out = json!({"block": i, "elem": line.elem, "shown": shown, "runs": line.runs});
            // Strict line breaks: Reading view shows this line and the next as one paragraph.
            let joins = mode == Mode::Reading
                && s.options.strict_line_breaks
                && !parts.tables.iter().any(|t| t.blocks.contains(&i))
                && s.tab.doc.block(i.saturating_add(1)).is_some_and(|n| pyrite_render::joins_next(b, n));
            if joins && let Some(o) = out.as_object_mut() {
                o.insert("joinsNext".into(), json!(true));
            }
            Some(out)
        })
        .collect();
    let Parts { tables, callouts, notes, maths, .. } = parts;
    let tables: Vec<Value> =
        tables.iter().map(|t| json!({"blocks": [t.blocks.start, t.blocks.end], "aligns": t.aligns})).collect();
    let callouts: Vec<Value> = callouts
        .iter()
        .map(|c| {
            // Folded as the source says, unless the reader flipped it (`format.toggleCalloutFold`).
            let flipped = s.tab.doc.block(c.blocks.start).is_some_and(|b| b.folded);
            let folded = c.fold.is_some() && (c.fold == Some('-')) != flipped;
            json!({"blocks": [c.blocks.start, c.blocks.end], "class": c.kind.class, "foldable": c.fold.is_some(), "folded": folded})
        })
        .collect();
    let maths: Vec<Value> = maths
        .iter()
        .map(|m| {
            json!({"blocks": [m.blocks.start, m.blocks.end], "tex": m.tex, "linear": math::linear(&m.tex), "quote": m.quote, "indent": m.indent})
        })
        .collect();
    let mut out =
        json!({"mode": mode_name(mode), "lines": lines, "tables": tables, "callouts": callouts, "math": maths});
    if let (Some(n), Some(o)) = (&notes, out.as_object_mut()) {
        let list =
            n.notes.iter().map(|f| json!({"label": f.label, "number": f.number, "def": f.def, "ref": f.first_ref.0}));
        o.insert("footnotes".into(), list.collect());
    }
    Ok(out)
}
