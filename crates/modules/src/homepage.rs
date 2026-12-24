//! A note to come back to. Pyrite can already open a vault on a note chosen (Settings › Files and
//! links › Default file to open); this adds what people have the Homepage plugin for besides: a
//! command, so a key and a button, that goes there from anywhere, and the note shown on top of the
//! tabs that come back when the vault opens.

use pyrite_extend::{
    About, Changes, Command, Contributes, Event, EventKind, Host, Module, Refused, Setting, SettingKind, Sight,
};
use serde_json::{Value as Json, json};

/// The module.
pub struct Homepage;

impl Module for Homepage {
    fn about(&self) -> About {
        About {
            id: "homepage".into(),
            name: "Homepage".into(),
            description: "A note to come back to with a key, and to open the vault on".into(),
            on: false,
        }
    }

    fn contributes(&self) -> Contributes {
        Contributes {
            commands: vec![Command {
                name: "open".into(),
                label: "Open the homepage".into(),
                icon: "home".into(),
                changes: Changes::Opens,
                ..Command::default()
            }],
            settings: vec![
                Setting {
                    name: "note".into(),
                    label: "Homepage".into(),
                    description: "Its path in the vault, such as Home or Notes/Start; empty: today's daily note".into(),
                    kind: SettingKind::Text,
                    default: json!(""),
                },
                Setting {
                    name: "atStart".into(),
                    label: "Open it with the vault".into(),
                    description: String::new(),
                    kind: SettingKind::Toggle,
                    default: json!(true),
                },
            ],
            events: vec![EventKind::VaultOpened],
            ..Contributes::default()
        }
    }

    fn run(&self, _: &str, _: &Json, host: &mut dyn Host) -> Result<Json, Refused> {
        open(host)
    }

    fn on(&self, _: &Event, host: &mut dyn Host) -> Result<(), Refused> {
        let sight = host.sight();
        // One not chosen yet opens nothing by itself.
        if sight.on("atStart") && !chosen(&sight).is_empty() {
            open(host)?;
        }
        Ok(())
    }
}

/// The note chosen, without what a path may end with.
fn chosen(sight: &Sight) -> &str {
    let note = sight.text("note").trim().trim_matches('/');
    note.strip_suffix(".md").unwrap_or(note)
}

fn open(host: &mut dyn Host) -> Result<Json, Refused> {
    let sight = host.sight();
    let note = chosen(&sight);
    if note.is_empty() {
        return host.call("tools.openDailyNote", json!({}));
    }
    match sight.vault.resolve(note, "") {
        Some(n) => host.call("file.open", json!({"path": &*n.path})),
        None => Err(Refused(format!("the homepage “{note}” isn't in the vault"))),
    }
}
