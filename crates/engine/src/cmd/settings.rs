//! The settings, described as data: sections of settings, each with its current value and the
//! command (and parameters) that changes it. The window's settings dialog is drawn from this
//! description, so every setting it shows is a command an agent can run too; programmatic
//! calls never open a dialog.

use serde_json::{Value, json};

use crate::appearance::{FONT_SIZES, scheme_name};
use crate::{CmdResult, CommandSpec, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("workspace.openSettings", "Open Settings", "View › Settings", open_settings)
            .key("Mod+,")
            .pure(),
    ]
}

/// A choice between values, each option with the parameters that select it.
fn choice(
    id: &str,
    label: &str,
    doc: &str,
    value: &str,
    command: &str,
    options: Vec<(String, String, Value)>,
) -> Value {
    let options: Vec<Value> =
        options.into_iter().map(|(v, l, params)| json!({"value": v, "label": l, "params": params})).collect();
    json!({"id": id, "label": label, "doc": doc, "kind": "choice", "value": value, "command": command, "options": options})
}

/// Every setting, by section. `kind` says how a window shows it:
/// - `toggle`: `value` is a bool, set with `{param: bool}`;
/// - `choice`: `value` is one option's `value`, set with that option's `params`;
/// - `number`: `value` (or null: the theme's own) from `min` to `max`, set with `{param: n}`,
///   reset with `{}`;
/// - `color`: `value` is `#rrggbb` (or null: the theme's own), set with `{param: colour}`, reset
///   with `{}`.
pub fn describe(s: &Session) -> Value {
    let a = &s.appearance;
    let mode = match a.mode {
        pyrite_render::Mode::Source => "source",
        pyrite_render::Mode::LivePreview => "livePreview",
        pyrite_render::Mode::Reading => "reading",
    };
    let views = [("livePreview", "Live Preview"), ("source", "Source mode"), ("reading", "Reading view")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"mode": v})))
        .collect();
    let schemes = [("light", "Light"), ("dark", "Dark")]
        .into_iter()
        .map(|(v, l)| (v.to_string(), l.to_string(), json!({"scheme": v})))
        .collect();
    let mut themes = vec![("default".to_string(), "Pyrite (default)".to_string(), json!({}))];
    themes.extend(
        pyrite_style::BUILTIN_THEMES
            .iter()
            .map(|t| (t.name.to_string(), t.name.to_string(), json!({"builtin": t.name}))),
    );
    let theme = match &a.theme {
        None => "default".to_string(),
        Some(t) => {
            if !t.builtin {
                // A theme from a file or CSS: shown, but chosen again with its CSS only.
                themes.push((t.name.clone(), format!("{} (custom)", t.name), Value::Null));
            }
            t.name.clone()
        }
    };
    json!({"sections": [
        {"id": "editor", "label": "Editor", "settings": [
            choice("view", "Default view", "How notes show when they open: Live Preview hides the Markdown syntax except where the caret is", mode, "workspace.setViewMode", views),
            {"id": "formatBar", "label": "Show formatting bar", "doc": "The bar of Markdown buttons under the note", "kind": "toggle", "value": a.format_bar, "command": "appearance.toggleFormatBar", "param": "value"},
        ]},
        {"id": "appearance", "label": "Appearance", "settings": [
            choice("scheme", "Base color scheme", "Light or dark", scheme_name(a.scheme), "appearance.setScheme", schemes),
            choice("theme", "Theme", "A theme made for one scheme switches to it", &theme, "appearance.setTheme", themes),
            {"id": "accent", "label": "Accent color", "doc": "Links, tags, the caret and selections", "kind": "color", "value": a.settings.accent.map(|c| c.hex()), "command": "appearance.setAccentColor", "param": "color"},
            {"id": "fontSize", "label": "Font size", "doc": "The note's text size, in pixels", "kind": "number", "value": a.settings.font_size, "min": FONT_SIZES.start(), "max": FONT_SIZES.end(), "command": "appearance.setFontSize", "param": "size"},
        ]},
    ]})
}

fn open_settings(s: &mut Session, _: &Value) -> CmdResult {
    Ok(describe(s))
}
