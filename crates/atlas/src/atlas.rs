//! The map itself: drawn whole the first time, then kept up with the notes that change.
//!
//! **People learn a map by heart**, so it moves as little as it can. A note edited is read again and
//! goes elsewhere only if its subject did; no other note moves (`Atlas::updated`). When much of the
//! vault has changed since it was drawn (`crate::update`) it is drawn again, starting from the places it had:
//! the continents breathe, they don't change seas.

use pyrite_geom::parallel;

use crate::coast::Land;
use crate::given::{Directions, Given, Space};
use crate::names::Written;
use crate::near::{self, Near};
use crate::place::{self, Before, Place, ROOM, Ties, among, aside, spiral};
use crate::settle;
use crate::weigh::{Bag, Text, Vector, bag};

/// Most notes on a map.
pub const MAX_NOTES: usize = 20_000;
/// The colours regions take ([`Region::hue`]).
pub const HUES: u8 = 8;
/// Notes read together, by one core.
const BATCH: usize = 128;

/// A note's text, taken apart ([`Text`], owned).
#[derive(Clone, Debug, Default)]
pub struct Read {
    /// Its name.
    pub title: String,
    /// Its tags, without `#`.
    pub tags: Vec<String>,
    /// Its headings, one per line.
    pub headings: String,
    /// The rest, without what isn't language.
    pub body: String,
}

impl Read {
    /// As the words are counted in it.
    pub fn text(&self) -> Text<'_> {
        Text { title: &self.title, tags: &self.tags, headings: &self.headings, body: &self.body }
    }
}

/// A note on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// What names it (its path).
    pub id: String,
    /// What its file was when it was read: another value, and it is read again.
    pub stamp: u64,
    /// Where it is.
    pub at: Place,
    /// Its region, in [`Atlas::regions`]; `None` at sea: alone in its kind, or saying nothing.
    pub region: Option<u16>,
    /// Its part of the region, in [`Region::parts`].
    pub part: Option<u16>,
    /// It changed since the map was drawn whole.
    pub(crate) changed: bool,
}

/// Where a name is written, and what it says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Named {
    /// The words that set it apart, the most telling first.
    pub words: Vec<String>,
    /// Its notes.
    pub notes: usize,
    /// The middle of them.
    pub middle: Place,
}

/// A region: notes that speak of the same things.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    /// Its name and its size.
    pub named: Named,
    /// Its colour, 0 to [`HUES`] - 1: not that of the regions around it.
    pub hue: u8,
    /// The smaller subjects in it, when it is big enough to have some.
    pub parts: Vec<Named>,
}

/// A map of the vault.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Atlas {
    /// The notes, in the order of their names.
    pub notes: Vec<Note>,
    /// The regions, the biggest first (when the map was drawn).
    pub regions: Vec<Region>,
    /// The land of each region.
    pub lands: Vec<Land>,
    /// What turns a text into a direction, and each note's.
    pub(crate) space: Space,
    pub(crate) vectors: Directions,
    /// Notes that left since the map was drawn whole.
    pub(crate) gone: usize,
}

/// Reads a note, by its place in the list; `None` when it can't be.
pub type Reader<'a> = &'a (dyn Fn(usize) -> Option<Read> + Sync);
/// Told how far along the work is (0 to 1); `false` gives up.
pub type Go<'a> = &'a (dyn Fn(f32) -> bool + Sync);

impl Atlas {
    /// The map of these notes (what names each, in order, and its stamp), from the one `before` when
    /// there was one: a small change is worked in, a large one has it drawn again. `given`: the notes'
    /// vectors, when they come from elsewhere than their words. `None`: told to give up.
    pub fn of(
        list: &[(String, u64)],
        read: Reader,
        given: Option<&Given>,
        before: Option<&Atlas>,
        go: Go,
    ) -> Option<Atlas> {
        let list = list.get(..MAX_NOTES.min(list.len())).unwrap_or(list);
        // Vectors from elsewhere, or no longer: another way to see the vault, so another map.
        let before = before.filter(|b| b.model() == given.map_or("", |g| g.model));
        match before {
            Some(b) if !b.is_worn_by(list) => Some(b.updated(list, read, given)),
            _ => Atlas::drawn(list, read, given, before, go),
        }
    }

    /// Where note `id` is in [`Atlas::notes`].
    pub fn find(&self, id: &str) -> Option<usize> {
        self.notes.binary_search_by(|n| n.id.as_str().cmp(id)).ok()
    }

    /// How many notes changed, came or left since the map was drawn whole.
    pub fn changes(&self) -> usize {
        self.gone + self.notes.iter().filter(|n| n.changed).count()
    }

    /// The model the notes' vectors come from; empty when it is their words.
    pub fn model(&self) -> &str {
        self.space.model()
    }

    /// The map drawn whole.
    fn drawn(
        list: &[(String, u64)],
        read: Reader,
        given: Option<&Given>,
        before: Option<&Atlas>,
        go: Go,
    ) -> Option<Atlas> {
        let (bags, written) = read_all(list.len(), read);
        go(0.0).then_some(())?;
        let (space, vectors) = Space::learn(&bags, given);
        go(0.0).then_some(())?;
        let near = near::all_nearest(&vectors.own);
        let ties = place::ties(&near);
        let start = before.and_then(|b| b.starts(list, &near));
        // The notes that say nothing are no part of the drawing: they would be pushed to its edge.
        let mut atlas = Atlas { space, vectors, ..Atlas::default() };
        let group = atlas.name_regions(&bags, &ties, &written);
        let own: Vec<Option<u16>> = group.iter().map(|g| g.0).collect();
        let at = place_said(&atlas.vectors.own, &place::held(&ties, &own), &own, start.as_deref(), go)?;
        atlas.notes = list
            .iter()
            .zip(&at)
            .zip(group)
            .map(|(((id, stamp), at), (region, part))| Note {
                id: id.clone(),
                stamp: *stamp,
                at: *at,
                region,
                part,
                changed: false,
            })
            .collect();
        atlas.measure();
        atlas.colour(before);
        Some(atlas)
    }

    /// The places of the map before, for the notes of a list, and whether each still says what it said; a new
    /// note's is that of its nearest one. `None` when too few were on it to start from them.
    fn starts(&self, list: &[(String, u64)], near: &[Vec<Near>]) -> Option<Vec<Before>> {
        let old = |(id, stamp): &(String, u64)| {
            let note = self.find(id).and_then(|i| self.notes.get(i))?;
            Some((note.at, note.stamp == *stamp && !note.changed))
        };
        let known: Vec<Option<Before>> = list.iter().map(old).collect();
        if known.iter().flatten().count() * 2 < list.len() {
            return None;
        }
        let place = |(i, before): (usize, &Option<Before>)| {
            let beside = || near.get(i)?.iter().find_map(|(j, _)| known.get(*j as usize).copied().flatten());
            // (Not on it: two notes in one place would never part.)
            let new = || (aside(beside().map_or((0.0, 0.0), |b| b.0), i), false);
            before.unwrap_or_else(new)
        };
        Some(known.iter().enumerate().map(place).collect())
    }
}

/// Every note's words, and how they were written; read in batches, each by one core.
fn read_all(count: usize, read: Reader) -> (Vec<Bag>, Vec<Written>) {
    let every: Vec<usize> = (0..count).collect();
    let batches: Vec<&[usize]> = every.chunks(BATCH).collect();
    let done = parallel::map_from(&batches, 2, &|batch: &&[usize]| {
        let mut written = Written::default();
        let bags: Vec<Bag> = batch
            .iter()
            .map(|i| read(*i).map(|r| bag(&r.text(), |w, k| written.add(w, k))).unwrap_or_default())
            .collect();
        (bags, written)
    });
    let (bags, written): (Vec<Vec<Bag>>, Vec<Written>) = done.into_iter().unzip();
    (bags.into_iter().flatten().collect(), written)
}

/// [`place::place`] for the notes that say something, then [`settle::settled`]; the others under the map.
fn place_said(
    vectors: &[Vector],
    ties: &Ties,
    group: &[Option<u16>],
    start: Option<&[Before]>,
    go: Go,
) -> Option<Vec<Place>> {
    let said: Vec<usize> = vectors.iter().enumerate().filter(|(_, v)| !near::is_blank(v)).map(|(i, _)| i).collect();
    let own: Vec<Vector> = said.iter().filter_map(|i| vectors.get(*i)).copied().collect();
    let start: Option<Vec<Before>> = start.map(|s| said.iter().filter_map(|i| s.get(*i)).copied().collect());
    let placed = place::place(&own, &among(ties, &said), start.as_deref(), go)?;
    let group: Vec<Option<u16>> = said.iter().map(|i| group.get(*i).copied().flatten()).collect();
    let placed = settle::settled(placed, &group);
    let bottom = placed.iter().map(|p| p.1).fold(0.0f32, f32::max);
    let mut out: Vec<Option<Place>> = vec![None; vectors.len()];
    for (i, p) in said.iter().zip(placed) {
        if let Some(o) = out.get_mut(*i) {
            *o = Some(p);
        }
    }
    let mut blank = 0usize..;
    let mut raft = || spiral((0.0, bottom + 6.0 * ROOM), 2 * blank.next().unwrap_or(0));
    Some(out.into_iter().map(|p| p.unwrap_or_else(&mut raft)).collect())
}
