//! What a base's expressions know of the vault: each file with its facts (`file.name`,
//! `file.size`, `file.mtime`…), a note's properties and tags, the links between files.
//! Gathered from the index (`LinkGraph`, which keeps every note's properties) and one look at
//! the vault's folders; a view keeps it until the vault changes.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use pyrite_model::{PropValue, VaultPath};

use super::value::{self, Value, list, parse_date, text};
use crate::properties::PropType;

/// Most files a base looks at.
pub const MAX_FILES: usize = 200_000;

/// One file of the vault.
#[derive(Clone, Debug, Default)]
pub struct FileRow {
    /// Its path in the vault. Shared: the same text is a key of every index here.
    pub path: Arc<str>,
    /// With its extension.
    pub name: String,
    /// Without its extension.
    pub basename: String,
    /// The path of its folder, empty at the root.
    pub folder: String,
    /// Its extension, without the dot.
    pub ext: String,
    /// In bytes.
    pub size: u64,
    /// Wall-clock milliseconds.
    pub mtime: Option<i64>,
    /// When it was made, the same way.
    pub ctime: Option<i64>,
    /// Its properties, for a note.
    pub props: BTreeMap<String, PropValue>,
    /// Without `#`.
    pub tags: Vec<String>,
    /// Link targets as written.
    pub links: Vec<String>,
    /// Embed targets as written.
    pub embeds: Vec<String>,
}

impl FileRow {
    /// A file known by its path alone.
    pub fn new(path: &str) -> FileRow {
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        let (basename, ext) = match name.rfind('.') {
            Some(i) if i > 0 => {
                (name.get(..i).unwrap_or(&name).to_string(), name.get(i + 1..).unwrap_or("").to_string())
            }
            _ => (name.clone(), String::new()),
        };
        let folder = path.rfind('/').and_then(|i| path.get(..i)).unwrap_or("").to_string();
        FileRow { path: path.into(), name, basename, folder, ext, ..FileRow::default() }
    }

    /// Whether it is a note.
    pub fn is_note(&self) -> bool {
        self.ext.eq_ignore_ascii_case("md")
    }
}

/// The vault's files, and how a link finds one.
#[derive(Clone, Debug, Default)]
pub struct Files {
    /// Every file.
    pub rows: Vec<FileRow>,
    by_path: HashMap<Arc<str>, usize>,
    /// A path without `.md`, lower-cased → the file.
    by_key: HashMap<String, usize>,
    /// A name (a note's without `.md`), lower-cased → its files, shortest path first.
    by_name: HashMap<String, Vec<usize>>,
    /// A file → the notes that link to it.
    backlinks: HashMap<Arc<str>, Vec<Arc<str>>>,
    /// Each property name's type in the vault.
    pub types: BTreeMap<String, PropType>,
}

impl Files {
    /// The files, with their indexes made: by path, by name, and who links to whom.
    pub fn new(rows: Vec<FileRow>, types: BTreeMap<String, PropType>) -> Files {
        let mut f = Files { rows, types, ..Files::default() };
        for (i, r) in f.rows.iter().enumerate() {
            f.by_path.insert(Arc::clone(&r.path), i);
            let key = r.path.strip_suffix(".md").unwrap_or(&r.path).to_lowercase();
            f.by_key.insert(key, i);
            let name = if r.is_note() { r.basename.to_lowercase() } else { r.name.to_lowercase() };
            f.by_name.entry(name).or_default().push(i);
        }
        let rows = &f.rows;
        for list in f.by_name.values_mut() {
            list.sort_by_key(|&i| rows.get(i).map_or(usize::MAX, |r| r.path.len()));
        }
        let mut back: HashMap<Arc<str>, Vec<Arc<str>>> = HashMap::new();
        for r in &f.rows {
            for l in &r.links {
                if let Some(target) = f.resolve(l, &r.path)
                    && *target != *r.path
                {
                    let list = back.entry(target).or_default();
                    if !list.contains(&r.path) {
                        list.push(Arc::clone(&r.path));
                    }
                }
            }
        }
        f.backlinks = back;
        f
    }

    /// The file at this path.
    pub fn row(&self, path: &str) -> Option<&FileRow> {
        self.by_path.get(path).and_then(|&i| self.rows.get(i))
    }

    /// The file a link target names, seen from the file `from`: an exact path, a path from
    /// `from`'s folder (`./`, `../`), else the shortest path with that name. Case aside.
    pub fn resolve(&self, target: &str, from: &str) -> Option<Arc<str>> {
        let t = target.split(['#', '|']).next().unwrap_or(target).trim();
        let t = t.strip_prefix("[[").and_then(|x| x.strip_suffix("]]")).unwrap_or(t);
        if t.is_empty() {
            return None;
        }
        if let Some(r) = self.row(t) {
            return Some(Arc::clone(&r.path));
        }
        let t = if t.starts_with("./") || t.starts_with("../") {
            let folder = from.rfind('/').and_then(|i| from.get(..i)).unwrap_or("");
            crate::graph::normalize(&format!("{folder}/{t}"))
        } else {
            t.trim_start_matches('/').to_string()
        };
        let lower = t.to_lowercase();
        let key = lower.strip_suffix(".md").unwrap_or(&lower);
        let found = self.by_key.get(key).copied().or_else(|| {
            let name = key.rsplit('/').next().unwrap_or(key);
            self.by_name.get(name).and_then(|l| l.first().copied())
        });
        found.and_then(|i| self.rows.get(i)).map(|r| Arc::clone(&r.path))
    }

    /// The files that link to `path`.
    pub fn backlinks(&self, path: &str) -> &[Arc<str>] {
        self.backlinks.get(path).map(Vec::as_slice).unwrap_or_default()
    }

    /// A note's property as a value: of its name's type when one was chosen, else as it looks.
    pub fn prop(&self, path: &str, name: &str) -> Value {
        let Some(row) = self.row(path) else { return Value::Null };
        let raw = row.props.get(name).or_else(|| {
            // Names ignore case, as in Obsidian.
            row.props.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v)
        });
        match raw {
            Some(v) => self.convert(name, v),
            None => Value::Null,
        }
    }

    /// Every property of a note, as values.
    pub fn props(&self, path: &str) -> Vec<(String, Value)> {
        let Some(row) = self.row(path) else { return Vec::new() };
        row.props.iter().map(|(k, v)| (k.clone(), self.convert(k, v))).collect()
    }

    fn convert(&self, name: &str, v: &PropValue) -> Value {
        let kind = self.types.get(&name.to_lowercase()).copied().or_else(|| crate::properties::fixed_type(name));
        match v {
            PropValue::List(items) => list(items.iter().map(|t| scalar(t, kind)).collect()),
            PropValue::Text(t) if kind.is_some_and(PropType::is_list) => {
                list(PropValue::Text(t.clone()).items().iter().map(|i| scalar(i, kind)).collect())
            }
            PropValue::Text(t) if t.is_empty() => Value::Null,
            PropValue::Text(t) => scalar(t, kind),
            PropValue::Other { raw } => match pyrite_formats::yaml::parse(raw) {
                Ok(y) => y.as_map().first().map_or(Value::Null, |(_, v)| from_yaml(v, 0)),
                Err(_) => text(raw.as_str()),
            },
        }
    }
}

/// A frontmatter scalar as a value, of `kind` when known, else as it looks: a boolean, a
/// number, a date, a `[[link]]`, a text.
pub fn scalar(t: &str, kind: Option<PropType>) -> Value {
    let t = t.trim();
    match kind {
        Some(PropType::Number) => return t.parse().map_or_else(|_| text(t), Value::Number),
        Some(PropType::Checkbox) => return Value::Bool(t.eq_ignore_ascii_case("true")),
        Some(PropType::Date | PropType::Datetime) => {
            return parse_date(t).map_or_else(|| text(t), |(ms, time)| Value::Date { ms, time });
        }
        Some(PropType::Tags) => return text(t.strip_prefix('#').unwrap_or(t)),
        _ => {}
    }
    if let Some(link) = link_value(t) {
        return link;
    }
    if kind.is_some() {
        return text(t);
    }
    match t {
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        _ => {}
    }
    if let Ok(n) = t.parse::<f64>()
        && n.is_finite()
        && t.chars().next().is_some_and(|c| c.is_ascii_digit() || c == '-' || c == '.')
    {
        return Value::Number(n);
    }
    if let Some((ms, time)) = parse_date(t) {
        return Value::Date { ms, time };
    }
    text(t)
}

/// `[[target|display]]` as a link.
pub fn link_value(t: &str) -> Option<Value> {
    let inner = t.strip_prefix("[[")?.strip_suffix("]]")?;
    if inner.contains("[[") || inner.contains("]]") {
        return None;
    }
    let (target, display) = match inner.split_once('|') {
        // In a table the alias bar is escaped: `[[Note\|alias]]`.
        Some((a, b)) => (a.trim_end().strip_suffix('\\').unwrap_or(a), Some(Arc::from(b))),
        None => (inner, None),
    };
    Some(Value::Link { target: target.trim().into(), display })
}

/// A YAML value as a formula's; past 32 levels deep, nothing.
pub fn from_yaml(y: &pyrite_formats::yaml::Yaml, depth: usize) -> Value {
    use pyrite_formats::yaml::Yaml;
    if depth > 32 {
        return Value::Null;
    }
    match y {
        Yaml::Null => Value::Null,
        Yaml::Bool(b) => Value::Bool(*b),
        Yaml::Number(n) => Value::Number(*n),
        Yaml::Str(s) => scalar(s, Some(PropType::Text)),
        Yaml::List(l) => list(l.iter().map(|v| from_yaml(v, depth + 1)).collect()),
        Yaml::Map(m) => Value::Object(Arc::new(m.iter().map(|(k, v)| (k.clone(), from_yaml(v, depth + 1))).collect())),
    }
}

/// The vault's files from the index and a scan of its folders: what [`Files`] holds.
pub fn gather(s: &crate::Session) -> Files {
    let Some(root) = s.vault_root.clone() else { return Files::default() };
    let scanned = crate::io::scan_vault_stamped(&s.access, &root).ok();
    let (tree, stamps) = scanned.unzip();
    let stamps = stamps.unwrap_or_default();
    let paths: Vec<VaultPath> = tree.iter().flat_map(|t| t.notes().cloned()).take(MAX_FILES).collect();
    let mut rows = Vec::with_capacity(paths.len());
    for p in paths {
        let mut row = FileRow::new(p.as_str());
        if let Some(st) = stamps.get(&p) {
            row.size = st.len;
            row.mtime = st.modified.map(value::system_ms);
        }
        let file = root.join(p.as_str());
        row.ctime = crate::io::file_birth(&s.access, &file).map(|secs| {
            let local = crate::clock::local(secs);
            value::from_civil(
                local.year,
                local.month,
                local.day,
                i64::from(local.hour),
                i64::from(local.minute),
                i64::from(local.second),
                0,
            )
        });
        if row.ctime.is_none() {
            row.ctime = row.mtime;
        }
        if p.is_markdown() {
            row.props = s.graph.values_of(&p).cloned().unwrap_or_default();
            row.tags = s.graph.tags_of(&p);
            row.links = s.graph.outgoing_links(&p).iter().map(|l| l.target.clone()).collect();
            row.embeds = s.graph.embeds_of(&p).to_vec();
        }
        rows.push(row);
    }
    // The open note's unsaved edits count.
    if let (Some(path), true) = (s.tab.path.as_ref(), s.tab.dirty)
        && let Some(rel) = crate::io::vault_relative(&root, path)
        && let Some(row) = rows.iter_mut().find(|r| *r.path == *rel)
    {
        row.props = s.tab.doc.frontmatter.clone();
    }
    Files::new(rows, s.property_types.clone())
}
