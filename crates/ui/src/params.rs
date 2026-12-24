//! A command's parameters as a form, from its typed description (`CommandSpec::shape`, the
//! same fields its JSON Schema lists): one field per parameter in order — a text field, a
//! path, a whole number, a number, a box or a list of choices — with its description under it
//! and its default as the hint. What the form holds becomes the command's JSON parameters.
//! Parameters of any other shape (objects, lists, positions) are typed as JSON in their field.

use pyrite_engine::params::Shape;
use serde_json::{Map, Value};

/// What a parameter takes.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Any text.
    Text,
    /// A text of several lines.
    Lines,
    /// A file or folder path (in the vault when relative).
    Path,
    /// A whole number.
    Integer,
    /// Any number.
    Number,
    /// A box to tick.
    Bool,
    /// One of these strings.
    Choice(Vec<String>),
    /// Anything else, written as JSON.
    Json,
}

/// One parameter of a command.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// Its name in the JSON, shown beside the field.
    pub name: String,
    /// The command doesn't run without it.
    pub required: bool,
    /// What the field accepts.
    pub kind: Kind,
    /// Its name as the form writes it.
    pub shown: String,
    /// What the description says about it.
    pub note: String,
    /// Its default when left out, as text (the field's hint), when it is a constant.
    pub default: String,
    /// The value being edited: text, a number, a choice, JSON; for a box, "true" or "false"
    /// (empty: left out).
    pub value: String,
}

/// A field's kind from its JSON Schema.
fn kind(schema: &Value) -> Kind {
    if let Some(choices) = schema.get("enum").and_then(Value::as_array) {
        let c: Vec<String> = choices.iter().filter_map(Value::as_str).map(String::from).collect();
        if c.len() == choices.len() && !c.is_empty() {
            return Kind::Choice(c);
        }
        return Kind::Json;
    }
    match schema.get("type").and_then(Value::as_str) {
        Some("string") if schema.get("format").and_then(Value::as_str) == Some("path") => Kind::Path,
        Some("string") if schema.get("x-lines").is_some() => Kind::Lines,
        Some("string") => Kind::Text,
        Some("integer") => Kind::Integer,
        Some("number") => Kind::Number,
        Some("boolean") => Kind::Bool,
        _ => Kind::Json,
    }
}

/// The parameters a command takes, in order.
pub fn fields(shape: &Shape) -> Vec<Field> {
    shape
        .fields
        .iter()
        .map(|f| Field {
            name: f.name.clone(),
            shown: label(&f.name),
            required: f.required,
            kind: kind(&f.schema),
            note: f.description.clone(),
            default: f.default.as_ref().map_or_else(String::new, |d| match d {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            }),
            value: String::new(),
        })
        .collect()
}

/// Whether a command has a required parameter (the palette then asks for them).
pub fn needs_params(shape: Option<&Shape>) -> bool {
    shape.is_some_and(|s| s.fields.iter().any(|f| f.required))
}

/// The form of a command: its fields, filled from `initial` (the example, or what the window
/// asks with).
pub fn form(shape: &Shape, initial: &Value) -> Vec<Field> {
    let mut out = fields(shape);
    for f in &mut out {
        f.value = match initial.get(&f.name) {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(Value::Bool(b)) => b.to_string(),
            Some(Value::Number(n)) => n.to_string(),
            Some(v) => v.to_string(),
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
            let texty = matches!(f.kind, Kind::Text | Kind::Lines | Kind::Path);
            if f.required && !texty {
                return Err(format!("{} is required", label(&f.name)));
            }
            if f.required {
                map.insert(f.name.clone(), Value::String(String::new()));
            }
            continue;
        }
        let value = match &f.kind {
            Kind::Text | Kind::Lines | Kind::Path | Kind::Choice(_) => Value::String(f.value.clone()),
            Kind::Bool => Value::Bool(v == "true"),
            Kind::Integer => match v.parse::<i64>() {
                Ok(i) => Value::from(i),
                Err(_) => return Err(format!("{} is a whole number", label(&f.name))),
            },
            Kind::Number => match (v.parse::<i64>(), v.parse::<f64>()) {
                (Ok(i), _) => Value::from(i),
                (_, Ok(x)) if x.is_finite() => Value::from(x),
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
    use pyrite_engine::Session;
    use pyrite_engine::sample::sample_document;
    use serde_json::json;

    use super::*;

    fn shape(id: &str) -> Shape {
        let s = Session::new(sample_document());
        s.registry().get(id).and_then(|c| c.shape.clone()).unwrap()
    }

    #[test]
    fn schemas_become_fields_and_fields_become_parameters() {
        let mut f = form(&shape("file.rename"), &json!({"from": "a.md", "to": "a.md"}));
        assert_eq!(f.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["to", "from", "updateLinks"]);
        assert!(f[0].required && !f[1].required);
        assert_eq!((&f[0].kind, &f[2].kind), (&Kind::Path, &Kind::Bool));
        assert!(f[2].note.contains("the setting"));
        assert_eq!(label("updateLinks"), "Update links");
        f[0].value = "b.md".into();
        assert_eq!(params(&f).unwrap(), json!({"to": "b.md", "from": "a.md"}));
        f[2].value = "false".into();
        assert_eq!(params(&f).unwrap()["updateLinks"], json!(false));

        let f = fields(&shape("files.setNewNoteLocation"));
        assert_eq!(f[0].kind, Kind::Choice(vec!["root".into(), "current".into(), "folder".into()]));

        let mut f = fields(&shape("recovery.show"));
        assert_eq!(f[0].kind, Kind::Integer);
        f[0].value = "12".into();
        assert_eq!(params(&f).unwrap(), json!({"id": 12}));
        f[0].value = "1.5".into();
        assert!(params(&f).is_err(), "an id is a whole number");

        let f = fields(&shape("link.suggest"));
        assert_eq!((f[1].kind.clone(), f[1].default.as_str()), (Kind::Integer, "20"));
        let mut f = fields(&shape("select.set"));
        assert_eq!(f[0].kind, Kind::Json, "a position is typed as JSON");
        f[0].value = r#"{"block": 1, "off": 2}"#.into();
        assert_eq!(params(&f).unwrap(), json!({"anchor": {"block": 1, "off": 2}}));
        assert!(fields(&shape("text.enter")).is_empty());
    }

    #[test]
    fn required_parameters_are_detected() {
        assert!(needs_params(Some(&shape("text.insert"))));
        assert!(needs_params(Some(&shape("find.replace"))));
        assert!(!needs_params(Some(&shape("format.bold"))));
        assert!(!needs_params(Some(&shape("text.enter"))));
        assert!(!needs_params(None));
    }

    /// Every command's form builds, and its example goes through the form unchanged in shape:
    /// what the form sends, the command accepts.
    #[test]
    fn every_example_survives_its_form() {
        let s = Session::new(sample_document());
        for spec in s.registry().all() {
            let Some(shape) = &spec.shape else { continue };
            let example: Value = serde_json::from_str(spec.example).unwrap();
            let sent = params(&form(shape, &example)).unwrap_or_else(|e| panic!("{}: {e}", spec.id));
            assert!((spec.check)(&sent).is_ok(), "{}: the form sends {sent}", spec.id);
        }
    }
}
