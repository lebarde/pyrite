//! The graph's dots on the vault's map ([`crate::vault_map`]): the notes where their subject puts them, and
//! what is no note among the notes that name it.
//!
//! The links have no say in it, on purpose: one between two far subjects is then a long line across the
//! map, and that is worth seeing. Nothing moves: the layout given is settled.

use pyrite_atlas::Atlas;

use super::forces::Layout;
use super::{GraphData, NodeKind};

/// Between two dots that would be in one place.
const BESIDE: f32 = 9.0;

/// Each dot's place on `map`.
pub fn on_map(data: &GraphData, map: &Atlas) -> Layout {
    let mut at: Vec<Option<(f32, f32)>> = data
        .nodes
        .iter()
        .map(|n| map.find(&n.id).filter(|_| n.kind == NodeKind::Note).and_then(|i| map.notes.get(i)).map(|n| n.at))
        .collect();
    // A tag, a missing note, a note too new for the map: amid those linked to it that are there.
    let mut around: Vec<(f32, f32, f32)> = vec![(0.0, 0.0, 0.0); data.nodes.len()];
    for &(a, b) in &data.links {
        for (from, to) in [(a, b), (b, a)] {
            if let (Some(Some(p)), Some(sum)) = (at.get(from as usize), around.get_mut(to as usize)) {
                *sum = (sum.0 + p.0, sum.1 + p.1, sum.2 + 1.0);
            }
        }
    }
    let shore = at.iter().flatten().map(|p| p.1).fold(0.0, f32::max) + 8.0 * BESIDE;
    for (i, (place, (x, y, count))) in at.iter_mut().zip(around).enumerate() {
        if place.is_none() {
            let middle = if count > 0.0 { (x / count, y / count) } else { (0.0, shore) };
            // (Three tags of the same two notes aren't one dot.)
            let turn = i as f32 * std::f32::consts::PI * (3.0 - 5.0f32.sqrt());
            *place = Some((middle.0 + BESIDE * turn.cos(), middle.1 + BESIDE * turn.sin()));
        }
    }
    let (x, y) = at.into_iter().map(Option::unwrap_or_default).unzip();
    Layout::settled_at(x, y)
}

/// The region of each dot: a note's own, none for the others.
pub fn regions(data: &GraphData, map: &Atlas) -> Vec<Option<u16>> {
    let of = |id: &str| map.find(id).and_then(|i| map.notes.get(i)).and_then(|n| n.region);
    data.nodes.iter().map(|n| of(&n.id).filter(|_| n.kind == NodeKind::Note)).collect()
}
