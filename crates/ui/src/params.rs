//! A command's parameters as a form: one field per parameter, read from the command's
//! description (`{"to": string, "from"?: string, "updateLinks"?: bool (…)}`): a text field, a
//! box, a number or a list of choices, with the description's note under it. What the form
//! holds becomes the command's JSON parameters. Parameters whose shape the description doesn't
//! say plainly (objects, lists, positions) are typed as JSON in their field.

use serde_json::{Map, Value};

/// What a parameter takes.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text,
    Bool,
    Number,
    /// One of these strings.
    Choice(Vec<String>),
    /// Anything else, written as JSON.
    Json,
}

/// One parameter of a command.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub required: bool,
    pub kind: Kind,
    /// What the description says about it (the text in parentheses).
    pub note: String,
    /// The value being edited: text, a number, a choice, JSON; for a box, "true" or "false"
    /// (empty: left out).
    pub value: String,
}

/// Split at top-level commas (outside quotes, parentheses, brackets and braces).
fn split_top(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut quoted, mut start) = (0i32, false, 0usize);
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' | '[' | '{' if !quoted => depth += 1,
            ')' | ']' | '}' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                out.push(s.get(start..i).unwrap_or(""));
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(s.get(start..).unwrap_or(""));
    out
}

/// The text of the outermost `{…}` of a description (what follows it is a remark).
fn object_body(doc: &str) -> Option<&str> {
    let open = doc.find('{')?;
    let mut depth = 0i32;
    let mut quoted = false;
    for (i, c) in doc.char_indices().skip_while(|(i, _)| *i < open) {
        match c {
            '"' => quoted = !quoted,
            '{' | '(' | '[' if !quoted => depth += 1,
            '}' | ')' | ']' if !quoted => {
                depth -= 1;
                if depth == 0 {
                    return doc.get(open + 1..i);
                }
            }
            _ => {}
        }
    }
    None
}

/// A type with its parenthesised notes taken out: (the type, the notes joined by "; ").
fn split_notes(ty: &str) -> (String, String) {
    let (mut head, mut notes, mut note) = (String::new(), Vec::new(), String::new());
    let mut depth = 0i32;
    for c in ty.chars() {
        match c {
            '(' => {
                if depth > 0 {
                    note.push(c);
                }
                depth += 1;
            }
            ')' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    notes.push(std::mem::take(&mut note).trim().to_string());
                } else {
                    note.push(c);
                }
            }
            _ if depth > 0 => note.push(c),
            _ => head.push(c),
        }
    }
    let head = head.split_whitespace().collect::<Vec<_>>().join(" ");
    (head, notes.join("; "))
}

/// The parameters a command's description lists.
pub fn fields(doc: &str) -> Vec<Field> {
    let Some(body) = object_body(doc) else { return Vec::new() };
    split_top(body)
        .into_iter()
        .filter_map(|part| {
            let part = part.trim();
            let rest = part.strip_prefix('"')?;
            let end = rest.find('"')?;
            let name = rest.get(..end)?.to_string();
            let after = rest.get(end + 1..)?;
            let (required, ty) = match after.strip_prefix('?') {
                Some(t) => (false, t),
                None => (true, after),
            };
            let ty = ty.trim_start().strip_prefix(':')?.trim();
            // The notes are the parenthesised texts; the type is what is left.
            let (head, note) = split_notes(ty);
            let head = head.as_str();
            let choices: Vec<String> = head
                .split('|')
                .map(str::trim)
                .filter_map(|c| c.strip_prefix('"').and_then(|c| c.strip_suffix('"')).map(String::from))
                .collect();
            let kind = if head == "string" {
                Kind::Text
            } else if head == "bool" {
                Kind::Bool
            } else if head == "n" || head == "number" || head.starts_with("n ") {
                Kind::Number
            } else if !choices.is_empty() && choices.len() == head.split('|').count() {
                Kind::Choice(choices)
            } else {
                Kind::Json
            };
            Some(Field { name, required, kind, note, value: String::new() })
        })
        .collect()
}

/// The form of a command: its fields, filled from `initial` (the example, or what the window
/// asks with).
pub fn form(doc: &str, initial: &Value) -> Vec<Field> {
    let mut out = fields(doc);
    for f in &mut out {
        f.value = match (initial.get(&f.name), &f.kind) {
            (None, _) | (Some(Value::Null), _) => String::new(),
            (Some(Value::String(s)), _) => s.clone(),
            (Some(Value::Bool(b)), _) => b.to_string(),
            (Some(Value::Number(n)), _) => n.to_string(),
            (Some(v), _) => v.to_string(),
        };
    }
    out
}

/// A field's name as a label: `updateLinks` → "Update links".
pub fn label(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else if i == 0 {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The command's parameters from the form, or what is wrong with it.
pub fn params(fields: &[Field]) -> Result<Value, String> {
    let mut map = Map::new();
    for f in fields {
        let v = f.value.trim();
        if v.is_empty() {
            if f.required && f.kind != Kind::Text {
                return Err(format!("{} is required", label(&f.name)));
            }
            if f.required {
                map.insert(f.name.clone(), Value::String(String::new()));
            }
            continue;
        }
        let value = match &f.kind {
            Kind::Text | Kind::Choice(_) => Value::String(f.value.clone()),
            Kind::Bool => Value::Bool(v == "true"),
            Kind::Number => match (v.parse::<i64>(), v.parse::<f64>()) {
                (Ok(i), _) => Value::from(i),
                (_, Ok(x)) => Value::from(x),
                _ => return Err(format!("{} is a number", label(&f.name))),
            },
            Kind::Json => match serde_json::from_str(v) {
                Ok(j) => j,
                // A bare word in a field of unclear shape is taken as text.
                Err(_) => Value::String(f.value.clone()),
            },
        };
        map.insert(f.name.clone(), value);
    }
    Ok(Value::Object(map))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn descriptions_become_fields_and_fields_become_parameters() {
        let doc = r#"{"to": string, "from"?: string, "updateLinks"?: bool (default: the setting, on)}"#;
        let mut f = form(doc, &json!({"from": "a.md", "to": "a.md"}));
        assert_eq!(f.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["to", "from", "updateLinks"]);
        assert!(f[0].required && !f[1].required);
        assert_eq!(f[2].kind, Kind::Bool);
        assert_eq!(f[2].note, "default: the setting, on");
        assert_eq!(label("updateLinks"), "Update links");
        f[0].value = "b.md".into();
        assert_eq!(params(&f).unwrap(), json!({"to": "b.md", "from": "a.md"}));
        f[2].value = "false".into();
        assert_eq!(params(&f).unwrap()["updateLinks"], json!(false));

        let doc = r#"{"location": "root" | "current" (the open note's folder) | "folder", "folder"?: string (with "folder")}"#;
        let f = fields(doc);
        assert_eq!(f[0].kind, Kind::Choice(vec!["root".into(), "current".into(), "folder".into()]));
        let f = fields(r#"{"id": n (from recovery.list), "at"?: {"block": n, "off": n}} (remark)"#);
        assert_eq!(f[0].kind, Kind::Number);
        assert_eq!(f[1].kind, Kind::Json);
        let mut f = f;
        f[0].value = "12".into();
        f[1].value = r#"{"block": 1, "off": 2}"#.into();
        assert_eq!(params(&f).unwrap(), json!({"id": 12, "at": {"block": 1, "off": 2}}));
        f[0].value = "x".into();
        assert!(params(&f).is_err());
        assert!(fields("{}").is_empty());
    }
}
