//! The settings a theme or a snippet declares in its own CSS, in a comment that starts with
//! `/* @settings`: a format many of Obsidian's themes are written for. The panel shows them, and
//! what the user chooses becomes CSS over the theme: variables, and classes of the root. Written from
//! the Style Settings plugin's published description of the format.
//!
//! The choices are kept under `section@@setting`, as the plugin keeps them, so that they can be
//! brought over.

use pyrite_extend::{
    About, Action, Changes, Command, Contributes, Field, FieldKind, Host, Module, Param, ParamKind, Refused, Setting,
    SettingKind, Side, Sight, Style, Tone, ViewDecl, Widget, command_id,
};
use pyrite_formats::yaml::{Yaml, parse};
use pyrite_i18n::tr;
use serde_json::{Map, Value as Json, json};

use crate::shared::text_param;

const ID: &str = "style-settings";
/// The setting that holds the choices.
const CHOICES: &str = "choices";
/// Most settings read in all the sheets.
const MAX_SETTINGS: usize = 5_000;
/// The longest text a choice is.
const MAX_TEXT: usize = 1000;

/// The module.
pub struct StyleSettings;

/// A section: what a sheet calls its settings.
#[derive(Clone, Debug)]
struct Section {
    id: String,
    name: String,
    settings: Vec<One>,
}

/// A setting as the CSS declares it.
#[derive(Clone, Debug)]
struct One {
    id: String,
    title: String,
    description: String,
    kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Heading(u8),
    Info,
    /// A class of the root.
    Toggle {
        default: bool,
    },
    /// One class of the root among several.
    Classes {
        default: Option<String>,
        options: Vec<(String, String)>,
        empty: bool,
    },
    Text {
        default: String,
        quotes: bool,
    },
    /// With its unit, and its bounds for a slider.
    Number {
        default: f64,
        unit: String,
        range: Option<(f64, f64, f64)>,
    },
    Select {
        default: String,
        options: Vec<(String, String)>,
        quotes: bool,
    },
    Color {
        default: String,
        dark: Option<String>,
        format: String,
        opacity: bool,
        alt: Vec<(String, String)>,
    },
}

/// A YAML value's text.
fn text(y: Option<&Yaml>) -> Option<String> {
    match y? {
        Yaml::Str(s) => Some(s.clone()),
        Yaml::Number(n) => Some(pyrite_value::number_text(*n)),
        Yaml::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn flag(y: Option<&Yaml>) -> bool {
    matches!(y, Some(Yaml::Bool(true)))
}

fn number(y: Option<&Yaml>) -> Option<f64> {
    match y? {
        Yaml::Number(n) => Some(*n),
        Yaml::Str(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|n: &f64| n.is_finite())
}

/// `name`, in the user's language when the sheet says it: `title.fr`.
fn said(y: &Yaml, name: &str) -> String {
    let lang = pyrite_i18n::language().code();
    let short = match lang {
        "zh-Hant" => "zh-TW",
        "zh-Hans" => "zh",
        "nb" => "no",
        other => other,
    };
    text(y.get(&format!("{name}.{short}"))).or_else(|| text(y.get(name))).unwrap_or_default()
}

/// A list's choices: a value, or a value with its name.
fn options(y: Option<&Yaml>) -> Vec<(String, String)> {
    let Some(Yaml::List(l)) = y else { return Vec::new() };
    let one = |o: &Yaml| match o {
        Yaml::Map(_) => {
            let value = text(o.get("value"))?;
            Some((value.clone(), text(o.get("label")).unwrap_or(value)))
        }
        o => text(Some(o)).map(|v| (v.clone(), v)),
    };
    l.iter().filter_map(one).collect()
}

/// Whether `id` can name a CSS variable or a class.
fn is_name(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && id.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
}

fn setting(y: &Yaml) -> Option<One> {
    let id = text(y.get("id")).filter(|id| is_name(id))?;
    let default = || text(y.get("default"));
    let kind = match text(y.get("type"))?.as_str() {
        "heading" => Kind::Heading(number(y.get("level")).map_or(1, |n| n.clamp(1.0, 6.0) as u8)),
        "info-text" => Kind::Info,
        "class-toggle" => Kind::Toggle { default: flag(y.get("default")) },
        "class-select" => Kind::Classes {
            default: default().filter(|d| d != "none"),
            options: options(y.get("options")).into_iter().filter(|(v, _)| is_name(v)).collect(),
            empty: flag(y.get("allowEmpty")),
        },
        "variable-text" => Kind::Text { default: default().unwrap_or_default(), quotes: flag(y.get("quotes")) },
        "variable-number" | "variable-number-slider" => {
            let bounds = (number(y.get("min")), number(y.get("max")), number(y.get("step")));
            let range = match bounds {
                (Some(a), Some(b), step) if a < b => Some((a, b, step.filter(|s| *s > 0.0).unwrap_or(1.0))),
                _ => None,
            };
            Kind::Number { default: number(y.get("default"))?, unit: text(y.get("format")).unwrap_or_default(), range }
        }
        "variable-select" => Kind::Select {
            default: default().unwrap_or_default(),
            options: options(y.get("options")),
            quotes: flag(y.get("quotes")),
        },
        "variable-color" | "variable-themed-color" => {
            let light = default().or_else(|| text(y.get("default-light"))).unwrap_or_default();
            let alt = match y.get("alt-format") {
                Some(Yaml::List(l)) => l
                    .iter()
                    .filter_map(|a| Some((text(a.get("id")).filter(|i| is_name(i))?, text(a.get("format"))?)))
                    .collect(),
                _ => Vec::new(),
            };
            Kind::Color {
                default: light,
                dark: text(y.get("default-dark")),
                format: text(y.get("format")).unwrap_or_else(|| "hex".into()),
                opacity: flag(y.get("opacity")),
                alt,
            }
        }
        _ => return None,
    };
    Some(One { title: said(y, "title"), description: said(y, "description"), id, kind })
}

/// What the sheets declare; a declaration that can't be read is said, the others stand.
fn sections(sheets: &[&str]) -> (Vec<Section>, Vec<String>) {
    let (mut out, mut wrong) = (Vec::<Section>::new(), Vec::new());
    let mut left = MAX_SETTINGS;
    for sheet in sheets {
        for comment in sheet.split("/*").skip(1).filter_map(|c| c.split_once("*/")).map(|(c, _)| c) {
            let Some(yaml) = comment.trim_start().strip_prefix("@settings") else { continue };
            // YAML knows no tab.
            let read = match parse(&yaml.replace('\t', "    ")) {
                Ok(y) => y,
                Err(e) => {
                    wrong.push(e.to_string());
                    continue;
                }
            };
            let Some(id) = text(read.get("id")).filter(|i| is_name(i)) else {
                wrong.push("a section without an id".into());
                continue;
            };
            let list = match read.get("settings") {
                Some(Yaml::List(l)) => l.iter().filter_map(setting).take(left).collect(),
                _ => Vec::new(),
            };
            left -= list.len();
            let name = Some(said(&read, "name")).filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone());
            out.push(Section { id, name, settings: list });
        }
    }
    (out, wrong)
}

/// What the user chose.
fn choices(sight: &Sight) -> Map<String, Json> {
    sight.settings.get(CHOICES).and_then(Json::as_object).cloned().unwrap_or_default()
}

fn key(section: &str, setting: &str) -> String {
    format!("{section}@@{setting}")
}

/// A colour's parts: red, green, blue from 0 to 255, and how opaque it is.
fn color(t: &str) -> Option<(f64, f64, f64, f64)> {
    let t = t.trim();
    if let Some(h) = t.strip_prefix('#') {
        let wide = if h.len() <= 4 { h.chars().flat_map(|c| [c, c]).collect::<String>() } else { h.to_string() };
        let part = |i: usize| wide.get(i..i + 2).and_then(|p| u8::from_str_radix(p, 16).ok()).map(f64::from);
        let alpha = if wide.len() == 8 { part(6)? / 255.0 } else { 1.0 };
        return matches!(wide.len(), 6 | 8).then_some((part(0)?, part(2)?, part(4)?, alpha));
    }
    let (name, inner) = t.strip_suffix(')')?.split_once('(')?;
    let n: Vec<f64> = inner
        .split([',', '/', ' '])
        .filter(|p| !p.is_empty())
        .map(|p| {
            p.trim_end_matches("deg")
                .strip_suffix('%')
                .map_or_else(|| p.trim_end_matches("deg").parse(), |x| x.parse::<f64>().map(|v| v / 100.0))
        })
        .collect::<Result<_, _>>()
        .ok()?;
    let (a, b, c) = (*n.first()?, *n.get(1)?, *n.get(2)?);
    let alpha = n.get(3).copied().unwrap_or(1.0).clamp(0.0, 1.0);
    match name.trim() {
        "rgb" | "rgba" => Some((a.clamp(0.0, 255.0), b.clamp(0.0, 255.0), c.clamp(0.0, 255.0), alpha)),
        "hsl" | "hsla" => {
            let (r, g, b) = from_hsl(a, b.clamp(0.0, 1.0), c.clamp(0.0, 1.0));
            Some((r, g, b, alpha))
        }
        _ => None,
    }
}

fn from_hsl(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    let a = s * l.min(1.0 - l);
    let f = |n: f64| {
        let k = (n + h.rem_euclid(360.0) / 30.0).rem_euclid(12.0);
        (l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0
    };
    (f(0.0), f(8.0), f(4.0))
}

fn to_hsl(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

/// The variables a colour sets, in a format of the documentation's.
fn color_vars(id: &str, value: &str, format: &str, opacity: bool) -> Vec<(String, String)> {
    let Some((r, g, b, a)) = color(value) else { return Vec::new() };
    let n = |x: f64| pyrite_value::number_text((x * 100.0).round() / 100.0);
    let whole = |x: f64| pyrite_value::number_text(x.round());
    let (h, s, l) = to_hsl(r, g, b);
    let (h, s, l) = (whole(h), n(s * 100.0), n(l * 100.0));
    let rgb = [whole(r), whole(g), whole(b)];
    let with = |mut parts: Vec<String>| {
        if opacity {
            parts.push(n(a));
        }
        parts
    };
    let one = |v: String| vec![(id.to_string(), v)];
    let split = |names: [&str; 4], parts: Vec<String>| {
        names.iter().zip(with(parts)).map(|(name, v)| (format!("{id}-{name}"), v)).collect::<Vec<_>>()
    };
    let suffix = if opacity { "a" } else { "" };
    match format {
        "rgb" => one(format!("rgb{suffix}({})", with(rgb.to_vec()).join(", "))),
        "rgb-values" => one(with(rgb.to_vec()).join(", ")),
        "rgb-split" => split(["r", "g", "b", "a"], rgb.to_vec()),
        "hsl" => one(format!("hsl{suffix}({})", with(vec![h, format!("{s}%"), format!("{l}%")]).join(", "))),
        "hsl-values" => one(with(vec![h, format!("{s}%"), format!("{l}%")]).join(", ")),
        "hsl-split" => split(["h", "s", "l", "a"], vec![h, format!("{s}%"), format!("{l}%")]),
        "hsl-split-decimal" => {
            let (x, y, z) = to_hsl(r, g, b);
            split(["h", "s", "l", "a"], vec![whole(x), n(y), n(z)])
        }
        _ => {
            let hex = |x: f64| format!("{:02x}", x.round().clamp(0.0, 255.0) as u8);
            let alpha = if opacity { hex(a * 255.0) } else { String::new() };
            one(format!("#{}{}{}{alpha}", hex(r), hex(g), hex(b)))
        }
    }
}

/// A value that stays inside its declaration: no `;`, no brace, no comment.
fn contained(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, ';' | '{' | '}' | '\n' | '\r'))
        .collect::<String>()
        .replace("/*", "")
        .replace("*/", "")
}

fn quoted(text: &str, quotes: bool) -> String {
    let t = contained(text);
    if quotes { format!("'{}'", t.replace(['\'', '\\'], "")) } else { t }
}

/// What the settings are worth in CSS, each with the user's choice or its default: a sheet may count
/// on a variable that it declares nowhere but in its settings.
fn style(sections: &[Section], chosen: &Map<String, Json>) -> Style {
    let mut out = Style::default();
    let (mut root, mut light, mut dark) = (Vec::new(), Vec::new(), Vec::new());
    for section in sections {
        for s in &section.settings {
            let own = chosen.get(&key(&section.id, &s.id));
            let text = own.and_then(Json::as_str);
            match &s.kind {
                Kind::Heading(_) | Kind::Info => {}
                Kind::Toggle { default } => {
                    if own.and_then(Json::as_bool).unwrap_or(*default) {
                        out.classes.push(s.id.clone());
                    }
                }
                Kind::Classes { default, options, .. } => {
                    let value = text.or(default.as_deref()).filter(|v| options.iter().any(|(o, _)| o == v));
                    out.classes.extend(value.map(str::to_string));
                }
                Kind::Text { default, quotes } => {
                    root.push((s.id.clone(), quoted(text.unwrap_or(default), *quotes)));
                }
                Kind::Number { default, unit, .. } => {
                    let n = own.and_then(Json::as_f64).unwrap_or(*default);
                    root.push((s.id.clone(), format!("{}{}", pyrite_value::number_text(n), contained(unit))));
                }
                Kind::Select { default, options, quotes } => {
                    let value = text.filter(|v| options.iter().any(|(o, _)| o == v)).unwrap_or(default);
                    root.push((s.id.clone(), quoted(value, *quotes)));
                }
                Kind::Color { default, dark: other, format, opacity, alt } => {
                    let vars = |value: &str| {
                        let mut all = color_vars(&s.id, value, format, *opacity);
                        all.extend(alt.iter().flat_map(|(id, f)| color_vars(id, value, f, *opacity)));
                        all
                    };
                    match other {
                        None => root.extend(vars(text.unwrap_or(default))),
                        Some(d) => {
                            let of = |name: &str| {
                                chosen.get(&format!("{}@@{name}", key(&section.id, &s.id))).and_then(Json::as_str)
                            };
                            light.extend(vars(of("light").unwrap_or(default)));
                            dark.extend(vars(of("dark").unwrap_or(d)));
                        }
                    }
                }
            }
        }
    }
    for (selector, vars) in [(":root", root), (".theme-light", light), (".theme-dark", dark)] {
        let body: String =
            vars.iter().filter(|(_, v)| !v.trim().is_empty()).map(|(id, v)| format!("  --{id}: {v};\n")).collect();
        if !body.is_empty() {
            out.css.push_str(&format!("{selector} {{\n{body}}}\n"));
        }
    }
    out
}

/// A setting as the panel shows it.
fn field(section: &str, s: &One, chosen: &Map<String, Json>) -> Vec<Widget> {
    let set = |k: String| Action::new(command_id(ID, "set"), json!({"key": k}));
    let k = key(section, &s.id);
    let own = chosen.get(&k);
    let make = |label: String, kind: FieldKind, value: Json, k: String| {
        let description = s.description.clone();
        Widget::Field(Field { label, description, kind, value, action: set(k), param: "value".into() })
    };
    let title = if s.title.is_empty() { s.id.clone() } else { s.title.clone() };
    let value = |default: Json| own.cloned().unwrap_or(default);
    let pick = |options: &[(String, String)], empty: bool| {
        let none = empty.then(|| pyrite_extend::Choice::new("", tr("None")));
        let all = options.iter().map(|(v, l)| pyrite_extend::Choice::new(v, l));
        FieldKind::Choice(none.into_iter().chain(all).collect())
    };
    vec![match &s.kind {
        Kind::Heading(level) => Widget::Heading { text: title, level: (level + 2).min(6) },
        Kind::Info => Widget::column(vec![
            Widget::Text { text: title, tone: Tone::Strong },
            Widget::markdown(s.description.as_str()),
        ]),
        Kind::Toggle { default } => make(title, FieldKind::Toggle, value(json!(default)), k),
        Kind::Classes { default, options, empty } => {
            make(title, pick(options, *empty), value(json!(default.clone().unwrap_or_default())), k)
        }
        Kind::Text { default, .. } => make(title, FieldKind::Text, value(json!(default)), k),
        Kind::Number { default, range, .. } => {
            let (min, max, step) = range.unwrap_or((-10_000.0, 10_000.0, 1.0));
            make(title, FieldKind::Number { min, max, step, slider: range.is_some() }, value(json!(default)), k)
        }
        Kind::Select { default, options, .. } => make(title, pick(options, false), value(json!(default)), k),
        Kind::Color { default, dark: None, .. } => make(title, FieldKind::Color, value(json!(default)), k),
        Kind::Color { default, dark: Some(dark), .. } => {
            let one = |name: &str, shown: &str, default: &str| {
                let k = format!("{k}@@{name}");
                let value = chosen.get(&k).cloned().unwrap_or(json!(default));
                make(format!("{title} ({shown})"), FieldKind::Color, value, k)
            };
            return vec![one("light", tr("Light"), default), one("dark", tr("Dark"), dark)];
        }
    }]
}

impl Module for StyleSettings {
    fn about(&self) -> About {
        About {
            id: ID.into(),
            name: "Style settings".into(),
            description: "The settings that themes and snippets declare in their CSS, in the right panel".into(),
            on: false,
        }
    }

    fn contributes(&self) -> Contributes {
        Contributes {
            commands: vec![
                Command {
                    name: "set".into(),
                    label: "Change a style setting".into(),
                    description:
                        "`key` is the section's id, @@, the setting's id; without a value, the sheet's own again".into(),
                    icon: "palette".into(),
                    params: vec![
                        Param {
                            name: "key".into(),
                            description: "Such as my-theme@@accent.".into(),
                            required: true,
                            ..Param::default()
                        },
                        Param { name: "value".into(), kind: ParamKind::Any, ..Param::default() },
                    ],
                    hidden: true,
                    changes: Changes::Nothing,
                    ..Command::default()
                },
                Command {
                    name: "reset".into(),
                    label: "Reset the style settings".into(),
                    icon: "undo".into(),
                    changes: Changes::Nothing,
                    ..Command::default()
                },
            ],
            views: vec![ViewDecl {
                name: "show".into(),
                label: "Show the style settings".into(),
                icon: "palette".into(),
                side: Side::Right,
            }],
            settings: vec![Setting {
                name: CHOICES.into(),
                kind: SettingKind::Hidden,
                default: json!({}),
                ..Setting::default()
            }],
            styles: true,
            ..Contributes::default()
        }
    }

    fn run(&self, name: &str, params: &Json, host: &mut dyn Host) -> Result<Json, Refused> {
        if name == "reset" {
            host.set(CHOICES, Json::Null)?;
            return Ok(json!({}));
        }
        let k = text_param(params, "key");
        if !k.contains("@@") || k.len() > 600 {
            return Err(Refused::new("`key` is the section's id, @@, the setting's id"));
        }
        let mut all = host.settings().get(CHOICES).and_then(Json::as_object).cloned().unwrap_or_default();
        match params.get("value") {
            None | Some(Json::Null) => {
                all.remove(k);
            }
            Some(v) if v.is_array() || v.is_object() || v.as_str().is_some_and(|t| t.len() > MAX_TEXT) => {
                return Err(Refused::new("`value` is a text, a number, true or false"));
            }
            Some(v) => {
                all.insert(k.to_string(), v.clone());
            }
        }
        host.set(CHOICES, Json::Object(all))?;
        Ok(json!({"key": k}))
    }

    fn view(&self, _: &str, sight: &Sight) -> Result<Widget, Refused> {
        let sheets: Vec<&str> = sight.sheets.iter().map(|s| &**s).collect();
        let (sections, wrong) = sections(&sheets);
        if sections.is_empty() && wrong.is_empty() {
            return Ok(Widget::faint(tr("The theme and the snippets in use declare no setting")));
        }
        let chosen = choices(sight);
        let mut parts: Vec<Widget> = wrong.into_iter().map(Widget::error).collect();
        for s in &sections {
            parts.push(Widget::Heading { text: s.name.clone(), level: 3 });
            parts.extend(s.settings.iter().flat_map(|one| field(&s.id, one, &chosen)));
        }
        if !chosen.is_empty() {
            parts.push(Widget::Rule);
            parts.push(Widget::Button {
                label: tr("Reset the style settings").to_string(),
                icon: String::new(),
                active: false,
                action: Action::new(command_id(ID, "reset"), Json::Null),
            });
        }
        Ok(Widget::column(parts))
    }

    fn style(&self, sheets: &[&str], sight: &Sight) -> Style {
        style(&sections(sheets).0, &choices(sight))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = "body { color: red }\n/* @settings\n\nname: My theme\nid: my-theme\nsettings:\n    -\n        id: head\n        title: Colours\n        type: heading\n        level: 2\n    -\n        id: accent\n        title: Accent\n        title.fr: Accentuation\n        type: variable-color\n        format: hex\n        alt-format:\n            -\n                id: accent-rgb\n                format: rgb-values\n        default: '#007AFF'\n    -\n        id: wide\n        title: Wide\n        type: class-toggle\n        default: true\n    -\n        id: layout\n        type: class-select\n        allowEmpty: true\n        default: none\n        options:\n            - cards\n            -\n                label: As a list\n                value: as-list\n    -\n        id: line\n        type: variable-number-slider\n        default: 42\n        min: 10\n        max: 100\n        step: 2\n        format: rem\n    -\n        id: quote\n        type: variable-text\n        default: Hi\n        quotes: true\n    -\n        id: link\n        type: variable-themed-color\n        format: hsl-split\n        opacity: true\n        default-light: '#ff0000'\n        default-dark: '#00ff0080'\n*/\n.x { }";

    #[test]
    fn a_sheet_s_settings_become_css() {
        let (s, wrong) = sections(&[SHEET, "/* a comment */"]);
        assert!(wrong.is_empty(), "{wrong:?}");
        assert_eq!(s.iter().map(|x| (x.name.as_str(), x.settings.len())).collect::<Vec<_>>(), [("My theme", 7)]);
        let made = style(&s, &Map::new());
        assert_eq!(made.classes, ["wide"]);
        for line in [
            "--accent: #007aff;",
            "--accent-rgb: 0, 122, 255;",
            "--line: 42rem;",
            "--quote: 'Hi';",
            ".theme-light {\n  --link-h: 0;\n  --link-s: 100%;\n  --link-l: 50%;\n  --link-a: 1;",
            ".theme-dark {\n  --link-h: 120;\n  --link-s: 100%;\n  --link-l: 50%;\n  --link-a: 0.5;",
        ] {
            assert!(made.css.contains(line), "{line}\n{}", made.css);
        }
        let chosen = json!({"my-theme@@wide": false, "my-theme@@layout": "as-list", "my-theme@@line": 50, "my-theme@@accent": "rgb(1, 2, 3)", "my-theme@@quote": "a'; } body { x: y"});
        let made = style(&s, chosen.as_object().unwrap());
        assert_eq!(made.classes, ["as-list"]);
        assert!(made.css.contains("--line: 50rem;") && made.css.contains("--accent: #010203;"), "{}", made.css);
        assert!(made.css.contains("--quote: 'a  body  x: y';"), "it stays in its declaration: {}", made.css);
    }

    #[test]
    fn colours_go_from_a_format_to_another() {
        assert_eq!(color("#abc"), Some((170.0, 187.0, 204.0, 1.0)));
        assert_eq!(
            color("hsl(211, 100%, 50%)").map(|(r, g, b, _)| (r.round(), g.round(), b.round())),
            Some((0.0, 123.0, 255.0))
        );
        assert_eq!(color("rgba(1 2 3 / 50%)"), Some((1.0, 2.0, 3.0, 0.5)));
        for bad in ["", "#12", "#zzzzzz", "rgb(1,2)", "red", "rgb(a,b,c)", "#ééé"] {
            assert_eq!(color(bad), None, "{bad}");
        }
        let of = |f: &str, o: bool| {
            color_vars("c", "#ff8000", f, o).into_iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(of("rgb", true), "c=rgba(255, 128, 0, 1)");
        assert_eq!(of("rgb-split", false), "c-r=255 c-g=128 c-b=0");
        assert_eq!(of("hsl", false), "c=hsl(30, 100%, 50%)");
        assert_eq!(of("hsl-split-decimal", false), "c-h=30 c-s=1 c-l=0.5");
        assert_eq!(of("hex", true), "c=#ff8000ff");
    }

    #[test]
    fn a_wrong_declaration_is_said_and_the_others_stand() {
        let (s, wrong) = sections(&["/* @settings\nname: x\n  : [ */", "/* @settings\nname: No id */", SHEET]);
        assert_eq!(s.len(), 1);
        assert_eq!(wrong.len(), 2, "{wrong:?}");
    }
}
