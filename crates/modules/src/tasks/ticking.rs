//! A task ticked from where it is listed, in the note it is in: the box alone changes, and a field
//! that says when, if the user wants one. The line is looked for by its text: the list may be older
//! than the note.

use pyrite_extend::{Action, Changes, Command, Host, Param, ParamKind, Refused, Setting, SettingKind, command_id};
use pyrite_model::BlockKind;
use pyrite_model::line::{classify, split_quotes};
use serde_json::{Value as Json, json};

use crate::shared::{change_line, number_param, text_param};

/// The command's name, in each module that lists tasks.
pub const NAME: &str = "toggle";
/// The setting that writes when a task was done.
const DONE_FIELD: &str = "completion";

/// The parameters that say which task.
pub fn which() -> Vec<Param> {
    let param = |name: &str, kind: ParamKind, required: bool, description: &str| Param {
        name: name.into(),
        kind,
        required,
        description: description.into(),
    };
    vec![
        param("note", ParamKind::Path, true, "The note the task is in."),
        param("line", ParamKind::Integer, true, "Its line in the file, from 0."),
        param("text", ParamKind::Text, false, "The task's text, to find it when it moved."),
    ]
}

/// The command that ticks a task or unticks it.
pub fn command() -> Command {
    Command {
        name: NAME.into(),
        label: "Tick a listed task".into(),
        icon: "task-list".into(),
        params: which(),
        changes: Changes::Files,
        hidden: true,
        ..Command::default()
    }
}

/// The setting for a done task's field.
pub fn done_field() -> Setting {
    Setting {
        name: DONE_FIELD.into(),
        label: "Write the day a task is done".into(),
        description: String::new(),
        kind: SettingKind::Toggle,
        default: json!(false),
    }
}

/// What ticks the task `text` of the note at `path`, for the module `id`.
pub fn action(id: &str, path: &str, line: usize, text: &str) -> Action {
    Action::new(command_id(id, NAME), json!({"note": path, "line": line, "text": text}))
}

/// The character between a task's brackets: where it is in the line, and what it is.
pub fn status(line: &str) -> Option<(usize, char)> {
    let (quotes, rest) = split_quotes(line);
    let info = classify(rest);
    if !matches!(info.kind, BlockKind::ListBullet | BlockKind::ListNumbered | BlockKind::ListTask { .. }) {
        return None;
    }
    let at = rest.find('[')?;
    // Nothing but the bullet before it.
    let bullet = rest.get(..at)?.trim();
    if bullet.len() > 11 || bullet.chars().any(char::is_alphabetic) {
        return None;
    }
    let c = rest.get(at + 1..)?.chars().next()?;
    rest.get(at + 1 + c.len_utf8()..)?.starts_with(']').then_some((quotes.len() + at + 1, c))
}

/// `line` with `c` between its brackets.
pub fn with_status(line: &str, c: char) -> Option<String> {
    let (at, was) = status(line)?;
    Some(format!("{}{c}{}", line.get(..at)?, line.get(at + was.len_utf8()..)?))
}

/// A text put at the end of a task, before its block's id.
pub fn appended(line: &str, more: &str) -> String {
    let line = line.trim_end();
    match line.rsplit_once(" ^") {
        Some((before, id)) if !id.is_empty() && !id.contains(char::is_whitespace) => format!("{before} {more} ^{id}"),
        _ => format!("{line} {more}"),
    }
}

/// Tick the task the parameters name, or untick it.
pub fn run(params: &Json, host: &mut dyn Host) -> Result<Json, Refused> {
    let sight = host.sight();
    let today = pyrite_value::date_text(sight.today(), false);
    let field = sight.on(DONE_FIELD).then(|| format!("[completion:: {today}]"));
    let mut now = ' ';
    let line =
        usize::try_from(number_param(params, "line").unwrap_or(-1)).map_err(|_| Refused::new("`line` is from 0"))?;
    let was = Some(text_param(params, "text")).filter(|t| !t.is_empty());
    let changed = change_line(host, text_param(params, "note"), line, was, |l| {
        let (_, c) = status(l)?;
        now = if c == ' ' { 'x' } else { ' ' };
        let mut out = with_status(l, now)?;
        if let Some(field) = &field {
            out = if now == 'x' { appended(&out, field) } else { without_completion(&out) };
        }
        Some(vec![out])
    })?;
    if !changed {
        return Err(Refused::new("this line is no task"));
    }
    Ok(json!({"status": now.to_string()}))
}

/// A line without its `[completion:: …]`.
fn without_completion(line: &str) -> String {
    let field = pyrite_extend::fields_in(line).into_iter().find(|f| line.get(f.key.clone()) == Some(DONE_FIELD));
    match field {
        Some(f) => {
            let before = line.get(..f.whole.start).unwrap_or("").trim_end();
            format!("{before}{}", line.get(f.whole.end..).unwrap_or(""))
        }
        None => line.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_is_found_and_changed_whatever_is_around_it() {
        assert_eq!(status("- [ ] a [x]"), Some((3, ' ')));
        assert_eq!(status("\t12. [/] é"), Some((6, '/')));
        assert_eq!(status("> > - [é] a"), Some((7, 'é')));
        for none in ["- a [x] b", "[x] a", "- [xx] a", "# [x]", "-[x] a", ""] {
            assert_eq!(status(none), None, "{none}");
        }
        assert_eq!(with_status("> - [é] a", 'x').as_deref(), Some("> - [x] a"));
        assert_eq!(appended("- [x] a ^id1 ", "✅ 2026-01-02"), "- [x] a ✅ 2026-01-02 ^id1");
        assert_eq!(without_completion("- [x] a [completion:: 2026-01-02] b"), "- [x] a b");
    }
}
