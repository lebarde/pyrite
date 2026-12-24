//! Icons for the files and the folders, as the Iconize plugin gives them: one of Pyrite's, or an
//! emoji, chosen for a path, or written in a note's `icon` property. A folder's can go for the
//! notes in it too.

use pyrite_extend::{
    About, Changes, Command, Contributes, Event, EventKind, Host, Menu, Module, Param, ParamKind, Refused, Setting,
    SettingKind, Sight,
};
use pyrite_model::PropValue;
use serde_json::{Map, Value as Json, json};

use crate::shared::text_param;

/// The setting that holds them, by path.
const ICONS: &str = "icons";
/// Most files with an icon of their own.
const MAX_ICONS: usize = 10_000;

/// The module.
pub struct Icons;

impl Module for Icons {
    fn about(&self) -> About {
        About {
            id: "icons".into(),
            name: "File icons".into(),
            description: "An icon or an emoji of your choice before a file or a folder".into(),
            on: false,
        }
    }

    fn contributes(&self) -> Contributes {
        let path = || Param {
            name: "path".into(),
            description: "A file or a folder of the vault.".into(),
            kind: ParamKind::Path,
            required: true,
        };
        Contributes {
            commands: vec![
                Command {
                    name: "set".into(),
                    label: "Choose an icon".into(),
                    description: "an emoji, or the name of one of Pyrite's icons".into(),
                    icon: "image".into(),
                    params: vec![
                        Param {
                            name: "icon".into(),
                            description: "An emoji, or a name: star, heart, flag, book, home, folder, calendar, or another of Pyrite's icons.".into(),
                            required: true,
                            ..Param::default()
                        },
                        path(),
                    ],
                    menus: vec![Menu::File],
                    hidden: true,
                    changes: Changes::Nothing,
                    ..Command::default()
                },
                Command {
                    name: "remove".into(),
                    label: "Remove its icon".into(),
                    icon: "trash".into(),
                    params: vec![path()],
                    menus: vec![Menu::File],
                    hidden: true,
                    changes: Changes::Nothing,
                    ..Command::default()
                },
            ],
            settings: vec![
                Setting {
                    name: "fromProperty".into(),
                    label: "Read the icon property".into(),
                    description: String::new(),
                    kind: SettingKind::Toggle,
                    default: json!(true),
                },
                Setting {
                    name: "inherit".into(),
                    label: "A folder's icon goes for its notes".into(),
                    description: String::new(),
                    kind: SettingKind::Toggle,
                    default: json!(false),
                },
                Setting { name: ICONS.into(), kind: SettingKind::Hidden, default: json!({}), ..Setting::default() },
            ],
            events: vec![EventKind::NoteRenamed, EventKind::NoteDeleted],
            icons: true,
            ..Contributes::default()
        }
    }

    fn run(&self, name: &str, params: &Json, host: &mut dyn Host) -> Result<Json, Refused> {
        let mut icons = chosen(&host.settings());
        let path = text_param(params, "path").trim_matches('/').to_string();
        if path.is_empty() {
            return Err(Refused::new("a file or a folder is expected"));
        }
        if name == "remove" {
            icons.remove(&path);
        } else {
            let icon = icon_of(text_param(params, "icon")).ok_or("an icon's name or an emoji is expected")?;
            if icons.len() >= MAX_ICONS {
                return Err(Refused::new("too many files have an icon"));
            }
            icons.insert(path.clone(), json!(icon));
        }
        host.set(ICONS, Json::Object(icons))?;
        Ok(json!({"path": path}))
    }

    fn on(&self, event: &Event, host: &mut dyn Host) -> Result<(), Refused> {
        let icons = chosen(&host.settings());
        let new: Map<String, Json> = match event {
            Event::NoteRenamed { from, to } => {
                let inside = format!("{from}/");
                let moved = |path: &String| match path.strip_prefix(&inside) {
                    _ if path == from => to.clone(),
                    Some(rest) => format!("{to}/{rest}"),
                    None => path.clone(),
                };
                icons.iter().map(|(p, i)| (moved(p), i.clone())).collect()
            }
            Event::NoteDeleted { note } => {
                icons.iter().filter(|(p, _)| *p != note).map(|(p, i)| (p.clone(), i.clone())).collect()
            }
            _ => return Ok(()),
        };
        if new == icons { Ok(()) } else { host.set(ICONS, Json::Object(new)) }
    }

    fn icon(&self, path: &str, sight: &Sight) -> Option<String> {
        let icons = sight.settings.get(ICONS).and_then(Json::as_object);
        let of = |p: &str| icons?.get(p).and_then(Json::as_str).map(str::to_string);
        if let Some(icon) = of(path) {
            return Some(icon);
        }
        if sight.on("fromProperty")
            && let Some(PropValue::Text(t)) = sight.vault.note(path).and_then(|n| n.properties.get("icon"))
            && let Some(icon) = icon_of(t)
        {
            return Some(icon);
        }
        if !sight.on("inherit") || !path.ends_with(".md") {
            return None;
        }
        let mut folder = path;
        while let Some((up, _)) = folder.rsplit_once('/') {
            if let Some(icon) = of(up) {
                return Some(icon);
            }
            folder = up;
        }
        None
    }
}

fn chosen(settings: &Map<String, Json>) -> Map<String, Json> {
    settings.get(ICONS).and_then(Json::as_object).cloned().unwrap_or_default()
}

/// An icon as it is kept: a name in small letters, or an emoji. The window draws a name it knows, and
/// any other text as it is, so what isn't short isn't one.
fn icon_of(text: &str) -> Option<String> {
    let t = text.trim();
    let name = t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let emoji = !t.is_ascii() && t.chars().count() <= 8 && !t.chars().any(char::is_whitespace);
    (!t.is_empty() && t.len() <= 40 && (name || emoji))
        .then(|| if name { t.to_ascii_lowercase() } else { t.to_string() })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pyrite_extend::{Note, Vault};

    use super::*;

    #[test]
    fn a_file_s_icon_is_its_own_then_its_note_s_then_its_folder_s() {
        let notes = [("a/x.md", ""), ("a/y.md", "---\nicon: 🌱\n---\n"), ("a/b/z.md", "")];
        let sight = |inherit: bool| Sight {
            vault: Arc::new(Vault::new(notes.iter().map(|(p, t)| Arc::new(Note::of(p, t))).collect())),
            settings: Arc::new(
                json!({"icons": {"a": "folder", "a/b/z.md": "star"}, "fromProperty": true, "inherit": inherit})
                    .as_object()
                    .cloned()
                    .unwrap(),
            ),
            ..Sight::default()
        };
        let icon = |p: &str, inherit: bool| Icons.icon(p, &sight(inherit));
        assert_eq!(icon("a", false).as_deref(), Some("folder"));
        assert_eq!(icon("a/x.md", false), None);
        assert_eq!(icon("a/x.md", true).as_deref(), Some("folder"));
        assert_eq!(icon("a/y.md", true).as_deref(), Some("🌱"));
        assert_eq!(icon("a/b/z.md", true).as_deref(), Some("star"));
    }

    #[test]
    fn what_can_be_an_icon() {
        assert_eq!(icon_of(" Star ").as_deref(), Some("star"));
        assert_eq!(icon_of("👩‍🌾").as_deref(), Some("👩‍🌾"));
        for bad in ["", "two words", "../x", "a very long name that no icon would ever have here", "é a"] {
            assert_eq!(icon_of(bad), None, "{bad}");
        }
    }
}
