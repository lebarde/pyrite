//! Which notes make a region: those more tied to one another than chance would have it. The number of
//! regions is found, not asked: notes are moved from group to group while the whole gains by it, then
//! the groups themselves (Louvain's method: Blondel and others, 2008, on the ties of [`crate::place`],
//! those the map is drawn from: so a region is, most often, one piece of land).

use std::collections::BTreeMap;

use crate::place::Ties;

/// Least gain worth a move: under it, rounding decides.
const LEAST_GAIN: f64 = 1e-12;
/// Passes over the notes at most, at each level.
const MAX_PASSES: usize = 50;

/// A group per note, the groups numbered from the biggest; `fine`: how small groups may be (1: the
/// usual; more: smaller).
pub fn groups(ties: &Ties, fine: f64) -> Vec<u32> {
    let mut graph: Vec<BTreeMap<u32, f64>> =
        ties.iter().map(|l| l.iter().map(|(j, p)| (*j, f64::from(*p))).collect()).collect();
    // Which node of the graph, folded again and again, each note is in.
    let mut member: Vec<u32> = (0..u32::try_from(ties.len()).unwrap_or(u32::MAX)).collect();
    loop {
        let (group, moved) = gather(&graph, fine);
        if !moved {
            break;
        }
        for m in &mut member {
            *m = group.get(*m as usize).copied().unwrap_or(0);
        }
        graph = folded(&graph, &group);
    }
    by_size(&member)
}

/// Move each node to the group it is the most tied to, until none gains by moving. The groups,
/// numbered without holes, and whether any node moved.
fn gather(graph: &[BTreeMap<u32, f64>], fine: f64) -> (Vec<u32>, bool) {
    let weight: Vec<f64> = graph.iter().map(|l| l.values().sum()).collect();
    let whole = weight.iter().sum::<f64>().max(1e-300);
    let mut group: Vec<u32> = (0..u32::try_from(graph.len()).unwrap_or(u32::MAX)).collect();
    let mut total = weight.clone();
    let mut any = false;
    for _ in 0..MAX_PASSES {
        let mut moved = false;
        for (i, links) in graph.iter().enumerate() {
            let (Some(&own), Some(&w)) = (group.get(i), weight.get(i)) else { continue };
            if let Some(t) = total.get_mut(own as usize) {
                *t -= w;
            }
            let mut to: BTreeMap<u32, f64> = BTreeMap::from([(own, 0.0)]);
            for (j, p) in links.iter().filter(|(j, _)| **j as usize != i) {
                if let Some(g) = group.get(*j as usize) {
                    *to.entry(*g).or_default() += p;
                }
            }
            let gain = |g: u32, p: f64| p - fine * w * total.get(g as usize).copied().unwrap_or(0.0) / whole;
            let stay = gain(own, to.get(&own).copied().unwrap_or(0.0));
            let mut best = (own, stay);
            for (g, p) in &to {
                let gained = gain(*g, *p);
                if gained > best.1 + LEAST_GAIN {
                    best = (*g, gained);
                }
            }
            if let Some(t) = total.get_mut(best.0 as usize) {
                *t += w;
            }
            if best.0 != own {
                moved = true;
                if let Some(g) = group.get_mut(i) {
                    *g = best.0;
                }
            }
        }
        any |= moved;
        if !moved {
            break;
        }
    }
    let mut names: BTreeMap<u32, u32> = BTreeMap::new();
    for g in &mut group {
        let next = u32::try_from(names.len()).unwrap_or(u32::MAX);
        *g = *names.entry(*g).or_insert(next);
    }
    (group, any)
}

/// The graph of the groups: each one node, tied by what tied their nodes.
fn folded(graph: &[BTreeMap<u32, f64>], group: &[u32]) -> Vec<BTreeMap<u32, f64>> {
    let count = group.iter().max().map_or(0, |g| *g as usize + 1);
    let mut out = vec![BTreeMap::new(); count];
    for (links, g) in graph.iter().zip(group) {
        for (j, p) in links {
            if let (Some(to), Some(l)) = (group.get(*j as usize), out.get_mut(*g as usize)) {
                *l.entry(*to).or_insert(0.0) += p;
            }
        }
    }
    out
}

/// The groups numbered from the biggest (of two as big, the one of the first note).
fn by_size(member: &[u32]) -> Vec<u32> {
    let mut size: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    for (i, g) in member.iter().enumerate() {
        size.entry(*g).or_insert((0, i)).0 += 1;
    }
    let mut order: Vec<(u32, (usize, usize))> = size.into_iter().collect();
    order.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.1.1.cmp(&b.1.1)));
    let rank: BTreeMap<u32, u32> = order.iter().zip(0u32..).map(|((g, _), r)| (*g, r)).collect();
    member.iter().map(|g| rank.get(g).copied().unwrap_or(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three rings of notes, held together by one tie each: three regions, the biggest first.
    #[test]
    fn regions_are_found_and_numbered_by_size() {
        let sizes = [5usize, 9, 7];
        let mut ties: Ties = Vec::new();
        for size in sizes {
            let from = ties.len();
            for i in 0..size {
                let others = (0..size).filter(|j| *j != i);
                ties.push(others.map(|j| ((from + j) as u32, 1.0)).collect());
            }
        }
        for (a, b) in [(0, 6), (7, 15)] {
            ties[a].push((b as u32, 0.5));
            ties[b].push((a as u32, 0.5));
        }
        let got = groups(&ties, 1.0);
        let want: Vec<u32> = [(5, 2), (9, 0), (7, 1)].iter().flat_map(|(n, g)| vec![*g; *n]).collect();
        assert_eq!(got, want);
        assert_eq!(groups(&Vec::new(), 1.0), Vec::<u32>::new());
        assert_eq!(groups(&vec![Vec::new(); 3], 1.0), [0, 1, 2], "a note tied to nothing is alone");
    }
}
