//! Terminals (`terminal.*`, [`crate::terminal`]): one opens in a new tab, or in an empty tab;
//! each setting of Settings › Terminal is a command.

use serde_json::{Value, json};

use crate::params::{NoParams, Toggle};
use crate::shows::Shows;
use crate::terminal::{self, Bell, CursorShape, MAX_ITEMS, MAX_TEXT, Settings, Slot, StartIn, TerminalTab};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

params! {
    pub struct SetShell {
        /// The program a new terminal runs (empty: the system's own shell).
        program: Option<String>,
        /// Its arguments, used with a program named.
        args: Option<Vec<String>>,
    }
}

params! {
    pub struct SetStartFolder {
        /// Where a new terminal starts.
        start: Option<StartIn>,
        /// The folder for `"folder"`: absolute, or in the vault.
        folder: Option<String>,
    }
}

params! {
    pub struct SetEnvironment {
        /// `NAME=value` each, added to Pyrite's own environment (a line without a name is left out).
        variables: Option<Vec<String>>,
    }
}

params! {
    pub struct SetFont {
        /// Font families, in the order tried (empty: the theme's monospace font).
        families: Option<Vec<String>>,
    }
}

params! {
    pub struct SetFontSize {
        /// In points, 6 to 48 (none: the theme's code size).
        size: Option<f64>,
    }
}

params! {
    pub struct SetNumber {
        /// The new value.
        value: Option<f64>,
    }
}

params! {
    pub struct SetColor {
        /// Which colour (none: the settings, unchanged; the window opens them there).
        slot: Option<Slot>,
        /// `#rrggbb` (none: the theme's own).
        color: Option<String>,
    }
}

params! {
    pub struct SetCursor {
        /// Its shape, until a program asks for another.
        shape: Option<CursorShape>,
        /// Whether it blinks.
        blink: Option<bool>,
    }
}

params! {
    pub struct SetBell {
        /// What a program's bell does.
        bell: Option<Bell>,
    }
}

const LOCATION: &str = "Settings › Terminal";

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("terminal.open", "Open Terminal", "View › Terminal", open)
            .note("always in a new tab, in the folder Settings › Terminal names, running its shell; the window starts the program when it first shows the tab")
            .when(terminal::available)
            .shows(Shows::Terminal)
            .keeps_document(),
        CommandSpec::new("terminal.openHere", "Open Terminal in This Tab", "View › Terminal", open_here)
            .note("an empty tab (a new tab's page) becomes a terminal")
            .when(empty_tab)
            .shows(Shows::Terminal)
            .not_in_palette()
            .keeps_document(),
        CommandSpec::new("terminal.setShell", "Terminal: Set Shell", LOCATION, set_shell)
            .shows(Shows::SettingsAt("terminalShell"))
            .note("for the terminals opened from now on; `program` empty: the system's own (the user's shell; PowerShell on Windows; /system/bin/sh on Android)")
            .example(r#"{"program": "/bin/bash", "args": ["--login"]}"#)
            .keeps_document(),
        CommandSpec::new("terminal.setStartFolder", "Terminal: Set Starting Folder", LOCATION, set_start_folder)
            .shows(Shows::SettingsAt("terminalStart"))
            .example(r#"{"start": "note"}"#)
            .keeps_document(),
        CommandSpec::new("terminal.setEnvironment", "Terminal: Set Environment Variables", LOCATION, set_environment)
            .shows(Shows::SettingsAt("terminalEnv"))
            .example(r#"{"variables": ["EDITOR=vim", "LANG=fr_FR.UTF-8"]}"#)
            .keeps_document(),
        CommandSpec::new("terminal.setFont", "Terminal: Set Font", LOCATION, set_font)
            .shows(Shows::SettingsAt("terminalFont"))
            .example(r#"{"families": ["JetBrains Mono", "Liberation Mono"]}"#)
            .keeps_document(),
        CommandSpec::new("terminal.setFontSize", "Terminal: Set Font Size", LOCATION, set_font_size)
            .note("none: the theme's code size")
            .example(r#"{"size": 14}"#)
            .keeps_document(),
        CommandSpec::new("terminal.setLineHeight", "Terminal: Set Line Height", LOCATION, set_line_height)
            .shows(Shows::SettingsAt("terminalLineHeight"))
            .note("a multiple of the font's own, 0.8 to 2")
            .example(r#"{"value": 1.2}"#)
            .keeps_document(),
        CommandSpec::new("terminal.setColor", "Terminal: Set Color", LOCATION, set_color)
            .shows(Shows::SettingsAt("terminalColor:black"))
            .note("`color` none: the theme's own (its `--terminal-…` variable)")
            .example(r##"{"slot": "red", "color": "#e06c75"}"##)
            .keeps_document(),
        CommandSpec::new("terminal.setCursor", "Terminal: Set Cursor", LOCATION, set_cursor)
            .shows(Shows::SettingsAt("terminalCursor"))
            .example(r#"{"shape": "bar", "blink": true}"#)
            .keeps_document(),
        CommandSpec::new("terminal.setScrollback", "Terminal: Set Scrollback", LOCATION, set_scrollback)
            .shows(Shows::SettingsAt("terminalScrollback"))
            .note("lines kept above the view, 0 to 100,000; for the terminals opened from now on")
            .example(r#"{"value": 5000}"#)
            .keeps_document(),
        CommandSpec::new("terminal.setCopyOnSelect", "Terminal: Copy on Select", LOCATION, set_copy_on_select)
            .example(r#"{"value": true}"#)
            .keeps_document(),
        CommandSpec::new("terminal.setBell", "Terminal: Set Bell", LOCATION, set_bell)
            .shows(Shows::SettingsAt("terminalBell"))
            .example(r#"{"bell": "none"}"#)
            .keeps_document(),
        CommandSpec::new("terminal.setOptionAsMeta", "Terminal: Option as Meta", LOCATION, set_option_as_meta)
            .note("on a Mac: Option sends Meta (Escape first) rather than its own characters")
            .example(r#"{"value": true}"#)
            .keeps_document(),
        CommandSpec::new("terminal.setPadding", "Terminal: Set Padding", LOCATION, set_padding)
            .shows(Shows::SettingsAt("terminalPadding"))
            .note("room around the cells, 0 to 48 points")
            .example(r#"{"value": 8}"#)
            .keeps_document(),
    ]
}

/// Enabled where there are terminals, in an empty tab.
fn empty_tab(s: &Session) -> Option<&'static str> {
    terminal::available(s).or(if s.tab_is_empty() { None } else { Some("the active tab isn't empty") })
}

/// What a command answers: the terminal's tab, what it runs, where.
fn opened(s: &Session) -> Value {
    let launch = s.tab.terminal.as_ref().map(|t| t.launch.clone()).unwrap_or_default();
    json!({"tab": s.active_tab(), "program": launch.program, "args": launch.args, "folder": launch.cwd})
}

fn open(s: &mut Session, _: NoParams) -> CmdResult {
    if s.tab_count() >= crate::tabs::MAX_TABS {
        return Err(CmdError::Failed(format!("at most {} tabs are open at once", crate::tabs::MAX_TABS)));
    }
    // Where it starts may be the open note's folder: read before the new tab hides the note.
    let launch = s.launch();
    crate::cmd::workspace::leave(s)?;
    s.push_tab();
    s.tab.terminal = Some(TerminalTab::new(launch));
    Ok(opened(s))
}

fn open_here(s: &mut Session, _: NoParams) -> CmdResult {
    s.tab.terminal = Some(TerminalTab::new(s.launch()));
    Ok(opened(s))
}

/// Change the settings with `change`, which checks its values first; the settings as they are
/// now, answered.
fn change(s: &mut Session, change: impl FnOnce(&mut Settings) -> Result<(), CmdError>) -> CmdResult {
    let mut next = s.terminals.settings.clone();
    change(&mut next)?;
    s.terminals.save(next)?;
    Ok(serde_json::to_value(&s.terminals.settings).unwrap_or(Value::Null))
}

/// A text within [`MAX_TEXT`].
fn text(name: &str, t: String) -> Result<String, CmdError> {
    if t.len() > MAX_TEXT {
        return Err(CmdError::Params(format!("`{name}` is at most {MAX_TEXT} bytes")));
    }
    Ok(t)
}

/// A list of at most [`MAX_ITEMS`] texts.
fn list(name: &str, items: Vec<String>) -> Result<Vec<String>, CmdError> {
    if items.len() > MAX_ITEMS {
        return Err(CmdError::Params(format!("`{name}` has at most {MAX_ITEMS} items")));
    }
    items.into_iter().map(|t| text(name, t)).collect()
}

/// A number within `range`.
fn within(name: &str, v: f64, range: &std::ops::RangeInclusive<f64>) -> Result<f64, CmdError> {
    if !v.is_finite() || !range.contains(&v) {
        return Err(CmdError::Params(format!("`{name}` is from {} to {}", range.start(), range.end())));
    }
    Ok(v)
}

fn set_shell(s: &mut Session, v: SetShell) -> CmdResult {
    change(s, |t| {
        if let Some(p) = v.program {
            t.program = text("program", p.trim().to_string())?;
        }
        if let Some(args) = v.args {
            t.args = list("args", args)?;
        }
        Ok(())
    })
}

fn set_start_folder(s: &mut Session, v: SetStartFolder) -> CmdResult {
    change(s, |t| {
        if let Some(folder) = v.folder {
            t.folder = text("folder", folder.trim().to_string())?;
        }
        if let Some(start) = v.start {
            t.start = start;
        }
        Ok(())
    })
}

fn set_environment(s: &mut Session, v: SetEnvironment) -> CmdResult {
    change(s, |t| {
        // Kept as written; a line without `NAME=` is left out when a terminal starts
        // ([`Settings::variables`]), as the settings field shows it.
        if let Some(lines) = v.variables {
            t.env = list("variables", lines)?;
        }
        Ok(())
    })
}

fn set_font(s: &mut Session, v: SetFont) -> CmdResult {
    change(s, |t| {
        if let Some(families) = v.families {
            let families = list("families", families)?;
            t.fonts = families.into_iter().map(|f| f.trim().to_string()).filter(|f| !f.is_empty()).collect();
        }
        Ok(())
    })
}

fn set_font_size(s: &mut Session, v: SetFontSize) -> CmdResult {
    change(s, |t| {
        t.font_size = v.size.map(|size| within("size", size, &terminal::FONT_SIZES)).transpose()?;
        Ok(())
    })
}

fn set_line_height(s: &mut Session, v: SetNumber) -> CmdResult {
    change(s, |t| {
        if let Some(value) = v.value {
            t.line_height = within("value", value, &terminal::LINE_HEIGHTS)?;
        }
        Ok(())
    })
}

fn set_color(s: &mut Session, v: SetColor) -> CmdResult {
    let Some(slot) = v.slot else {
        if v.color.is_some() {
            return Err(CmdError::Params("`color` needs its `slot`".into()));
        }
        return change(s, |_| Ok(()));
    };
    change(s, |t| {
        match v.color {
            Some(c) => {
                let rgb = terminal::parse_hex(c.trim())
                    .ok_or_else(|| CmdError::Params(format!("`color` is #rrggbb, not {c:?}")))?;
                let hex = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
                t.colors.insert(slot.as_str().to_string(), hex);
            }
            None => {
                t.colors.remove(slot.as_str());
            }
        }
        Ok(())
    })
}

fn set_cursor(s: &mut Session, v: SetCursor) -> CmdResult {
    change(s, |t| {
        if let Some(shape) = v.shape {
            t.cursor = shape;
        }
        if let Some(blink) = v.blink {
            t.blink = blink;
        }
        Ok(())
    })
}

fn set_scrollback(s: &mut Session, v: SetNumber) -> CmdResult {
    change(s, |t| {
        if let Some(value) = v.value {
            t.scrollback = within("value", value.round(), &terminal::SCROLLBACKS)? as u32;
        }
        Ok(())
    })
}

fn set_copy_on_select(s: &mut Session, v: Toggle) -> CmdResult {
    change(s, |t| {
        t.copy_on_select = v.value.unwrap_or(!t.copy_on_select);
        Ok(())
    })
}

fn set_bell(s: &mut Session, v: SetBell) -> CmdResult {
    change(s, |t| {
        if let Some(bell) = v.bell {
            t.bell = bell;
        }
        Ok(())
    })
}

fn set_option_as_meta(s: &mut Session, v: Toggle) -> CmdResult {
    change(s, |t| {
        t.option_as_meta = v.value.unwrap_or(!t.option_as_meta);
        Ok(())
    })
}

fn set_padding(s: &mut Session, v: SetNumber) -> CmdResult {
    change(s, |t| {
        if let Some(value) = v.value {
            t.padding = within("value", value, &terminal::PADDINGS)?;
        }
        Ok(())
    })
}

/// Settings › Terminal ([`crate::cmd::settings::describe`]).
pub fn section(s: &Session) -> Value {
    let t = &s.terminals.settings;
    let options = |pairs: &[(&str, &str)], param: &str| -> Vec<Value> {
        pairs.iter().map(|(v, l)| json!({"value": v, "label": l, "params": {param: v}})).collect()
    };
    let starts = options(
        &[
            ("vault", "Vault folder"),
            ("note", "Same folder as current file"),
            ("folder", "In the folder specified below"),
        ],
        "start",
    );
    let mut rows = vec![
        json!({"id": "terminalShell", "label": "Shell", "doc": "The program a new terminal runs. Empty: the system's own shell", "kind": "text", "value": t.program, "command": "terminal.setShell", "param": "program", "placeholder": default_shell()}),
        json!({"id": "terminalArgs", "label": "Shell arguments", "doc": "One per line, given to the program named above", "kind": "lines", "value": t.args, "command": "terminal.setShell", "param": "args"}),
        json!({"id": "terminalStart", "label": "Starting folder", "doc": "Where a new terminal starts", "kind": "choice", "value": t.start.as_str(), "command": "terminal.setStartFolder", "options": starts}),
    ];
    if t.start == StartIn::Folder {
        rows.push(json!({"id": "terminalFolder", "label": "Folder", "doc": "Absolute, or in the vault", "kind": "text", "value": t.folder, "command": "terminal.setStartFolder", "param": "folder", "params": {"start": "folder"}, "placeholder": "~/Projects"}));
    }
    rows.extend([
        json!({"id": "terminalEnv", "label": "Environment variables", "doc": "One NAME=value per line, added to Pyrite's own environment", "kind": "lines", "value": t.env, "command": "terminal.setEnvironment", "param": "variables"}),
        fonts_row(s),
        json!({"id": "terminalFontSize", "label": "Font size", "doc": "Reset: the size of the theme's code", "kind": "number", "value": t.font_size, "min": terminal::FONT_SIZES.start(), "max": terminal::FONT_SIZES.end(), "unit": "px", "reset": true, "command": "terminal.setFontSize", "param": "size"}),
        json!({"id": "terminalLineHeight", "label": "Line height", "doc": "A multiple of the font's own", "kind": "number", "value": t.line_height, "min": terminal::LINE_HEIGHTS.start(), "max": terminal::LINE_HEIGHTS.end(), "step": 0.05, "command": "terminal.setLineHeight", "param": "value"}),
        json!({"id": "terminalPadding", "label": "Padding", "doc": "Room around the text", "kind": "number", "value": t.padding, "min": terminal::PADDINGS.start(), "max": terminal::PADDINGS.end(), "unit": "px", "command": "terminal.setPadding", "param": "value"}),
        json!({"id": "terminalCursor", "label": "Cursor shape", "doc": "Until a program asks for another", "kind": "choice", "value": t.cursor.as_str(), "command": "terminal.setCursor", "options": options(&[("block", "Block"), ("bar", "Bar"), ("underline", "Underline")], "shape")}),
        json!({"id": "terminalBlink", "label": "Blinking cursor", "doc": "", "kind": "toggle", "value": t.blink, "command": "terminal.setCursor", "param": "blink"}),
        json!({"id": "terminalScrollback", "label": "Scrollback", "doc": "Lines kept above the view, for the terminals opened from now on", "kind": "number", "value": t.scrollback, "min": terminal::SCROLLBACKS.start(), "max": terminal::SCROLLBACKS.end(), "step": 1000, "command": "terminal.setScrollback", "param": "value"}),
        json!({"id": "terminalCopyOnSelect", "label": "Copy on select", "doc": "Selected text goes to the clipboard at once", "kind": "toggle", "value": t.copy_on_select, "command": "terminal.setCopyOnSelect", "param": "value"}),
        json!({"id": "terminalBell", "label": "Bell", "doc": "What a program's bell does", "kind": "choice", "value": t.bell.as_str(), "command": "terminal.setBell", "options": options(&[("visual", "Visual"), ("none", "None")], "bell")}),
    ]);
    // Option is a Mac's key.
    if cfg!(target_os = "macos") {
        rows.push(json!({"id": "terminalOptionAsMeta", "label": "Option as Meta", "doc": "Option sends Meta (Escape first), as shells' Alt shortcuts want, rather than its own characters", "kind": "toggle", "value": t.option_as_meta, "command": "terminal.setOptionAsMeta", "param": "value"}));
    }
    rows.extend(Slot::ALL.iter().map(|slot| {
        json!({"id": format!("terminalColor:{}", slot.as_str()), "label": slot.label(), "doc": "", "kind": "color",
               "value": t.color(*slot), "var": slot.var(), "command": "terminal.setColor", "param": "color",
               "params": {"slot": slot.as_str()}})
    }));
    json!({"id": "terminal", "label": "Terminal", "settings": rows})
}

/// The font families' row: those listed, and those that can be added (the bundled ones, then
/// the system's).
fn fonts_row(s: &Session) -> Value {
    let value = &s.terminals.settings.fonts;
    let listed = |f: &str| value.iter().any(|v| v.eq_ignore_ascii_case(f));
    let bundled = crate::system_fonts::BUNDLED.iter().copied();
    let system = crate::system_fonts::families().iter().map(|f| f.name.as_str());
    let choices: Vec<&str> = bundled.chain(system).filter(|f| !listed(f)).collect();
    json!({
        "id": "terminalFont", "label": "Font", "doc": "Families tried in order; none: the theme's monospace font",
        "kind": "fonts", "value": value, "choices": choices, "none": "Theme default",
        "command": "terminal.setFont", "param": "families",
    })
}

/// The system's shell, named in the empty field.
#[cfg(not(target_arch = "wasm32"))]
fn default_shell() -> String {
    pyrite_terminal::shell::default_name()
}

#[cfg(target_arch = "wasm32")]
fn default_shell() -> String {
    String::new()
}
