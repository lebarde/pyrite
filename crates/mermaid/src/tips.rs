//! What an edge ends with: arrow heads, a class diagram's triangles and diamonds, an entity
//! diagram's crow's feet. Hollow marks are closed lines, so painters need nothing more than
//! lines and filled heads, and the edge stops at their base: nothing shows through them.

use super::{Head, Item, Line, Point, Role, arc, pt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tip {
    None,
    Arrow,
    Circle,
    Cross,
    /// Inheritance, realization: a hollow triangle.
    Triangle,
    /// Composition: a filled diamond.
    Diamond,
    /// Aggregation: a hollow diamond.
    HollowDiamond,
    /// Crow's feet of an entity diagram: exactly one, at most one, at least one, any number.
    One,
    ZeroOrOne,
    OneOrMore,
    ZeroOrMore,
}

/// A crow's foot's length, and half its width, in tip sizes.
const FOOT_LENGTH: f32 = 1.2;
const FOOT_HALF_WIDTH: f32 = 0.7;
/// A small circle's radius, in tip sizes.
const RING: f32 = 0.4;

/// How far an edge stops short of its end to leave room for a tip.
fn room(tip: Tip, size: f32) -> f32 {
    let foot = size * FOOT_LENGTH;
    let ring = size * RING;
    match tip {
        Tip::Arrow => size,
        Tip::Circle => size * 0.8,
        Tip::Cross => size * 0.5,
        Tip::Triangle => size * 1.1,
        Tip::Diamond | Tip::HollowDiamond => size * 1.6,
        Tip::ZeroOrOne => foot * 0.6 + 2.0 * ring,
        Tip::ZeroOrMore => foot + 2.0 * ring,
        Tip::None | Tip::One | Tip::OneOrMore => 0.0,
    }
}

/// The end of an edge and the way it arrives: `u` along it, `n` across it.
#[derive(Clone, Copy)]
struct Arrival {
    end: Point,
    u: (f32, f32),
    n: (f32, f32),
}

impl Arrival {
    /// `back` before the end along the edge, `side` across it.
    fn at(self, back: f32, side: f32) -> Point {
        pt(self.end.x - self.u.0 * back + self.n.0 * side, self.end.y - self.u.1 * back + self.n.1 * side)
    }

    fn line(self, points: Vec<Point>, role: Role) -> Item {
        Item::Line(Line { points, role, dashed: false })
    }

    /// A bar across the edge.
    fn bar(self, back: f32, half: f32, role: Role) -> Item {
        self.line(vec![self.at(back, -half), self.at(back, half)], role)
    }

    /// A small circle, hollow, that ends `back` before the end.
    fn ring(self, back: f32, r: f32, role: Role) -> Item {
        let mut ring = Vec::new();
        arc(&mut ring, self.at(back + r, 0.0), r, r, 0.0, std::f32::consts::TAU, 16);
        self.line(ring, role)
    }

    /// The three toes of a crow's foot, from a point `length` before the end.
    fn crow(self, length: f32, half: f32, role: Role) -> [Item; 2] {
        let heel = self.at(length, 0.0);
        [self.line(vec![self.at(0.0, half), heel], role), self.line(vec![self.at(0.0, -half), heel], role)]
    }

    /// A closed outline through points given as (back, side).
    fn outline(self, corners: &[(f32, f32)], role: Role) -> Item {
        let mut points: Vec<Point> = corners.iter().map(|(b, s)| self.at(*b, *s)).collect();
        points.extend(points.first().copied());
        self.line(points, role)
    }
}

/// The way a line arrives at its last point, measured over the last `size` of it.
fn arrival(points: &[Point], size: f32) -> Option<Arrival> {
    let end = points.last().copied()?;
    let mut from = end;
    for p in points.iter().rev().skip(1) {
        from = *p;
        if ((p.x - end.x).powi(2) + (p.y - end.y).powi(2)).sqrt() >= size {
            break;
        }
    }
    let (dx, dy) = (end.x - from.x, end.y - from.y);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-3 {
        return None;
    }
    let u = (dx / len, dy / len);
    Some(Arrival { end, u, n: (-u.1, u.0) })
}

/// Where a label for this end of a line sits: beside the line, just before its end.
pub fn beside_end(points: &[Point], along: f32, side: f32) -> Option<Point> {
    let a = arrival(points, along)?;
    Some(a.at(along, side))
}

/// Cut a tip's room off the end of a line, and give the tip's items.
pub fn tip(points: &mut Vec<Point>, tip: Tip, size: f32, role: Role) -> Vec<Item> {
    if tip == Tip::None || points.len() < 2 {
        return Vec::new();
    }
    let Some(a) = arrival(points, size) else { return Vec::new() };
    let back = room(tip, size);
    if back > 0.0 {
        let (end, u) = (a.end, a.u);
        while points.len() > 1 && points.last().is_some_and(|p| (p.x - end.x) * u.0 + (p.y - end.y) * u.1 > -back) {
            points.pop();
        }
        points.push(a.at(back, 0.0));
    }
    let foot = size * FOOT_LENGTH;
    let half = size * FOOT_HALF_WIDTH;
    let ring = size * RING;
    match tip {
        Tip::None => Vec::new(),
        Tip::Arrow => {
            let w = size * 0.45;
            vec![Item::Head(Head { points: vec![a.end, a.at(back, w), a.at(back, -w)], role })]
        }
        Tip::Circle => {
            let mut disc = Vec::new();
            arc(&mut disc, a.at(ring, 0.0), ring, ring, 0.0, std::f32::consts::TAU, 16);
            disc.pop();
            vec![Item::Head(Head { points: disc, role })]
        }
        Tip::Cross => {
            let (c, d) = (ring, ring * 0.7);
            vec![
                a.line(vec![a.at(c - d, -d), a.at(c + d, d)], role),
                a.line(vec![a.at(c - d, d), a.at(c + d, -d)], role),
            ]
        }
        Tip::Triangle => vec![a.outline(&[(0.0, 0.0), (back, half), (back, -half)], role)],
        Tip::Diamond => {
            let points = vec![a.end, a.at(back / 2.0, half * 0.75), a.at(back, 0.0), a.at(back / 2.0, -half * 0.75)];
            vec![Item::Head(Head { points, role })]
        }
        Tip::HollowDiamond => {
            vec![a.outline(&[(0.0, 0.0), (back / 2.0, half * 0.75), (back, 0.0), (back / 2.0, -half * 0.75)], role)]
        }
        Tip::One => vec![a.bar(foot * 0.5, half, role), a.bar(foot * 0.95, half, role)],
        Tip::ZeroOrOne => vec![a.bar(foot * 0.3, half, role), a.ring(foot * 0.6, ring, role)],
        Tip::OneOrMore => {
            let mut items = a.crow(foot, half, role).to_vec();
            items.push(a.bar(foot * 1.3, half, role));
            items
        }
        Tip::ZeroOrMore => {
            let mut items = a.crow(foot, half, role).to_vec();
            items.push(a.ring(foot, ring, role));
            items
        }
    }
}
