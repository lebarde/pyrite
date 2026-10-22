//! Appearance: light or dark, the editing view, themes and CSS snippets, and how a line
//! renders. None of these change the document; all of them work without a window (CLI,
//! control channel, MCP), so an agent can restyle Pyrite or check a theme.

use std::path::Path;

use pyrite_render::{
    Mode, callout, code, footnote, math, render_callout_line, render_code_line, render_line, render_math_line,
    render_table_row, table,
};
use pyrite_style::Scheme;
use serde_json::{Value, json};

use crate::appearance::{FONT_SIZES, FontRole, MAX_SNIPPETS, Sheet, font_name, scheme_name};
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
            .params(r#"{"builtin"?: string (see appearance.listThemes), "css"?: string, "path"?: string (a .css file), "name"?: string} (none: back to the default theme)"#)
            .example(r#"{"css": ":root { --accent: #8a4fff; }", "name": "violet"}"#)
            .pure(),
        CommandSpec::new("appearance.listThemes", "List Themes", "Settings › Appearance", list_themes).pure(),
        CommandSpec::new("appearance.addSnippet", "Add CSS Snippet", "Settings › Appearance", add_snippet)
            .params(r#"{"name": string, "css"?: string, "path"?: string} (same name: replaced)"#)
            .example(r#"{"name": "big-headings", "css": "h1 { font-size: 2.4em; }"}"#)
            .pure(),
        CommandSpec::new("appearance.removeSnippet", "Remove CSS Snippet", "Settings › Appearance", remove_snippet)
            .params(r#"{"name": string}"#)
            .example(r#"{"name": "big-headings"}"#)
            .pure(),
        CommandSpec::new("appearance.setAccentColor", "Set Accent Color", "Settings › Appearance", set_accent)
            .params(r#"{"color"?: CSS colour} (none: the theme's own)"#)
            .example(r##"{"color": "#8a4fff"}"##)
            .pure(),
        CommandSpec::new("appearance.setFontSize", "Set Font Size", "Settings › Appearance", set_font_size)
            .params(r#"{"size"?: number (pixels, 8 to 48)} (none: the theme's own)"#)
            .example(r#"{"size": 18}"#)
            .pure(),
        CommandSpec::new("appearance.setFont", "Set Font", "Settings › Appearance", set_font)
            .params(r#"{"role": "interface" | "text" | "monospace", "family"?: string} (no family: the theme's own)"#)
            .example(r#"{"role": "text", "family": "Liberation Serif"}"#)
            .pure(),
        CommandSpec::new("appearance.toggleInlineTitle", "Show Inline Title", "Settings › Appearance", toggle_inline_title)
            .params(r#"{"value"?: bool (default: toggle)} (the note's name on top of it, editable: editing it renames the note)"#)
            .example(r#"{"value": false}"#)
            .pure(),
        CommandSpec::new("appearance.toggleFormatBar", "Toggle Formatting Bar", "Settings › Editor", toggle_format_bar)
            .params(r#"{"value"?: bool (default: toggle)}"#)
            .example(r#"{"value": false}"#)
            .pure(),
        CommandSpec::new("appearance.vocabulary", "Theme Vocabulary", "Agents", vocabulary)
            .params(r#"{"part"?: "nodes" | "variables" | "properties"} (default: all)"#)
            .example(r#"{"part": "variables"}"#)
            .pure(),
        CommandSpec::new("appearance.checkTheme", "Check Theme", "Agents", check_theme)
            .params(r#"{"css"?: string, "path"?: string} (neither: the current theme and snippets)"#)
            .example(r#"{"css": "h1 { colour: red }"}"#)
            .pure(),
        CommandSpec::new("appearance.inspect", "Inspect Style", "Agents", inspect)
            .params(r#"{"path": string (style nodes, e.g. "editor > h1 > strong" or "palette item.is-selected:hover"), "vars"?: true | [string] (the custom properties in scope)}"#)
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

/// The bar of Markdown formatting buttons under the note (the window shows it; saved in the
/// vault like the appearance).
fn toggle_inline_title(s: &mut Session, v: &Value) -> CmdResult {
    s.appearance.inline_title = p::bool(v, "value").unwrap_or(!s.appearance.inline_title);
    done(s, json!({"inlineTitle": s.appearance.inline_title}))
}

fn toggle_format_bar(s: &mut Session, v: &Value) -> CmdResult {
    s.appearance.format_bar = p::bool(v, "value").unwrap_or(!s.appearance.format_bar);
    done(s, json!({"formatBar": s.appearance.format_bar}))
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
    d.iter().map(|d| json!({"line": d.line, "level": d.level, "message": d.message})).collect()
}

fn errors(d: &[pyrite_style::Diagnostic]) -> usize {
    d.iter().filter(|d| d.level == pyrite_style::Level::Error).count()
}

fn set_theme(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(name) = p::str(v, "builtin") {
        if v.get("css").is_some() || v.get("path").is_some() {
            return Err(CmdError::Params("give `builtin`, `css` or `path`, not several".into()));
        }
        let t = pyrite_style::builtin_theme(name).ok_or_else(|| {
            let names: Vec<&str> = pyrite_style::BUILTIN_THEMES.iter().map(|t| t.name).collect();
            CmdError::Params(format!(
                "no built-in theme `{}` (there are: {})",
                name.chars().take(40).collect::<String>(),
                names.join(", ")
            ))
        })?;
        // A theme made for one scheme switches to it: that is where its colours are.
        s.appearance.scheme = t.scheme;
        s.appearance.theme = Sheet::builtin(t.name);
        s.appearance.rebuild();
        return done(s, json!({"theme": t.name, "builtin": true, "scheme": scheme_name(t.scheme)}));
    }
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

/// The themes Pyrite ships and the one in use.
fn list_themes(s: &mut Session, _: &Value) -> CmdResult {
    let current = s.appearance.theme.as_ref().map(|t| json!({"name": t.name, "builtin": t.builtin}));
    Ok(json!({"default": "default", "builtin": pyrite_style::BUILTIN_THEMES, "current": current}))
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

fn inspect(s: &mut Session, v: &Value) -> CmdResult {
    let path = p::req_str(v, "path")?;
    let style = s.appearance.inspect(path).map_err(CmdError::Params)?;
    let mut out = serde_json::to_value(&style).map_err(|e| CmdError::Failed(e.to_string()))?;
    // The variables in scope, resolved: what `var()` would give here.
    let wanted: Vec<String> = match v.get("vars") {
        Some(Value::Array(names)) => names.iter().filter_map(Value::as_str).take(64).map(str::to_string).collect(),
        Some(Value::Bool(true)) => style.vars.keys().take(256).cloned().collect(),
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

fn state(s: &mut Session, _: &Value) -> CmdResult {
    let a = &s.appearance;
    Ok(json!({
        "scheme": scheme_name(a.scheme),
        "mode": mode_name(a.mode),
        "theme": a.theme.as_ref().map_or("default", |t| t.name.as_str()),
        "builtinTheme": a.theme.as_ref().is_none_or(|t| t.builtin),
        "snippets": a.snippets.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(),
        "settings": a.settings.to_json(),
        "diagnostics": a.diagnostics().len(),
    }))
}

fn set_accent(s: &mut Session, v: &Value) -> CmdResult {
    let accent = match p::str(v, "color") {
        None => None,
        Some(c) => Some(pyrite_style::value::parse_color(c).ok_or_else(|| {
            CmdError::Params(format!("`{}` is not a CSS colour", c.chars().take(40).collect::<String>()))
        })?),
    };
    s.appearance.settings.accent = accent;
    s.appearance.rebuild();
    done(s, json!({"accent": accent.map(|c| c.hex())}))
}

fn set_font_size(s: &mut Session, v: &Value) -> CmdResult {
    let size = match v.get("size") {
        None | Some(Value::Null) => None,
        Some(n) => {
            let px = n.as_f64().map(|x| x as f32).filter(|x| FONT_SIZES.contains(x)).ok_or_else(|| {
                CmdError::Params(format!(
                    "`size` is a number of pixels from {} to {}",
                    FONT_SIZES.start(),
                    FONT_SIZES.end()
                ))
            })?;
            Some(px)
        }
    };
    s.appearance.settings.font_size = size;
    s.appearance.rebuild();
    done(s, json!({"fontSize": size}))
}

fn set_font(s: &mut Session, v: &Value) -> CmdResult {
    let role = FontRole::parse(p::req_str(v, "role")?)
        .ok_or_else(|| CmdError::Params("`role` is \"interface\", \"text\" or \"monospace\"".into()))?;
    let family = match p::str(v, "family") {
        None => None,
        Some(f) => Some(font_name(f).ok_or_else(|| {
            CmdError::Params("`family` is a font name: letters, digits, spaces, `-`, `_`, at most 64".into())
        })?),
    };
    s.appearance.settings.set_font(role, family.clone());
    s.appearance.rebuild();
    done(s, json!({"role": role.name(), "family": family}))
}

/// What a theme can select and change: the style tree's nodes, the built-in theme's variables,
/// the properties of the subset.
fn vocabulary(_: &mut Session, v: &Value) -> CmdResult {
    use pyrite_style::{State, parse::PSEUDO_ELEMENTS, props::PROPERTIES, vocab};
    let all = json!({
        "nodes": vocab::NODES,
        "variables": vocab::VARIABLES,
        "properties": PROPERTIES,
        "pseudoClasses": State::NAMES.iter().copied().chain(["root", "is()", "where()", "not()"]).collect::<Vec<_>>(),
        "pseudoElements": PSEUDO_ELEMENTS.iter().map(|p| format!("::{p}")).collect::<Vec<_>>(),
    });
    match p::str(v, "part") {
        None => Ok(all),
        Some(part @ ("nodes" | "variables" | "properties")) => Ok(json!({ part: all.get(part) })),
        Some(_) => Err(CmdError::Params("`part` is \"nodes\", \"variables\" or \"properties\"".into())),
    }
}

/// How lines render: their element and runs (source range, style nodes, display).
fn render(s: &mut Session, v: &Value) -> CmdResult {
    let mode = match p::str(v, "mode") {
        Some(m) => parse_mode(m)?,
        None => s.appearance.mode,
    };
    let caret = s.tab.sel.focus.block;
    let range = match p::usize(v, "block") {
        Some(b) if b >= s.tab.doc.blocks.len() => {
            return Err(CmdError::Params(format!("no block {b} (the document has {})", s.tab.doc.blocks.len())));
        }
        Some(b) => b..b.saturating_add(1),
        None => 0..s.tab.doc.blocks.len().min(200),
    };
    let tables = table::tables(&s.tab.doc);
    let callouts = callout::callouts(&s.tab.doc);
    let code_lines = code::lines(&s.tab.doc);
    // Reading view numbers the footnotes (and gathers their definitions at the end).
    let notes = (mode == Mode::Reading).then(|| footnote::footnotes(&s.tab.doc));
    let maths = math::blocks(&s.tab.doc);
    let sel = s.tab.sel.ordered();
    let lines: Vec<Value> = range
        .filter_map(|i| s.tab.doc.block(i).map(|b| (i, b)))
        .map(|(i, b)| {
            let in_table = tables.iter().find(|t| t.blocks.contains(&i));
            let mut r = match in_table.and_then(|t| t.role(i).map(|role| (t, role))) {
                Some((t, role)) => {
                    // A table shows as source while the selection touches it.
                    let active = mode != Mode::Reading && t.blocks.start <= sel.1.block && sel.0.block < t.blocks.end;
                    render_table_row(b, role, mode, active)
                }
                None => match callouts.iter().find(|c| c.blocks.contains(&i)) {
                    Some(c) => render_callout_line(b, c.kind, i == c.blocks.start, mode, i == caret),
                    None => {
                        match (maths.iter().find(|m| m.blocks.contains(&i)), code_lines.get(i).copied().flatten()) {
                            // A `$$` block shows as source while the selection touches it.
                            (Some(m), _) => {
                                let active = mode != Mode::Reading
                                    && m.blocks.start <= sel.1.block
                                    && sel.0.block < m.blocks.end;
                                render_math_line(b, i == m.blocks.start, &m.tex, mode, active)
                            }
                            (None, Some(c)) => render_code_line(b, c),
                            (None, None) => render_line(b, mode, i == caret),
                        }
                    }
                },
            };
            if let Some(n) = &notes {
                footnote::renumber(&mut r, &b.text, n);
            }
            let (shown, _) = r.shown(&b.text);
            json!({"block": i, "elem": r.elem, "shown": shown, "runs": r.runs})
        })
        .collect();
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
        .map(|m| json!({"blocks": [m.blocks.start, m.blocks.end], "tex": m.tex, "linear": math::linear(&m.tex)}))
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
