//! Notes named by the date: the daily note, one a day, and the days before and after it
//! (Obsidian's Daily notes plugin); unique notes, named down to the minute (its Unique note
//! creator); and the date and time written at the caret (its Templates plugin). Each kind has
//! its folder, its name's format (Moment-style tokens, [`crate::clock::format()`]) and the note
//! a new one starts from.

use std::path::PathBuf;

use pyrite_model::VaultPath;
use serde_json::json;

use crate::clock::{self, DateTime};
use crate::{CmdError, CmdResult, CommandSpec, Session, io, params};

params! {
    pub struct Daily {
        /// "YYYY-MM-DD" (default: today, local time).
        date: Option<String>,
        /// In a new tab (a note open in another tab: that tab becomes active).
        new_tab: Option<bool>,
    }
}

params! {
    pub struct Now {
        /// `YYYY-MM-DD[THH:MM[:SS]]` (default: the local time).
        now: Option<String>,
    }
}

params! {
    pub struct PickFormat {
        /// The daily notes' format; default: common formats to choose from, each with the name it
        /// gives today.
        format: Option<String>,
        /// The moment the names are shown for (default: now), `YYYY-MM-DD[THH:MM[:SS]]`.
        now: Option<String>,
    }
}

/// The daily notes' formats offered ([`pick_daily_format`]): the default, others' orders of the
/// day, month and year, and folders by year and month.
const DAILY_FORMATS: &[&str] = &[
    crate::options::DAILY_FORMAT,
    "DD-MM-YYYY",
    "MM-DD-YYYY",
    "YYYYMMDD",
    "YYYY-MM-DD dddd",
    "dddd, MMMM Do YYYY",
    "YYYY/YYYY-MM-DD",
    "YYYY/MM/YYYY-MM-DD",
    "YYYY/MM-MMMM/YYYY-MM-DD-dddd",
];

params! {
    pub struct Dated {
        /// The folder they go in ("": the vault's root).
        folder: Option<String>,
        /// Their name, in Moment-style tokens (`YYYY-MM-DD`; a `/` makes folders).
        format: Option<String>,
        /// The note a new one starts from ("": none).
        template: Option<String>,
    }
}

/// Which kind of note named by the date.
#[derive(Clone, Copy)]
enum Kind {
    Daily,
    Unique,
}

fn need_vault(s: &Session) -> Option<&'static str> {
    if s.vault_root.is_some() { None } else { Some("no vault is open") }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    let notes = "Tools › Notes";
    vec![
        CommandSpec::new("tools.openDailyNote", "Open Today's Daily Note", notes, daily_note)
            .unrecorded()
            .note("in the daily notes' folder, named by their format, made from their template the first time")
            .example(r#"{"date": "2026-10-20"}"#)
            .when(need_vault)
            .loads(),
        CommandSpec::new(
            "tools.previousDailyNote",
            "Open Previous Daily Note",
            notes,
            |s, _: crate::params::NoParams| neighbour(s, false),
        )
        .unrecorded()
        .note("the daily note of the latest day before the open one's (or today), among those that exist")
        .when(need_vault)
        .loads(),
        CommandSpec::new("tools.nextDailyNote", "Open Next Daily Note", notes, |s, _: crate::params::NoParams| {
            neighbour(s, true)
        })
        .unrecorded()
        .note("the daily note of the first day after the open one's (or today), among those that exist")
        .when(need_vault)
        .loads(),
        CommandSpec::new("tools.newUniqueNote", "New Unique Note", notes, new_unique)
            .unrecorded()
            .note("named by the time, to the minute by default, in the unique notes' folder")
            .example(r#"{"now": "2026-11-20T21:30"}"#)
            .when(need_vault)
            .loads(),
        CommandSpec::new("tools.insertUniqueLink", "Insert Link to New Unique Note", notes, insert_unique_link)
            .unrecorded()
            .note("a new unique note is made and linked at the caret; the open note stays")
            .example(r#"{"now": "2026-11-20T21:30"}"#)
            .when(need_vault),
        CommandSpec::new("tools.insertDate", "Insert Current Date", notes, |s, v: Now| {
            insert_now(s, v, |s| s.options.date_format.clone())
        })
        .unrecorded()
        .note("in the templates' date format")
        .at_each_cursor()
        .example(r#"{"now": "2026-11-20"}"#),
        CommandSpec::new("tools.insertTime", "Insert Current Time", notes, |s, v: Now| {
            insert_now(s, v, |s| s.options.time_format.clone())
        })
        .unrecorded()
        .note("in the templates' time format")
        .at_each_cursor()
        .example(r#"{"now": "2026-11-20T21:30"}"#),
        CommandSpec::new("tools.setDailyNote", "Daily Note Settings", "Settings › Daily notes", |s, v: Dated| {
            settings(s, v, Kind::Daily)
        })
        .unrecorded()
        .example(r#"{"folder": "Journal", "format": "YYYY/MM/YYYY-MM-DD", "template": "Templates/Day"}"#)
        .keeps_document(),
        CommandSpec::new(
            "tools.pickDailyFormat",
            "Choose the Daily Notes' Format",
            "Settings › Daily notes",
            pick_daily_format,
        )
        .unrecorded()
        .shows(crate::shows::Shows::Picks("format", crate::shows::List::Formats))
        .note("common formats, each shown with the name it gives today; any other is typed in Settings › Daily notes")
        .example(r#"{"format": "YYYY/MM/YYYY-MM-DD"}"#)
        .keeps_document(),
        CommandSpec::new("tools.setUniqueNote", "Unique Note Settings", "Settings › Unique notes", |s, v: Dated| {
            settings(s, v, Kind::Unique)
        })
        .unrecorded()
        .example(r#"{"folder": "Inbox", "format": "YYYYMMDDHHmm"}"#)
        .keeps_document(),
    ]
}

/// `now` as given, or the local time.
pub(crate) fn moment(now: Option<&str>) -> Result<DateTime, CmdError> {
    match now {
        Some(t) => DateTime::parse(t)
            .ok_or_else(|| CmdError::Params("`now` is YYYY-MM-DD, YYYY-MM-DDTHH:MM or YYYY-MM-DDTHH:MM:SS".into())),
        None => Ok(clock::now()),
    }
}

/// A day's moment, at midnight.
fn day(y: i64, m: u32, d: u32) -> Option<DateTime> {
    DateTime::parse(&format!("{y:04}-{m:02}-{d:02}"))
}

/// The settings of a kind: folder, format, template.
fn kind_settings(s: &Session, kind: Kind) -> (&str, &str, &str) {
    let o = &s.options;
    match kind {
        Kind::Daily => (&o.daily_folder, &o.daily_format, &o.daily_template),
        Kind::Unique => (&o.unique_folder, &o.unique_format, &o.unique_template),
    }
}

/// The note of `kind` for moment `t`: its place in the vault.
fn dated_path(s: &Session, kind: Kind, t: &DateTime) -> Result<VaultPath, CmdError> {
    let (folder, format, _) = kind_settings(s, kind);
    let name = clock::format(format, t);
    let name = name.trim_matches('/');
    if name.is_empty() {
        return Err(CmdError::Params("the format names nothing".into()));
    }
    let rel = if folder.is_empty() { format!("{name}.md") } else { format!("{folder}/{name}.md") };
    Ok(VaultPath::new(&rel)?)
}

/// The text a new note of `kind` starts with: its template filled for `title` at `t`.
fn first_text(s: &Session, kind: Kind, title: &str, t: &DateTime) -> Result<String, CmdError> {
    let (_, _, template) = kind_settings(s, kind);
    if template.is_empty() {
        return Ok(String::new());
    }
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let name = template.strip_suffix(".md").unwrap_or(template);
    let rel = VaultPath::new(&format!("{name}.md"))?;
    let path = root.join(rel.as_str());
    if !io::exists(&s.access, &path) {
        return Err(CmdError::Params(format!("no template note `{name}`")));
    }
    let text = io::read_text(&s.access, &path, pyrite_model::MAX_DOC_BYTES)?;
    Ok(crate::cmd::tools::fill_template(&text, title, t, &s.options.date_format, &s.options.time_format))
}

/// Make the note at `path` with `text` (its folders too), and index it.
fn create(s: &mut Session, path: &std::path::Path, text: &str) -> Result<(), CmdError> {
    if let Some(dir) = path.parent() {
        io::ensure_folder(&s.access, dir)?;
    }
    if text.is_empty() {
        io::create_file(&s.access, path)?;
    } else {
        io::write_text(&s.access, path, text)?;
    }
    if let Some(note) = crate::vault::note_path(s, path) {
        s.graph.index_note(&note, text);
    }
    Ok(())
}

/// Open the note of `kind` at `rel`, made first from its template if it isn't there.
fn open_dated(
    s: &mut Session,
    kind: Kind,
    rel: &VaultPath,
    t: &DateTime,
    new_tab: Option<bool>,
) -> Result<bool, CmdError> {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let path = root.join(rel.as_str());
    let created = !io::exists(&s.access, &path);
    if created {
        let text = first_text(s, kind, rel.note_name(), t)?;
        create(s, &path, &text)?;
    }
    s.run("file.open", &json!({"path": path, "newTab": new_tab}))?;
    s.loaded = true;
    Ok(created)
}

fn daily_note(s: &mut Session, v: Daily) -> CmdResult {
    let t = match v.date.as_deref() {
        Some(d) => clock::parse_day("YYYY-MM-DD", d)
            .and_then(|(y, m, dd)| day(y, m, dd))
            .ok_or_else(|| CmdError::Params("`date` is YYYY-MM-DD".into()))?,
        None => clock::now(),
    };
    let rel = dated_path(s, Kind::Daily, &t)?;
    let created = open_dated(s, Kind::Daily, &rel, &t, v.new_tab)?;
    Ok(json!({"note": rel.as_str(), "created": created}))
}

/// The day a daily note is of, from its place in the vault.
fn daily_day(s: &Session, note: &VaultPath) -> Option<(i64, u32, u32)> {
    let (folder, format, _) = kind_settings(s, Kind::Daily);
    let rel = note.as_str().strip_suffix(".md")?;
    let name = if folder.is_empty() { rel } else { rel.strip_prefix(folder)?.strip_prefix('/')? };
    clock::parse_day(format, name)
}

/// The daily note of the nearest day before (or after) the open one's, or today's.
fn neighbour(s: &mut Session, later: bool) -> CmdResult {
    let open = s.tab.path.as_deref().and_then(|p| crate::vault::note_path(s, p));
    let now = clock::now();
    let from = open.as_ref().and_then(|n| daily_day(s, n)).unwrap_or((now.year, now.month, now.day));
    let found = s
        .graph
        .notes()
        .filter_map(|n| daily_day(s, n).map(|d| (d, n.clone())))
        .filter(|(d, _)| if later { *d > from } else { *d < from })
        .reduce(|a, b| if (b.0 < a.0) == later { b } else { a });
    let Some((_, note)) = found else {
        return Err(CmdError::Disabled(if later { "no later daily note" } else { "no earlier daily note" }.into()));
    };
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    s.run("file.open", &json!({"path": root.join(note.as_str())}))?;
    s.loaded = true;
    Ok(json!({"note": note.as_str()}))
}

/// Make a unique note for `t` (named as the format says, then ` 1`, ` 2` when taken): its path.
fn make_unique(s: &mut Session, t: &DateTime) -> Result<PathBuf, CmdError> {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let rel = dated_path(s, Kind::Unique, t)?;
    let wanted = root.join(rel.as_str());
    let dir = wanted.parent().map_or_else(|| root.clone(), std::path::Path::to_path_buf);
    let path = io::free_name(&dir, rel.note_name(), "md");
    let title = path.file_stem().and_then(|n| n.to_str()).unwrap_or_default().to_string();
    let text = first_text(s, Kind::Unique, &title, t)?;
    create(s, &path, &text)?;
    Ok(path)
}

fn new_unique(s: &mut Session, v: Now) -> CmdResult {
    let t = moment(v.now.as_deref())?;
    let path = make_unique(s, &t)?;
    s.run("file.open", &json!({"path": path, "newTab": !s.tab_is_empty()}))?;
    s.loaded = true;
    Ok(json!({"note": crate::vault::note_path(s, &path).map(|n| n.as_str().to_string())}))
}

fn insert_unique_link(s: &mut Session, v: Now) -> CmdResult {
    let t = moment(v.now.as_deref())?;
    let path = make_unique(s, &t)?;
    let note =
        crate::vault::note_path(s, &path).ok_or_else(|| CmdError::Failed("the note isn't in the vault".into()))?;
    let link = crate::cmd::links::written_link(s, &crate::cmd::links::link_text(s, &note));
    s.run("text.insert", &json!({"text": link}))?;
    Ok(json!({"note": note.as_str(), "link": link}))
}

fn insert_now(s: &mut Session, v: Now, format: impl Fn(&Session) -> String) -> CmdResult {
    let t = moment(v.now.as_deref())?;
    let text = clock::format(&format(s), &t);
    s.run("text.insert", &json!({"text": text}))?;
    Ok(json!({"text": text}))
}

fn pick_daily_format(s: &mut Session, v: PickFormat) -> CmdResult {
    let Some(format) = v.format else {
        let t = moment(v.now.as_deref())?;
        let current = s.options.daily_format.clone();
        let mut formats: Vec<&str> = DAILY_FORMATS.to_vec();
        if !formats.contains(&current.as_str()) {
            formats.insert(0, &current);
        }
        // Each shown with today's name; choosing one sets the format.
        let labels: Vec<String> = formats.iter().map(|f| format!("{f} — {}", clock::format(f, &t))).collect();
        return Ok(json!({"formats": formats, "labels": labels, "current": current}));
    };
    settings(s, Dated { folder: None, format: Some(format), template: None }, Kind::Daily)
}

fn settings(s: &mut Session, v: Dated, kind: Kind) -> CmdResult {
    let folder = v.folder.as_deref().map(crate::cmd::options::folder).transpose()?;
    // Emptied, the format is the default again (a note needs a name).
    let default = match kind {
        Kind::Daily => crate::options::DAILY_FORMAT,
        Kind::Unique => crate::options::UNIQUE_FORMAT,
    };
    let format = match v.format.as_deref().map(str::trim) {
        Some("") => Some(default.to_string()),
        Some(f) => Some(crate::cmd::options::format(f)?),
        None => None,
    };
    let template = match v.template.as_deref().map(|t| t.trim().trim_matches('/')) {
        Some("") => Some(String::new()),
        Some(t) => Some(VaultPath::new(t.strip_suffix(".md").unwrap_or(t))?.as_str().to_string()),
        None => None,
    };
    let o = &mut s.options;
    let (f, fmt, tpl) = match kind {
        Kind::Daily => (&mut o.daily_folder, &mut o.daily_format, &mut o.daily_template),
        Kind::Unique => (&mut o.unique_folder, &mut o.unique_format, &mut o.unique_template),
    };
    if let Some(x) = folder {
        *f = x;
    }
    if let Some(x) = format {
        *fmt = x;
    }
    if let Some(x) = template {
        *tpl = x;
    }
    let answer = json!({"folder": f.clone(), "format": fmt.clone(), "template": tpl.clone()});
    crate::cmd::options::done(s, answer)
}
