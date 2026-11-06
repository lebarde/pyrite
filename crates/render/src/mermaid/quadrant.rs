//! Quadrant charts (`quadrantChart`): `title …`, `x-axis Low --> High`, `y-axis Low --> High`,
//! `quadrant-1 …` to `quadrant-4 …` (1 at the top right, going anticlockwise), then points,
//! `Name: [0.3, 0.6]`, between 0 and 1. Style settings after a point are left out.

use super::draw::{after, circle, rect, slice, text, title, unquote};
use super::{Anchor, Error, Geometry, MAX_NODES, Metrics, Role, clip, label_lines, pt};

/// The chart's side, in font sizes.
const SIDE: f32 = 26.0;

#[derive(Clone, Debug, Default, PartialEq)]
/// A `quadrantChart`.
pub struct Quadrant {
    /// Its `title`.
    pub title: Option<String>,
    /// The ends of the horizontal axis.
    pub x_axis: (String, String),
    /// The ends of the vertical axis.
    pub y_axis: (String, String),
    /// `quadrant-1` to `quadrant-4`: 1 at the top right, going anticlockwise.
    pub names: [String; 4],
    /// Each point's name, and where it is.
    pub points: Vec<(String, f32, f32)>,
}

/// `Low --> High`, or just `Low`.
fn ends(r: &str) -> (String, String) {
    let (a, b) = r.split_once("-->").unwrap_or((r, ""));
    (clip(unquote(a), 80), clip(unquote(b), 80))
}

fn point(t: &str) -> Option<(String, f32, f32)> {
    let (name, rest) = t.rsplit_once(":::").map_or(t, |(a, _)| a).split_once('[')?;
    let (values, _) = rest.split_once(']')?;
    let (x, y) = values.split_once(',')?;
    let (x, y) = (x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?);
    let ok = |v: f32| (0.0..=1.0).contains(&v);
    (ok(x) && ok(y)).then(|| (label_lines(name.trim().trim_end_matches(':')).join(" "), x, y))
}

pub fn parse(lines: &[(usize, String)]) -> Result<Quadrant, Error> {
    let mut q = Quadrant::default();
    for (n, t) in lines.iter().filter(|(_, t)| !t.is_empty()).skip(1) {
        if let Some(r) = after(t, "title") {
            q.title = Some(clip(r, 200));
        } else if let Some(r) = after(t, "x-axis") {
            q.x_axis = ends(r);
        } else if let Some(r) = after(t, "y-axis") {
            q.y_axis = ends(r);
        } else if let Some((i, r)) = (1..=4).find_map(|i| Some((i, after(t, &format!("quadrant-{i}"))?))) {
            if let Some(name) = q.names.get_mut(i - 1) {
                *name = clip(unquote(r), 80);
            }
        } else if !t.starts_with("accTitle") && !t.starts_with("accDescr") {
            let p = point(t).ok_or_else(|| Error::new(*n, "a point is `Name: [x, y]`, each from 0 to 1"))?;
            if q.points.len() >= MAX_NODES {
                return Err(Error::new(*n, format!("more than {MAX_NODES} points")));
            }
            q.points.push(p);
        }
    }
    Ok(q)
}

pub fn layout(q: &Quadrant, m: &Metrics<'_>) -> Geometry {
    let fs = m.fs();
    let side = SIDE * fs;
    let half = side / 2.0;
    let mut items = Vec::new();
    title(&mut items, q.title.as_deref(), half, m);
    // Quadrant 1 is top right, then anticlockwise: their cells, as (column, row).
    let cells = [(1.0, 0.0), (0.0, 0.0), (0.0, 1.0), (1.0, 1.0)];
    for (k, (col, row)) in cells.iter().enumerate() {
        let (x, y) = (col * half, row * half);
        items.push(rect(x, y, half, half, Role::Band, 0.0));
        items.push(rect(x, y, half, half, Role::Frame, 0.0));
        let name = q.names.get(k).cloned().unwrap_or_default();
        items.push(text(pt(x + half / 2.0, y + fs), name, Role::Title, Anchor::Middle, 1.0, true));
    }
    let (below, left) = (side + m.line_h(), -fs);
    let axis = |a: &(String, String), place: f32| [(place, a.0.clone()), (place + half, a.1.clone())];
    for (x, label) in axis(&q.x_axis, 0.0) {
        items.push(text(pt(x + half / 2.0, below), label, Role::Title, Anchor::Middle, 0.9, false));
    }
    for (y, label) in axis(&q.y_axis, 0.0) {
        // (The lower half names the low end.)
        let at = side - y - half / 2.0;
        let w = (m.measure)(&label) * 0.9;
        items.push(text(pt(left - w, at), label, Role::Title, Anchor::Start, 0.9, false));
    }
    for (k, (name, x, y)) in q.points.iter().enumerate() {
        let c = pt(x * side, (1.0 - y) * side);
        items.push(circle(c, fs * 0.4, slice(k)));
        items.push(text(pt(c.x, c.y + fs), name.clone(), Role::Title, Anchor::Middle, 0.85, false));
    }
    Geometry { items, ..Geometry::default() }
}
