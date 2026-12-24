//! Typed command parameters (refactoring R3).
//!
//! A command declares its parameters once, with [`params!`](crate::params!): a struct that serde
//! deserializes (names in camelCase, **unknown fields refused**), and its description — each
//! field's name, type, whether it is required, its default and its doc comment. From that
//! description come:
//!
//! - the command's JSON Schema ([`Shape::schema`]): `commands`, the control channel, MCP;
//! - its one-line human summary ([`Shape::summary`], [`CommandSpec::params`](crate::CommandSpec));
//! - the palette's parameter form (`pyrite-ui`);
//! - the junk the hostile-params test throws at it.
//!
//! The schema is written by hand from the field types ([`Schema`]), without a derive crate.
//! Every parameter is still hostile: a type only says what shape it has, the command still
//! clamps numbers and checks positions.

use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::CmdError;

/// A command's parameters: deserialized from the JSON object a caller sends.
/// Implemented by [`params!`](crate::params!).
pub trait Params: DeserializeOwned + 'static {
    /// Its fields, in order, with their schemas and docs.
    fn shape() -> Shape;
    /// What is wrong with `map`, naming the field (only called once serde refused it).
    fn diagnose(map: &Map<String, Value>) -> Option<String>;
}

/// The JSON Schema of a type that can be a parameter.
pub trait Schema {
    /// What a value of this type may be.
    fn schema() -> Value;
    /// May be left out (`Option<T>`).
    const OPTIONAL: bool = false;
}

/// One parameter of a command.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// Its JSON name (`updateLinks`).
    pub name: String,
    /// The command doesn't run without it.
    pub required: bool,
    /// What it is for (its doc comment).
    pub description: String,
    /// The value it takes when left out, when that is a constant.
    pub default: Option<Value>,
    /// Its own JSON Schema (type, `enum`, `format: "path"`…).
    pub schema: Value,
}

/// A command's parameters: their fields in order and a remark about them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    /// The remark: what the fields' own descriptions don't say.
    pub description: String,
    /// The fields.
    pub fields: Vec<Field>,
}

impl Shape {
    /// The JSON Schema of the parameter object: `additionalProperties: false`, the required
    /// fields, each field's description and default.
    pub fn schema(&self) -> Value {
        let mut props = Map::new();
        let mut required = Vec::new();
        for f in &self.fields {
            let mut s = f.schema.clone();
            if let Value::Object(m) = &mut s {
                if !f.description.is_empty() {
                    m.insert("description".into(), Value::String(f.description.clone()));
                }
                if let Some(d) = &f.default {
                    m.insert("default".into(), d.clone());
                }
            }
            props.insert(f.name.clone(), s);
            if f.required {
                required.push(Value::String(f.name.clone()));
            }
        }
        let mut out = json!({"type": "object", "properties": props, "additionalProperties": false});
        if let Value::Object(m) = &mut out {
            if !required.is_empty() {
                m.insert("required".into(), Value::Array(required));
            }
            if !self.description.is_empty() {
                m.insert("description".into(), Value::String(self.description.clone()));
            }
        }
        out
    }

    /// The human summary: `{"to": path, "updateLinks"?: bool (default: the setting)} (remark)`.
    /// `note` is the command's own remark; without one, the struct's doc is used.
    pub fn summary(&self, note: &str) -> String {
        let fields: Vec<String> = self
            .fields
            .iter()
            .map(|f| {
                let mut s = format!("\"{}\"{}: {}", f.name, if f.required { "" } else { "?" }, type_word(&f.schema, 0));
                let mut notes = Vec::new();
                if !f.description.is_empty() {
                    notes.push(aside(&f.description));
                }
                if let Some(d) = &f.default
                    && !f.description.to_ascii_lowercase().contains("default")
                {
                    notes.push(format!("default {d}"));
                }
                if !notes.is_empty() {
                    s.push_str(&format!(" ({})", notes.join("; ")));
                }
                s
            })
            .collect();
        let mut out = format!("{{{}}}", fields.join(", "));
        let remark = if note.is_empty() { self.description.as_str() } else { note };
        if !remark.is_empty() {
            out.push_str(&format!(" ({remark})"));
        }
        out
    }

    /// Whether `v` are parameters of this shape: for a command described while Pyrite runs, whose
    /// parameters no Rust type reads. Each field is of the kind its schema says; what is in a list
    /// or an object is the command's to check.
    pub fn check(&self, v: &Value) -> Result<(), CmdError> {
        let empty = Map::new();
        let map = match v {
            Value::Null => &empty,
            Value::Object(map) => map,
            other => return Err(CmdError::Params(format!("parameters are a JSON object, not {}", kind_of(other)))),
        };
        if let Some(bad) = map.keys().find(|k| !self.fields.iter().any(|f| f.name == **k)) {
            let bad: String = bad.chars().take(60).collect();
            let names: Vec<String> = self.names().iter().map(|n| format!("`{n}`")).collect();
            return Err(CmdError::Params(match names.is_empty() {
                true => format!("unknown parameter `{bad}`: this command takes none"),
                false => format!("unknown parameter `{bad}`; accepted: {}", names.join(", ")),
            }));
        }
        for f in &self.fields {
            let fits = match map.get(&f.name).filter(|v| !v.is_null()) {
                Some(v) => fits(&f.schema, v),
                None => !f.required,
            };
            if !fits {
                let need = if f.required { " is required" } else { "" };
                return Err(CmdError::Params(format!("`{}` ({}){need}", f.name, type_word(&f.schema, 0))));
            }
        }
        Ok(())
    }

    /// The JSON names of its fields.
    pub fn names(&self) -> Vec<&str> {
        self.fields.iter().map(|f| f.name.as_str()).collect()
    }
}

/// A sentence as a parenthesised aside: no final full stop, a lowercase first letter (unless
/// the first word is all capitals, `YYYY`, or a code: `"a4"`).
fn aside(sentence: &str) -> String {
    let t = sentence.trim().strip_suffix('.').unwrap_or(sentence.trim());
    let mut chars = t.chars();
    match (chars.next(), chars.next()) {
        (Some(a), Some(b)) if a.is_uppercase() && !b.is_uppercase() => {
            let mut out: String = a.to_lowercase().collect();
            out.push_str(t.get(a.len_utf8()..).unwrap_or(""));
            out
        }
        _ => t.to_string(),
    }
}

/// A schema as a short type word for the summary: `string`, `n`, `"a" | "b"`, `[string]`.
pub fn type_word(s: &Value, depth: usize) -> String {
    if depth > 4 {
        return "…".into();
    }
    if let Some(choices) = s.get("enum").and_then(Value::as_array) {
        return choices.iter().map(Value::to_string).collect::<Vec<_>>().join(" | ");
    }
    if let Some(any) = s.get("anyOf").and_then(Value::as_array) {
        return any.iter().map(|a| type_word(a, depth + 1)).collect::<Vec<_>>().join(" | ");
    }
    if let Some(c) = s.get("const") {
        return c.to_string();
    }
    match s.get("type").and_then(Value::as_str) {
        Some("string") if s.get("format").and_then(Value::as_str) == Some("path") => "path".into(),
        Some("string") => "string".into(),
        Some("integer") => "n".into(),
        Some("number") => "number".into(),
        Some("boolean") => "bool".into(),
        Some("array") => format!("[{}]", s.get("items").map_or("any".into(), |i| type_word(i, depth + 1))),
        Some("object") => match s.get("properties").and_then(Value::as_object) {
            Some(p) if !p.is_empty() => {
                let req: Vec<&str> = s
                    .get("required")
                    .and_then(Value::as_array)
                    .map_or(Vec::new(), |r| r.iter().filter_map(Value::as_str).collect());
                let fields: Vec<String> = p
                    .iter()
                    .map(|(k, v)| {
                        format!(
                            "\"{k}\"{}: {}",
                            if req.contains(&k.as_str()) { "" } else { "?" },
                            type_word(v, depth + 1)
                        )
                    })
                    .collect();
                format!("{{{}}}", fields.join(", "))
            }
            _ => "object".into(),
        },
        _ => "any".into(),
    }
}

/// Doc-comment lines as one sentence.
pub fn doc(lines: &[&str]) -> String {
    lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

/// A Rust field name as its JSON name, as serde's `rename_all = "camelCase"` writes it.
pub fn camel(rust: &str) -> String {
    let rust = rust.strip_prefix("r#").unwrap_or(rust);
    let mut out = String::new();
    let mut up = false;
    for c in rust.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// One field's description (used by [`params!`](crate::params!)).
pub fn field<T: Schema>(rust: &str, docs: &[&str], default: Option<Value>) -> Field {
    Field { name: camel(rust), required: !T::OPTIONAL, description: doc(docs), default, schema: T::schema() }
}

/// What is wrong with one field of `map`, or `None` (used by [`params!`](crate::params!)).
pub fn check<T: Schema + DeserializeOwned>(map: &Map<String, Value>, rust: &str) -> Option<String> {
    let name = camel(rust);
    match map.get(&name) {
        None if T::OPTIONAL => None,
        None => Some(format!("`{name}` ({}) is required", type_word(&T::schema(), 0))),
        Some(v) => serde_json::from_value::<T>(v.clone()).err().map(|e| format!("`{name}`: {e}")),
    }
}

/// The fields of `map` that `names` doesn't accept, as an error message.
pub fn unknown(map: &Map<String, Value>, rust_names: &[&str]) -> Option<String> {
    let names: Vec<String> = rust_names.iter().map(|n| camel(n)).collect();
    let bad = map.keys().find(|k| !names.iter().any(|n| n == *k))?;
    let bad: String = bad.chars().take(60).collect();
    Some(if names.is_empty() {
        format!("unknown parameter `{bad}`: this command takes none")
    } else {
        format!(
            "unknown parameter `{bad}`; accepted: {}",
            names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
        )
    })
}

/// The parameters of a command from what a caller sent: `null` is `{}`; anything but an
/// object, an unknown field or a field of the wrong type is an error that names it.
pub fn parse<P: Params>(v: &Value) -> Result<P, CmdError> {
    let empty = Value::Object(Map::new());
    let v = if v.is_null() { &empty } else { v };
    let Value::Object(map) = v else {
        return Err(CmdError::Params(format!("parameters are a JSON object, not {}", kind_of(v))));
    };
    serde_json::from_value::<P>(v.clone())
        .map_err(|e| CmdError::Params(P::diagnose(map).unwrap_or_else(|| e.to_string())))
}

/// `Ok(())` when `v` are valid parameters for `P` (examples, forms, recorded macros).
pub fn validate<P: Params>(v: &Value) -> Result<(), CmdError> {
    parse::<P>(v).map(drop)
}

/// Whether `v` is what a field's schema says, as deep as its own type.
fn fits(schema: &Value, v: &Value) -> bool {
    if let Some(choices) = schema.get("enum").and_then(Value::as_array) {
        return choices.contains(v);
    }
    match schema.get("type").and_then(Value::as_str) {
        Some("string") => v.is_string(),
        Some("integer") => v.is_i64() || v.is_u64(),
        Some("number") => v.is_number(),
        Some("boolean") => v.is_boolean(),
        Some("array") => v.is_array(),
        Some("object") => v.is_object(),
        _ => true,
    }
}

fn kind_of(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

/// Declares a command's parameters: a struct (fields public, deserialized in camelCase,
/// unknown fields refused) and its [`Params`] description, from one field list.
///
/// ```ignore
/// params! {
///     /// Remark shown after the fields.
///     pub struct Rename {
///         /// Its new path.
///         to: FilePath,
///         /// Change the links to it.
///         update_links: Option<bool>,
///         limit: Option<usize> = 200,   // a default, for the schema and the summary
///     }
/// }
/// ```
///
/// A default given with `= value` is documentation: the field stays an `Option` and the
/// command applies it (use a constant for both).
///
/// A comment here is not only for who reads the code: it goes into the schema, which agents read and
/// pay for. So a parameter whose name says it all has none, and `missing_docs` doesn't ask.
#[macro_export]
macro_rules! params {
    (
        $(#[doc = $doc:literal])*
        $vis:vis struct $name:ident {
            $(
                $(#[doc = $fdoc:literal])*
                $field:ident : $ty:ty $(= $default:expr)?
            ),* $(,)?
        }
    ) => {
        $(#[doc = $doc])*
        #[allow(missing_docs)]
        #[derive(Debug, Clone, ::serde::Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        $vis struct $name {
            $( $(#[doc = $fdoc])* pub $field: $ty, )*
        }
        impl $crate::params::Params for $name {
            fn shape() -> $crate::params::Shape {
                $crate::params::Shape {
                    description: $crate::params::doc(&[$($doc),*]),
                    fields: vec![$(
                        $crate::params::field::<$ty>(
                            stringify!($field),
                            &[$($fdoc),*],
                            $crate::params!(@default $($default)?),
                        )
                    ),*],
                }
            }
            #[allow(unused_variables)]
            fn diagnose(map: &::serde_json::Map<String, ::serde_json::Value>) -> Option<String> {
                if let Some(e) = $crate::params::unknown(map, &[$(stringify!($field)),*]) {
                    return Some(e);
                }
                $( if let Some(e) = $crate::params::check::<$ty>(map, stringify!($field)) {
                    return Some(e);
                } )*
                None
            }
        }
        impl $crate::params::Schema for $name {
            fn schema() -> ::serde_json::Value {
                <$name as $crate::params::Params>::shape().schema()
            }
        }
    };
    (@default) => { None };
    (@default $d:expr) => { Some(::serde_json::json!($d)) };
}

/// Declares a parameter that is one of a few strings: a unit enum (deserialized from those
/// strings, and serialized to them) and its schema (`{"type": "string", "enum": […]}`); each
/// variant's doc comment joins the description. A setting is one too, so that its command takes
/// the setting's own type: `enum FileSort default NameAsc { … }` also gives it a [`Default`].
#[macro_export]
macro_rules! choice {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident $(default $default:ident)? {
            $( $(#[doc = $vdoc:literal])* $variant:ident = $s:literal ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[allow(missing_docs)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, ::serde::Deserialize, ::serde::Serialize)]
        $vis enum $name {
            $( $(#[doc = $vdoc])* #[serde(rename = $s)] $variant, )*
        }
        impl $name {
            /// Every choice, in order.
            #[allow(dead_code)]
            pub const ALL: &[$name] = &[$( Self::$variant ),*];

            /// Its JSON string.
            #[allow(dead_code)]
            pub const fn as_str(self) -> &'static str {
                match self { $( Self::$variant => $s, )* }
            }

            /// The choice named `s` (its JSON string).
            #[allow(dead_code)]
            pub fn parse(s: &str) -> Option<$name> {
                Self::ALL.iter().copied().find(|c| c.as_str() == s)
            }
        }
        $(
            impl Default for $name {
                fn default() -> Self {
                    Self::$default
                }
            }
        )?
        impl $crate::params::Schema for $name {
            fn schema() -> ::serde_json::Value {
                let notes: Vec<String> = [$( ($s, $crate::params::doc(&[$($vdoc),*])) ),*]
                    .into_iter()
                    .filter(|(_, d)| !d.is_empty())
                    .map(|(s, d)| format!("\"{s}\": {d}"))
                    .collect();
                let mut out = ::serde_json::json!({"type": "string", "enum": [$($s),*]});
                if !notes.is_empty() && let ::serde_json::Value::Object(m) = &mut out {
                    m.insert("x-choices".into(), ::serde_json::Value::String(notes.join("; ")));
                }
                out
            }
        }
    };
}

/// A command that takes no parameters (`{}`; any field is refused).
#[derive(Debug, Clone, Copy, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoParams {}

impl Params for NoParams {
    fn shape() -> Shape {
        Shape::default()
    }
    fn diagnose(map: &Map<String, Value>) -> Option<String> {
        unknown(map, &[])
    }
}

// A switch: on, off, or the other way (most view and format commands). No doc comment: it
// would be every such command's remark.
crate::params! {
    pub struct Toggle {
        /// Default: toggle.
        value: Option<bool>,
    }
}

/// A file or folder path (a string; `format: "path"` in the schema, so a form can offer to
/// browse). Relative paths are in the vault.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(transparent)]
pub struct FilePath(pub String);

impl FilePath {
    /// The path as it was given.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for FilePath {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl From<FilePath> for String {
    fn from(p: FilePath) -> String {
        p.0
    }
}

impl std::fmt::Display for FilePath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Schema for FilePath {
    fn schema() -> Value {
        json!({"type": "string", "format": "path"})
    }
}

impl Schema for String {
    fn schema() -> Value {
        json!({"type": "string"})
    }
}

impl Schema for bool {
    fn schema() -> Value {
        json!({"type": "boolean"})
    }
}

macro_rules! unsigned {
    ($($t:ty),*) => { $(impl Schema for $t {
        fn schema() -> Value {
            json!({"type": "integer", "minimum": 0, "maximum": <$t>::MAX})
        }
    })* };
}
unsigned!(u8, u16, u32, u64, usize);

macro_rules! signed {
    ($($t:ty),*) => { $(impl Schema for $t {
        fn schema() -> Value {
            json!({"type": "integer", "minimum": <$t>::MIN, "maximum": <$t>::MAX})
        }
    })* };
}
signed!(i32, i64);

impl Schema for f64 {
    fn schema() -> Value {
        json!({"type": "number"})
    }
}

impl Schema for f32 {
    fn schema() -> Value {
        json!({"type": "number"})
    }
}

impl<T: Schema> Schema for Option<T> {
    fn schema() -> Value {
        T::schema()
    }
    const OPTIONAL: bool = true;
}

impl<T: Schema> Schema for Vec<T> {
    fn schema() -> Value {
        json!({"type": "array", "items": T::schema()})
    }
}

/// Any JSON value (a command's own parameters inside a macro step…).
impl Schema for Value {
    fn schema() -> Value {
        json!({})
    }
}

/// Any JSON object.
impl Schema for Map<String, Value> {
    fn schema() -> Value {
        json!({"type": "object"})
    }
}

impl Schema for pyrite_model::Pos {
    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {"block": {"type": "integer", "minimum": 0}, "off": {"type": "integer", "minimum": 0}},
            "required": ["block", "off"],
            "description": "a block index and a byte offset in it",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::choice! {
        enum Keep {
            /// write mine over it
            Mine = "mine",
            Disk = "disk",
        }
    }

    crate::params! {
        /// A remark.
        struct Sample {
            /// Where to.
            to: FilePath,
            update_links: Option<bool>,
            limit: Option<usize> = 200,
            keep: Option<Keep>,
        }
    }

    #[test]
    fn a_struct_is_its_schema_and_its_summary() {
        let shape = Sample::shape();
        assert_eq!(shape.names(), ["to", "updateLinks", "limit", "keep"]);
        let s = shape.schema();
        assert_eq!(s["required"], json!(["to"]));
        assert_eq!(s["additionalProperties"], json!(false));
        assert_eq!(s["properties"]["to"]["format"], "path");
        assert_eq!(s["properties"]["limit"]["default"], 200);
        assert_eq!(s["properties"]["keep"]["enum"], json!(["mine", "disk"]));
        assert_eq!(
            shape.summary(""),
            r#"{"to": path (where to), "updateLinks"?: bool, "limit"?: n (default 200), "keep"?: "mine" | "disk"} (A remark.)"#
        );
    }

    #[test]
    fn errors_name_the_field() {
        let a: Sample = parse(&json!({"to": "a.md", "keep": "disk", "limit": 3})).unwrap();
        assert_eq!((&*a.to, a.keep, a.update_links, a.limit), ("a.md", Some(Keep::Disk), None, Some(3)));
        let e = |v: Value| parse::<Sample>(&v).err().unwrap().to_string();
        assert!(e(json!({})).contains("`to` (path) is required"), "{}", e(json!({})));
        let u = e(json!({"to": "a", "tooo": 1}));
        assert!(u.contains("`tooo`") && u.contains("`updateLinks`"), "{u}");
        assert!(e(json!({"to": 3})).contains("`to`"));
        assert!(e(json!({"to": "a", "limit": -1})).contains("`limit`"));
        assert!(e(json!({"to": "a", "keep": "both"})).contains("`keep`"));
        assert!(e(json!([1])).contains("JSON object"));
        assert!(parse::<NoParams>(&Value::Null).is_ok());
        assert!(parse::<NoParams>(&json!({"x": 1})).unwrap_err().to_string().contains("takes none"));
    }
}
