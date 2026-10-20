//! Appearance: light or dark, the editing view, themes and CSS snippets, and how a line
//! renders. None of these change the document; all of them work without a window (CLI,
//! control channel, MCP), so an agent can restyle Pyrite or check a theme.

use std::path::Path;

use pyrite_render::{Mode, render_line, render_table_row, table};
use pyrite_style::Scheme;
use serde_json::{Value, json};

use crate::appearance::{MAX_SNIPPETS, Sheet, scheme_name};
use crate::{CmdError, CmdResult, CommandSpec, Session, io, p};

/// Largest theme or snippet accepted.
const MAX_CSS: usize = pyrite_style::parse::MAX_CSS_BYTES;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("appearance.setScheme", "Use Light or Dark Mode", "Settings › Appearance", set_scheme)
            .params(r#"{"scheme": "light" | "dark"}"#)
            .example(r#"{"scheme": "dark"}"#)
            .pure(),
        CommandSpec::new("appearance.toggleScheme", "Toggle Light/Dark Mode", "Settings › Appearance", toggle_scheme)
            .pure(),
        CommandSpec::new("workspace.togglePreviewMode", "Toggle Reading View", "View › Modes", toggle_reading)
            .key("Mod+E")
            .pure(),
        CommandSpec::new("workspace.toggleSourceMode", "Toggle Live Preview/Source Mode", "View › Modes", toggle_source)
            .pure(),
        CommandSpec::new("workspace.setViewMode", "Set Editing View", "View › Modes", set_mode)
            .params(r#"{"mode": "source" | "livePreview" | "reading"}"#)
            .example(r#"{"mode": "source"}"#)
            .pure(),
        CommandSpec::new("appearance.setTheme", "Set Theme", "Settings › Appearance", set_theme)
            .params(r#"{"css"?: string, "path"?: string (a .css file), "name"?: string} (neither: back to the built-in theme)"#)
            .example(r#"{"css": ":root { --accent: #8a4fff; }", "name": "violet"}"#)
            .pure(),
        CommandSpec::new("appearance.addSnippet", "Add CSS Snippet", "Settings › Appearance", add_snippet)
            .params(r#"{"name": string, "css"?: string, "path"?: string} (same name: replaced)"#)
            .example(r#"{"name": "big-headings", "css": "h1 { font-size: 2.4em; }"}"#)
            .pure(),
        CommandSpec::new("appearance.removeSnippet", "Remove CSS Snippet", "Settings › Appearance", remove_snippet)
            .params(r#"{"name": string}"#)
            .example(r#"{"name": "big-headings"}"#)
            .pure(),
        CommandSpec::new("appearance.checkTheme", "Check Theme", "Agents", check_theme)
            .params(r#"{"css"?: string, "path"?: string} (neither: the current theme and snippets)"#)
            .example(r#"{"css": "h1 { colour: red }"}"#)
            .pure(),
        CommandSpec::new("appearance.inspect", "Inspect Style", "Agents", inspect)
            .params(r#"{"path": string (style nodes, e.g. "editor > h1 > strong" or "palette item.is-selected:hover")}"#)
            .example(r#"{"path": "editor > h1"}"#)
            .pure(),
        CommandSpec::new("appearance.state", "Appearance State", "Agents", state).pure(),
        CommandSpec::new("document.render", "Render Lines", "Agents", render)
            .params(r#"{"block"?: usize (default: all, up to 200), "mode"?: "source" | "livePreview" | "reading"}"#)
            .example(r#"{"block": 0}"#)
            .pure(),
    ]
}

/// The command's result, with whether the vault's settings were saved (see
/// [`crate::appearance::Appearance::save`]).
fn done(s: &Session, mut v: Value) -> CmdResult {
    let report = s.appearance.save(&s.access, s.vault_root.as_deref());
    if let Some(o) = v.as_object_mut() {
        o.insert("settings".into(), report);
    }
    Ok(v)
}

fn parse_mode(v: &str) -> Result<Mode, CmdError> {
    match v {
        "source" => Ok(Mode::Source),
        "livePreview" => Ok(Mode::LivePreview),
        "reading" => Ok(Mode::Reading),
        _ => Err(CmdError::Params("`mode` is \"source\", \"livePreview\" or \"reading\"".into())),
    }
}

fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Source => "source",
        Mode::LivePreview => "livePreview",
        Mode::Reading => "reading",
    }
}

fn set_scheme(s: &mut Session, v: &Value) -> CmdResult {
    let scheme = match p::req_str(v, "scheme")? {
        "light" => Scheme::Light,
        "dark" => Scheme::Dark,
        _ => return Err(CmdError::Params("`scheme` is \"light\" or \"dark\"".into())),
    };
    s.appearance.scheme = scheme;
    s.appearance.rebuild();
    done(s, json!({"scheme": scheme_name(scheme)}))
}

fn toggle_scheme(s: &mut Session, _: &Value) -> CmdResult {
    let next = if s.appearance.scheme == Scheme::Dark { "light" } else { "dark" };
    set_scheme(s, &json!({"scheme": next}))
}

fn set_mode(s: &mut Session, v: &Value) -> CmdResult {
    s.appearance.mode = parse_mode(p::req_str(v, "mode")?)?;
    done(s, json!({"mode": mode_name(s.appearance.mode)}))
}

/// Reading view and back to the editing view (Live Preview).
fn toggle_reading(s: &mut Session, _: &Value) -> CmdResult {
    s.appearance.mode = if s.appearance.mode == Mode::Reading { Mode::LivePreview } else { Mode::Reading };
    Ok(json!({"mode": mode_name(s.appearance.mode)}))
}

/// Source mode and Live Preview (from Reading view: Source).
fn toggle_source(s: &mut Session, _: &Value) -> CmdResult {
    s.appearance.mode = if s.appearance.mode == Mode::Source { Mode::LivePreview } else { Mode::Source };
    Ok(json!({"mode": mode_name(s.appearance.mode)}))
}

/// The CSS of `css` or of the file at `path` (read through `io`, under the session's access).
fn css_param(s: &Session, v: &Value) -> Result<Option<(String, String)>, CmdError> {
    match (p::str(v, "css"), p::str(v, "path")) {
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
    d.iter().map(|d| json!({"line": d.line, "message": d.message})).collect()
}

fn set_theme(s: &mut Session, v: &Value) -> CmdResult {
    let Some((default_name, css)) = css_param(s, v)? else {
        s.appearance.theme = None;
        s.appearance.rebuild();
        return done(s, json!({"theme": "default"}));
    };
    let name: String = p::str(v, "name").unwrap_or(&default_name).chars().take(80).collect();
    let sheet = Sheet::new(name.clone(), css);
    let report = json!({"theme": name, "rules": sheet.parsed.rules.len(), "diagnostics": diagnostics_json(&sheet.parsed.diagnostics)});
    s.appearance.theme = Some(sheet);
    s.appearance.rebuild();
    done(s, report)
}

fn add_snippet(s: &mut Session, v: &Value) -> CmdResult {
    let name: String = p::req_str(v, "name")?.chars().take(80).collect();
    let Some((_, css)) = css_param(s, v)? else {
        return Err(CmdError::Params("give the snippet's `css` or `path`".into()));
    };
    let replaces = s.appearance.snippets.iter().any(|x| x.name == name);
    if !replaces && s.appearance.snippets.len() >= MAX_SNIPPETS {
        return Err(CmdError::Params(format!("at most {MAX_SNIPPETS} snippets")));
    }
    let sheet = Sheet::new(name.clone(), css);
    let report = json!({"snippet": name, "replaced": replaces, "rules": sheet.parsed.rules.len(), "diagnostics": diagnostics_json(&sheet.parsed.diagnostics)});
    match s.appearance.snippets.iter_mut().find(|x| x.name == name) {
        Some(old) => *old = sheet,
        None => s.appearance.snippets.push(sheet),
    }
    s.appearance.rebuild();
    done(s, report)
}

fn remove_snippet(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?;
    let before = s.appearance.snippets.len();
    s.appearance.snippets.retain(|x| x.name != name);
    if s.appearance.snippets.len() == before {
        return Err(CmdError::Disabled(format!("no snippet named `{}`", name.chars().take(80).collect::<String>())));
    }
    s.appearance.rebuild();
    done(s, json!({"removed": name}))
}

fn check_theme(s: &mut Session, v: &Value) -> CmdResult {
    match css_param(s, v)? {
        Some((name, css)) => {
            let sheet = pyrite_style::parse(&css);
            Ok(
                json!({"name": name, "rules": sheet.rules.len(), "ok": sheet.diagnostics.is_empty(), "diagnostics": diagnostics_json(&sheet.diagnostics)}),
            )
        }
        None => {
            let all: Vec<Value> = s
                .appearance
                .diagnostics()
                .into_iter()
                .map(|(sheet, d)| json!({"sheet": sheet, "line": d.line, "message": d.message}))
                .collect();
            Ok(json!({"ok": all.is_empty(), "diagnostics": all}))
        }
    }
}

fn inspect(s: &mut Session, v: &Value) -> CmdResult {
    let path = p::req_str(v, "path")?;
    let style = s.appearance.inspect(path).map_err(CmdError::Params)?;
    let mut out = serde_json::to_value(&style).map_err(|e| CmdError::Failed(e.to_string()))?;
    // Colours as `#rrggbb(aa)`: what a theme author writes.
    if let Some(obj) = out.as_object_mut() {
        obj.insert("color".into(), json!(style.color.hex()));
        obj.insert("background".into(), json!(style.background.hex()));
        obj.insert("border_color".into(), json!(style.border_color.hex()));
    }
    Ok(out)
}

fn state(s: &mut Session, _: &Value) -> CmdResult {
    let a = &s.appearance;
    Ok(json!({
        "scheme": scheme_name(a.scheme),
        "mode": mode_name(a.mode),
        "theme": a.theme.as_ref().map_or("default", |t| t.name.as_str()),
        "snippets": a.snippets.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(),
        "diagnostics": a.diagnostics().len(),
    }))
}

/// How lines render: their element and runs (source range, style nodes, display).
fn render(s: &mut Session, v: &Value) -> CmdResult {
    let mode = match p::str(v, "mode") {
        Some(m) => parse_mode(m)?,
        None => s.appearance.mode,
    };
    let caret = s.sel.focus.block;
    let range = match p::usize(v, "block") {
        Some(b) if b >= s.doc.blocks.len() => {
            return Err(CmdError::Params(format!("no block {b} (the document has {})", s.doc.blocks.len())));
        }
        Some(b) => b..b.saturating_add(1),
        None => 0..s.doc.blocks.len().min(200),
    };
    let tables = table::tables(&s.doc);
    let sel = s.sel.ordered();
    let lines: Vec<Value> = range
        .filter_map(|i| s.doc.block(i).map(|b| (i, b)))
        .map(|(i, b)| {
            let in_table = tables.iter().find(|t| t.blocks.contains(&i));
            let r = match in_table.and_then(|t| t.role(i).map(|role| (t, role))) {
                Some((t, role)) => {
                    // A table shows as source while the selection touches it.
                    let active = mode != Mode::Reading && t.blocks.start <= sel.1.block && sel.0.block < t.blocks.end;
                    render_table_row(b, role, mode, active)
                }
                None => render_line(b, mode, i == caret),
            };
            let (shown, _) = r.shown(&b.text);
            json!({"block": i, "elem": r.elem, "shown": shown, "runs": r.runs})
        })
        .collect();
    let tables: Vec<Value> =
        tables.iter().map(|t| json!({"blocks": [t.blocks.start, t.blocks.end], "aligns": t.aligns})).collect();
    Ok(json!({"mode": mode_name(mode), "lines": lines, "tables": tables}))
}
