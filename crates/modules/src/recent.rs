//! The notes opened lately, in the left panel, the last one first. The list is kept with the vault;
//! a note renamed keeps its place, one deleted leaves it.

use pyrite_extend::{
    About, Action, Changes, Command, Contributes, Event, EventKind, Host, Module, Refused, Setting, SettingKind, Side,
    Sight, ViewDecl, Widget, command_id,
};
use pyrite_i18n::tr;
use serde_json::{Value as Json, json};

const ID: &str = "recent-files";
/// The setting that holds the list.
const LIST: &str = "list";
/// Most notes kept.
const MAX_KEPT: i64 = 200;

/// The module.
pub struct RecentFiles;

/// The notes kept, the last opened first.
fn kept(sight: &Sight) -> Vec<String> {
    let list = sight.settings.get(LIST).and_then(Json::as_array);
    list.map_or(Vec::new(), |l| l.iter().filter_map(Json::as_str).map(str::to_string).collect())
}

/// The list after `event`, `most` long at most; `None`: it stays as it is.
fn after(event: &Event, list: &[String], most: usize) -> Option<Vec<String>> {
    let mut new = list.to_vec();
    match event {
        Event::NoteOpened { note } => {
            new.retain(|n| n != note);
            new.insert(0, note.clone());
        }
        Event::NoteRenamed { from, to } => {
            // A folder's notes follow it.
            let inside = format!("{from}/");
            for n in &mut new {
                if n == from {
                    n.clone_from(to);
                } else if let Some(rest) = n.strip_prefix(&inside) {
                    *n = format!("{to}/{rest}");
                }
            }
        }
        Event::NoteDeleted { note } => new.retain(|n| n != note),
        _ => {}
    }
    new.truncate(most);
    (new != list).then_some(new)
}

impl Module for RecentFiles {
    fn about(&self) -> About {
        About {
            id: ID.into(),
            name: "Recent files".into(),
            description: "The notes opened lately, listed in the left panel".into(),
            on: false,
        }
    }

    fn contributes(&self) -> Contributes {
        Contributes {
            commands: vec![Command {
                name: "clear".into(),
                label: "Forget the recent files".into(),
                icon: "trash".into(),
                changes: Changes::Nothing,
                ..Command::default()
            }],
            views: vec![ViewDecl {
                name: "show".into(),
                label: "Show the recent files".into(),
                icon: "history".into(),
                side: Side::Left,
            }],
            settings: vec![
                Setting {
                    name: "count".into(),
                    label: "How many files".into(),
                    description: String::new(),
                    kind: SettingKind::Number { min: 5, max: MAX_KEPT },
                    default: json!(30),
                },
                Setting { name: LIST.into(), kind: SettingKind::Hidden, default: json!([]), ..Setting::default() },
            ],
            events: vec![EventKind::NoteOpened, EventKind::NoteRenamed, EventKind::NoteDeleted],
            ..Contributes::default()
        }
    }

    fn run(&self, _: &str, _: &Json, host: &mut dyn Host) -> Result<Json, Refused> {
        host.set(LIST, json!([]))?;
        Ok(json!({"files": []}))
    }

    fn on(&self, event: &Event, host: &mut dyn Host) -> Result<(), Refused> {
        let settings = host.settings();
        let count = settings.get("count").and_then(Json::as_u64).and_then(|n| usize::try_from(n).ok()).unwrap_or(30);
        let list: Vec<String> = settings
            .get(LIST)
            .and_then(Json::as_array)
            .map_or(Vec::new(), |l| l.iter().filter_map(Json::as_str).map(str::to_string).collect());
        match after(event, &list, count) {
            Some(new) => host.set(LIST, json!(new)),
            None => Ok(()),
        }
    }

    fn view(&self, _: &str, sight: &Sight) -> Result<Widget, Refused> {
        let list = kept(sight);
        if list.is_empty() {
            return Ok(Widget::faint(tr("The notes you open will be listed here")));
        }
        let row = |path: &String| {
            let name = path.rsplit('/').next().unwrap_or(path);
            let open = Action::new("file.open", json!({"path": path}));
            let link = Widget::Link { text: name.strip_suffix(".md").unwrap_or(name).to_string(), action: open };
            match path.rsplit_once('/') {
                Some((folder, _)) => Widget::row(vec![link, Widget::faint(folder)]),
                None => link,
            }
        };
        let mut rows: Vec<Widget> = list.iter().map(row).collect();
        rows.push(Widget::Rule);
        rows.push(Widget::Button {
            label: tr("Forget the recent files").to_string(),
            icon: String::new(),
            active: false,
            action: Action::new(command_id(ID, "clear"), Json::Null),
        });
        Ok(Widget::column(rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_follows_what_happens() {
        let list = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let start = list(&["a.md", "d/b.md", "c.md"]);
        let opened = |n: &str| Event::NoteOpened { note: n.into() };
        assert_eq!(after(&opened("c.md"), &start, 9), Some(list(&["c.md", "a.md", "d/b.md"])));
        assert_eq!(after(&opened("a.md"), &start, 9), None, "it is the first already: nothing to write");
        assert_eq!(after(&opened("e.md"), &start, 3), Some(list(&["e.md", "a.md", "d/b.md"])));
        let renamed = |from: &str, to: &str| Event::NoteRenamed { from: from.into(), to: to.into() };
        assert_eq!(after(&renamed("d", "z/d"), &start, 9), Some(list(&["a.md", "z/d/b.md", "c.md"])));
        assert_eq!(after(&renamed("a.md", "A.md"), &start, 9), Some(list(&["A.md", "d/b.md", "c.md"])));
        assert_eq!(after(&Event::NoteDeleted { note: "a.md".into() }, &start, 9), Some(list(&["d/b.md", "c.md"])));
    }
}
