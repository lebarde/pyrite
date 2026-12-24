//! The vault's map ([`crate::vault_map`]) as commands: the graph laid out by subject, the regions, a
//! question placed among the notes, the notes nearest to one, and the door for vectors made elsewhere.

use pyrite_atlas::{Atlas, Named, Region, Text};
use serde_json::{Value, json};

use super::graph::{active_note, active_or};
use super::graph_settings::answer;
use crate::graph_view::settings::GraphLayout;
use crate::params::{FilePath, NoParams};
use crate::shows::Shows;
use crate::vault_map::{self, Question};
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
        /// The question's own vector, when the map is drawn from a model's (`map.setSource`).
        vector: Option<Vec<f64>>,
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

params! {
    pub struct Missing {
        /// The model's name.
        model: String,
        /// At most 1000.
        limit: Option<usize> = 100,
    }
}

params! {
    /// A note's vector.
    pub struct NoteVector {
        path: FilePath,
        /// What it was made from, as `map.missingVectors` gave it.
        of: String,
        vector: Vec<f64>,
    }
}

params! {
    pub struct Give {
        /// The model's name.
        model: String,
        /// At most 1000 at once.
        notes: Vec<NoteVector>,
    }
}

params! {
    pub struct Source {
        /// A model whose vectors were given; empty: the notes' own words.
        model: String,
    }
}

/// Most vectors taken or asked for at once.
const MAX_AT_ONCE: usize = 1000;
/// Most notes of each kind in an answer of `link.related`.
const MAX_RELATED: usize = 50;
/// Notes that answer a question.
const ANSWERS: usize = 12;
/// Notes less near than this share nothing worth telling.
const LEAST_NEAR: f32 = 0.15;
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
        CommandSpec::new("map.missingVectors", "Notes Without Vectors", place, missing_vectors)
            .not_in_palette()
            .note("experimental: the notes a model gave no vector for since they changed, with the text to turn into one")
            .example(r#"{"model": "my-embeddings"}"#)
            .when(needs_vault)
            .keeps_document(),
        CommandSpec::new("map.giveVectors", "Give Notes Their Vectors", place, give_vectors)
            .not_in_palette()
            .note("experimental: vectors made outside Pyrite, kept in the user's cache folder for each model; Pyrite asks no model for them")
            .example(r#"{"model": "my-embeddings", "notes": []}"#)
            .when(needs_vault)
            .keeps_document(),
        CommandSpec::new("map.setSource", "Map Source", place, set_source)
            .not_in_palette()
            .note("experimental: what the map is drawn from, the notes' words or the vectors given for a model")
            .example(r#"{"model": ""}"#)
            .when(needs_vault)
            .keeps_document(),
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

fn numbers(vector: &[f64]) -> Vec<f32> {
    vector.iter().map(|x| *x as f32).collect()
}

fn search(s: &mut Session, v: Search) -> CmdResult {
    let Some(query) = v.query else { return Ok(answered(s)) };
    let text: String = query.trim().chars().take(MAX_QUESTION).collect();
    s.vault_map.question = None;
    if text.is_empty() {
        return Ok(answered(s));
    }
    let map = vault_map::current(s)?;
    let mut near = match &v.vector {
        Some(vector) => map.nearest_to_given(&numbers(vector), ANSWERS),
        None => map.nearest_to(&Text { body: &text, ..Text::default() }, ANSWERS),
    };
    near.retain(|(_, w)| *w >= LEAST_NEAR);
    if near.is_empty() {
        near = that_say(s, &map, &text);
    }
    if let Some(spot) = map.spot(&near) {
        let path = |(i, w): &(u32, f32)| Some((map.notes.get(*i as usize)?.id.clone(), *w));
        let words = spot.region.and_then(|r| map.regions.get(usize::from(r))).map(|r| r.named.words.clone());
        let near = near.iter().filter_map(path).collect();
        s.vault_map.question = Some(Question { text, spot, words: words.unwrap_or_default(), near });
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

/// The notes that hold a question's words, when those are too rare to have a place of their own on the map (a
/// name one note alone says).
fn that_say(s: &mut Session, map: &Atlas, text: &str) -> Vec<(u32, f32)> {
    let found = s.run("search.global", &json!({"query": text})).unwrap_or_default();
    let notes = found.get("results").and_then(Value::as_array).cloned().unwrap_or_default();
    let place = |n: &Value| u32::try_from(map.find(n.get("path")?.as_str()?)?).ok();
    notes.iter().filter_map(place).take(ANSWERS).map(|i| (i, 1.0)).collect()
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
        out.extend(near(linked).iter().filter(|(_, w)| *w >= LEAST_NEAR).filter_map(|n| told(n, linked)));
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

fn missing_vectors(s: &mut Session, v: Missing) -> CmdResult {
    vault_map::missing(s, &v.model, v.limit.unwrap_or(100).min(MAX_AT_ONCE))
}

fn give_vectors(s: &mut Session, v: Give) -> CmdResult {
    if v.notes.len() > MAX_AT_ONCE {
        return Err(CmdError::Params(format!("at most {MAX_AT_ONCE} vectors at once")));
    }
    let notes = v.notes.into_iter().map(|n| (n.path.to_string(), n.of, numbers(&n.vector))).collect();
    vault_map::give(s, &v.model, notes)
}

fn set_source(s: &mut Session, v: Source) -> CmdResult {
    let vectors = vault_map::use_model(s, &v.model)?;
    let mut out = answer(s, true)?;
    if let Some(o) = out.as_object_mut() {
        o.insert("vectors".into(), vectors.into());
    }
    Ok(out)
}
