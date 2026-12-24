//! The modules turned on in a session: which they are, the commands they add to the registry, the
//! settings each keeps with the vault.
//!
//! What a module adds is registered beside Pyrite's own commands, as the same kind of thing
//! ([`CommandSpec`]): the palette, the keys, the command line, MCP and the control channel know no
//! difference, and `Session::run` gives an extension's command the undo and the rollback it gives
//! any other. A module can't take the place of a command that is there, nor its key
//! (`a_module_never_takes_a_command_or_a_key_that_is_there`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use pyrite_extend::{
    About, Changes, Command, Contributes, Event, EventKind, Module, Param, ParamKind, Setting, SettingKind, Side,
    ViewDecl, command_id,
};
use serde_json::{Map, Value, json};

use super::host;
use super::index::Index;
use crate::{CmdError, CommandSpec, LeftView, Registry, RightView, Session, io, names, params};

/// Where an extension's commands are in the window's menus.
pub const LOCATION: &str = "Extensions";
/// The folder of the extensions' own, in the vault's settings folder.
pub const FOLDER: &str = "extensions";
/// An extension's settings, in its folder.
const DATA: &str = "data.json";
/// The largest settings file of an extension.
const MAX_DATA: usize = 1024 * 1024;
/// The longest text a setting shown in the settings window holds.
const MAX_TEXT: usize = 4096;
/// The icon of what names none.
const ICON: &str = "puzzle";

/// A module and what it said of itself, asked once.
pub struct Loaded {
    /// Who it is.
    pub about: About,
    /// What it adds.
    pub contributes: Contributes,
    /// What answers.
    pub module: Arc<dyn Module>,
}

impl Loaded {
    /// `module`, asked who it is and what it adds.
    pub fn new(module: Arc<dyn Module>) -> Arc<Loaded> {
        Arc::new(Loaded { about: module.about(), contributes: module.contributes(), module })
    }

    /// Whether it draws the code blocks of `language`.
    pub(crate) fn draws(&self, language: &str) -> bool {
        self.contributes.blocks.iter().any(|b| match b.strip_suffix('*') {
            Some(start) => language.starts_with(start),
            None => b == language,
        })
    }
}

/// Pyrite's own modules, whether they are on or not, by name.
pub fn built_in() -> &'static [Arc<Loaded>] {
    static ALL: LazyLock<Vec<Arc<Loaded>>> = LazyLock::new(|| {
        let mut all: Vec<_> = pyrite_modules::all().into_iter().map(Loaded::new).collect();
        all.sort_by(|a, b| a.about.name.cmp(&b.about.name));
        all
    });
    &ALL
}

/// What the extensions have in a session.
#[derive(Default)]
pub struct Plugins {
    /// The modules that don't come with Pyrite, on or not.
    pub(crate) installed: Vec<Arc<Loaded>>,
    /// The modules on.
    pub(crate) on: Vec<Arc<Loaded>>,
    /// Each one's settings: those the user changed, by its id.
    pub(super) settings: BTreeMap<String, Map<String, Value>>,
    /// What each keeps until Pyrite closes ([`pyrite_extend::Host::keep`]).
    pub(super) kept: BTreeMap<String, Arc<Map<String, Value>>>,
    /// What they read of the vault.
    pub(crate) index: Index,
    /// What happened and wasn't told yet.
    pub(super) happened: Vec<Event>,
    /// Events are being told.
    pub(super) telling: bool,
    /// The version of the theme the modules' styles were made for ([`Session::follow_styles`]).
    pub(super) styled: Option<(u64, u64)>,
    /// Moves when a module is turned on or off, or a setting or something kept changes: what is
    /// drawn is drawn again.
    pub version: u64,
}

impl Plugins {
    /// The module `id`, if it is on.
    pub(crate) fn get(&self, id: &str) -> Option<&Arc<Loaded>> {
        self.on.iter().find(|l| l.about.id == id)
    }

    /// Whether something happened that no module was told yet.
    pub(crate) fn has_news(&self) -> bool {
        !self.happened.is_empty()
    }

    /// The modules on, in the order of their names.
    pub fn on(&self) -> &[Arc<Loaded>] {
        &self.on
    }
}

/// The modules a session starts with, and the registry with their commands: the same for every
/// session, so made once.
pub(crate) fn at_first() -> (Vec<Arc<Loaded>>, Arc<Registry>) {
    static FIRST: LazyLock<(Vec<Arc<Loaded>>, Arc<Registry>)> = LazyLock::new(|| {
        let on: Vec<_> = built_in().iter().filter(|l| l.about.on).cloned().collect();
        let registry = Arc::new(with_modules(&crate::session::default_registry(), &on, &BTreeMap::new()));
        (on, registry)
    });
    FIRST.clone()
}

/// `base` and the commands of the modules `on`.
fn with_modules(base: &Registry, on: &[Arc<Loaded>], settings: &BTreeMap<String, Map<String, Value>>) -> Registry {
    let mut specs = base.all().to_vec();
    let mut keys: std::collections::HashSet<String> = specs
        .iter()
        .flat_map(|s| std::iter::once(s.shortcut).chain(s.also.iter().copied()))
        .chain(specs.iter().flat_map(|s| s.bindings.iter().map(|b| b.key)))
        .filter(|k| !k.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut ids: std::collections::HashSet<&'static str> = specs.iter().map(|s| s.id).collect();
    for loaded in on {
        let made = loaded.module.commands(settings.get(&loaded.about.id).unwrap_or(&Map::new()));
        let commands = loaded.contributes.commands.iter().chain(&made).filter_map(|c| command(loaded, c));
        let commands: Vec<CommandSpec> = commands.collect();
        let views = loaded.contributes.views.iter().filter_map(|v| show(loaded, v));
        for mut spec in commands.into_iter().chain(views) {
            // Never in the place of another, nor on its key.
            if !ids.insert(spec.id) {
                continue;
            }
            let key = crate::hotkeys::canonical(spec.shortcut).map(|k| k.to_ascii_lowercase());
            if !key.is_some_and(|k| keys.insert(k)) {
                spec.shortcut = "";
            }
            specs.push(spec);
        }
    }
    Registry::new(specs)
}

/// A parameter as the registry describes it.
fn field(p: &Param) -> params::Field {
    let schema = match &p.kind {
        ParamKind::Text => json!({"type": "string"}),
        ParamKind::Lines => json!({"type": "string", "x-lines": true}),
        ParamKind::Integer => json!({"type": "integer"}),
        ParamKind::Number => json!({"type": "number"}),
        ParamKind::Bool => json!({"type": "boolean"}),
        ParamKind::Path => json!({"type": "string", "format": "path"}),
        ParamKind::Choice(of) => json!({"type": "string", "enum": of}),
        ParamKind::Any => json!({}),
    };
    params::Field {
        name: p.name.clone(),
        required: p.required,
        description: p.description.clone(),
        default: None,
        schema,
    }
}

/// An example of a command that gives none: what it can't run without.
fn example(params: &[Param]) -> Value {
    let some = |p: &Param| match &p.kind {
        ParamKind::Text | ParamKind::Lines => json!("text"),
        ParamKind::Integer | ParamKind::Number => json!(0),
        ParamKind::Bool => json!(true),
        ParamKind::Path => json!("Projects/Plan.md"),
        ParamKind::Choice(of) => json!(of.first()),
        ParamKind::Any => json!({}),
    };
    params.iter().filter(|p| p.required).map(|p| (p.name.clone(), some(p))).collect::<serde_json::Map<_, _>>().into()
}

/// Parameters as a command's are described: what a module asks a person ([`pyrite_extend::asking`]).
pub fn shape_of(params: &[Param]) -> params::Shape {
    params::Shape { description: String::new(), fields: params.iter().map(field).collect() }
}

/// A module's command as one of the registry's. `None`: its name isn't one, or too many names were
/// made ([`names::keep`]).
fn command(loaded: &Arc<Loaded>, c: &Command) -> Option<CommandSpec> {
    let mut spec = spec(loaded, &c.name, &c.label, &c.icon)?;
    let shape = params::Shape { description: c.description.clone(), fields: c.params.iter().map(field).collect() };
    spec.params = shape.summary("");
    let checked = shape.clone();
    spec.check = Arc::new(move |v| checked.check(v));
    spec.shape = Some(shape);
    spec.shortcut = names::keep(&c.shortcut)?;
    let example = if c.example.is_object() { c.example.clone() } else { example(&c.params) };
    spec.example = names::keep(&example.to_string())?;
    spec.palette = !c.hidden;
    let spec = match c.changes {
        Changes::Nothing => spec.keeps_document(),
        Changes::Opens => spec.loads(),
        Changes::Note => spec,
        Changes::Files => spec.files(),
    };
    let (loaded, name, changes, check) = (Arc::clone(loaded), c.name.clone(), c.changes, Arc::clone(&spec.check));
    Some(CommandSpec {
        run: Arc::new(move |s, v| {
            check(v)?;
            host::run(s, &loaded, &name, v, changes)
        }),
        ..spec
    })
}

/// The command that shows a module's view.
fn show(loaded: &Arc<Loaded>, view: &ViewDecl) -> Option<CommandSpec> {
    let spec = spec(loaded, &view.name, &view.label, &view.icon)?;
    let (id, side) = (spec.id, view.side);
    let run = move |s: &mut Session, _: &Value| {
        match side {
            Side::Left => {
                (s.workspace.left_sidebar, s.workspace.left_view) = (true, LeftView::Extension(names::Name(id)))
            }
            Side::Right => {
                (s.workspace.right_sidebar, s.workspace.right_view) = (true, RightView::Extension(names::Name(id)));
            }
        }
        Ok(json!({"view": id}))
    };
    Some(CommandSpec { run: Arc::new(run), ..spec.keeps_document() })
}

/// The start of a command of `loaded`.
fn spec(loaded: &Loaded, name: &str, label: &str, icon: &str) -> Option<CommandSpec> {
    if !pyrite_extend::is_id(&loaded.about.id) || !pyrite_extend::is_name(name) {
        return None;
    }
    let id = names::keep(&command_id(&loaded.about.id, name))?;
    let mut spec = CommandSpec::raw(id, names::keep(label)?, LOCATION, |_, _| Ok(Value::Null));
    // An icon it can't be drawn with is none.
    let known = crate::icons::path(icon).is_some();
    spec.icon = if known { names::keep(icon)? } else { ICON };
    Some(spec)
}

impl Session {
    /// One more module, which doesn't come with Pyrite; off until the user turns it on. Refused when
    /// its id isn't one or is taken: an extension never passes for another.
    pub fn install_module(&mut self, module: Arc<dyn Module>) -> Result<(), CmdError> {
        let loaded = Loaded::new(module);
        let id = loaded.about.id.as_str();
        if !pyrite_extend::is_id(id) {
            return Err(CmdError::Params(format!(
                "`{}` can't name an extension",
                id.chars().take(60).collect::<String>()
            )));
        }
        if super::all(self).any(|(known, ..)| known == id) {
            return Err(CmdError::Params(format!("there is an extension `{id}` already")));
        }
        self.plugins.installed.push(loaded);
        self.follow_plugins();
        Ok(())
    }

    /// Turn on the modules the options say, off the others: their commands join the registry or
    /// leave it. Nothing is made again when nothing changes.
    pub(crate) fn follow_plugins(&mut self) {
        let wanted: Vec<Arc<Loaded>> =
            super::modules(self).filter(|l| super::is_on(self, &l.about.id)).cloned().collect();
        let ids = |list: &[Arc<Loaded>]| list.iter().map(|l| l.about.id.clone()).collect::<Vec<_>>();
        if ids(&wanted) == ids(&self.plugins.on) {
            return;
        }
        let new: Vec<_> = wanted.iter().filter(|l| self.plugins.get(&l.about.id).is_none()).cloned().collect();
        self.plugins.on = wanted;
        for l in &new {
            self.read_settings(&l.about.id);
        }
        self.register_modules();
        for l in new {
            // One turned on in an open vault finds it as one that was on does.
            if self.vault_root.is_some() && l.contributes.events.contains(&EventKind::VaultOpened) {
                self.plugins.happened.push(Event::VaultOpened);
            }
        }
        // A view that went away leaves its panel to the first one.
        if let LeftView::Extension(id) = self.workspace.left_view
            && self.registry().get(id.0).is_none()
        {
            self.workspace.left_view = LeftView::Files;
        }
        if let RightView::Extension(id) = self.workspace.right_view
            && self.registry().get(id.0).is_none()
        {
            self.workspace.right_view = RightView::Backlinks;
        }
    }

    /// The registry made again with the commands of the modules on, those their settings make among
    /// them.
    fn register_modules(&mut self) {
        let settings = self.plugins.on.iter().map(|l| (l.about.id.clone(), self.settings_of(l))).collect();
        let registry = with_modules(&self.base_registry, &self.plugins.on, &settings);
        self.set_registry(Arc::new(registry));
        self.plugins.version = self.plugins.version.wrapping_add(1);
    }

    /// Another vault (or none): its modules, their settings.
    pub(crate) fn load_plugins(&mut self) {
        self.plugins.settings.clear();
        self.plugins.kept.clear();
        self.plugins.version = self.plugins.version.wrapping_add(1);
        for l in self.plugins.on.clone() {
            self.read_settings(&l.about.id);
        }
        self.follow_plugins();
        // The modules that stay on have this vault's settings now, and the commands those make.
        self.register_modules();
        // Those just turned on were told already ([`Self::follow_plugins`]).
        self.plugins.happened.retain(|e| *e != Event::VaultOpened);
        self.happened(Event::VaultOpened);
    }

    /// The file of an extension's settings (`None`: a session without a vault to keep them in).
    fn settings_file(&self, id: &str) -> Option<PathBuf> {
        Some(self.settings_dir()?.join(FOLDER).join(id).join(DATA))
    }

    /// Read a module's settings again from the vault.
    pub(crate) fn read_settings(&mut self, id: &str) {
        let read = self
            .settings_file(id)
            .and_then(|file| io::read_json::<Map<String, Value>>(&self.access, &file, MAX_DATA).ok().flatten());
        self.plugins.settings.insert(id.to_string(), read.unwrap_or_default());
    }

    /// A module's settings, each with its value, or its default when the user chose none or what
    /// is in the file isn't one.
    pub(crate) fn settings_of(&self, loaded: &Loaded) -> Map<String, Value> {
        let own = self.plugins.settings.get(&loaded.about.id);
        let value = |s: &Setting| {
            let chosen = own.and_then(|m| m.get(&s.name)).filter(|v| checked(s, (*v).clone()).is_ok());
            chosen.unwrap_or(&s.default).clone()
        };
        loaded.contributes.settings.iter().map(|s| (s.name.clone(), value(s))).collect()
    }

    /// Change a module's setting and keep it with the vault (`null`: its default again).
    pub(crate) fn set_plugin_setting(&mut self, id: &str, name: &str, value: Value) -> Result<Value, CmdError> {
        let loaded = self.plugins.get(id).ok_or_else(|| CmdError::Params(format!("no extension `{id}` is on")))?;
        let setting = loaded.contributes.settings.iter().find(|s| s.name == name);
        let makes_commands = !loaded.module.commands(&self.settings_of(loaded)).is_empty();
        let setting = setting.ok_or_else(|| {
            CmdError::Params(format!("`{id}` has no setting `{}`", name.chars().take(60).collect::<String>()))
        })?;
        let own = self.plugins.settings.get(id).cloned().unwrap_or_default();
        let mut changed = own;
        if value.is_null() || value == setting.default {
            changed.remove(name);
        } else {
            changed.insert(name.to_string(), checked(setting, value)?);
        }
        if let Some(file) = self.settings_file(id) {
            io::write_json::<Map<String, Value>>(&self.access, &file, MAX_DATA, &changed)?;
        }
        self.plugins.settings.insert(id.to_string(), changed);
        self.plugins.version = self.plugins.version.wrapping_add(1);
        let makes_now =
            |s: &Session| s.plugins.get(id).is_some_and(|l| !l.module.commands(&s.settings_of(l)).is_empty());
        if makes_commands || makes_now(self) {
            self.register_modules();
        }
        let saved = self.settings_file(id).is_some();
        Ok(json!({"plugin": id, "setting": name, "saved": saved}))
    }
}

impl Session {
    /// Lay over the theme what the modules add to it, made again when the theme, the snippets or
    /// a module's settings changed. Costs a comparison otherwise, and nothing without a module that
    /// styles.
    pub(crate) fn follow_styles(&mut self) {
        let styles = |l: &&Arc<Loaded>| l.contributes.styles;
        let now = (self.appearance.theme().version(), self.plugins.version);
        if self.plugins.styled == Some(now)
            || (self.plugins.styled.is_none() && !self.plugins.on.iter().any(|l| styles(&l)))
        {
            return;
        }
        let sheets = self.appearance.sheet_texts();
        let mut all = pyrite_extend::Style::default();
        for l in self.plugins.on.iter().filter(styles) {
            let style = l.module.style(&sheets, &self.sight(l, None, Arc::default()));
            all.css.push_str(&style.css);
            all.classes.extend(style.classes);
        }
        self.appearance.set_modules_style(all);
        self.plugins.styled = Some((self.appearance.theme().version(), self.plugins.version));
    }
}

/// `value` as `setting` takes it, or why it doesn't.
fn checked(setting: &Setting, value: Value) -> Result<Value, CmdError> {
    let wrong = |what: &str| Err(CmdError::Params(format!("`{}` is {what}", setting.name)));
    match &setting.kind {
        SettingKind::Toggle if !value.is_boolean() => wrong("true or false"),
        SettingKind::Text => match value.as_str() {
            Some(t) if t.len() <= MAX_TEXT => Ok(value),
            Some(_) => wrong("too long"),
            None => wrong("a text"),
        },
        SettingKind::Number { min, max } => match value.as_i64() {
            Some(n) => Ok(json!(n.clamp(*min, *max))),
            None => wrong("a whole number"),
        },
        SettingKind::Choice(of) if !value.as_str().is_some_and(|v| of.iter().any(|c| c.value == v)) => {
            let values: Vec<String> = of.iter().map(|c| format!("\"{}\"", c.value)).collect();
            wrong(&format!("one of {}", values.join(", ")))
        }
        SettingKind::Hidden if value.to_string().len() > MAX_DATA / 2 => wrong("too long"),
        _ => Ok(value),
    }
}
