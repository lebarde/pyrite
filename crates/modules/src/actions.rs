//! Actions of the user's own, as the QuickAdd plugin has them, each a command with its key: a line
//! added to a note (*capture*), a note made from a template, a macro. What they write is a format
//! that asks and tells (`{{VALUE}}`, `{{DATE}}`), nothing that computes: an action can't do what its
//! owner couldn't.

use pyrite_extend::{
    About, Action, Changes, Command, Contributes, Host, Module, Param, ParamKind, Refused, Setting, SettingKind, Side,
    Sight, Tone, ViewDecl, Widget, asking, command_id, first_line, is_name,
};
use pyrite_i18n::{fill, tr};
use pyrite_model::line::{classify, heading_title};
use pyrite_value::date::format as date_format;
use pyrite_value::{MS_DAY, civil};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json, json};

use crate::shared::{note_link, text_param};

const ID: &str = "actions";
/// The setting that holds them.
const LIST: &str = "list";
/// Most actions.
const MAX_ACTIONS: usize = 200;

/// The module.
pub struct Actions;

/// An action.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct One {
    /// Its command's name.
    name: String,
    /// What the user calls it.
    label: String,
    #[serde(flatten)]
    does: Does,
}

/// Where a line goes in a note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Place {
    Top,
    #[default]
    Bottom,
    /// Under the heading `under`, after what it holds already.
    Under,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "does")]
enum Does {
    /// Add `text` to the note.
    Capture {
        note: String,
        text: String,
        #[serde(default)]
        place: Place,
        #[serde(default)]
        under: String,
        #[serde(default)]
        open: bool,
    },
    /// Make a note called `title` from a template.
    Template {
        template: String,
        title: String,
        #[serde(default)]
        folder: String,
    },
    /// Run commands one after the other.
    Macro { steps: Json },
}

fn listed(settings: &Map<String, Json>) -> Vec<One> {
    let list = settings.get(LIST).and_then(Json::as_array);
    let read = |j: &Json| serde_json::from_value::<One>(j.clone()).ok();
    list.map_or(Vec::new(), |l| l.iter().filter_map(read).take(MAX_ACTIONS).collect())
}

/// The names of the commands every session has.
const OWN: &[&str] = &["show", "addCapture", "addTemplate", "saveMacro", "remove"];

/// A command's name from what the user calls it: `Add a task!` is `addATask`; another one has it, a
/// number follows.
fn name_of(label: &str, taken: &[One]) -> String {
    let mut out = String::new();
    for word in label.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()) {
        let (first, rest) = word.split_at(1);
        out.push_str(&if out.is_empty() { first.to_ascii_lowercase() } else { first.to_ascii_uppercase() });
        out.push_str(rest);
    }
    out.truncate(40);
    if !is_name(&out) {
        out = format!("action{out}");
    }
    let free = |n: &String| !taken.iter().any(|a| a.name == *n) && !OWN.contains(&n.as_str());
    let numbered = (2..).map(|k| format!("{out}{k}")).take(MAX_ACTIONS + OWN.len() + 1);
    std::iter::once(out.clone()).chain(numbered).find(free).unwrap_or(out)
}

/// What a format is filled with.
struct Filling<'a> {
    sight: &'a Sight,
    selected: &'a str,
    title: &'a str,
    answers: &'a Map<String, Json>,
    questions: Vec<Param>,
}

impl Filling<'_> {
    /// `text` with its `{{…}}` said. One that isn't known stays as it is.
    fn fill(&mut self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find("{{") {
            out.push_str(rest.get(..start).unwrap_or(""));
            let after = rest.get(start + 2..).unwrap_or("");
            let Some(end) = after.find("}}") else {
                rest = rest.get(start..).unwrap_or("");
                break;
            };
            let inner = after.get(..end).unwrap_or("");
            match self.said(inner) {
                Some(t) => out.push_str(&t),
                None => out.push_str(&format!("{{{{{inner}}}}}")),
            }
            rest = after.get(end + 2..).unwrap_or("");
        }
        out.push_str(rest);
        out
    }

    fn said(&mut self, inner: &str) -> Option<String> {
        let (word, more) = inner.split_once(':').map_or((inner, ""), |(w, m)| (w, m));
        let note = self.sight.note.as_deref().and_then(|n| self.sight.vault.note(n));
        // `DATE+7`, `DATE:format+7`.
        let (word, days) = match word.split_once('+') {
            Some((w, n)) => (w, n.trim().parse::<i64>().ok()?),
            None => (word, 0),
        };
        Some(match word.trim().to_uppercase().as_str() {
            "VALUE" | "NAME" if more.is_empty() => self.ask(tr("A value"), ParamKind::Text),
            "VALUE" => {
                let options: Vec<String> = more.split(',').map(|o| o.trim().to_string()).collect();
                if options.len() > 1 {
                    let question = options.join(" / ");
                    return Some(self.ask(&question, ParamKind::Choice(options)));
                }
                self.ask(more, ParamKind::Text)
            }
            "DATE" | "TIME" => {
                let format = match (word.trim().eq_ignore_ascii_case("time"), more) {
                    (true, "") => "HH:mm",
                    (false, "") => "YYYY-MM-DD",
                    (_, f) => f,
                };
                let at = self.sight.now.checked_add(days.checked_mul(MS_DAY)?)?;
                date_format(format, &civil(at))
            }
            "SELECTED" => self.selected.to_string(),
            "LINKCURRENT" => note.map_or(String::new(), |n| note_link(n)),
            "FILENAMECURRENT" => note.map_or(String::new(), |n| n.name().to_string()),
            "FOLDERCURRENT" => note.map_or(String::new(), |n| n.folder().to_string()),
            "TITLE" => self.title.to_string(),
            _ => return None,
        })
    }

    fn ask(&mut self, question: &str, kind: ParamKind) -> String {
        if let Some(answer) = self.answers.get(question) {
            return answer.as_str().map_or_else(|| answer.to_string(), str::to_string);
        }
        if !self.questions.iter().any(|q| q.name == question) {
            self.questions.push(Param { name: question.into(), description: String::new(), kind, required: false });
        }
        String::new()
    }
}

/// `line` put in a note's text where `place` says.
fn placed(text: &str, line: &str, place: Place, under: &str) -> Result<String, Refused> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let ended = lines.last() == Some(&"");
    if ended {
        lines.pop();
    }
    let front = first_line(text);
    let level = |l: &str| classify(l).kind.heading_level();
    let at = match place {
        Place::Top => front,
        Place::Bottom => lines.len(),
        Place::Under => {
            let wanted = under.trim_start_matches('#').trim();
            let is_it = |l: &&str| {
                let info = classify(l);
                level(l).is_some() && heading_title(l.get(info.prefix_len..).unwrap_or("")).eq_ignore_ascii_case(wanted)
            };
            let heading = lines.iter().skip(front).position(is_it).map(|i| i + front);
            let heading =
                heading.ok_or_else(|| Refused(fill(tr("The note has no heading “{name}”"), &[("name", &wanted)])))?;
            let of = lines.get(heading).and_then(|l| level(l));
            let next = lines.iter().skip(heading + 1).position(|l| level(l).is_some_and(|n| Some(n) <= of));
            let end = next.map_or(lines.len(), |n| heading + 1 + n);
            // Not after the blank lines before the next heading.
            let used = lines.iter().take(end).skip(heading).rposition(|l| !l.trim().is_empty()).map_or(0, |i| i + 1);
            heading + used
        }
    };
    let added: Vec<&str> = line.split('\n').collect();
    lines.splice(at.min(lines.len())..at.min(lines.len()), added);
    Ok(lines.join(eol) + eol)
}

fn text(name: &str, description: &str, required: bool) -> Param {
    Param { name: name.into(), description: description.into(), required, ..Param::default() }
}

fn answers() -> Param {
    Param {
        name: "answers".into(),
        description: "What it asks, by its questions.".into(),
        kind: ParamKind::Any,
        required: false,
    }
}

impl Module for Actions {
    fn about(&self) -> About {
        About {
            id: ID.into(),
            name: "Quick actions".into(),
            description: "Commands of your own: add a line to a note, make a note from a template, run a macro".into(),
            on: false,
        }
    }

    fn contributes(&self) -> Contributes {
        let label = || text("label", "What the command is called.", true);
        let command = |name: &str, label: &str, icon: &str, params: Vec<Param>| Command {
            name: name.into(),
            label: label.into(),
            icon: icon.into(),
            params,
            ..Command::default()
        };
        Contributes {
            commands: vec![
                command(
                    "addCapture",
                    "New action: add a line to a note",
                    "new",
                    vec![
                        label(),
                        text("note", "Its path; {{DATE}} works in it.", true),
                        text("text", "Such as - [ ] {{VALUE}} {{DATE}}: what {{VALUE}} is, the action asks.", true),
                        text("heading", "The heading it goes under; without one, at the end of the note.", false),
                        Param { kind: ParamKind::Bool, ..text("atTop", "At the top of the note instead.", false) },
                        Param { kind: ParamKind::Bool, ..text("open", "Open the note after.", false) },
                    ],
                ),
                command(
                    "addTemplate",
                    "New action: make a note from a template",
                    "new",
                    vec![
                        label(),
                        text("template", "A note of the vault: its path or its name.", true),
                        text("title", "The new note's name, such as {{DATE}} {{VALUE:Title}}.", true),
                        text("folder", "Its folder.", false),
                    ],
                ),
                Command {
                    description: "the macro being recorded (Record Macro) ends, and is kept as a command".into(),
                    ..command("saveMacro", "New action: the macro just recorded", "new", vec![label()])
                },
                Command {
                    hidden: true,
                    ..command("remove", "Remove an action", "trash", vec![text("name", "Its command's name.", true)])
                },
            ],
            views: vec![ViewDecl {
                name: "show".into(),
                label: "Show your actions".into(),
                icon: "play".into(),
                side: Side::Right,
            }],
            settings: vec![Setting {
                name: LIST.into(),
                kind: SettingKind::Hidden,
                default: json!([]),
                ..Setting::default()
            }],
            ..Contributes::default()
        }
    }

    fn commands(&self, settings: &Map<String, Json>) -> Vec<Command> {
        let command = |a: One| Command {
            name: a.name,
            label: a.label,
            icon: "play".into(),
            params: vec![answers()],
            changes: Changes::Files,
            ..Command::default()
        };
        listed(settings).into_iter().map(command).collect()
    }

    fn run(&self, name: &str, params: &Json, host: &mut dyn Host) -> Result<Json, Refused> {
        let mut all = listed(&host.settings());
        let p = |n: &str| text_param(params, n).trim().to_string();
        let does = match name {
            "remove" => {
                let gone = text_param(params, "name");
                all.retain(|a| a.name != gone);
                host.set(LIST, json!(all))?;
                return Ok(json!({"removed": gone}));
            }
            "addCapture" => Does::Capture {
                note: p("note"),
                text: text_param(params, "text").to_string(),
                place: match params.get("atTop").and_then(Json::as_bool) {
                    Some(true) => Place::Top,
                    _ if !p("heading").is_empty() => Place::Under,
                    _ => Place::Bottom,
                },
                under: p("heading"),
                open: params.get("open").and_then(Json::as_bool).unwrap_or(false),
            },
            "addTemplate" => Does::Template { template: p("template"), title: p("title"), folder: p("folder") },
            "saveMacro" => {
                let recorded = host.call("tools.recordMacro", json!({"action": "stop"}))?;
                Does::Macro { steps: recorded.get("steps").cloned().unwrap_or_default() }
            }
            _ => {
                let action = all.into_iter().find(|a| a.name == name).ok_or("no such action")?;
                return perform(&action.does, params, host);
            }
        };
        let label = p("label");
        if label.is_empty() || all.len() >= MAX_ACTIONS {
            return Err(Refused::new(if label.is_empty() { "a name is expected" } else { "too many actions" }));
        }
        let name = name_of(&label, &all);
        all.push(One { name: name.clone(), label, does });
        host.set(LIST, json!(all))?;
        Ok(json!({"command": command_id(ID, &name)}))
    }

    fn view(&self, _: &str, sight: &Sight) -> Result<Widget, Refused> {
        let new = |name: &str, label: &str| Widget::Button {
            label: label.to_string(),
            icon: String::new(),
            active: false,
            action: Action::new(command_id(ID, name), Json::Null),
        };
        let mut parts = Vec::new();
        for a in listed(&sight.settings) {
            let what = match &a.does {
                Does::Capture { note, text, .. } => format!("{note} ← {text}"),
                Does::Template { template, title, .. } => format!("{template} → {title}"),
                Does::Macro { steps } => steps
                    .as_array()
                    .map_or(Vec::new(), |s| s.iter().filter_map(|x| x.get("command")?.as_str()).collect())
                    .join(", "),
            };
            let run = Action::new(command_id(ID, &a.name), Json::Null);
            let remove = Action::new(command_id(ID, "remove"), json!({"name": a.name}));
            parts.push(Widget::row(vec![
                Widget::Link { text: a.label, action: run },
                Widget::Button {
                    label: tr("Remove an action").to_string(),
                    icon: "trash".into(),
                    active: false,
                    action: remove,
                },
            ]));
            parts.push(Widget::Text { text: what.chars().take(200).collect(), tone: Tone::Faint });
        }
        if parts.is_empty() {
            parts.push(Widget::faint(tr("An action is a command of your own: it gets a key in Settings › Hotkeys")));
        }
        parts.push(Widget::Rule);
        parts.push(new("addCapture", tr("New action: add a line to a note")));
        parts.push(new("addTemplate", tr("New action: make a note from a template")));
        parts.push(new("saveMacro", tr("New action: the macro just recorded")));
        Ok(Widget::column(parts))
    }
}

/// Do what an action says; what it must ask first, answered to be asked.
fn perform(does: &Does, params: &Json, host: &mut dyn Host) -> Result<Json, Refused> {
    let sight = host.sight();
    let state = host.call("document.inspect", json!({}))?;
    let answers = params.get("answers").and_then(Json::as_object).cloned().unwrap_or_default();
    let selected = state.get("selectedText").and_then(Json::as_str).unwrap_or("").to_string();
    let mut f = Filling { sight: &sight, selected: &selected, title: "", answers: &answers, questions: Vec::new() };
    let asked = |f: Filling<'_>| {
        (!f.questions.is_empty() && params.get("answers").is_none()).then(|| asking(f.questions, params.clone()))
    };
    match does {
        Does::Macro { steps } => host.call("tools.playMacro", json!({"steps": steps})),
        Does::Capture { note, text, place, under, open } => {
            let (note, text) = (f.fill(note), f.fill(text));
            if let Some(questions) = asked(f) {
                return Ok(questions);
            }
            let path = path_of(&note)?;
            let (old, there) = match host.read(&path) {
                Ok(t) => (t, true),
                Err(_) => (String::new(), false),
            };
            let new = placed(&old, &text, if there { *place } else { Place::Bottom }, under)?;
            host.call(if there { "note.write" } else { "note.create" }, json!({"path": path, "text": new}))?;
            if *open {
                host.call("file.open", json!({"path": path}))?;
            }
            host.say(&fill(tr("Added to {name}"), &[("name", &path.trim_end_matches(".md"))]));
            Ok(json!({"note": path}))
        }
        Does::Template { template, title, folder } => {
            let source = sight
                .vault
                .resolve(template, "")
                .ok_or_else(|| Refused(format!("no template “{template}” in the vault")))?;
            let source = host.read(&source.path)?;
            let title = f.fill(title);
            let folder = f.fill(folder);
            f.title = &title;
            let text = f.fill(&source);
            if let Some(questions) = asked(f) {
                return Ok(questions);
            }
            let folder = folder.trim_matches('/');
            let path = path_of(&if folder.is_empty() { title } else { format!("{folder}/{title}") })?;
            if host.read(&path).is_ok() {
                return Err(Refused(fill(
                    tr("There is a note “{name}” already"),
                    &[("name", &path.trim_end_matches(".md"))],
                )));
            }
            host.call("note.create", json!({"path": path, "text": text}))?;
            host.call("file.open", json!({"path": path}))?;
            Ok(json!({"note": path}))
        }
    }
}

/// A note's path from what a format made: a name, folders before it.
fn path_of(text: &str) -> Result<String, Refused> {
    let name = text.trim().trim_matches('/').trim_end_matches(".md").trim();
    if name.is_empty() { Err(Refused::new("the note's name is empty")) } else { Ok(format!("{name}.md")) }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pyrite_extend::{Note, Vault};

    use super::*;

    #[test]
    fn a_line_goes_where_it_is_told() {
        let note = "---\na: 1\n---\n# Log\nfirst\n\n## Today\n- one\n\n# Other\nend\n";
        let at = |p, u| placed(note, "- new", p, u).unwrap();
        assert_eq!(at(Place::Bottom, ""), format!("{note}- new\n"));
        assert_eq!(at(Place::Top, ""), note.replace("# Log", "- new\n# Log"));
        assert_eq!(at(Place::Under, "Today"), note.replace("- one\n", "- one\n- new\n"));
        assert_eq!(at(Place::Under, "## log"), note.replace("- one\n", "- one\n- new\n"), "after all it holds");
        assert!(placed(note, "x", Place::Under, "Nowhere").is_err());
        assert_eq!(placed("", "x", Place::Bottom, "").unwrap(), "x\n");
        assert_eq!(placed("a\r\nb", "x", Place::Bottom, "").unwrap(), "a\r\nb\r\nx\r\n");
    }

    #[test]
    fn a_format_tells_and_asks() {
        let vault = Vault::new(vec![Arc::new(Note::of("d/A.md", ""))]);
        let sight = Sight {
            vault: Arc::new(vault),
            note: Some("d/A.md".into()),
            now: crate::shared::day(2026, 12, 24) + 32_400_000,
            ..Sight::default()
        };
        let filled = |t: &str, answers: Json| {
            let answers = answers.as_object().cloned().unwrap_or_default();
            let mut f =
                Filling { sight: &sight, selected: "sel", title: "T", answers: &answers, questions: Vec::new() };
            (f.fill(t), f.questions.iter().map(|q| q.name.clone()).collect::<Vec<_>>())
        };
        assert_eq!(
            filled("{{DATE}} {{date+7}} {{DATE:DD/MM}} {{TIME}} {{LINKCURRENT}} {{FOLDERCURRENT}} {{SELECTED}} {{TITLE}} {{WHAT}} {{", json!({})).0,
            "2026-12-24 2026-12-31 24/12 09:00 [[d/A|A]] d sel T {{WHAT}} {{"
        );
        assert_eq!(filled("{{VALUE:Title}} {{VALUE:Red,Blue}} {{VALUE:Title}}", json!({})).1, ["Title", "Red / Blue"]);
        assert_eq!(
            filled("{{VALUE:Title}} {{VALUE:Red,Blue}}", json!({"Title": "x", "Red / Blue": "Blue"})),
            ("x Blue".into(), vec![])
        );
    }

    #[test]
    fn a_command_s_name_is_one_and_its_own() {
        let one = |n: &str| One { name: n.into(), label: n.into(), does: Does::Macro { steps: json!([]) } };
        assert_eq!(name_of("Add a task!", &[]), "addATask");
        assert_eq!(name_of("Add a task", &[one("addATask")]), "addATask2");
        assert_eq!(name_of("Tâche", &[]), "tChe");
        assert_eq!(name_of("日記", &[]), "action");
        assert_eq!(name_of("2 things", &[]), "action2Things");
        assert_eq!(name_of("remove", &[]), "remove2", "not one of the module's own");
    }

    #[test]
    fn actions_are_kept_as_json_and_back() {
        let all = vec![
            One {
                name: "a".into(),
                label: "A".into(),
                does: Does::Capture {
                    note: "N".into(),
                    text: "t".into(),
                    place: Place::Under,
                    under: "h".into(),
                    open: true,
                },
            },
            One {
                name: "b".into(),
                label: "B".into(),
                does: Does::Macro { steps: json!([{"command": "caret.docEnd"}]) },
            },
        ];
        let settings = json!({LIST: all}).as_object().cloned().unwrap();
        assert_eq!(listed(&settings), all);
        let broken =
            json!({LIST: [{"name": 3}, "x", {"name": "a", "label": "A", "does": "fly"}]}).as_object().cloned().unwrap();
        assert!(listed(&broken).is_empty());
    }
}
