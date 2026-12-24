//! A month in the side panel, a dot on each day that has its note; a click opens the day's, made
//! from the template of the daily notes the first time. The notes themselves are Pyrite's daily
//! notes: their folder, their names and their template are those of its settings.

use pyrite_extend::{
    About, Action, Changes, Command, Contributes, Host, Module, Param, ParamKind, Refused, Setting, SettingKind, Side,
    Sight, ViewDecl, Widget, command_id,
};
use pyrite_i18n::{fill, tr};
use pyrite_value::{MS_DAY, civil, date_text};
use serde_json::{Value as Json, json};

use crate::shared::{iso_week, monday, month_grid, month_head, months_from, number_param, text_param};

const ID: &str = "calendar";
/// The view.
const VIEW: &str = "show";
/// What a dot stands for, in bytes: some two hundred words.
const DOT: u64 = 1200;

/// The module.
pub struct Calendar;

impl Module for Calendar {
    fn about(&self) -> About {
        About {
            id: ID.into(),
            name: "Calendar".into(),
            description: "A month in the right panel, with a dot on the days that have a daily note".into(),
            on: false,
        }
    }

    fn contributes(&self) -> Contributes {
        let toggle = |name: &str, label: &str, description: &str, on: bool| Setting {
            name: name.into(),
            label: label.into(),
            description: description.into(),
            kind: SettingKind::Toggle,
            default: json!(on),
        };
        Contributes {
            commands: vec![
                Command {
                    name: "openDay".into(),
                    label: "Open a day's note".into(),
                    description: "the daily note of that day, made if it isn't there".into(),
                    icon: "calendar".into(),
                    params: vec![
                        Param {
                            name: "date".into(),
                            description: "The day, YYYY-MM-DD.".into(),
                            required: true,
                            ..Param::default()
                        },
                        Param { name: "newTab".into(), kind: ParamKind::Bool, ..Param::default() },
                    ],
                    example: json!({"date": "2026-12-24"}),
                    hidden: true,
                    changes: Changes::Opens,
                    ..Command::default()
                },
                Command {
                    name: "month".into(),
                    label: "Change the calendar's month".into(),
                    description: "`by` months from the one shown; 0: this one".into(),
                    icon: "calendar".into(),
                    params: vec![Param { name: "by".into(), kind: ParamKind::Integer, ..Param::default() }],
                    hidden: true,
                    ..Command::default()
                },
            ],
            views: vec![ViewDecl {
                name: VIEW.into(),
                label: "Show the calendar".into(),
                icon: "calendar".into(),
                side: Side::Right,
            }],
            settings: vec![
                toggle("mondayFirst", "Weeks start on Monday", "", true),
                toggle("weekNumbers", "Show the weeks' numbers", "", false),
                toggle("confirm", "Ask before making a day's note", "", true),
            ],
            ..Contributes::default()
        }
    }

    fn run(&self, name: &str, params: &Json, host: &mut dyn Host) -> Result<Json, Refused> {
        match name {
            "openDay" => host.call(
                "tools.openDailyNote",
                json!({"date": text_param(params, "date"), "newTab": params.get("newTab").and_then(Json::as_bool)}),
            ),
            "month" => {
                let by = number_param(params, "by").unwrap_or(0);
                let shown = shown(&host.sight());
                let month = if by == 0 { 0 } else { shown.saturating_add(by).clamp(-12_000, 12_000) };
                host.keep("month", json!(month))?;
                Ok(json!({"month": month}))
            }
            _ => Err(Refused::new("no such command")),
        }
    }

    fn view(&self, _: &str, sight: &Sight) -> Result<Widget, Refused> {
        let today = civil(sight.today());
        let (year, month) = months_from(today.year, today.month, shown(sight));
        let go = |by: i64| Action::new(command_id(ID, "month"), json!({"by": by}));
        let grid = month_grid(year, month, sight.today(), sight.on("mondayFirst"), |at, cell| {
            let date = date_text(at, false);
            let path = sight.daily.path(&civil(at));
            let open = Action::new(command_id(ID, "openDay"), json!({"date": date}));
            match sight.vault.note(&path) {
                Some(note) => {
                    cell.dots = usize::try_from(note.size / DOT).unwrap_or(0).clamp(1, 4);
                    cell.selected = sight.note.as_deref() == Some(&*note.path);
                    cell.hint = note.name().to_string();
                    cell.action = Some(open);
                }
                None => {
                    cell.hint = fill(tr("Make the note of {date}"), &[("date", &date)]);
                    // Shown before it is made: Enter makes it, Escape leaves it.
                    cell.action = Some(if sight.on("confirm") { open.asking(&["date"]) } else { open });
                }
            }
        });
        let grid = if sight.on("weekNumbers") { numbered(grid, year, month, sight.on("mondayFirst")) } else { grid };
        Ok(Widget::column(vec![month_head(year, month, go), grid]))
    }
}

/// How many months from this one the panel shows.
fn shown(sight: &Sight) -> i64 {
    sight.kept.get("month").and_then(Json::as_i64).unwrap_or(0)
}

/// A month's grid with each week's number before it.
fn numbered(grid: Widget, year: i64, month: u32, monday_first: bool) -> Widget {
    let Widget::Grid { columns, cells } = grid else { return grid };
    let first = monday(crate::shared::day(year, month, 1));
    // A week that starts on a Sunday has the number of the Monday after it.
    let first =
        if monday_first || civil(crate::shared::day(year, month, 1)).weekday != 0 { first } else { first + 7 * MS_DAY };
    let mut out = Vec::with_capacity(cells.len() + cells.len() / columns.max(1));
    for (row, week) in cells.chunks(columns.max(1)).enumerate() {
        let number = row.checked_sub(1).and_then(|r| i64::try_from(r).ok()).map(|r| iso_week(first + r * 7 * MS_DAY).1);
        out.push(pyrite_extend::Cell {
            text: number.map_or(String::new(), |n| n.to_string()),
            tone: pyrite_extend::Tone::Strong,
            ..Default::default()
        });
        out.extend(week.iter().cloned());
    }
    Widget::Grid { columns: columns + 1, cells: out }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pyrite_extend::{Cell, Daily, Note, Vault};

    use super::*;
    use crate::shared::day;

    fn cells(settings: Json, month: i64) -> Vec<Cell> {
        let notes = [("Journal/2026-12-24.md", "x".repeat(3000)), ("Journal/2026-12-01.md", "x".into())];
        let sight = Sight {
            vault: Arc::new(Vault::new(notes.iter().map(|(p, t)| Arc::new(Note::of(p, t))).collect())),
            note: Some("Journal/2026-12-24.md".into()),
            now: day(2026, 12, 25),
            settings: Arc::new(settings.as_object().cloned().unwrap()),
            kept: Arc::new(json!({"month": month}).as_object().cloned().unwrap()),
            daily: Arc::new(Daily { folder: "Journal".into(), format: "YYYY-MM-DD".into() }),
            ..Sight::default()
        };
        let Widget::Column { mut children } = Calendar.view(VIEW, &sight).unwrap() else { panic!() };
        let Some(Widget::Grid { cells, .. }) = children.pop() else { panic!() };
        cells
    }

    #[test]
    fn days_with_a_note_are_dotted_and_open() {
        let all = cells(json!({"mondayFirst": true, "confirm": true}), 0);
        let of =
            |text: &str| all.iter().skip(7).find(|c| c.text == text && c.tone == pyrite_extend::Tone::Plain).unwrap();
        assert_eq!((of("24").dots, of("24").selected, of("25").current), (2, true, true));
        assert_eq!((of("1").dots, of("2").dots), (1, 0));
        assert!(of("24").action.as_ref().unwrap().ask.is_empty(), "it is there: it opens");
        assert_eq!(of("2").action.as_ref().unwrap().ask, ["date"], "it isn't: asked first");
        assert!(cells(json!({}), 1).iter().all(|c| c.dots == 0 || c.tone == pyrite_extend::Tone::Faint));
    }

    #[test]
    fn weeks_are_numbered() {
        let numbers = |monday_first: bool, month: i64| -> Vec<String> {
            cells(json!({"mondayFirst": monday_first, "weekNumbers": true}), month)
                .chunks(8)
                .skip(1)
                .map(|w| w[0].text.clone())
                .collect()
        };
        assert_eq!(numbers(true, 0), ["49", "50", "51", "52", "53"]);
        assert_eq!(numbers(true, 1), ["53", "1", "2", "3", "4"]);
        // November 2026 starts on a Sunday: its first row is the week of Monday the 2nd.
        assert_eq!(numbers(false, -1).first().map(String::as_str), Some("45"));
    }
}
