//! Who is near whom: the notes that point the most the same way. Every pair is compared, which no
//! index does better for a vault: 20,000 notes are 200 million short products, half a second of
//! one core, and the answer is exact, so the same everywhere.

use pyrite_geom::parallel;

use crate::weigh::Vector;

/// Neighbours a note is placed by.
pub const NEIGHBOURS: usize = 15;

/// A note, by its place in the list, and how near it is: 1 the same subject, 0 nothing in common.
pub type Near = (u32, f32);

/// How much two notes point the same way.
#[inline]
pub fn alike(a: &Vector, b: &Vector) -> f32 {
    // Eight sums side by side, which the processor works out at once.
    let mut sums = [0.0f32; 8];
    for (x, y) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        for ((s, x), y) in sums.iter_mut().zip(x).zip(y) {
            *s += x * y;
        }
    }
    sums.iter().sum()
}

/// Whether a vector points nowhere (a note that says nothing).
pub fn is_blank(v: &Vector) -> bool {
    v.iter().all(|x| *x == 0.0)
}

/// The `count` notes the nearest to `to`, the nearest first, among those `wanted`.
pub fn nearest(vectors: &[Vector], to: &Vector, count: usize, wanted: impl Fn(usize) -> bool) -> Vec<Near> {
    let mut best: Vec<Near> = Vec::with_capacity(count + 1);
    for (i, v) in vectors.iter().enumerate() {
        let sim = alike(v, to);
        let worst = if best.len() < count { 0.0 } else { best.last().map_or(0.0, |b| b.1) };
        // (An equal one comes after: the order of the notes decides.)
        if !(sim > worst && wanted(i)) {
            continue;
        }
        let Ok(id) = u32::try_from(i) else { break };
        let at = best.partition_point(|b| b.1 >= sim);
        best.insert(at, (id, sim));
        best.truncate(count);
    }
    best
}

/// Each note's [`NEIGHBOURS`] nearest. None for a note that says nothing, and it is nobody's.
pub fn all_nearest(vectors: &[Vector]) -> Vec<Vec<Near>> {
    let every: Vec<usize> = (0..vectors.len()).collect();
    parallel::map(&every, &|i: &usize| {
        vectors.get(*i).map(|v| nearest(vectors, v, NEIGHBOURS, |j| j != *i)).unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weigh::{DIMS, unit};

    fn at(angle: f32) -> Vector {
        let mut v = [0.0; DIMS];
        (v[0], v[1]) = (angle.cos(), angle.sin());
        unit(v)
    }

    #[test]
    fn the_nearest_come_first_and_a_blank_note_is_near_nobody() {
        let v = [at(0.0), at(0.5), at(0.1), [0.0; DIMS], at(1.2)];
        let near = all_nearest(&v);
        assert_eq!(near[0].iter().map(|n| n.0).collect::<Vec<_>>(), [2, 1, 4]);
        assert!(near[3].is_empty());
        assert!(near.iter().flatten().all(|n| n.0 != 3));
        assert_eq!(nearest(&v, &at(0.45), 1, |i| i != 1)[0].0, 2);
    }
}
