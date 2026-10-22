//! Panes: the window's note area cut into panes, side by side or one over the other, as a
//! tree ([`PaneNode`]). Each pane has its own tabs (by tab id, in its tab bar's order) and
//! shows one of them; one pane has the focus, and the tab it shows is the session's active
//! tab. Splits of the same direction are kept flat (three panes side by side are one split
//! with three children), and a split left with one pane becomes that pane.
//!
//! Pure data: [`crate::tabs`] keeps it in step with the tabs (a tab opened goes into the
//! focused pane, a tab closed leaves its pane, a pane with no tab left closes).

use serde::Serialize;

/// Most panes at once.
pub const MAX_PANES: usize = 16;

/// One pane: its tabs, in order, and the one it shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pane {
    pub id: u64,
    pub tabs: Vec<u64>,
    pub shown: u64,
}

/// A pane, or panes side by side (`vertical`: a vertical line between them) or one over the
/// other, `sizes` giving each child's share (weights; empty or not one per child: equal
/// shares).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum PaneNode {
    Pane(Pane),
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
    pub root: PaneNode,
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

    /// Put `new` next to pane `id` (after it), split in `vertical`'s direction.
    fn split_at(&mut self, id: u64, vertical: bool, new: &mut Option<Pane>) -> bool {
        match self {
            PaneNode::Pane(p) if p.id == id => {
                let Some(n) = new.take() else { return false };
                let old =
                    std::mem::replace(self, PaneNode::Split { vertical, children: Vec::new(), sizes: Vec::new() });
                *self = PaneNode::Split { vertical, children: vec![old, PaneNode::Pane(n)], sizes: Vec::new() };
                true
            }
            PaneNode::Pane(_) => false,
            PaneNode::Split { vertical: v, children, sizes } => {
                let at = children.iter().position(|c| matches!(c, PaneNode::Pane(p) if p.id == id));
                match at {
                    Some(i) if *v == vertical => match new.take() {
                        Some(n) => {
                            children.insert(i.saturating_add(1), PaneNode::Pane(n));
                            // The new pane takes half of the one it splits.
                            if sizes.len() == children.len().saturating_sub(1)
                                && let Some(w) = sizes.get_mut(i)
                            {
                                let half = *w / 2;
                                *w = w.saturating_sub(half);
                                sizes.insert(i.saturating_add(1), half);
                            } else {
                                sizes.clear();
                            }
                            true
                        }
                        None => false,
                    },
                    _ => children.iter_mut().any(|c| c.split_at(id, vertical, new)),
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

impl PaneNode {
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

    /// One pane holding `tab`.
    pub fn new(tab: u64) -> Layout {
        Layout { root: PaneNode::Pane(Pane { id: 1, tabs: vec![tab], shown: tab }), focus: 1, next_pane: 1 }
    }

    /// The panes in order (left to right, top to bottom).
    pub fn panes(&self) -> Vec<&Pane> {
        let mut out = Vec::new();
        self.root.panes(&mut out);
        out
    }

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
        if self.pane_count() >= MAX_PANES {
            return false;
        }
        let id = self
            .next_pane
            .saturating_add(1)
            .max(self.panes().iter().map(|p| p.id).max().unwrap_or(0).saturating_add(1));
        self.next_pane = id;
        let mut new = Some(Pane { id, tabs: vec![tab], shown: tab });
        if !self.root.split_at(self.focus, vertical, &mut new) {
            return false;
        }
        self.root.normalize();
        self.focus = id;
        true
    }

    /// One pane again: every tab in it, in order; it shows the focused pane's tab.
    pub fn merge(&mut self) {
        let shown = self.focused().map(|p| p.shown);
        let tabs = self.order();
        let id = self.focus;
        let shown = shown.or(tabs.first().copied()).unwrap_or(0);
        self.root = PaneNode::Pane(Pane { id, tabs, shown });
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
    fn panes_are_bounded() {
        let mut l = Layout::new(0);
        for t in 1..100 {
            l.split(t % 2 == 0, t);
        }
        assert_eq!(l.pane_count(), MAX_PANES);
        assert_eq!(l.order().len(), MAX_PANES);
    }
}
