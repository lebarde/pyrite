//! A `.base` file: YAML holding a filter on the vault's files, formulas, properties' display
//! names, custom summaries, and views (a table, cards, a list, a board, a map). Its shape follows
//! Obsidian's published syntax; the keys it doesn't document (`sort`, `columnSize`, the cards'
//! `image`, `cardSize`, `imageFit`, `imageAspectRatio`, `rowHeight`; the map's `coordinates`,
//! `center`, `defaultZoom`) are those its files hold, from memory for the map's.
//! What Pyrite doesn't know is kept and written back as it was.

use pyrite_formats::yaml::{self, Yaml};

/// The largest `.base` file read.
pub const MAX_BYTES: usize = 1 << 20;
/// Most views in a base.
pub const MAX_VIEWS: usize = 100;

/// A condition on files: an expression, or several joined.
#[derive(Clone, Debug, PartialEq)]
pub enum Filter {
    /// An expression that must hold (`status != "done"`).
    Expr(String),
    /// All must hold.
    And(Vec<Filter>),
    /// One is enough.
    Or(Vec<Filter>),
    /// None may hold.
    Not(Vec<Filter>),
}

impl Filter {
    fn read(y: &Yaml, depth: usize) -> Result<Filter, String> {
        if depth > 32 {
            return Err("filters nested too deeply".into());
        }
        if let Some(t) = y.as_text() {
            return Ok(Filter::Expr(t));
        }
        let m = y.as_map();
        let [(key, items)] = m else { return Err("a filter is an expression, or one of `and`, `or`, `not`".into()) };
        let list: Result<Vec<Filter>, String> = match items {
            Yaml::List(l) => l.iter().map(|i| Filter::read(i, depth + 1)).collect(),
            Yaml::Null => Ok(Vec::new()),
            other => Ok(vec![Filter::read(other, depth + 1)?]),
        };
        match key.as_str() {
            "and" => Ok(Filter::And(list?)),
            "or" => Ok(Filter::Or(list?)),
            "not" => Ok(Filter::Not(list?)),
            other => Err(format!("`{other}` isn't a filter's key (`and`, `or`, `not`)")),
        }
    }

    /// As the file writes it.
    pub fn to_yaml(&self) -> Yaml {
        let group =
            |k: &str, l: &[Filter]| Yaml::Map(vec![(k.into(), Yaml::List(l.iter().map(Filter::to_yaml).collect()))]);
        match self {
            Filter::Expr(e) => Yaml::Str(e.clone()),
            Filter::And(l) => group("and", l),
            Filter::Or(l) => group("or", l),
            Filter::Not(l) => group("not", l),
        }
    }

    /// From JSON: a text, or `{"and" | "or" | "not": [...]}` (a command's parameter).
    pub fn from_json(v: &serde_json::Value, depth: usize) -> Result<Filter, String> {
        if depth > 32 {
            return Err("filters nested too deeply".into());
        }
        match v {
            serde_json::Value::String(s) => Ok(Filter::Expr(s.clone())),
            serde_json::Value::Object(m) if m.len() == 1 => {
                let Some((k, items)) = m.iter().next() else { return Err("an empty filter".into()) };
                let list = items.as_array().ok_or("a filter group holds a list")?;
                let list: Result<Vec<Filter>, String> = list.iter().map(|i| Filter::from_json(i, depth + 1)).collect();
                match k.as_str() {
                    "and" => Ok(Filter::And(list?)),
                    "or" => Ok(Filter::Or(list?)),
                    "not" => Ok(Filter::Not(list?)),
                    other => Err(format!("`{other}` isn't a filter's key (`and`, `or`, `not`)")),
                }
            }
            _ => Err("a filter is a text, or {\"and\" | \"or\" | \"not\": [...]}".into()),
        }
    }

    /// As a command answers it.
    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            Filter::Expr(e) => json!(e),
            Filter::And(l) => json!({"and": l.iter().map(Filter::to_json).collect::<Vec<_>>()}),
            Filter::Or(l) => json!({"or": l.iter().map(Filter::to_json).collect::<Vec<_>>()}),
            Filter::Not(l) => json!({"not": l.iter().map(Filter::to_json).collect::<Vec<_>>()}),
        }
    }

    /// Every expression in it.
    pub fn exprs(&self) -> Vec<&str> {
        match self {
            Filter::Expr(e) => vec![e.as_str()],
            Filter::And(l) | Filter::Or(l) | Filter::Not(l) => l.iter().flat_map(Filter::exprs).collect(),
        }
    }
}

/// An order on a property.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortBy {
    /// The property's key.
    pub property: String,
    /// From the greatest to the least.
    pub desc: bool,
}

impl SortBy {
    fn read(y: &Yaml) -> Option<SortBy> {
        let property = y.get("property")?.as_text()?;
        let desc = y.get("direction").and_then(Yaml::as_text).is_some_and(|d| d.eq_ignore_ascii_case("desc"));
        Some(SortBy { property, desc })
    }

    fn to_yaml(&self) -> Yaml {
        Yaml::Map(vec![
            ("property".into(), Yaml::Str(self.property.clone())),
            ("direction".into(), Yaml::Str(if self.desc { "DESC" } else { "ASC" }.into())),
        ])
    }
}

/// A view's layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// A row per file, a column per property.
    Table,
    /// A card per file, with its picture.
    Cards,
    /// A line per file.
    List,
    /// A column per value of the grouping property, cards in it.
    Kanban,
    /// The notes with coordinates, on a map of the world.
    Map,
}

impl Layout {
    /// Every layout.
    pub const ALL: [Layout; 5] = [Layout::Table, Layout::Cards, Layout::List, Layout::Kanban, Layout::Map];

    /// Its name in the file ([`View::kind`]).
    pub fn name(self) -> &'static str {
        match self {
            Layout::Table => "table",
            Layout::Cards => "cards",
            Layout::List => "list",
            Layout::Kanban => "kanban",
            Layout::Map => "map",
        }
    }

    /// The layout [`Self::name`] names.
    pub fn from_name(n: &str) -> Option<Layout> {
        Layout::ALL.into_iter().find(|l| l.name() == n)
    }

    /// The name a person reads (translated where shown).
    pub fn label(self) -> &'static str {
        match self {
            Layout::Table => "Table",
            Layout::Cards => "Cards",
            Layout::List => "List",
            Layout::Kanban => "Board",
            Layout::Map => "Map",
        }
    }
}

/// A place written in YAML: `[latitude, longitude]` or `"latitude, longitude"`.
fn place_of_yaml(y: &Yaml) -> Option<(f64, f64)> {
    match y {
        Yaml::List(l) => {
            let n = |i: usize| l.get(i).and_then(|v| v.as_f64().or_else(|| v.as_text()?.trim().parse().ok()));
            super::value::checked_place(n(0)?, n(1)?)
        }
        _ => super::value::place_of_text(&y.as_text()?),
    }
}

/// One view of a base.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// `table`, `cards`, `list`, `kanban`, or another program's type (shown as a table).
    pub kind: String,
    /// Its name, which the person gave.
    pub name: String,
    /// The most files it shows.
    pub limit: Option<usize>,
    /// The files it keeps, among those the base keeps.
    pub filters: Option<Filter>,
    /// The properties shown, in order.
    pub order: Vec<String>,
    /// How the files are sorted: by the first, then the second among equals…
    pub sort: Vec<SortBy>,
    /// The property that makes the groups.
    pub group_by: Option<SortBy>,
    /// The groups shown, in this order; `None`: all.
    pub group_order: Option<Vec<String>>,
    /// Property → summary name.
    pub summaries: Vec<(String, String)>,
    /// Property → column width.
    pub column_size: Vec<(String, f64)>,
    /// The cards' picture property.
    pub image: Option<String>,
    /// A card's width.
    pub card_size: Option<f64>,
    /// `cover` or `contain`.
    pub image_fit: Option<String>,
    /// A card picture's height for a width of 1.
    pub image_aspect_ratio: Option<f64>,
    /// `short`, `medium`, `tall`, `extra-tall`.
    pub row_height: Option<String>,
    /// The map's property holding each note's place (`[latitude, longitude]` or
    /// `"latitude, longitude"`).
    pub coordinates: Option<String>,
    /// Where the map opens: latitude and longitude; `None`: around its notes.
    pub center: Option<(f64, f64)>,
    /// How near the map opens (0: the whole world).
    pub default_zoom: Option<f64>,
    /// Keys Pyrite doesn't read, kept.
    pub extra: Vec<(String, Yaml)>,
}

impl View {
    /// A view that shows everything.
    pub fn new(layout: Layout, name: &str) -> View {
        View {
            kind: layout.name().into(),
            name: name.into(),
            limit: None,
            filters: None,
            order: vec!["file.name".into()],
            sort: Vec::new(),
            group_by: None,
            group_order: None,
            summaries: Vec::new(),
            column_size: Vec::new(),
            image: None,
            card_size: None,
            image_fit: None,
            image_aspect_ratio: None,
            row_height: None,
            coordinates: None,
            center: None,
            default_zoom: None,
            extra: Vec::new(),
        }
    }

    /// Its layout; another program's type shows as a table.
    pub fn layout(&self) -> Layout {
        Layout::from_name(&self.kind).unwrap_or(Layout::Table)
    }

    fn read(y: &Yaml, i: usize) -> Result<View, String> {
        let mut v = View::new(Layout::Table, "");
        v.order.clear();
        for (k, val) in y.as_map() {
            match k.as_str() {
                "type" => v.kind = val.as_text().unwrap_or_else(|| "table".into()),
                "name" => v.name = val.as_text().unwrap_or_default(),
                "limit" => v.limit = val.as_f64().filter(|n| *n >= 1.0).map(|n| n.min(1e9) as usize),
                "filters" => v.filters = if matches!(val, Yaml::Null) { None } else { Some(Filter::read(val, 0)?) },
                "order" => v.order = val.as_list().iter().filter_map(Yaml::as_text).collect(),
                "sort" => v.sort = val.as_list().iter().filter_map(SortBy::read).collect(),
                "groupBy" => v.group_by = SortBy::read(val),
                "groupOrder" => {
                    v.group_order = Some(val.as_list().iter().map(|g| g.as_text().unwrap_or_default()).collect());
                }
                "summaries" => {
                    v.summaries = val.as_map().iter().filter_map(|(k, s)| Some((k.clone(), s.as_text()?))).collect()
                }
                "columnSize" => {
                    v.column_size = val.as_map().iter().filter_map(|(k, s)| Some((k.clone(), s.as_f64()?))).collect()
                }
                "image" => v.image = val.as_text(),
                "cardSize" => v.card_size = val.as_f64(),
                "imageFit" => v.image_fit = val.as_text(),
                "imageAspectRatio" => v.image_aspect_ratio = val.as_f64(),
                "rowHeight" => v.row_height = val.as_text(),
                "coordinates" => v.coordinates = val.as_text(),
                "center" => v.center = place_of_yaml(val),
                "defaultZoom" => v.default_zoom = val.as_f64().filter(|z| z.is_finite()),
                _ => v.extra.push((k.clone(), val.clone())),
            }
        }
        if v.name.is_empty() {
            v.name = format!("View {}", i + 1);
        }
        Ok(v)
    }

    fn to_yaml(&self) -> Yaml {
        let mut m: Vec<(String, Yaml)> =
            vec![("type".into(), Yaml::Str(self.kind.clone())), ("name".into(), Yaml::Str(self.name.clone()))];
        if let Some(l) = self.limit {
            m.push(("limit".into(), Yaml::Number(l as f64)));
        }
        if let Some(f) = &self.filters {
            m.push(("filters".into(), f.to_yaml()));
        }
        if let Some(g) = &self.group_by {
            m.push(("groupBy".into(), g.to_yaml()));
        }
        if let Some(o) = &self.group_order {
            m.push((
                "groupOrder".into(),
                Yaml::List(o.iter().map(|g| if g.is_empty() { Yaml::Null } else { Yaml::Str(g.clone()) }).collect()),
            ));
        }
        if !self.order.is_empty() {
            m.push(("order".into(), Yaml::List(self.order.iter().map(|o| Yaml::Str(o.clone())).collect())));
        }
        if !self.sort.is_empty() {
            m.push(("sort".into(), Yaml::List(self.sort.iter().map(SortBy::to_yaml).collect())));
        }
        if !self.summaries.is_empty() {
            m.push((
                "summaries".into(),
                Yaml::Map(self.summaries.iter().map(|(k, s)| (k.clone(), Yaml::Str(s.clone()))).collect()),
            ));
        }
        if !self.column_size.is_empty() {
            m.push((
                "columnSize".into(),
                Yaml::Map(self.column_size.iter().map(|(k, s)| (k.clone(), Yaml::Number(s.round()))).collect()),
            ));
        }
        if let Some(i) = &self.image {
            m.push(("image".into(), Yaml::Str(i.clone())));
        }
        if let Some(c) = self.card_size {
            m.push(("cardSize".into(), Yaml::Number(c.round())));
        }
        if let Some(f) = &self.image_fit {
            m.push(("imageFit".into(), Yaml::Str(f.clone())));
        }
        if let Some(r) = self.image_aspect_ratio {
            m.push(("imageAspectRatio".into(), Yaml::Number(r)));
        }
        if let Some(c) = &self.coordinates {
            m.push(("coordinates".into(), Yaml::Str(c.clone())));
        }
        if let Some((lat, lng)) = self.center {
            m.push(("center".into(), Yaml::List(vec![Yaml::Number(lat), Yaml::Number(lng)])));
        }
        if let Some(z) = self.default_zoom {
            m.push(("defaultZoom".into(), Yaml::Number(z)));
        }
        if let Some(r) = &self.row_height {
            m.push(("rowHeight".into(), Yaml::Str(r.clone())));
        }
        m.extend(self.extra.iter().cloned());
        Yaml::Map(m)
    }

    /// A property's column width, if set.
    pub fn width(&self, key: &str) -> Option<f64> {
        self.column_size.iter().find(|(k, _)| k == key).map(|(_, w)| *w)
    }

    /// The summary chosen under the column `key`.
    pub fn summary(&self, key: &str) -> Option<&str> {
        self.summaries.iter().find(|(k, _)| k == key).map(|(_, s)| s.as_str())
    }
}

/// `new`'s entries, each written as `read` had it when it equals `was` (the read entry as
/// Pyrite writes it): unchanged. A changed entry is `deeper`'s, if it answers, else `new`'s.
/// Entries `read` had that Pyrite didn't read (`was` lacks them) are kept.
fn merged(
    new: &[(String, Yaml)],
    was: &[(String, Yaml)],
    read: &[(String, Yaml)],
    deeper: impl Fn(&str, &Yaml, &Yaml, &Yaml) -> Option<Yaml>,
) -> Vec<(String, Yaml)> {
    let get = |m: &[(String, Yaml)], k: &str| m.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
    let mut out: Vec<(String, Yaml)> = new
        .iter()
        .map(|(k, n)| {
            let v = match (get(was, k), get(read, k)) {
                (Some(w), Some(r)) if w == *n => r,
                (Some(w), Some(r)) => deeper(k, n, &w, &r).unwrap_or_else(|| n.clone()),
                _ => n.clone(),
            };
            (k.clone(), v)
        })
        .collect();
    for (k, r) in read {
        if get(was, k).is_none() && get(new, k).is_none() {
            out.push((k.clone(), r.clone()));
        }
    }
    out
}

/// The views: each that didn't change as read (found among those read, wherever it moved),
/// each that changed with its settings that didn't as read; the views past [`MAX_VIEWS`],
/// which Pyrite doesn't read, kept.
fn merged_views(new: &[Yaml], was: &[Yaml], read: &[Yaml]) -> Vec<Yaml> {
    let mut out: Vec<Yaml> = new
        .iter()
        .enumerate()
        .map(|(i, n)| {
            if let Some(j) = was.iter().position(|w| w == n) {
                return read.get(j).cloned().unwrap_or_else(|| n.clone());
            }
            // The same view changed: by its name, else by its place when no view came or went.
            let name = |v: &Yaml| v.get("name").and_then(Yaml::as_text);
            let same = was.iter().position(|w| name(w) == name(n)).or((was.len() == new.len()).then_some(i));
            match same.and_then(|j| Some((was.get(j)?, read.get(j)?))) {
                Some((w, r)) => Yaml::Map(merged(n.as_map(), w.as_map(), r.as_map(), |_, _, _, _| None)),
                None => n.clone(),
            }
        })
        .collect();
    out.extend(read.iter().skip(MAX_VIEWS).cloned());
    out
}

/// A whole `.base` file.
#[derive(Clone, Debug, PartialEq)]
pub struct Base {
    /// The files every view keeps.
    pub filters: Option<Filter>,
    /// Name → formula. In the file's order, as all the lists here: someone's file is written back as
    /// they laid it out.
    pub formulas: Vec<(String, String)>,
    /// Property → display name.
    pub display_names: Vec<(String, String)>,
    /// Other settings of a property, kept.
    pub property_extra: Vec<(String, Vec<(String, Yaml)>)>,
    /// Custom summaries: name → formula over `values`.
    pub summaries: Vec<(String, String)>,
    /// Its views; the first is shown when it opens.
    pub views: Vec<View>,
    /// Keys Pyrite doesn't read, kept.
    pub extra: Vec<(String, Yaml)>,
    /// The file as read, which writing it back keeps where nothing changed.
    pub source: Source,
}

/// A base file's YAML as read: what [`Base::to_text`] writes for every part the base doesn't
/// change, so that what Pyrite doesn't read, or reads only in part (a view's setting it can't
/// make sense of, a formula that isn't a text, views past [`MAX_VIEWS`]), is kept. Not part of
/// what the base says: two bases differing only by it are equal.
#[derive(Clone, Debug, Default)]
pub struct Source(Option<Vec<(String, Yaml)>>);

impl PartialEq for Source {
    fn eq(&self, _: &Source) -> bool {
        true
    }
}

impl Default for Base {
    /// A new base: one table of the vault's files.
    fn default() -> Base {
        Base {
            filters: None,
            formulas: Vec::new(),
            display_names: Vec::new(),
            property_extra: Vec::new(),
            summaries: Vec::new(),
            views: vec![View::new(Layout::Table, "Table")],
            extra: Vec::new(),
            source: Source::default(),
        }
    }
}

impl Base {
    /// Read a `.base` file's text (an empty file is a base of one table).
    pub fn parse(text: &str) -> Result<Base, String> {
        if text.len() > MAX_BYTES {
            return Err(format!("a base is at most {MAX_BYTES} bytes"));
        }
        let y = yaml::parse(text).map_err(|e| e.to_string())?;
        let mut b = Base { views: Vec::new(), ..Base::default() };
        if matches!(y, Yaml::Null) {
            return Ok(Base::default());
        }
        let Yaml::Map(m) = y else { return Err("a base is a YAML map (`filters:`, `views:`…)".into()) };
        b.source = Source(Some(m.clone()));
        for (k, v) in m {
            match k.as_str() {
                "filters" => b.filters = if matches!(v, Yaml::Null) { None } else { Some(Filter::read(&v, 0)?) },
                "formulas" => {
                    b.formulas = v.as_map().iter().map(|(k, f)| (k.clone(), f.as_text().unwrap_or_default())).collect()
                }
                "properties" => {
                    for (key, conf) in v.as_map() {
                        let mut rest = Vec::new();
                        for (ck, cv) in conf.as_map() {
                            if ck == "displayName" {
                                if let Some(name) = cv.as_text() {
                                    b.display_names.push((key.clone(), name));
                                }
                            } else {
                                rest.push((ck.clone(), cv.clone()));
                            }
                        }
                        if !rest.is_empty() {
                            b.property_extra.push((key.clone(), rest));
                        }
                    }
                }
                "summaries" => {
                    b.summaries = v.as_map().iter().filter_map(|(k, f)| Some((k.clone(), f.as_text()?))).collect()
                }
                "views" => {
                    for (i, view) in v.as_list().iter().take(MAX_VIEWS).enumerate() {
                        b.views.push(View::read(view, i)?);
                    }
                }
                _ => b.extra.push((k, v)),
            }
        }
        if b.views.is_empty() {
            b.views.push(View::new(Layout::Table, "Table"));
        }
        Ok(b)
    }

    /// The file's text: what changed since it was read written from the base, the rest as it
    /// was ([`Source`]).
    pub fn to_text(&self) -> String {
        let new = self.to_yaml();
        let Source(Some(read)) = &self.source else { return yaml::write(&Yaml::Map(new)) };
        // The file as read, as Pyrite would write it: what equals it in `new` didn't change.
        let mut unchanged = Base::parse(&yaml::write(&Yaml::Map(read.clone()))).unwrap_or_default();
        unchanged.source = Source(None);
        let was = unchanged.to_yaml();
        yaml::write(&Yaml::Map(merged(&new, &was, read, |k, n, w, r| match k {
            "views" => Some(Yaml::List(merged_views(n.as_list(), w.as_list(), r.as_list()))),
            _ => None,
        })))
    }

    /// The base as YAML, from what it says (no [`Source`]).
    fn to_yaml(&self) -> Vec<(String, Yaml)> {
        let mut m: Vec<(String, Yaml)> = Vec::new();
        if let Some(f) = &self.filters {
            m.push(("filters".into(), f.to_yaml()));
        }
        if !self.formulas.is_empty() {
            m.push((
                "formulas".into(),
                Yaml::Map(self.formulas.iter().map(|(k, f)| (k.clone(), Yaml::Str(f.clone()))).collect()),
            ));
        }
        let mut props: Vec<(String, Yaml)> = Vec::new();
        for (k, name) in &self.display_names {
            props.push((k.clone(), Yaml::Map(vec![("displayName".into(), Yaml::Str(name.clone()))])));
        }
        for (k, rest) in &self.property_extra {
            match props.iter_mut().find(|(p, _)| p == k) {
                Some((_, Yaml::Map(conf))) => conf.extend(rest.iter().cloned()),
                _ => props.push((k.clone(), Yaml::Map(rest.clone()))),
            }
        }
        if !props.is_empty() {
            m.push(("properties".into(), Yaml::Map(props)));
        }
        if !self.summaries.is_empty() {
            m.push((
                "summaries".into(),
                Yaml::Map(self.summaries.iter().map(|(k, f)| (k.clone(), Yaml::Str(f.clone()))).collect()),
            ));
        }
        m.extend(self.extra.iter().cloned());
        m.push(("views".into(), Yaml::List(self.views.iter().map(View::to_yaml).collect())));
        m
    }

    /// The view named `name`, else the first (the default view).
    pub fn view_index(&self, name: Option<&str>) -> usize {
        name.and_then(|n| self.views.iter().position(|v| v.name == n)).unwrap_or(0)
    }

    /// The name chosen for a property, with or without `note.` before it.
    pub fn display_name(&self, key: &str) -> Option<&str> {
        let short = key.strip_prefix("note.").unwrap_or(key);
        self.display_names
            .iter()
            .find(|(k, _)| k == key || k.strip_prefix("note.").unwrap_or(k) == short)
            .map(|(_, n)| n.as_str())
    }

    /// The formula of this name.
    pub fn formula(&self, name: &str) -> Option<&str> {
        self.formulas.iter().find(|(k, _)| k == name).map(|(_, f)| f.as_str())
    }

    /// A name for a new view, not yet taken.
    pub fn free_view_name(&self, base: &str) -> String {
        let mut name = base.to_string();
        let mut n = 2;
        while self.views.iter().any(|v| v.name == name) {
            name = format!("{base} {n}");
            n += 1;
        }
        name
    }
}

/// Where a property's value comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prop {
    /// A note's property (`status`, `note.status`).
    Note(String),
    /// A fact of the file (`file.name`).
    File(String),
    /// A formula's result (`formula.ppu`).
    Formula(String),
}

impl Prop {
    /// What a key of the file names: `file.…`, `formula.…`, or a note's property.
    pub fn of(key: &str) -> Prop {
        if let Some(f) = key.strip_prefix("file.") {
            Prop::File(f.into())
        } else if let Some(f) = key.strip_prefix("formula.") {
            Prop::Formula(f.into())
        } else {
            Prop::Note(key.strip_prefix("note.").unwrap_or(key).into())
        }
    }

    /// The expression that reads it.
    pub fn expr(&self) -> super::expr::Expr {
        use super::expr::Expr;
        match self {
            Prop::Note(n) => {
                Expr::Index(Box::new(Expr::Name("note".into())), Box::new(Expr::Lit(super::value::text(n.as_str()))))
            }
            Prop::File(n) => Expr::Field(Box::new(Expr::Name("file".into())), n.clone()),
            Prop::Formula(n) => {
                Expr::Index(Box::new(Expr::Name("formula".into())), Box::new(Expr::Lit(super::value::text(n.as_str()))))
            }
        }
    }

    /// The name shown when the base gives none: a note's property as written, `file.name` as
    /// "file name", a formula by its name.
    pub fn default_label(&self) -> String {
        match self {
            Prop::Note(n) | Prop::Formula(n) => n.clone(),
            Prop::File(n) => format!("file {n}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"filters:
  or:
    - file.hasTag("tag")
    - and:
        - file.hasTag("book")
        - file.hasLink("Textbook")
    - not:
        - file.hasTag("book")
        - file.inFolder("Required Reading")
formulas:
  formatted_price: 'if(price, price.toFixed(2) + " dollars")'
  ppu: "(price / age).toFixed(2)"
properties:
  status:
    displayName: Status
  formula.formatted_price:
    displayName: "Price"
  file.ext:
    displayName: Extension
summaries:
  customAverage: 'values.mean().round(3)'
views:
  - type: table
    name: "My table"
    limit: 10
    groupBy:
      property: note.age
      direction: DESC
    filters:
      and:
        - 'status != "done"'
        - or:
            - "formula.ppu > 5"
            - "price > 2.1"
    order:
      - file.name
      - file.ext
      - note.age
      - formula.ppu
      - formula.formatted_price
    summaries:
      formula.ppu: Average
    myPluginKey: kept
"#;

    /// A base rewritten after one change keeps the rest as read: a setting Pyrite can't read
    /// (a map's center it can't place), a formula that isn't a text, an unchanged view as
    /// written, views past MAX_VIEWS (found by fuzzing the rewrite).
    #[test]
    fn a_rewritten_base_keeps_what_it_did_not_change() {
        let mut views = String::new();
        for i in 0..MAX_VIEWS + 2 {
            views.push_str(&format!("  - type: table\n    name: V{i}\n"));
        }
        let text = format!(
            "formulas:\n  odd: {{a: 1}}\n  ok: price * 2\nviews:\n  - type: map\n    name: Map\n    center: somewhere\n    order: [ file.name ]\n  - type: cards\n    name: Cards\n    order: [ file.name ]\n{views}"
        );
        let mut b = Base::parse(&text).unwrap();
        b.views[1].limit = Some(5);
        let y = yaml::parse(&b.to_text()).unwrap();
        assert_eq!(y.get("formulas").unwrap().get("odd"), Some(&Yaml::Map(vec![("a".into(), Yaml::Number(1.0))])));
        let read = y.get("views").unwrap().as_list();
        assert_eq!(read[0].get("center"), Some(&Yaml::Str("somewhere".into())), "kept though unread");
        assert_eq!(read[0].get("order"), Some(&Yaml::List(vec![Yaml::Str("file.name".into())])));
        assert_eq!(read[1].get("limit"), Some(&Yaml::Number(5.0)), "the change");
        assert_eq!(read.len(), MAX_VIEWS + 4, "views past the limit kept");
        // Unchanged, the file is written back as it was read (as YAML).
        let b = Base::parse(&text).unwrap();
        assert_eq!(yaml::parse(&b.to_text()).unwrap(), yaml::parse(&text).unwrap());
    }

    #[test]
    fn the_documented_base_reads_and_writes_back() {
        let b = Base::parse(DOC).unwrap();
        let Some(Filter::Or(any)) = &b.filters else { panic!("{:?}", b.filters) };
        assert_eq!(any.len(), 3);
        assert!(matches!(&any[2], Filter::Not(l) if l.len() == 2));
        assert_eq!(b.formula("ppu"), Some("(price / age).toFixed(2)"));
        assert_eq!(b.display_name("note.status"), Some("Status"));
        assert_eq!(b.display_name("file.ext"), Some("Extension"));
        let v = &b.views[0];
        assert_eq!((v.name.as_str(), v.limit, v.layout()), ("My table", Some(10), Layout::Table));
        assert_eq!(v.group_by, Some(SortBy { property: "note.age".into(), desc: true }));
        assert_eq!(v.order.len(), 5);
        assert_eq!(v.summary("formula.ppu"), Some("Average"));
        assert_eq!(v.extra, vec![("myPluginKey".to_string(), Yaml::Str("kept".into()))]);
        assert_eq!(b.summaries, vec![("customAverage".to_string(), "values.mean().round(3)".to_string())]);
        let again = Base::parse(&b.to_text()).unwrap();
        assert_eq!(again, b);
        assert_eq!(Prop::of("status"), Prop::Note("status".into()));
        assert_eq!(Prop::of("file.mtime"), Prop::File("mtime".into()));
    }

    #[test]
    fn odd_bases() {
        assert_eq!(Base::parse("").unwrap(), Base::default());
        assert_eq!(Base::parse("views: []").unwrap().views.len(), 1);
        assert!(Base::parse("- a").is_err());
        assert!(Base::parse("filters:\n  xor: []").is_err());
        assert!(Base::parse("filters:\n  and: [a]\n  or: [b]").is_err());
        let b = Base::parse(
            "views:\n  - type: kanban\n  - type: timeline\n    name: Days\n  - type: map\n    center: \"48.85, 2.35\"",
        )
        .unwrap();
        assert_eq!((b.views[0].name.as_str(), b.views[0].layout()), ("View 1", Layout::Kanban));
        assert_eq!(b.views[1].layout(), Layout::Table, "another program's type shows as a table");
        assert_eq!(Base::parse(&b.to_text()).unwrap().views[1].kind, "timeline", "and is kept");
        assert_eq!((b.views[2].layout(), b.views[2].center), (Layout::Map, Some((48.85, 2.35))));
    }
}
