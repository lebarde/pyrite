//! Panes: the window's note area cut into panes, side by side or one over the other, as a
//! tree ([`PaneNode`]). Each pane has its own tabs (by tab id, in its tab bar's order) and
//! shows one of them; one pane has the focus, and the tab it shows is the session's active
//! tab. Splits of the same direction are kept flat (three panes side by side are one split
//! with three children), and a split left with one pane becomes that pane.
//!
//! Pure data: [`crate::tabs`] keeps it in step with the tabs (a tab opened goes into the
//! focused pane, a tab closed leaves its pane, a pane with no tab left closes).

use serde::{Deserialize, Serialize};

/// Most panes at once.
pub const MAX_PANES: usize = 16;

/// One pane: its tabs, in order, and the one it shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pane {
    /// Its id, while the window lives.
    pub id: u64,
    /// Its tabs' ids. The tabs themselves are the session's: a pane only says where they show.
    pub tabs: Vec<u64>,
    /// The one it shows.
    pub shown: u64,
    /// Its tabs show as strips on either side of the one it shows, instead of a tab bar.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stacked: bool,
}

/// Where a tab goes beside a pane: which side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
    /// Beside it (else above or under it).
    pub vertical: bool,
    /// Left of it or above it (else right of it or under it).
    pub before: bool,
}

/// The panes as `workspace.json` keeps them: the tabs by their place in its list.
#[allow(missing_docs)] // The same fields as [`PaneNode`]'s, where they are told.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum SavedPanes {
    Pane {
        tabs: Vec<usize>,
        shown: usize,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        stacked: bool,
    },
    Split {
        vertical: bool,
        children: Vec<SavedPanes>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        sizes: Vec<u32>,
    },
}

/// The deepest saved tree read (there can't be more splits than panes).
const MAX_SAVED_DEPTH: usize = MAX_PANES;

/// A pane, or panes side by side (`vertical`: a vertical line between them) or one over the
/// other, `sizes` giving each child's share (weights; empty or not one per child: equal
/// shares).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum PaneNode {
    /// One pane.
    Pane(Pane),
    /// Several, along a line.
    #[allow(missing_docs)]
    Split {
        vertical: bool,
        children: Vec<PaneNode>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        sizes: Vec<u32>,
    },
}

/// The smallest share a resized pane keeps, in thousandths.
pub const MIN_SHARE: u32 = 50;

/// The tree and which pane has the focus.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    /// The first cut, or the only pane.
    pub root: PaneNode,
    /// The pane with the keyboard.
    pub focus: u64,
    #[serde(skip)]
    next_pane: u64,
}

impl Default for Layout {
    /// One pane with the first tab (id 0).
    fn default() -> Self {
        Layout::new(0)
    }
}

impl PaneNode {
    fn panes<'a>(&'a self, out: &mut Vec<&'a Pane>) {
        match self {
            PaneNode::Pane(p) => out.push(p),
            PaneNode::Split { children, .. } => children.iter().for_each(|c| c.panes(out)),
        }
    }

    fn pane_mut(&mut self, id: u64) -> Option<&mut Pane> {
        match self {
            PaneNode::Pane(p) => (p.id == id).then_some(p),
            PaneNode::Split { children, .. } => children.iter_mut().find_map(|c| c.pane_mut(id)),
        }
    }

    /// Put `new` next to pane `id`, on `side`.
    fn split_at(&mut self, id: u64, side: Side, new: &mut Option<Pane>) -> bool {
        let Side { vertical, before } = side;
        match self {
            PaneNode::Pane(p) if p.id == id => {
                let Some(n) = new.take() else { return false };
                let old =
                    std::mem::replace(self, PaneNode::Split { vertical, children: Vec::new(), sizes: Vec::new() });
                let n = PaneNode::Pane(n);
                let children = if before { vec![n, old] } else { vec![old, n] };
                *self = PaneNode::Split { vertical, children, sizes: Vec::new() };
                true
            }
            PaneNode::Pane(_) => false,
            PaneNode::Split { vertical: v, children, sizes } => {
                let at = children.iter().position(|c| matches!(c, PaneNode::Pane(p) if p.id == id));
                match at {
                    Some(i) if *v == vertical => match new.take() {
                        Some(n) => {
                            let at = if before { i } else { i.saturating_add(1) };
                            children.insert(at, PaneNode::Pane(n));
                            // The new pane takes half of the one it splits.
                            if sizes.len() == children.len().saturating_sub(1)
                                && let Some(w) = sizes.get_mut(i)
                            {
                                let half = *w / 2;
                                *w = w.saturating_sub(half);
                                sizes.insert(at, half);
                            } else {
                                sizes.clear();
                            }
                            true
                        }
                        None => false,
                    },
                    _ => children.iter_mut().any(|c| c.split_at(id, side, new)),
                }
            }
        }
    }

    /// Remove pane `id`; whether it was found.
    fn remove_pane(&mut self, id: u64) -> bool {
        let PaneNode::Split { children, sizes, .. } = self else { return false };
        if let Some(i) = children.iter().position(|c| matches!(c, PaneNode::Pane(p) if p.id == id)) {
            children.remove(i);
            if sizes.len() == children.len().saturating_add(1) {
                sizes.remove(i);
            } else {
                sizes.clear();
            }
            return true;
        }
        children.iter_mut().any(|c| c.remove_pane(id))
    }

    /// This part of the tree as saved; `None` when none of its tabs is. `index`: a tab's place
    /// in the saved list.
    fn saved(&self, index: &impl Fn(u64) -> Option<usize>) -> Option<SavedPanes> {
        match self {
            PaneNode::Pane(p) => {
                let tabs: Vec<usize> = p.tabs.iter().filter_map(|t| index(*t)).collect();
                let shown = index(p.shown).or(tabs.first().copied())?;
                Some(SavedPanes::Pane { tabs, shown, stacked: p.stacked })
            }
            PaneNode::Split { vertical, children, sizes } => {
                let kept: Vec<(usize, SavedPanes)> =
                    children.iter().enumerate().filter_map(|(i, c)| Some((i, c.saved(index)?))).collect();
                let weight = |i: &usize| sizes.get(*i).copied();
                let weights: Option<Vec<u32>> = kept.iter().map(|(i, _)| weight(i)).collect();
                let mut out: Vec<SavedPanes> = kept.into_iter().map(|(_, c)| c).collect();
                match out.len() {
                    0 => None,
                    1 => out.pop(),
                    _ => Some(SavedPanes::Split {
                        vertical: *vertical,
                        children: out,
                        sizes: weights.unwrap_or_default(),
                    }),
                }
            }
        }
    }

    /// The tree a saved one gives, its panes numbered from `next`; `ids`: each saved tab's id
    /// now (`None`: it didn't open), used once each.
    fn from_saved(
        saved: &SavedPanes,
        ids: &mut [Option<u64>],
        next: &mut u64,
        room: &mut usize,
        depth: usize,
    ) -> Option<PaneNode> {
        if depth > MAX_SAVED_DEPTH {
            return None;
        }
        match saved {
            SavedPanes::Pane { tabs, shown, stacked } => {
                if *room == 0 {
                    return None;
                }
                let wanted = ids.get(*shown).copied().flatten();
                let tabs: Vec<u64> = tabs.iter().filter_map(|i| ids.get_mut(*i)?.take()).collect();
                let first = *tabs.first()?;
                *room = room.saturating_sub(1);
                *next = next.saturating_add(1);
                let shown = wanted.filter(|t| tabs.contains(t)).unwrap_or(first);
                Some(PaneNode::Pane(Pane { id: *next, tabs, shown, stacked: *stacked }))
            }
            SavedPanes::Split { vertical, children, sizes } => {
                let mut kept = Vec::new();
                let mut weights = Vec::new();
                for (i, c) in children.iter().enumerate() {
                    if let Some(node) = PaneNode::from_saved(c, ids, next, room, depth.saturating_add(1)) {
                        kept.push(node);
                        weights.extend(sizes.get(i).copied());
                    }
                }
                let sizes = if weights.len() == kept.len() { weights } else { Vec::new() };
                match kept.len() {
                    0 => None,
                    1 => kept.pop(),
                    _ => Some(PaneNode::Split { vertical: *vertical, children: kept, sizes }),
                }
            }
        }
    }

    /// A split with one child becomes it; a split inside a split of the same direction is
    /// flattened.
    fn normalize(&mut self) {
        let PaneNode::Split { vertical, children, sizes } = self else { return };
        let vertical = *vertical;
        let mut flat = Vec::with_capacity(children.len());
        let mut flattened = false;
        for mut c in std::mem::take(children) {
            c.normalize();
            match c {
                PaneNode::Split { vertical: v, children: inner, .. } if v == vertical => {
                    flat.extend(inner);
                    flattened = true;
                }
                other => flat.push(other),
            }
        }
        *children = flat;
        if flattened {
            sizes.clear();
        }
        if children.len() == 1
            && let Some(only) = children.pop()
        {
            *self = only;
        }
    }
}

/// Where a pane is in the note area, the whole area being `0..1` across and down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// From 0 to 1.
    pub left: f32,
    /// From 0 to 1.
    pub top: f32,
    /// From 0 to 1.
    pub right: f32,
    /// From 0 to 1.
    pub bottom: f32,
}

/// A way to look from a pane.
#[allow(missing_docs)] // The names say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Left,
    Right,
    Up,
    Down,
}

/// How far apart two edges may be and still touch (shares are thousandths).
const TOUCH: f32 = 1e-3;

impl Place {
    const WHOLE: Place = Place { left: 0.0, top: 0.0, right: 1.0, bottom: 1.0 };

    /// How far `other` is from this place toward `way`, if it lies wholly that way and the
    /// two face each other (their spans across `way` overlap): the gap and the overlap.
    fn toward(&self, other: &Place, way: Toward) -> Option<(f32, f32)> {
        let overlap = |a0: f32, a1: f32, b0: f32, b1: f32| a1.min(b1) - a0.max(b0);
        let (gap, facing) = match way {
            Toward::Left => (self.left - other.right, overlap(self.top, self.bottom, other.top, other.bottom)),
            Toward::Right => (other.left - self.right, overlap(self.top, self.bottom, other.top, other.bottom)),
            Toward::Up => (self.top - other.bottom, overlap(self.left, self.right, other.left, other.right)),
            Toward::Down => (other.top - self.bottom, overlap(self.left, self.right, other.left, other.right)),
        };
        (gap > -TOUCH && facing > TOUCH).then_some((gap, facing))
    }
}

impl PaneNode {
    /// Each pane's place, this node filling `at`.
    fn places(&self, at: Place, out: &mut Vec<(u64, Place)>) {
        match self {
            PaneNode::Pane(p) => out.push((p.id, at)),
            PaneNode::Split { vertical, children, .. } => {
                let mut start = 0.0;
                for (child, share) in children.iter().zip(self.shares()) {
                    let end = start + share;
                    let place = if *vertical {
                        let w = at.right - at.left;
                        Place { left: at.left + w * start, right: at.left + w * end, ..at }
                    } else {
                        let h = at.bottom - at.top;
                        Place { top: at.top + h * start, bottom: at.top + h * end, ..at }
                    };
                    child.places(place, out);
                    start = end;
                }
            }
        }
    }

    /// Each child's share of a split, summing to 1 (equal shares when `sizes` doesn't fit).
    pub fn shares(&self) -> Vec<f32> {
        let PaneNode::Split { children, sizes, .. } = self else { return vec![1.0] };
        let n = children.len().max(1);
        let total: u64 = sizes.iter().map(|w| u64::from(*w)).sum();
        if sizes.len() != children.len() || total == 0 {
            return vec![1.0 / n as f32; n];
        }
        sizes.iter().map(|w| *w as f32 / total as f32).collect()
    }

    fn forget_sizes(&mut self) {
        if let PaneNode::Split { children, sizes, .. } = self {
            sizes.clear();
            children.iter_mut().for_each(PaneNode::forget_sizes);
        }
    }

    /// The split at `path` (child indexes from here).
    fn split_mut(&mut self, path: &[usize]) -> Option<&mut PaneNode> {
        match path.split_first() {
            None => matches!(self, PaneNode::Split { .. }).then_some(self),
            Some((i, rest)) => match self {
                PaneNode::Split { children, .. } => children.get_mut(*i)?.split_mut(rest),
                PaneNode::Pane(_) => None,
            },
        }
    }
}

impl Layout {
    /// Set the shares of the split at `path` (child indexes from the root; `[]`: the root):
    /// one weight per child, any positive numbers, kept as thousandths with at least
    /// [`MIN_SHARE`] each. Whether there is such a split.
    pub fn resize(&mut self, path: &[usize], weights: &[f64]) -> bool {
        let Some(PaneNode::Split { children, sizes, .. }) = self.root.split_mut(path) else { return false };
        if weights.len() != children.len() || weights.iter().any(|w| !w.is_finite() || *w <= 0.0) {
            return false;
        }
        let total: f64 = weights.iter().sum();
        if total <= 0.0 || !total.is_finite() {
            return false;
        }
        *sizes = weights.iter().map(|w| ((w / total * 1000.0).round() as u32).max(MIN_SHARE)).collect();
        true
    }

    /// Back to equal shares everywhere.
    pub fn forget_sizes(&mut self) {
        self.root.forget_sizes();
    }

    /// One pane holding `tab`, its pane ids counted from `first` (another window's panes
    /// never take the ids of the main window's).
    pub fn numbered_from(tab: u64, first: u64) -> Layout {
        let pane = Pane { id: first, tabs: vec![tab], shown: tab, stacked: false };
        Layout { root: PaneNode::Pane(pane), focus: first, next_pane: first }
    }

    /// One pane holding `tab`.
    pub fn new(tab: u64) -> Layout {
        let pane = Pane { id: 1, tabs: vec![tab], shown: tab, stacked: false };
        Layout { root: PaneNode::Pane(pane), focus: 1, next_pane: 1 }
    }

    /// The panes in order (left to right, top to bottom).
    pub fn panes(&self) -> Vec<&Pane> {
        let mut out = Vec::new();
        self.root.panes(&mut out);
        out
    }

    /// How many panes.
    pub fn pane_count(&self) -> usize {
        self.panes().len()
    }

    /// Every tab id, pane after pane.
    pub fn order(&self) -> Vec<u64> {
        self.panes().into_iter().flat_map(|p| p.tabs.iter().copied()).collect()
    }

    /// The pane holding `tab`.
    pub fn pane_of(&self, tab: u64) -> Option<&Pane> {
        self.panes().into_iter().find(|p| p.tabs.contains(&tab))
    }

    /// The pane with the keyboard.
    pub fn focused(&self) -> Option<&Pane> {
        self.panes().into_iter().find(|p| p.id == self.focus)
    }

    fn focused_mut(&mut self) -> Option<&mut Pane> {
        self.root.pane_mut(self.focus)
    }

    /// Add `tab` to the focused pane after the tab it shows, and show it.
    pub fn open(&mut self, tab: u64) {
        if self.pane_of(tab).is_some() {
            self.show(tab);
            return;
        }
        if self.focused().is_none() {
            // Never happens (the focus is a pane); a layout that lost it starts again.
            *self = Layout::new(tab);
            return;
        }
        if let Some(p) = self.focused_mut() {
            let at = p.tabs.iter().position(|t| *t == p.shown).map_or(p.tabs.len(), |i| i.saturating_add(1));
            p.tabs.insert(at.min(p.tabs.len()), tab);
            p.shown = tab;
        }
    }

    /// Show `tab` in its pane and give that pane the focus; `false` if no pane holds it.
    pub fn show(&mut self, tab: u64) -> bool {
        let Some(id) = self.pane_of(tab).map(|p| p.id) else { return false };
        self.focus = id;
        if let Some(p) = self.root.pane_mut(id) {
            p.shown = tab;
        }
        true
    }

    /// Take `tab` out of its pane. The pane then shows the tab on the right of it, else the
    /// one on its left; a pane left with no tab closes (unless it is the only one), and the
    /// focus goes to the pane before it. The tab the focused pane shows afterwards, if any.
    pub fn remove(&mut self, tab: u64) -> Option<u64> {
        let pane = self.pane_of(tab).map(|p| p.id);
        if let Some(p) = pane.and_then(|id| self.root.pane_mut(id))
            && let Some(i) = p.tabs.iter().position(|t| *t == tab)
        {
            p.tabs.remove(i);
            if p.shown == tab
                && let Some(next) = p.tabs.get(i).or(p.tabs.last())
            {
                p.shown = *next;
            }
        }
        if let Some(id) = pane
            && self.pane_count() > 1
            && self.panes().iter().any(|p| p.id == id && p.tabs.is_empty())
        {
            let order: Vec<u64> = self.panes().iter().map(|p| p.id).collect();
            let at = order.iter().position(|p| *p == id).unwrap_or(0);
            let next = at.checked_sub(1).and_then(|i| order.get(i)).or(order.get(at.saturating_add(1))).copied();
            self.root.remove_pane(id);
            self.root.normalize();
            if self.focus == id
                && let Some(n) = next
            {
                self.focus = n;
            }
        }
        self.focused().filter(|p| !p.tabs.is_empty()).map(|p| p.shown)
    }

    /// A new pane beside the focused one (`vertical`) or under it, holding `tab`, with the
    /// focus; `false` at [`MAX_PANES`].
    pub fn split(&mut self, vertical: bool, tab: u64) -> bool {
        self.new_pane(self.focus, Side { vertical, before: false }, tab)
    }

    /// A new pane on `side` of pane `of`, holding `tab`, with the focus.
    fn new_pane(&mut self, of: u64, side: Side, tab: u64) -> bool {
        if self.pane_count() >= MAX_PANES {
            return false;
        }
        let id = self
            .next_pane
            .saturating_add(1)
            .max(self.panes().iter().map(|p| p.id).max().unwrap_or(0).saturating_add(1));
        self.next_pane = id;
        let mut new = Some(Pane { id, tabs: vec![tab], shown: tab, stacked: false });
        if !self.root.split_at(of, side, &mut new) {
            return false;
        }
        self.root.normalize();
        self.focus = id;
        true
    }

    /// Move `tab` into pane `to`, to place `at` of its tabs (default: the end), and show it
    /// there with the focus. A pane it leaves empty closes. `false`: no such tab or pane.
    pub fn move_tab(&mut self, tab: u64, to: u64, at: Option<usize>) -> bool {
        let Some(from) = self.pane_of(tab).map(|p| p.id) else { return false };
        if self.root.pane_mut(to).is_none() {
            return false;
        }
        // Dropped further along its own bar, its place counts the tab it left.
        let mut at = at;
        if from == to {
            let i = self.root.pane_mut(to).and_then(|p| p.tabs.iter().position(|t| *t == tab));
            at = at.map(|a| if i.is_some_and(|i| i < a) { a.saturating_sub(1) } else { a });
            if let Some(p) = self.root.pane_mut(to) {
                p.tabs.retain(|t| *t != tab);
            }
        } else {
            self.remove(tab);
        }
        let Some(p) = self.root.pane_mut(to) else { return false };
        let at = at.unwrap_or(p.tabs.len()).min(p.tabs.len());
        p.tabs.insert(at, tab);
        p.shown = tab;
        self.focus = to;
        true
    }

    /// Move `tab` into a new pane on `side` of pane `to`, with the focus. A pane it leaves
    /// empty closes. `false`: no such tab or pane, a pane's only tab beside itself, or
    /// [`MAX_PANES`] panes already.
    pub fn split_off(&mut self, tab: u64, to: u64, side: Side) -> bool {
        let Some((from, alone)) = self.pane_of(tab).map(|p| (p.id, p.tabs.len() == 1)) else { return false };
        let full = self.pane_count() >= MAX_PANES && !alone;
        if self.root.pane_mut(to).is_none() || (from == to && alone) || full {
            return false;
        }
        self.remove(tab);
        self.new_pane(to, side, tab)
    }

    /// Whether the focused pane shows its tabs as a stack.
    pub fn toggle_stacked(&mut self) -> bool {
        match self.focused_mut() {
            Some(p) => {
                p.stacked = !p.stacked;
                p.stacked
            }
            None => false,
        }
    }

    /// The panes as saved; `index`: a tab's place in the saved list (tabs not saved have none).
    pub fn saved(&self, index: &impl Fn(u64) -> Option<usize>) -> Option<SavedPanes> {
        self.root.saved(index)
    }

    /// The layout a saved tree gives, with the tabs that opened (`ids`, by place in the saved
    /// list). `None` when no pane is left. Tabs it doesn't name are the caller's to add.
    pub fn from_saved(saved: &SavedPanes, ids: &[Option<u64>]) -> Option<Layout> {
        let mut ids = ids.to_vec();
        let (mut next, mut room) = (0u64, MAX_PANES);
        let root = PaneNode::from_saved(saved, &mut ids, &mut next, &mut room, 0)?;
        let mut layout = Layout { root, focus: 1, next_pane: next };
        layout.root.normalize();
        Some(layout)
    }

    /// One pane again: every tab in it, in order; it shows the focused pane's tab.
    pub fn merge(&mut self) {
        let shown = self.focused().map(|p| p.shown);
        let stacked = self.focused().is_some_and(|p| p.stacked);
        let tabs = self.order();
        let id = self.focus;
        let shown = shown.or(tabs.first().copied()).unwrap_or(0);
        self.root = PaneNode::Pane(Pane { id, tabs, shown, stacked });
    }

    /// Each pane's place in the note area, by pane id.
    pub fn places(&self) -> Vec<(u64, Place)> {
        let mut out = Vec::new();
        self.root.places(Place::WHOLE, &mut out);
        out
    }

    /// The pane next to the focused one toward `way` (the nearest; of those as near, the one
    /// facing it most): the tab it shows.
    pub fn neighbour(&self, way: Toward) -> Option<u64> {
        let places = self.places();
        let here = places.iter().find(|(id, _)| *id == self.focus)?.1;
        let best = places
            .iter()
            .filter(|(id, _)| *id != self.focus)
            .filter_map(|(id, p)| here.toward(p, way).map(|(gap, facing)| (*id, gap, facing)))
            .min_by(|a, b| a.1.total_cmp(&b.1).then(b.2.total_cmp(&a.2)))?;
        self.panes().into_iter().find(|p| p.id == best.0).map(|p| p.shown)
    }

    /// The pane after the focused one (the first after the last): the tab it shows.
    pub fn next_pane(&self) -> Option<u64> {
        let panes = self.panes();
        let at = panes.iter().position(|p| p.id == self.focus)?;
        let next = panes.get(at.saturating_add(1)).or(panes.first())?;
        (next.id != self.focus).then_some(next.shown)
    }

    /// Keep only the tabs `keep` accepts (the others were closed elsewhere), closing the panes
    /// left empty. The tab the focused pane shows afterwards, if any.
    pub fn retain(&mut self, keep: impl Fn(u64) -> bool) -> Option<u64> {
        let gone: Vec<u64> = self.order().into_iter().filter(|t| !keep(*t)).collect();
        for t in gone {
            self.remove(t);
        }
        self.focused().filter(|p| !p.tabs.is_empty()).map(|p| p.shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(l: &Layout) -> String {
        fn go(n: &PaneNode) -> String {
            match n {
                PaneNode::Pane(p) => format!("{:?}", p.tabs),
                PaneNode::Split { vertical, children, .. } => {
                    let inner: Vec<String> = children.iter().map(go).collect();
                    format!("{}({})", if *vertical { "V" } else { "H" }, inner.join(" "))
                }
            }
        }
        go(&l.root)
    }

    /// The neighbouring pane: on that side, the nearest, then the one facing the focused one
    /// most; none past the window's edge.
    #[test]
    fn the_neighbouring_pane_is_found_by_its_place() {
        // [1] | ([2] over [3]) | [4], the middle column cut at a third.
        let mut l = Layout::new(1);
        assert!(l.split(true, 2));
        assert!(l.split(false, 3));
        l.focus = l.pane_of(3).map(|p| p.id).unwrap();
        assert!(l.split(true, 4));
        assert_eq!(shape(&l), "V([1] H([2] V([3] [4])))");
        let at = |l: &mut Layout, tab: u64| l.focus = l.pane_of(tab).map(|p| p.id).unwrap();
        at(&mut l, 1);
        assert_eq!(l.neighbour(Toward::Right), Some(2), "both as near and as facing: the first");
        assert_eq!(l.neighbour(Toward::Left), None);
        assert_eq!(l.neighbour(Toward::Up), None);
        at(&mut l, 4);
        assert_eq!(l.neighbour(Toward::Left), Some(3));
        assert_eq!(l.neighbour(Toward::Up), Some(2));
        at(&mut l, 3);
        assert_eq!(l.neighbour(Toward::Left), Some(1));
        let mut r = l.clone();
        assert!(r.resize(&[1], &[1.0, 3.0]));
        at(&mut r, 1);
        assert_eq!(r.neighbour(Toward::Right), Some(3), "the lower pane faces it most now");
    }

    #[test]
    fn panes_split_flat_and_collapse() {
        let mut l = Layout::new(1);
        l.open(2);
        assert_eq!(shape(&l), "[1, 2]");
        assert!(l.split(true, 3));
        assert!(l.split(true, 4));
        assert_eq!(shape(&l), "V([1, 2] [3] [4])", "same direction: flat");
        // A new pane beside a resized one takes half of its share.
        let mut r = l.clone();
        assert!(r.resize(&[], &[2.0, 1.0, 1.0]));
        r.focus = r.panes().get(1).unwrap().id;
        assert!(r.split(true, 9));
        assert!(matches!(&r.root, PaneNode::Split { sizes, .. } if sizes == &vec![500, 125, 125, 250]), "{:?}", r.root);
        assert!(r.remove(9).is_some());
        assert!(matches!(&r.root, PaneNode::Split { sizes, .. } if sizes == &vec![500, 125, 250]));
        assert!(l.split(false, 5));
        assert_eq!(shape(&l), "V([1, 2] [3] H([4] [5]))");
        assert_eq!(l.focused().map(|p| p.shown), Some(5));
        l.open(6);
        assert_eq!(shape(&l), "V([1, 2] [3] H([4] [5, 6]))");
        assert_eq!(l.order(), vec![1, 2, 3, 4, 5, 6]);
        // Closing the last tabs of a pane closes it; the split of one pane becomes it.
        assert_eq!(l.remove(6), Some(5));
        assert_eq!(l.remove(5), Some(4));
        assert_eq!(shape(&l), "V([1, 2] [3] [4])");
        assert!(l.show(1));
        assert_eq!(l.remove(1), Some(2), "the tab on its right takes its place");
        assert_eq!(l.next_pane(), Some(3));
        l.merge();
        assert_eq!(shape(&l), "[2, 3, 4]");
        assert_eq!(l.focused().map(|p| p.shown), Some(2));
        assert_eq!(l.next_pane(), None);
        // The only pane stays, even empty (a new tab goes in it).
        assert_eq!(l.retain(|_| false), None);
        assert_eq!(l.pane_count(), 1);
        l.open(9);
        assert_eq!(shape(&l), "[9]");
    }

    #[test]
    fn tabs_move_along_a_bar_and_between_panes() {
        let mut l = Layout::new(1);
        l.open(2);
        l.open(3);
        let first = l.focus;
        // Along its own bar: the place is the one between tabs it was dropped at.
        assert!(l.move_tab(1, first, Some(2)));
        assert_eq!(shape(&l), "[2, 1, 3]");
        assert!(l.move_tab(3, first, Some(0)));
        assert_eq!(shape(&l), "[3, 2, 1]");
        assert!(l.move_tab(3, first, None));
        assert_eq!(shape(&l), "[2, 1, 3]");

        assert!(l.split(true, 4));
        let second = l.focus;
        assert!(l.move_tab(2, second, Some(0)));
        assert_eq!(shape(&l), "V([1, 3] [2, 4])");
        assert_eq!((l.focus, l.focused().map(|p| p.shown)), (second, Some(2)));
        assert!(l.move_tab(1, second, None));
        assert!(l.move_tab(3, second, Some(99)));
        assert_eq!(shape(&l), "[2, 4, 1, 3]", "the pane left empty closed");
        assert!(!l.move_tab(9, second, None));
        assert!(!l.move_tab(1, 99, None));
    }

    #[test]
    fn a_tab_makes_a_pane_on_any_side() {
        let mut l = Layout::new(1);
        l.open(2);
        let first = l.focus;
        let (left, down) = (Side { vertical: true, before: true }, Side { vertical: false, before: false });
        assert!(l.split_off(2, first, left));
        assert_eq!(shape(&l), "V([2] [1])");
        assert!(!l.split_off(1, first, left), "a pane's only tab stays");
        assert!(l.split_off(2, first, down));
        assert_eq!(shape(&l), "H([1] [2])", "the pane it left closed");
        assert!(l.resize(&[], &[3.0, 1.0]));
        let lower = l.focus;
        assert!(l.split_off(1, lower, Side { vertical: true, before: false }));
        assert_eq!(shape(&l), "V([2] [1])", "and the split of one pane became it");

        let mut full = Layout::new(0);
        for t in 1..MAX_PANES as u64 {
            full.split(true, t);
        }
        full.open(100);
        let at = full.focus;
        assert!(!full.split_off(100, at, left), "at the most panes");
        assert_eq!(full.order().len(), MAX_PANES + 1, "and nothing was lost");
        assert!(full.split_off(0, at, left), "a pane's only tab only moves");
        assert_eq!(full.pane_count(), MAX_PANES);
    }

    #[test]
    fn panes_are_saved_with_the_tabs_that_are() {
        let mut l = Layout::new(1);
        l.open(2);
        assert!(l.split(true, 3));
        assert!(l.split(false, 4));
        assert!(l.resize(&[], &[3.0, 1.0]));
        l.toggle_stacked();
        // Tab 4 isn't saved (a new tab): its pane goes, the split of one pane with it.
        let places = [1, 2, 3];
        let index = |t: u64| places.iter().position(|p| *p == t);
        let saved = l.saved(&index).unwrap();
        let again = Layout::from_saved(&saved, &[Some(11), Some(12), Some(13)]).unwrap();
        assert_eq!(shape(&again), "V([11, 12] [13])");
        assert!(matches!(&again.root, PaneNode::Split { sizes, .. } if sizes == &vec![750, 250]));
        assert_eq!(again.panes().get(1).map(|p| p.shown), Some(13));

        // What didn't open is left out; a file naming a tab twice or nothing is harmless.
        let gone = Layout::from_saved(&saved, &[None, Some(12), None]).unwrap();
        assert_eq!(shape(&gone), "[12]");
        assert!(Layout::from_saved(&saved, &[None, None, None]).is_none());
        let twice = SavedPanes::Split {
            vertical: true,
            sizes: vec![1],
            children: vec![
                SavedPanes::Pane { tabs: vec![0, 0, 7], shown: 7, stacked: true },
                SavedPanes::Pane { tabs: vec![0], shown: 0, stacked: false },
            ],
        };
        let one = Layout::from_saved(&twice, &[Some(5)]).unwrap();
        assert_eq!(shape(&one), "[5]");
        assert!(one.panes().first().is_some_and(|p| p.stacked && p.shown == 5));

        // More panes than a window can hold: the first ones.
        let many = SavedPanes::Split {
            vertical: false,
            sizes: Vec::new(),
            children: (0..40).map(|i| SavedPanes::Pane { tabs: vec![i], shown: i, stacked: false }).collect(),
        };
        let ids: Vec<Option<u64>> = (0..40).map(Some).collect();
        assert_eq!(Layout::from_saved(&many, &ids).unwrap().pane_count(), MAX_PANES);
    }

    #[test]
    fn panes_are_bounded() {
        let mut l = Layout::new(0);
        for t in 1..100 {
            l.split(t % 2 == 0, t);
        }
        assert_eq!(l.pane_count(), MAX_PANES);
        assert_eq!(l.order().len(), MAX_PANES);
    }
}
