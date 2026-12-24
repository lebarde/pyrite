//! The vault's map ([`crate::vault_map`]) as commands: the graph laid out by subject, the regions, a
//! question placed among the notes, the notes nearest to one.

use pyrite_atlas::{Atlas, Named, Region};
use serde_json::{Value, json};

use super::graph::{active_note, active_or};
use super::graph_settings::answer;
use crate::graph_view::settings::GraphLayout;
use crate::params::{FilePath, NoParams};
use crate::shows::Shows;
use crate::vault_map;
use crate::{Binding, CmdError, CmdResult, CommandSpec, RightView, Session, io, params};

params! {
    pub struct SetLayout {
        layout: GraphLayout,
    }
}

params! {
    pub struct Search {
        /// A few words or a sentence; empty: the question goes away; absent: the one asked last.
        query: Option<String>,
    }
}

params! {
    pub struct Regions {
        /// This one with its notes (its place in the list).
        region: Option<usize>,
    }
}

params! {
    pub struct Related {
        /// Default: the open note.
        path: Option<FilePath>,
        /// Of each kind, not linked and linked, at most 50.
        limit: Option<usize> = 10,
    }
}

/// Most notes of each kind in an answer of `link.related`.
const MAX_RELATED: usize = 50;
/// Longest question, in characters.
const MAX_QUESTION: usize = 1000;
/// Words told of what brings two notes together.
const WORDS_TOLD: usize = 3;

/// `M` over the graph: the same dots the other way.
const LAYOUT_KEYS: &[Binding] = &[Binding::new("M", "{}")];

pub(crate) fn specs() -> Vec<CommandSpec> {
    let place = "View › Graph";
    vec![
        CommandSpec::new("graph.openMap", "Open Map of Subjects", place, open_map)
            .note("the whole vault's graph laid out by what the notes say: near ones speak of the same things, and each region of the map is a subject, found and named from the notes' own words")
            .when(vault_map::refused)
            .keeps_document(),
        CommandSpec::new("graph.setLayout", "Graph Layout", place, set_layout)
            .note("kept with the vault")
            .example(r#"{"layout": "subjects"}"#)
            .when(needs_vault)
            .keeps_document(),
        CommandSpec::new("graph.toggleLayout", "Toggle Links / Subjects", place, toggle_layout)
            .note("the graph shown: laid out by its links, or on the map of the vault's subjects")
            .bindings(LAYOUT_KEYS)
            .when(|s| if s.tab.graph_view.is_none() { Some("the graph view isn't open") } else { vault_map::refused(s) })
            .keeps_document(),
        CommandSpec::new("map.search", "Search on the Map", place, search)
            .note("where a question belongs on the map, and the notes nearest to it: {\"found\", \"x\", \"y\", \"around\", \"region\", \"near\": [{\"path\", \"near\"}]}; the graph view shows it")
            .example(r#"{"query": "bread and flour"}"#)
            .shows(Shows::MapField)
            .when(vault_map::refused)
            .keeps_document(),
        CommandSpec::new("map.regions", "Regions of the Map", place, regions)
            .note("the vault's subjects, each named by the words that set it apart: {\"regions\": [{\"words\", \"notes\", \"x\", \"y\", \"parts\"}], \"alone\": notes in none}")
            .when(vault_map::refused)
            .keeps_document(),
        CommandSpec::new("map.redraw", "Redraw the Map", place, redraw)
            .note("from nothing: its regions may change place; the map otherwise only follows the notes that change")
            .when(vault_map::refused)
            .keeps_document(),
        CommandSpec::new("link.related", "Related Notes", "Links › Navigation", related)
            .note("the notes that speak of the same things, by their words: those not linked to it first, the nearest first, each with the words that bring them together")
            .example(r#"{"path": "My Note.md"}"#)
            .when(vault_map::refused)
            .keeps_document(),
        CommandSpec::new("workspace.showRelated", "Show Related Notes", "View › Sidebars", show_related).keeps_document(),
    ]
}

fn needs_vault(s: &Session) -> Option<&'static str> {
    if s.vault_root.is_none() { Some("no vault is open") } else { None }
}

/// The graph laid out this way from now on, in this vault.
fn lay_out(s: &mut Session, layout: GraphLayout) -> CmdResult {
    if layout == GraphLayout::Subjects
        && let Some(reason) = vault_map::refused(s)
    {
        return Err(CmdError::Disabled(reason.into()));
    }
    s.options.graph.layout = layout;
    answer(s, true)
}

fn open_map(s: &mut Session, _: NoParams) -> CmdResult {
    lay_out(s, GraphLayout::Subjects)?;
    s.run("graph.openGlobal", &json!({}))
}

fn set_layout(s: &mut Session, v: SetLayout) -> CmdResult {
    lay_out(s, v.layout)
}

fn toggle_layout(s: &mut Session, _: NoParams) -> CmdResult {
    let other = match s.options.graph.layout {
        GraphLayout::Links => GraphLayout::Subjects,
        GraphLayout::Subjects => GraphLayout::Links,
    };
    lay_out(s, other)
}

/// A number as answers give it: people and agents read it.
fn short(x: f32, places: i32) -> f64 {
    let by = 10f64.powi(places);
    (f64::from(x) * by).round() / by
}

fn named(n: &Named) -> Value {
    json!({"words": n.words, "notes": n.notes, "x": short(n.middle.0, 1), "y": short(n.middle.1, 1)})
}

/// A region, for an answer.
fn told(r: &Region) -> Value {
    let mut out = named(&r.named);
    if let Some(o) = out.as_object_mut() {
        o.insert("parts".into(), r.parts.iter().map(named).collect());
    }
    out
}

/// The map's regions, for an answer (`graph.data` too).
pub(super) fn told_regions(map: &Atlas) -> Value {
    map.regions.iter().map(told).collect()
}

fn regions(s: &mut Session, v: Regions) -> CmdResult {
    let map = vault_map::current(s)?;
    let Some(i) = v.region else {
        let alone = map.notes.iter().filter(|n| n.region.is_none()).count();
        return Ok(json!({"regions": told_regions(&map), "alone": alone}));
    };
    let count = map.regions.len();
    let region = map.regions.get(i).ok_or_else(|| CmdError::Params(format!("no region {i} (there are {count})")))?;
    let own = map.notes.iter().filter(|n| n.region.map(usize::from) == Some(i));
    let notes: Vec<Value> = own.map(|n| json!({"path": n.id, "part": n.part})).collect();
    let mut out = told(region);
    if let Some(o) = out.as_object_mut() {
        o.insert("paths".into(), notes.into());
    }
    Ok(out)
}

fn redraw(s: &mut Session, _: NoParams) -> CmdResult {
    vault_map::afresh(s);
    if s.vault_map.background {
        return Ok(json!({"drawing": true}));
    }
    let map = vault_map::current(s)?;
    Ok(json!({"regions": map.regions.len(), "notes": map.notes.len()}))
}

fn search(s: &mut Session, v: Search) -> CmdResult {
    let Some(query) = v.query else { return Ok(answered(s)) };
    let text: String = query.trim().chars().take(MAX_QUESTION).collect();
    (s.vault_map.question, s.embeddings.asked) = (None, None);
    if text.is_empty() {
        return Ok(answered(s));
    }
    let map = vault_map::current(s)?;
    vault_map::place_by_words(s, &map, text.clone());
    if !map.model().is_empty() {
        // The model reads the question too: here and now, or on the window's thread for it, which places it better
        // in a moment.
        s.embeddings.asked = Some(text);
        if !s.vault_map.background {
            vault_map::current(s)?;
        }
    }
    Ok(answered(s))
}

/// The question on the map and what answers it.
fn answered(s: &Session) -> Value {
    let Some(q) = &s.vault_map.question else { return json!({"found": false, "near": []}) };
    json!({
        "found": true,
        "query": q.text,
        "x": short(q.spot.at.0, 1), "y": short(q.spot.at.1, 1), "around": short(q.spot.around, 1),
        "region": q.spot.region, "words": q.words,
        "near": q.near.iter().map(|(p, w)| json!({"path": p, "near": short(*w, 2)})).collect::<Vec<_>>(),
    })
}

/// Two notes with a link between them, whichever holds it.
fn are_linked(s: &Session, a: &pyrite_model::VaultPath, b: &str) -> bool {
    let Ok(b) = pyrite_model::VaultPath::new(b) else { return false };
    let from = |x: &pyrite_model::VaultPath, y| s.graph.incoming.get(x).is_some_and(|sources| sources.contains(y));
    from(a, &b) || from(&b, a)
}

fn related(s: &mut Session, v: Related) -> CmdResult {
    let note = active_or(s, v.path.as_deref())?;
    let limit = v.limit.unwrap_or(10).min(MAX_RELATED);
    let map = vault_map::current(s)?;
    let own = read(s, note.as_str());
    let near = |linked: bool| {
        let wanted =
            |j: usize| map.notes.get(j).is_some_and(|n| n.id != note.as_str() && are_linked(s, &note, &n.id) == linked);
        match map.find(note.as_str()) {
            Some(i) => map.nearest(i, limit, wanted),
            // Too new for the map, or left out of it: by what it says now.
            None => {
                let near = own.as_ref().map(|r| map.nearest_to(&r.text(), MAX_RELATED * 2)).unwrap_or_default();
                near.into_iter().filter(|(j, _)| wanted(*j as usize)).take(limit).collect()
            }
        }
    };
    let told = |(j, w): &(u32, f32), linked: bool| {
        let id = &map.notes.get(*j as usize)?.id;
        let words = own.as_ref().zip(read(s, id)).map(|(a, b)| map.shared(&a.text(), &b.text(), WORDS_TOLD));
        Some(json!({"path": id, "near": short(*w, 2), "linked": linked, "words": words.unwrap_or_default()}))
    };
    let mut out: Vec<Value> = Vec::new();
    for linked in [false, true] {
        out.extend(near(linked).iter().filter(|(_, w)| *w >= vault_map::LEAST_NEAR).filter_map(|n| told(n, linked)));
    }
    Ok(json!({"path": note.as_str(), "related": out}))
}

/// A note's text taken apart, as the map reads it.
fn read(s: &Session, path: &str) -> Option<pyrite_atlas::Read> {
    let file = s.vault_root.as_ref()?.join(path);
    io::read_text(&s.access, &file, pyrite_model::MAX_DOC_BYTES).ok().map(|t| vault_map::fields(path, &t))
}

fn show_related(s: &mut Session, _: NoParams) -> CmdResult {
    s.workspace.right_view = RightView::Related;
    s.workspace.right_sidebar = true;
    Ok(json!({"workspace": s.workspace, "note": active_note(s)}))
}
