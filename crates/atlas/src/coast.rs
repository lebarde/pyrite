//! The land under the notes: which part of the map each region holds, and the line of its coast.
//!
//! **A height at every point.** Each note raises the ground around it, for its region (`REACH`). Where the
//! whole is above the sea (`SEA`) there is land, and it is the region's that raised it the most.
//! So a coast is smooth by nature, two regions that touch share one border, and an island far from its
//! continent is still its colour. A region's own height (`Field::own`) is above zero on its land and
//! under it elsewhere: its coast is where it crosses zero, found between the points of a grid
//! (marching squares) fine enough for the eye to see a curve.
//!
//! **Only what is near counts**: a note's hill ends at `REACH`, so a note more or less changes the
//! coast around it and nowhere else.

use std::collections::BTreeMap;

use pyrite_geom::parallel;

use crate::place::Place;

/// How far a note raises the ground, in the graph's units (dots stand some 16 apart).
const REACH: f32 = 56.0;
/// The height of the sea: about that of a lone note at a third of its reach, so that one note alone is a
/// small island and two neighbours share theirs.
const SEA: f32 = 0.62;
/// Between two points of the grid; more for a wide map ([`MOST_POINTS`]).
const STEP: f32 = 5.0;
/// Points of the grid at most.
const MOST_POINTS: usize = 400_000;
/// Smallest piece of coast drawn, in points of its line.
const LEAST_COAST: usize = 6;

/// The land of one region.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Land {
    /// Its surface, in triangles.
    pub surface: Vec<[Place; 3]>,
    /// The lines around it, each closed (its last point is joined to its first): coasts, borders, lakes.
    pub coasts: Vec<Vec<Place>>,
}

/// A grid over the map, and the height each region gives each of its points.
struct Field {
    origin: Place,
    step: f32,
    across: usize,
    down: usize,
    /// For each point, the regions that raise it, the highest first.
    heights: Vec<Vec<(u16, f32)>>,
}

/// The land of each region (as many as `count`), from where the notes are and whose they are.
pub fn lands(dots: &[(Place, u16)], count: usize) -> Vec<Land> {
    let Some(field) = Field::new(dots) else { return vec![Land::default(); count] };
    let regions: Vec<u16> = (0..count).filter_map(|r| u16::try_from(r).ok()).collect();
    parallel::map_from(&regions, 2, &|r: &u16| field.land(*r))
}

/// A bell that ends: 1 on the note, 0 at its reach, flat at both.
fn hill(d2: f32) -> f32 {
    let t = 1.0 - d2 / (REACH * REACH);
    if t <= 0.0 { 0.0 } else { t * t * t }
}

impl Field {
    fn new(dots: &[(Place, u16)]) -> Option<Field> {
        let (first, _) = dots.first()?;
        let (mut low, mut high) = (*first, *first);
        for ((x, y), _) in dots.iter().filter(|((x, y), _)| x.is_finite() && y.is_finite()) {
            low = (low.0.min(*x), low.1.min(*y));
            high = (high.0.max(*x), high.1.max(*y));
        }
        let margin = REACH + STEP * 2.0;
        let (wide, tall) = (high.0 - low.0 + 2.0 * margin, high.1 - low.1 + 2.0 * margin);
        let step = STEP.max((wide * tall / MOST_POINTS as f32).sqrt());
        let count = |length: f32| -> usize { (length / step).ceil().clamp(1.0, MOST_POINTS as f32) as usize + 1 };
        let (across, down) = (count(wide), count(tall));
        let origin = (low.0 - margin, low.1 - margin);
        // Each row of the grid by itself, from the notes near enough: they are sorted by height.
        let mut sorted: Vec<&(Place, u16)> = dots.iter().filter(|((x, y), _)| x.is_finite() && y.is_finite()).collect();
        sorted.sort_by(|a, b| a.0.1.total_cmp(&b.0.1));
        let rows: Vec<usize> = (0..down).collect();
        let heights = parallel::map(&rows, &|j: &usize| row_heights(&sorted, origin, step, across, *j));
        Some(Field { origin, step, across, down, heights: heights.into_iter().flatten().collect() })
    }

    fn at(&self, i: usize, j: usize) -> Place {
        (self.origin.0 + i as f32 * self.step, self.origin.1 + j as f32 * self.step)
    }

    /// How high region `r` stands over the sea and the other regions, under zero where it doesn't.
    fn own(&self, r: u16, i: usize, j: usize) -> f32 {
        let Some(list) = self.heights.get(j * self.across + i).filter(|_| i < self.across) else { return -SEA };
        let mine = list.iter().find(|(k, _)| *k == r).map_or(0.0, |h| h.1);
        let other = list.iter().filter(|(k, _)| *k != r).map(|h| h.1).fold(0.0, f32::max);
        let whole: f32 = list.iter().map(|h| h.1).sum();
        (whole - SEA).min(mine - other)
    }

    /// Marching squares: each square of the grid whose corners aren't all under zero gives a piece of land,
    /// and, when they aren't all above, a piece of coast.
    fn land(&self, r: u16) -> Land {
        let mut surface = Vec::new();
        let mut pieces: Vec<(Edge, Place, Edge)> = Vec::new();
        for j in 0..self.down.saturating_sub(1) {
            // The squares wholly on land, side by side, make one long piece.
            let mut run: Option<usize> = None;
            for i in 0..self.across {
                let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
                let heights = corners.map(|(i, j)| self.own(r, i, j));
                if heights.iter().all(|h| *h > 0.0) {
                    run = run.or(Some(i));
                    continue;
                }
                if let Some(from) = run.take() {
                    let [a, b, c, d] = [(from, j), (i, j), (i, j + 1), (from, j + 1)].map(|(i, j)| self.at(i, j));
                    surface.extend([[a, b, c], [a, c, d]]);
                }
                if heights.iter().any(|h| *h > 0.0) {
                    self.square(corners, heights, &mut surface, &mut pieces);
                }
            }
        }
        Land { surface, coasts: joined(pieces) }
    }

    fn square(
        &self,
        corners: [(usize, usize); 4],
        heights: [f32; 4],
        surface: &mut Vec<[Place; 3]>,
        pieces: &mut Vec<(Edge, Place, Edge)>,
    ) {
        // Around the square, the corners on land and the points where its sides cross the coast.
        let mut around: Vec<(Place, Option<(Edge, bool)>)> = Vec::with_capacity(8);
        let sides =
            corners.iter().zip(&heights).zip(corners.iter().cycle().skip(1).zip(heights.iter().cycle().skip(1)));
        for ((a, ha), (b, hb)) in sides {
            let (pa, pb) = (self.at(a.0, a.1), self.at(b.0, b.1));
            if *ha > 0.0 {
                around.push((pa, None));
            }
            if (*ha > 0.0) != (*hb > 0.0) {
                let t = ha / (ha - hb);
                let p = (pa.0 + (pb.0 - pa.0) * t, pa.1 + (pb.1 - pa.1) * t);
                let edge = if a <= b { (*a, *b) } else { (*b, *a) };
                around.push((p, Some((edge, *ha > 0.0))));
            }
        }
        // (Two corners on land across from each other are joined: the land passes, not the sea.)
        if let Some((first, rest)) = around.split_first() {
            for w in rest.windows(2) {
                if let [b, c] = w {
                    surface.push([first.0, b.0, c.0]);
                }
            }
        }
        // The coast goes from where the walk leaves the land to where it comes back.
        let crossings: Vec<(Place, Edge, bool)> =
            around.iter().filter_map(|(p, e)| e.map(|(e, leaves)| (*p, e, leaves))).collect();
        for (k, (p, e, leaves)) in crossings.iter().enumerate() {
            if *leaves && let Some((_, back, _)) = crossings.get((k + 1) % crossings.len()) {
                pieces.push((*e, *p, *back));
            }
        }
    }
}

/// A side of a square of the grid, by its two ends.
type Edge = ((usize, usize), (usize, usize));

/// The heights of the points of row `j`, from the notes (sorted down the map) within reach.
fn row_heights(sorted: &[&(Place, u16)], origin: Place, step: f32, across: usize, j: usize) -> Vec<Vec<(u16, f32)>> {
    let y = origin.1 + j as f32 * step;
    let from = sorted.partition_point(|d| d.0.1 < y - REACH);
    let mut row: Vec<Vec<(u16, f32)>> = vec![Vec::new(); across];
    for ((dx, dy), r) in sorted.iter().skip(from).take_while(|d| d.0.1 <= y + REACH) {
        let first = ((dx - REACH - origin.0) / step).ceil().max(0.0) as usize;
        let last = ((dx + REACH - origin.0) / step).floor().max(0.0) as usize;
        for i in first..=last.min(across.saturating_sub(1)) {
            let x = origin.0 + i as f32 * step;
            let h = hill((x - dx) * (x - dx) + (y - dy) * (y - dy));
            let Some(cell) = row.get_mut(i).filter(|_| h > 0.0) else { continue };
            match cell.iter_mut().find(|(k, _)| k == r) {
                Some(c) => c.1 += h,
                None => cell.push((*r, h)),
            }
        }
    }
    row
}

/// The pieces of coast put end to end.
fn joined(pieces: Vec<(Edge, Place, Edge)>) -> Vec<Vec<Place>> {
    let mut next: BTreeMap<Edge, (Place, Edge)> = pieces.into_iter().map(|(from, p, to)| (from, (p, to))).collect();
    let mut out = Vec::new();
    while let Some((start, (p, mut to))) = next.pop_first() {
        let mut line = vec![p];
        while to != start {
            let Some((p, further)) = next.remove(&to) else { break };
            line.push(p);
            to = further;
        }
        if line.len() >= LEAST_COAST {
            out.push(line);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Twice the area inside a closed line, signed by the way it turns.
    fn area(line: &[Place]) -> f32 {
        line.iter().zip(line.iter().cycle().skip(1)).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f32>()
    }

    fn surface(land: &Land) -> f32 {
        land.surface.iter().map(|t| area(t).abs()).sum()
    }

    #[test]
    fn a_lone_note_is_an_island_and_two_regions_share_a_border() {
        let one = lands(&[((10.0, -20.0), 0)], 1);
        assert_eq!(one[0].coasts.len(), 1);
        let round = one[0].coasts[0].iter().map(|p| (p.0 - 10.0).hypot(p.1 + 20.0));
        let (low, high) = round.fold((f32::MAX, 0.0f32), |m, r| (m.0.min(r), m.1.max(r)));
        assert!(low > 15.0 && high < 25.0 && high - low < 1.0, "{low} {high}");
        // What is filled is what the line goes around.
        assert!((surface(&one[0]) - area(&one[0].coasts[0]).abs()).abs() < 1.0);

        let two = lands(&[((0.0, 0.0), 0), ((30.0, 0.0), 1), ((400.0, 0.0), 1)], 3);
        assert_eq!((two[0].coasts.len(), two[1].coasts.len()), (1, 2), "an island apart keeps its colour");
        assert!(two[0].surface.iter().flatten().all(|p| p.0 <= 15.1), "the border is half way");
        assert_eq!(two[2], Land::default(), "a region without notes has no land");
    }

    #[test]
    fn a_ring_of_notes_holds_a_lake() {
        let ring = |i: usize| ((i as f32 * 0.2).cos() * 200.0, (i as f32 * 0.2).sin() * 200.0);
        let land = &lands(&(0..32).map(|i| (ring(i), 0)).collect::<Vec<_>>(), 1)[0];
        assert_eq!(land.coasts.len(), 2);
        let sum: f32 = land.coasts.iter().map(|l| area(l)).sum();
        assert!((surface(land) - sum.abs()).abs() < sum.abs() * 0.001, "the lake isn't filled");
    }

    #[test]
    fn hostile_places_make_no_land() {
        assert_eq!(lands(&[], 2), vec![Land::default(); 2]);
        lands(&[((f32::NAN, 0.0), 0), ((1e30, 0.0), 0), ((-1e30, f32::INFINITY), 7)], 1);
    }
}
