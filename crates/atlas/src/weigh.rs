//! What a note is about, in numbers: each word weighed by where it stands and how rare it is, then the
//! thousands of words brought down to a few dozen directions ([`DIMS`]).
//!
//! **Rarity** (TF-IDF): a word of every note tells none from another; one of a few notes brings them
//! together. **Fewer directions** (a truncated singular value decomposition: latent semantic
//! analysis, Deerwester and others, 1990): words met in the same notes come to point the same
//! way, so two notes that say *oven* and *dough* are near though they share neither word. That is all
//! the map knows of meaning, and it learns it from the vault alone: two words never met near each
//! other, `four` and `oven`, stay strangers.
//!
//! **The same on every machine**: the words are taken in the order of their numbers, the first
//! guess is drawn from those numbers, and `crate::matrix` adds in a fixed order.

use std::collections::HashMap;

use crate::matrix::{self, Row, Sparse, WIDE};
use crate::words::{self, Key};

/// Directions a note's subject is told in, at most.
pub const DIMS: usize = 64;
/// A note's subject: a direction, of length 1 (or 0 for a note that says nothing).
pub type Vector = [f32; DIMS];

/// What a word counts in a title, a tag, a heading, the text.
const IN_TITLE: f32 = 2.0;
const IN_TAG: f32 = 3.0;
const IN_HEADING: f32 = 2.0;
const IN_BODY: f32 = 1.0;
/// Words of a note that count, the heaviest: a note is told by a few hundred.
const MOST_WORDS: usize = 400;
/// Words of the vault that count, those in the most notes.
pub(crate) const MOST_KEYS: usize = 60_000;
/// A word in more of the notes than this says nothing of any (in a vault of [`FEW`] notes or more).
const EVERYWHERE: f32 = 0.4;
const FEW: usize = 40;
/// Directions for a vault, by the square root of its notes: more would tell its few notes apart by words
/// that mean nothing, fewer would mix its subjects. (Measured, `docs/semantic-map.md`; it also decides
/// whether notes in two languages meet.)
const DIMS_FOR_NOTES: f64 = 1.2;
const LEAST_DIMS: f64 = 8.0;
/// Passes that sharpen the directions: beyond, the map no longer changes.
const PASSES: usize = 5;
const _: () = assert!(DIMS <= WIDE);

/// What a note's text gives to weigh.
#[derive(Clone, Copy, Debug, Default)]
pub struct Text<'a> {
    /// Its name.
    pub title: &'a str,
    /// Its tags, without `#`.
    pub tags: &'a [String],
    /// Its headings, one per line.
    pub headings: &'a str,
    /// The rest, without what isn't language: code, addresses.
    pub body: &'a str,
}

/// The words of a note, each with how much it is said there; in the order of their numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bag(pub Vec<(Key, f32)>);

/// Count a note's words. `seen` is told each as it is written (what names a region needs).
pub fn bag<'a>(text: &Text<'a>, mut seen: impl FnMut(&'a str, Key)) -> Bag {
    let mut said: HashMap<Key, f32> = HashMap::new();
    let mut count = |part: &'a str, weight: f32| {
        words::each(part, |w, k| {
            *said.entry(k).or_default() += weight;
            seen(w, k);
        });
    };
    count(text.title, IN_TITLE);
    count(text.headings, IN_HEADING);
    count(text.body, IN_BODY);
    for tag in text.tags {
        count(tag, IN_TAG);
    }
    // A tag gathers its notes by itself, whatever its words.
    for tag in text.tags {
        said.insert(words::hash(&format!("#{}", tag.to_lowercase())), IN_TAG);
    }
    let mut out: Vec<(Key, f32)> = said.into_iter().collect();
    if out.len() > MOST_WORDS {
        out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        out.truncate(MOST_WORDS);
    }
    out.sort_by_key(|(k, _)| *k);
    // Said ten times isn't ten times more about it.
    for (_, n) in &mut out {
        *n = 1.0 + libm::logf(*n);
    }
    Bag(out)
}

/// The vault's words, how rare each is, and which way it points: what turns a text into a direction.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Basis {
    /// The words, in the order of their numbers.
    pub(crate) keys: Vec<Key>,
    /// How rare each is.
    pub(crate) rare: Vec<f32>,
    /// Where each points.
    pub(crate) ways: Vec<Vector>,
}

impl Basis {
    /// The basis of a vault of these notes.
    pub fn learn(bags: &[Bag]) -> Basis {
        let (keys, rare) = rarity(bags);
        let mut basis = Basis { keys, rare, ways: Vec::new() };
        let table = Sparse::new(bags.iter().map(|b| basis.weighed(b)), basis.keys.len());
        basis.ways = directions(&table, &basis.keys);
        basis
    }

    /// How many words it knows.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Whether it knows no word.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// How rare a word is; `None` when it doesn't count.
    pub fn rarity(&self, key: Key) -> Option<f32> {
        self.keys.binary_search(&key).ok().and_then(|i| self.rare.get(i)).copied()
    }

    /// A note's row: its words that count, by their place in `keys`, the whole of length 1.
    pub(crate) fn weighed(&self, bag: &Bag) -> Vec<(u32, f32)> {
        let mut row: Vec<(u32, f32)> = bag
            .0
            .iter()
            .filter_map(|(k, n)| {
                let i = self.keys.binary_search(k).ok()?;
                Some((u32::try_from(i).ok()?, n * self.rare.get(i)?))
            })
            .collect();
        let long = row.iter().map(|(_, v)| v * v).sum::<f32>().sqrt();
        if long > 0.0 {
            row.iter_mut().for_each(|(_, v)| *v /= long);
        }
        row
    }

    /// Which way a text points.
    pub fn vector(&self, bag: &Bag) -> Vector {
        let mut out = [0.0f32; DIMS];
        for (i, v) in self.weighed(bag) {
            for (o, w) in out.iter_mut().zip(self.ways.get(i as usize).into_iter().flatten()) {
                *o += v * w;
            }
        }
        unit(out)
    }
}

/// `v` brought to length 1; zeros when it points nowhere.
pub fn unit(mut v: Vector) -> Vector {
    let long = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if long.is_finite() && long > 1e-6 {
        v.iter_mut().for_each(|x| *x /= long);
        v
    } else {
        [0.0; DIMS]
    }
}

/// The words that count, in order, and how rare each is.
fn rarity(bags: &[Bag]) -> (Vec<Key>, Vec<f32>) {
    let mut notes: HashMap<Key, u32> = HashMap::new();
    for (k, _) in bags.iter().flat_map(|b| &b.0) {
        *notes.entry(*k).or_default() += 1;
    }
    let total = bags.len();
    let most = if total < FEW { f32::INFINITY } else { total as f32 * EVERYWHERE };
    // A word of one note relates it to no other.
    let mut kept: Vec<(Key, u32)> = notes.into_iter().filter(|(_, n)| *n >= 2 && *n as f32 <= most).collect();
    if kept.len() > MOST_KEYS {
        kept.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        kept.truncate(MOST_KEYS);
    }
    kept.sort_by_key(|(k, _)| *k);
    let rare = |n: u32| libm::logf((total as f32 + 1.0) / n as f32);
    // (A little more than its logarithm: the usual measure leaves too much to the words of half the notes.)
    kept.into_iter().map(|(k, n)| (k, rare(n) * rare(n).sqrt())).unzip()
}

/// Which way each word points: the directions the notes spread in the most (subspace iteration, Halko,
/// Martinsson and Tropp, 2011).
pub(crate) fn directions(table: &Sparse, keys: &[Key]) -> Vec<Vector> {
    if keys.is_empty() {
        return Vec::new();
    }
    let turned_table = table.transposed();
    // The first guess is each word's own, drawn from its number: a word more in the vault doesn't
    // change the others'.
    let guess = |key: &Key| -> Row {
        std::array::from_fn(|j| if words::mix(key.wrapping_add(j as u64)) & 1 == 0 { 1.0 } else { -1.0 })
    };
    let mut ways: Vec<Row> = matrix::squared(&keys.iter().map(guess).collect::<Vec<_>>());
    for _ in 0..PASSES {
        ways = matrix::squared(&turned_table.times(&table.times(&ways)));
    }
    let (turn, _) = matrix::stretches(&matrix::gram(&table.times(&ways)));
    let ways = matrix::turned(&ways, &turn);
    let dims = (DIMS_FOR_NOTES * (table.rows() as f64).sqrt()).clamp(LEAST_DIMS, DIMS as f64) as usize;
    ways.iter().map(|row| std::array::from_fn(|j| row.get(j).filter(|_| j < dims).map_or(0.0, |v| *v as f32))).collect()
}
