//! What is told about the notes once they have their places: the regions and their parts, their names, their
//! colours, their land.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashMap};

use crate::atlas::{Atlas, HUES, Named, Region};
use crate::coast;
use crate::names::{self, Written};
use crate::place::{Place, ROOM, Ties, among, far};
use crate::regions;
use crate::weigh::Bag;

/// Notes a region has at least; fewer are islets in the sea, without a name.
const LEAST_REGION: usize = 4;
/// Notes a region has at least to be told in parts, and a part.
const LEAST_PARTED: usize = 24;
const LEAST_PART: usize = 6;

impl Atlas {
    /// Find the regions, name them, colour them; each note's region and part.
    pub(crate) fn name_regions(
        &mut self,
        bags: &[Bag],
        ties: &Ties,
        written: &[Written],
    ) -> Vec<(Option<u16>, Option<u16>)> {
        let (group, count) = kept(&regions::groups(ties, 1.0), LEAST_REGION);
        let every: Vec<&Bag> = bags.iter().collect();
        let words = names::names(&every, &group, count, &self.space.basis, written);
        self.regions = words
            .into_iter()
            .map(|words| Region { named: Named { words, ..Named::default() }, ..Region::default() })
            .collect();
        let mut part: Vec<Option<u16>> = vec![None; bags.len()];
        for (r, region) in self.regions.iter_mut().enumerate() {
            let members: Vec<usize> =
                group.iter().enumerate().filter(|(_, g)| g.map(usize::from) == Some(r)).map(|(i, _)| i).collect();
            if members.len() < LEAST_PARTED {
                continue;
            }
            let (own, count) = kept(&regions::groups(&among(ties, &members), 1.0), LEAST_PART);
            if count < 2 {
                continue;
            }
            let bags: Vec<&Bag> = members.iter().filter_map(|i| bags.get(*i)).collect();
            let words = names::names(&bags, &own, count, &self.space.basis, written);
            region.parts = words.into_iter().map(|words| Named { words, ..Named::default() }).collect();
            for (i, p) in members.iter().zip(own) {
                if let Some(to) = part.get_mut(*i) {
                    *to = p;
                }
            }
        }
        group.into_iter().zip(part).collect()
    }

    /// The colours: a region that was on the map before keeps its own, the others take the one seen the
    /// least around them.
    pub(crate) fn colour(&mut self, before: Option<&Atlas>) {
        let kept = before.map(|b| self.were(b)).unwrap_or_default();
        let mut given: Vec<(Place, u8)> = Vec::new();
        let mut waiting: Vec<usize> = Vec::new();
        for (r, region) in self.regions.iter_mut().enumerate() {
            match kept.get(&r) {
                Some(hue) => {
                    region.hue = *hue;
                    given.push((region.named.middle, *hue));
                }
                None => waiting.push(r),
            }
        }
        for r in waiting {
            let Some(region) = self.regions.get_mut(r) else { continue };
            let here = region.named.middle;
            // How near the nearest region of each colour is: the one the farthest away.
            let near = |hue: u8| {
                given.iter().filter(|(_, h)| *h == hue).map(|(p, _)| far(*p, here)).fold(f32::INFINITY, f32::min)
            };
            let farthest = (0..HUES).map(|h| (h, near(h))).reduce(|a, b| if b.1 > a.1 { b } else { a });
            region.hue = farthest.map_or(0, |f| f.0);
            given.push((here, region.hue));
        }
    }

    /// The colours of the regions of `before` that are still here: those whose notes are, the most in
    /// common first.
    fn were(&self, before: &Atlas) -> BTreeMap<usize, u8> {
        let mut shared: BTreeMap<(u16, u16), usize> = BTreeMap::new();
        for n in &self.notes {
            let old = before.find(&n.id).and_then(|i| before.notes.get(i)).and_then(|n| n.region);
            if let Some(pair) = n.region.zip(old) {
                *shared.entry(pair).or_default() += 1;
            }
        }
        let mut pairs: Vec<((u16, u16), usize)> = shared.into_iter().collect();
        pairs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut taken: Vec<u16> = Vec::new();
        let mut out = BTreeMap::new();
        for ((new, old), _) in pairs {
            let Some(region) = before.regions.get(usize::from(old)).filter(|_| !taken.contains(&old)) else { continue };
            if let Entry::Vacant(slot) = out.entry(usize::from(new)) {
                slot.insert(region.hue);
                taken.push(old);
            }
        }
        out
    }

    /// What follows from the notes' places: each region's size and middle, its colour if it has none, the
    /// land.
    pub(crate) fn measure(&mut self) {
        let mut members: HashMap<(u16, Option<u16>), Vec<Place>> = HashMap::new();
        for n in &self.notes {
            let Some(r) = n.region else { continue };
            members.entry((r, None)).or_default().push(n.at);
            if n.part.is_some() {
                members.entry((r, n.part)).or_default().push(n.at);
            }
        }
        for (r, region) in (0u16..).zip(&mut self.regions) {
            let set = |named: &mut Named, part: Option<u16>| {
                let at = members.get(&(r, part)).map_or(&[][..], Vec::as_slice);
                (named.notes, named.middle) = (at.len(), middle(at));
            };
            set(&mut region.named, None);
            for (p, part) in (0u16..).zip(&mut region.parts) {
                set(part, Some(p));
            }
        }
        let dots: Vec<(Place, u16)> = self.notes.iter().filter_map(|n| Some((n.at, n.region?))).collect();
        self.lands = coast::lands(&dots, self.regions.len());
    }
}

/// Where to write the name of the notes that are `at`: the middle of where they are the closest together, so
/// that one far off on an island doesn't pull it out to sea.
fn middle(at: &[Place]) -> Place {
    // (Among many, a few hundred candidates find the crowd as well.)
    let around = ROOM * (at.len() as f32 / std::f32::consts::PI).sqrt().max(1.5);
    let crowd = |c: Place| at.iter().filter(move |p| far(**p, c) <= around);
    let candidates = at.iter().step_by((at.len() / 300).max(1));
    let best = candidates.map(|p| (*p, crowd(*p).count())).reduce(|a, b| if b.1 > a.1 { b } else { a });
    let Some((center, count)) = best else { return (0.0, 0.0) };
    let sum = crowd(center).fold((0.0f32, 0.0f32), |s, p| (s.0 + p.0, s.1 + p.1));
    (sum.0 / count.max(1) as f32, sum.1 / count.max(1) as f32)
}

/// The groups of `least` notes or more, renumbered in the same order, and how many.
fn kept(group: &[u32], least: usize) -> (Vec<Option<u16>>, usize) {
    let mut size: BTreeMap<u32, usize> = BTreeMap::new();
    group.iter().for_each(|g| *size.entry(*g).or_default() += 1);
    let number: BTreeMap<u32, u16> =
        size.into_iter().filter(|(_, n)| *n >= least).map(|(g, _)| g).zip(0u16..).collect();
    (group.iter().map(|g| number.get(g).copied()).collect(), number.len())
}
