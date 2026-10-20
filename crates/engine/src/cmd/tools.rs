//! Tools: word count, macro recording and playback. A macro is a list of (command, params):
//! the same thing an agent sends, so recorded macros double as scripts.

use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session, io, p};

/// Steps a macro may contain.
const MAX_MACRO_STEPS: usize = 10_000;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("tools.wordCount", "Word Count", "Review › Proofing", word_count).pure(),
        CommandSpec::new("tools.openDailyNote", "Open Today's Daily Note", "Tools › Notes", daily_note)
            .params(r#"{"date"?: "YYYY-MM-DD" (default: today, UTC)}"#)
            .example(r#"{"date": "2026-10-20"}"#)
            .when(|s| if s.vault_root.is_some() { None } else { Some("no vault is open") })
            .loads(),
        CommandSpec::new("tools.recordMacro", "Record Macro", "View › Macros", record)
            .params(r#"{"action": "start" | "stop"}"#)
            .example(r#"{"action": "start"}"#)
            .pure(),
        CommandSpec::new("tools.playMacro", "Play Macro", "View › Macros", play)
            .params(r#"{"steps": [{"command": id, "params"?: object}]}"#)
            .example(
                r#"{"steps": [{"command": "caret.docEnd"}, {"command": "text.insert", "params": {"text": "!"}}]}"#,
            ),
    ]
}

fn word_count(s: &mut Session, _: &Value) -> CmdResult {
    Ok(json!({"words": s.doc.word_count(), "characters": s.doc.plain_text().chars().count()}))
}

fn record(s: &mut Session, v: &Value) -> CmdResult {
    match v.get("action").and_then(Value::as_str) {
        Some("start") => {
            s.recording = Some(Vec::new());
            Ok(json!({"recording": true}))
        }
        Some("stop") => {
            let steps = s.recording.take().ok_or_else(|| CmdError::Disabled("not recording".into()))?;
            let steps: Vec<Value> = steps.into_iter().map(|(c, p)| json!({"command": c, "params": p})).collect();
            Ok(json!({"steps": steps}))
        }
        _ => Err(CmdError::Params("`action` is \"start\" or \"stop\"".into())),
    }
}

/// All steps or none: the first failing step fails the macro and `Session::run` rolls back.
fn play(s: &mut Session, v: &Value) -> CmdResult {
    let steps = v
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| CmdError::Params("`steps` (array) is required".into()))?;
    if steps.len() > MAX_MACRO_STEPS {
        return Err(CmdError::Params(format!("at most {MAX_MACRO_STEPS} steps")));
    }
    for (i, step) in steps.iter().enumerate() {
        let id = step
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| CmdError::Params(format!("step {i}: `command` is required")))?;
        if id == "tools.playMacro" {
            return Err(CmdError::Params(format!("step {i}: a macro can't play a macro")));
        }
        let params = step.get("params").cloned().unwrap_or_else(|| json!({}));
        s.run(id, &params).map_err(|e| CmdError::Failed(format!("step {i} ({id}): {e}")))?;
    }
    Ok(json!({"steps": steps.len()}))
}

/// The civil date of a day count since 1970-01-01 (Howard Hinnant's algorithm).
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (y, m, d) = civil_from_days(i64::try_from(secs / 86_400).unwrap_or(0));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Open the daily note `YYYY-MM-DD.md` at the vault's root, created empty if needed.
fn daily_note(s: &mut Session, v: &Value) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let date = match p::str(v, "date") {
        Some(d) => {
            let ok = d.len() == 10
                && d.char_indices().all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() });
            if !ok {
                return Err(CmdError::Params("`date` is YYYY-MM-DD".into()));
            }
            d.to_string()
        }
        None => today(),
    };
    let path = root.join(format!("{date}.md"));
    let created = !io::exists(&s.access, &path);
    if created {
        io::create_file(&s.access, &path)?;
    }
    s.run("file.open", &json!({"path": path}))?;
    s.loaded = true;
    Ok(json!({"note": format!("{date}.md"), "created": created}))
}

#[cfg(test)]
mod date_tests {
    use super::civil_from_days;

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_746), (2026, 10, 20));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }
}
