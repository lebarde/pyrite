//! Where the notes' directions come from: their own words ([`Basis`]), or vectors made elsewhere, by a
//! model that knows languages ([`Given`]).
//!
//! **A port, not a source.** Nothing here asks a model anything: vectors are handed over, one per note, with the
//! model's name, and the map is drawn from them as it is from words. They are first brought to as
//! many directions as the words' ([`DIMS`]), those the vault spreads in the most: a model's vectors
//! all lean the same way, which would make every note near every other.
//!
//! **Some may be missing** (a new note, an edited one): a note without its vector stands among the notes whose
//! words are the nearest to its own, until it comes.

use std::sync::Arc;

use pyrite_geom::parallel;

use crate::matrix::Sparse;
use crate::near;
use crate::weigh::{Bag, Basis, DIMS, Vector, directions, unit};

/// Longest vector taken.
pub const MAX_LENGTH: usize = 8192;
/// Notes whose words stand for a vector that is missing.
const STAND_INS: usize = 5;

/// The notes' vectors, made by a model.
pub struct Given<'a> {
    /// The model's name: vectors of two models can't be compared.
    pub model: &'a str,
    /// The vector of a note, by its place in the list; `None` when there is none yet. All of one length:
    /// one that isn't as long as the first is left out.
    pub of: &'a (dyn Fn(usize) -> Option<Vec<f32>> + Sync),
}

/// What turns a text into a direction among the notes.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Space {
    /// By its words.
    pub basis: Arc<Basis>,
    /// By a model's vectors, when they were given.
    pub other: Option<Arc<Other>>,
}

/// A model's vectors, brought to the map's directions.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Other {
    pub model: String,
    /// Their middle, taken out of each.
    pub mean: Vec<f32>,
    /// Which way each of their numbers points.
    pub ways: Vec<Vector>,
}

/// The notes' directions.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Directions {
    /// Those the map is drawn from.
    pub own: Vec<Vector>,
    /// Those of their words when `own` come from elsewhere (else empty): what a text without a vector is
    /// compared to.
    pub words: Vec<Vector>,
}

impl Space {
    /// The space of these notes, and each one's direction in it.
    pub fn learn(bags: &[Bag], given: Option<&Given>) -> (Space, Directions) {
        let basis = Arc::new(Basis::learn(bags));
        let words: Vec<Vector> = parallel::map(bags, &|b: &Bag| basis.vector(b));
        let Some(given) = given else {
            return (Space { basis, other: None }, Directions { own: words, words: Vec::new() });
        };
        let raw: Vec<Option<Vec<f32>>> = (0..bags.len()).map(|i| (given.of)(i).filter(|v| is_sound(v))).collect();
        let length = raw.iter().flatten().map(Vec::len).next().unwrap_or(0);
        let (mean, table) = centred(&raw, length);
        let keys: Vec<u64> = (0..length as u64).map(crate::words::mix).collect();
        let other = Other { model: given.model.to_string(), mean, ways: directions(&table, &keys) };
        let known: Vec<Option<Vector>> = raw.iter().map(|v| other.reduced(v.as_ref()?)).collect();
        let every: Vec<usize> = (0..known.len()).collect();
        let own = parallel::map(&every, &|i: &usize| match (known.get(*i), words.get(*i)) {
            (Some(Some(v)), _) => *v,
            (_, Some(w)) => stand_in(&words, w, |j| known.get(j).and_then(Option::as_ref)),
            _ => [0.0; DIMS],
        });
        (Space { basis, other: Some(Arc::new(other)) }, Directions { own, words })
    }

    pub fn model(&self) -> &str {
        self.other.as_ref().map_or("", |o| &o.model)
    }

    /// The direction of a model's vector; `None` for another model's, or without a model.
    pub fn reduced(&self, vector: &[f32]) -> Option<Vector> {
        self.other.as_ref()?.reduced(vector)
    }

    /// The direction, among these notes, of a text whose words point this way.
    pub fn among(&self, words: &Vector, notes: &Directions) -> Vector {
        if self.other.is_none() { *words } else { stand_in(&notes.words, words, |j| notes.own.get(j)) }
    }
}

impl Other {
    fn reduced(&self, vector: &[f32]) -> Option<Vector> {
        if vector.len() != self.mean.len() || !is_sound(vector) {
            return None;
        }
        let long = length(vector);
        let mut out = [0.0f32; DIMS];
        for ((x, m), way) in vector.iter().zip(&self.mean).zip(&self.ways) {
            let x = x / long - m;
            out.iter_mut().zip(way).for_each(|(o, w)| *o += x * w);
        }
        Some(unit(out))
    }
}

pub(crate) fn length(vector: &[f32]) -> f32 {
    vector.iter().map(|x| x * x).sum::<f32>().sqrt()
}

/// Whether a vector can be used: numbers, not all zero, not too many.
pub fn is_sound(vector: &[f32]) -> bool {
    let long = length(vector);
    (1..=MAX_LENGTH).contains(&vector.len()) && long.is_finite() && long > 1e-12
}

/// The vectors at length 1 less their middle, as a table; and that middle.
fn centred(raw: &[Option<Vec<f32>>], long: usize) -> (Vec<f32>, Sparse) {
    let sound = || raw.iter().flatten().filter(|v| v.len() == long);
    let count = sound().count().max(1) as f64;
    let mut sum = vec![0.0f64; long];
    for v in sound() {
        let by = f64::from(length(v));
        sum.iter_mut().zip(v).for_each(|(s, x)| *s += f64::from(*x) / by);
    }
    let mean: Vec<f32> = sum.iter().map(|s| (s / count) as f32).collect();
    let row = |v: &Vec<f32>| -> Vec<(u32, f32)> {
        let by = length(v);
        (0u32..).zip(v.iter().zip(&mean).map(|(x, m)| x / by - m)).collect()
    };
    let table = Sparse::new(sound().map(row), long);
    (mean, table)
}

/// The middle of the directions (`own`) of the notes whose `words` are the nearest to `to`.
fn stand_in<'a>(words: &[Vector], to: &Vector, own: impl Fn(usize) -> Option<&'a Vector>) -> Vector {
    let near = near::nearest(words, to, STAND_INS, |j| own(j).is_some());
    let mut out = [0.0f32; DIMS];
    for (j, w) in near {
        if let Some(v) = own(j as usize) {
            out.iter_mut().zip(v).for_each(|(o, x)| *o += x * w);
        }
    }
    unit(out)
}
