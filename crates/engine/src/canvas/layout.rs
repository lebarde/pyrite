//! A board's geometry: cards aligned, spread out, set in a row, a column or a grid, and a card
//! being moved or resized snapped to the grid and to the other cards' edges. Pure: what moves
//! and by how much, given the board; the commands make one change of it (one undo step).
//!
//! A group listed with cards that lie inside it carries them: they follow it rather than being
//! placed on their own, as the board moves them when the group is dragged.

use super::{Canvas, Card, FAR, inside};

/// The board's grid: what snapping rounds to, the plane's dots apart.
pub const GRID: i64 = 20;

/// A rectangle: left, top, right, bottom.
pub type Bounds = (i64, i64, i64, i64);

/// A card's rectangle.
pub fn rect(c: &Card) -> Bounds {
    (c.x, c.y, c.x.saturating_add(c.width), c.y.saturating_add(c.height))
}

/// What holds all of `rects`.
pub fn union(rects: impl IntoIterator<Item = Bounds>) -> Option<Bounds> {
    rects.into_iter().reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
}

/// What holds the cards `ids` (those on the board).
pub fn bounds_of(board: &Canvas, ids: &[String]) -> Option<Bounds> {
    union(ids.iter().filter_map(|id| board.card(id)).map(rect))
}

/// How cards line up on the selection's bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// On the left side.
    Left,
    /// On the right side.
    Right,
    /// On the top.
    Top,
    /// On the bottom.
    Bottom,
    /// Their centres on one vertical line.
    CenterX,
    /// Their centres on one horizontal line.
    CenterY,
}

/// How cards are set out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrange {
    /// The same space between each, left to right; the first and last stay.
    SpreadX,
    /// The same space between each, top to bottom; the first and last stay.
    SpreadY,
    /// Side by side, tops aligned.
    Row,
    /// One under another, left sides aligned.
    Column,
    /// Rows and columns, as square as the count allows, in reading order.
    Grid,
}

/// The listed cards that are on the board and not inside another listed group (those follow
/// their group), each once, in order.
pub fn tops(board: &Canvas, ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        if board.card(id).is_none() || out.contains(id) {
            continue;
        }
        let held = ids.iter().any(|g| g != id && inside(board, std::slice::from_ref(g)).contains(id));
        if !held {
            out.push(id.clone());
        }
    }
    out
}

/// Move cards by their own amounts, each group taking what lies inside it along (unless that
/// is moved on its own, or by a smaller group within). Out of range: kept on the board's edge.
pub fn apply(board: &mut Canvas, moves: &[(String, i64, i64)]) {
    let mut by_card: Vec<(String, i64, i64)> = Vec::new();
    // The cards named first, then the smaller groups' contents before the larger ones'.
    for (id, dx, dy) in moves {
        by_card.push((id.clone(), *dx, *dy));
    }
    let mut groups: Vec<&(String, i64, i64)> =
        moves.iter().filter(|(id, ..)| board.card(id).is_some_and(|c| c.kind == "group")).collect();
    groups.sort_by_key(|(id, ..)| board.card(id).map_or(0, |c| c.width.saturating_mul(c.height)));
    for (id, dx, dy) in groups {
        for held in inside(board, std::slice::from_ref(id)) {
            if !by_card.iter().any(|(c, ..)| *c == held) {
                by_card.push((held, *dx, *dy));
            }
        }
    }
    for (id, dx, dy) in by_card {
        if let Some(c) = board.card_mut(&id) {
            c.x = c.x.saturating_add(dx).clamp(-FAR, FAR);
            c.y = c.y.saturating_add(dy).clamp(-FAR, FAR);
        }
    }
}

/// The moves that line the cards `ids` up.
pub fn align(board: &Canvas, ids: &[String], how: Align) -> Vec<(String, i64, i64)> {
    let ids = tops(board, ids);
    let Some((x0, y0, x1, y1)) = bounds_of(board, &ids) else { return Vec::new() };
    let (cx, cy) = (mid(x0, x1), mid(y0, y1));
    ids.iter()
        .filter_map(|id| board.card(id))
        .map(|c| {
            let (l, t, r, b) = rect(c);
            let (dx, dy) = match how {
                Align::Left => (x0 - l, 0),
                Align::Right => (x1 - r, 0),
                Align::Top => (0, y0 - t),
                Align::Bottom => (0, y1 - b),
                Align::CenterX => (cx - mid(l, r), 0),
                Align::CenterY => (0, cy - mid(t, b)),
            };
            (c.id.clone(), dx, dy)
        })
        .filter(|(_, dx, dy)| *dx != 0 || *dy != 0)
        .collect()
}

fn mid(a: i64, b: i64) -> i64 {
    a.saturating_add(b.saturating_sub(a) / 2)
}

/// The moves that set the cards `ids` out, `gap` apart (rows, columns, the grid).
pub fn arrange(board: &Canvas, ids: &[String], how: Arrange, gap: i64) -> Vec<(String, i64, i64)> {
    let ids = tops(board, ids);
    let mut cards: Vec<&Card> = ids.iter().filter_map(|id| board.card(id)).collect();
    let Some((x0, y0, ..)) = union(cards.iter().map(|c| rect(c))) else { return Vec::new() };
    let mut to: Vec<(&Card, i64, i64)> = Vec::with_capacity(cards.len());
    match how {
        Arrange::SpreadX | Arrange::SpreadY => {
            let across = how == Arrange::SpreadX;
            let start = |c: &Card| if across { c.x } else { c.y };
            let size = |c: &Card| if across { c.width } else { c.height };
            cards.sort_by_key(|c| (start(c), c.id.clone()));
            let (Some(first), Some(last)) = (cards.first(), cards.last()) else { return Vec::new() };
            if cards.len() < 3 {
                return Vec::new();
            }
            let span = (start(last) + size(last) - start(first)) as f64;
            let sizes: f64 = cards.iter().map(|c| size(c) as f64).sum();
            let space = (span - sizes) / (cards.len() - 1) as f64;
            let mut at = start(first) as f64;
            for c in &cards {
                let p = at.round().clamp(-(FAR as f64), FAR as f64) as i64;
                to.push(if across { (c, p, c.y) } else { (c, c.x, p) });
                at += size(c) as f64 + space;
            }
        }
        Arrange::Row | Arrange::Column => {
            let across = how == Arrange::Row;
            cards.sort_by_key(|c| if across { (c.x, c.y) } else { (c.y, c.x) });
            let mut at = if across { x0 } else { y0 };
            for c in &cards {
                to.push(if across { (c, at, y0) } else { (c, x0, at) });
                at = at.saturating_add(if across { c.width } else { c.height }).saturating_add(gap);
            }
        }
        Arrange::Grid => {
            cards.sort_by_key(|c| (c.y, c.x));
            let n = cards.len();
            let cols = (1..=n).find(|k| k.saturating_mul(*k) >= n).unwrap_or(1).max(1);
            let widths: Vec<i64> =
                (0..cols).map(|col| cards.iter().skip(col).step_by(cols).map(|c| c.width).max().unwrap_or(0)).collect();
            let mut top = y0;
            for row in cards.chunks(cols) {
                let mut left = x0;
                for (c, w) in row.iter().zip(&widths) {
                    to.push((c, left, top));
                    left = left.saturating_add(*w).saturating_add(gap);
                }
                let tallest = row.iter().map(|c| c.height).max().unwrap_or(0);
                top = top.saturating_add(tallest).saturating_add(gap);
            }
        }
    }
    to.into_iter()
        .map(|(c, x, y)| (c.id.clone(), x.saturating_sub(c.x), y.saturating_sub(c.y)))
        .filter(|(_, dx, dy)| *dx != 0 || *dy != 0)
        .collect()
}

/// Which snapping is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snap {
    /// To the grid ([`GRID`]).
    pub grid: bool,
    /// To the other cards' edges and centres.
    pub objects: bool,
}

/// What `v` (one of a moving rectangle's edges or centre) best snaps to among `targets`:
/// the smallest correction within `slop`.
fn nearest(values: &[i64], targets: &[i64], slop: i64) -> Option<i64> {
    let mut best: Option<i64> = None;
    for v in values {
        for t in targets {
            let d = t.saturating_sub(*v);
            if d.abs() <= slop && best.is_none_or(|b| d.abs() < b.abs()) {
                best = Some(d);
            }
        }
    }
    best
}

fn to_grid(v: i64) -> i64 {
    let r = v.rem_euclid(GRID);
    if r * 2 < GRID { -r } else { GRID - r }
}

/// The edges and centres of the cards but `moving`, across (`x`) or down.
fn targets(board: &Canvas, moving: &[String], x: bool) -> Vec<i64> {
    let still = board.nodes.iter().filter(|c| !moving.contains(&c.id)).map(rect);
    still.flat_map(|(l, t, r, b)| if x { [l, mid(l, r), r] } else { [t, mid(t, b), b] }).collect()
}

/// The correction (dx, dy) that snaps `moved` (the moving cards' bounds where the pointer puts
/// them): an edge or centre onto another card's within `slop`, else the left and top onto the
/// grid.
pub fn snap_move(board: &Canvas, moving: &[String], moved: Bounds, snap: Snap, slop: i64) -> (i64, i64) {
    let (l, t, r, b) = moved;
    let axis = |x: bool| {
        let own = if x { [l, mid(l, r), r] } else { [t, mid(t, b), b] };
        let by_card = snap.objects.then(|| nearest(&own, &targets(board, moving, x), slop)).flatten();
        by_card.unwrap_or(if snap.grid { to_grid(if x { l } else { t }) } else { 0 })
    };
    (axis(true), axis(false))
}

/// The correction (dw, dh) that snaps a card being resized (its bounds `sized`): its right and
/// bottom edges onto another card's within `slop`, else onto the grid.
pub fn snap_size(board: &Canvas, id: &str, sized: Bounds, snap: Snap, slop: i64) -> (i64, i64) {
    let moving = [id.to_string()];
    let axis = |x: bool| {
        let edge = if x { sized.2 } else { sized.3 };
        let by_card = snap.objects.then(|| nearest(&[edge], &targets(board, &moving, x), slop)).flatten();
        by_card.unwrap_or(if snap.grid { to_grid(edge) } else { 0 })
    };
    (axis(true), axis(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str, kind: &str, x: i64, y: i64, w: i64, h: i64) -> Card {
        Card { id: id.into(), kind: kind.into(), x, y, width: w, height: h, ..Card::default() }
    }

    fn board(cards: Vec<Card>) -> Canvas {
        Canvas { nodes: cards, ..Canvas::default() }
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn after(mut b: Canvas, moves: &[(String, i64, i64)]) -> Vec<(i64, i64)> {
        apply(&mut b, moves);
        b.nodes.iter().map(|c| (c.x, c.y)).collect()
    }

    #[test]
    fn cards_line_up_on_the_selections_edges() {
        let b = board(vec![card("a", "text", 0, 0, 100, 50), card("b", "text", 40, 100, 200, 30)]);
        let both = ids(&["a", "b"]);
        assert_eq!(after(b.clone(), &align(&b, &both, Align::Left)), vec![(0, 0), (0, 100)]);
        assert_eq!(after(b.clone(), &align(&b, &both, Align::Right)), vec![(140, 0), (40, 100)]);
        assert_eq!(after(b.clone(), &align(&b, &both, Align::Bottom)), vec![(0, 80), (40, 100)]);
        assert_eq!(after(b.clone(), &align(&b, &both, Align::CenterX)), vec![(70, 0), (20, 100)]);
        assert_eq!(after(b.clone(), &align(&b, &both, Align::Top)), vec![(0, 0), (40, 0)]);
    }

    #[test]
    fn a_group_carries_what_lies_inside_it() {
        let b = board(vec![
            card("g", "group", 100, 0, 100, 100),
            card("in", "text", 110, 10, 20, 20),
            card("out", "text", 0, 200, 20, 20),
        ]);
        // `in` is listed but held by `g`: it follows the group.
        let moves = align(&b, &ids(&["g", "in", "out"]), Align::Left);
        assert_eq!(moves, vec![("g".to_string(), -100, 0)]);
        assert_eq!(after(b, &moves), vec![(0, 0), (10, 10), (0, 200)]);
    }

    #[test]
    fn cards_spread_out_and_set_out() {
        let b = board(vec![
            card("a", "text", 0, 0, 10, 10),
            card("b", "text", 15, 50, 10, 10),
            card("c", "text", 100, 20, 10, 10),
        ]);
        let all = ids(&["c", "a", "b"]);
        assert_eq!(after(b.clone(), &arrange(&b, &all, Arrange::SpreadX, 0)), vec![(0, 0), (50, 50), (100, 20)]);
        assert_eq!(after(b.clone(), &arrange(&b, &all, Arrange::Row, 5)), vec![(0, 0), (15, 0), (30, 0)]);
        assert_eq!(after(b.clone(), &arrange(&b, &all, Arrange::Column, 5)), vec![(0, 0), (0, 30), (0, 15)]);
        // Reading order a, c, b in a 2×2 grid.
        assert_eq!(after(b.clone(), &arrange(&b, &all, Arrange::Grid, 5)), vec![(0, 0), (0, 15), (15, 0)]);
        assert!(
            arrange(&b, &ids(&["a", "b"]), Arrange::SpreadY, 0).is_empty(),
            "two cards have no space between to share"
        );
    }

    #[test]
    fn a_moving_card_snaps_to_its_neighbours_then_to_the_grid() {
        let b = board(vec![card("a", "text", 0, 0, 100, 100), card("m", "text", 300, 300, 50, 50)]);
        let on = Snap { grid: true, objects: true };
        let moving = ids(&["m"]);
        // Its left edge 4 units past a's right edge: onto it; its top on the grid.
        assert_eq!(snap_move(&b, &moving, (96, 207, 146, 257), on, 8), (4, -7));
        assert_eq!(snap_move(&b, &moving, (104, 207, 154, 257), Snap { grid: true, objects: false }, 8), (-4, -7));
        assert_eq!(snap_move(&b, &moving, (104, 207, 154, 257), Snap::default(), 8), (0, 0));
        assert_eq!(snap_size(&b, "m", (300, 300, 397, 309), on, 8), (3, -9));
        let objects = Snap { grid: false, objects: true };
        assert_eq!(snap_size(&b, "m", (40, 300, 97, 309), objects, 8), (3, 0), "onto a's right edge");
        assert_eq!((to_grid(-9), to_grid(-11)), (9, -9), "below zero too");
    }
}
