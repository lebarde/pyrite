//! What the charts' layouts share: making items, and reading their sources' small syntax.

use super::{Anchor, Item, Line, Metrics, Outline, Point, Role, SLICE_COLORS, Shape, Text, pt};

/// A line of text.
pub(super) fn text(at: Point, line: impl Into<String>, role: Role, anchor: Anchor, size: f32, bold: bool) -> Item {
    Item::Text(Text { at, lines: vec![line.into()], role, anchor, size, bold, width: 0.0 })
}

/// Several lines of text, centred on `at`.
pub(super) fn block(at: Point, lines: Vec<String>, role: Role) -> Item {
    Item::Text(Text { at, lines, role, anchor: Anchor::Middle, size: 1.0, bold: false, width: 0.0 })
}

/// A rectangle.
pub(super) fn rect(x: f32, y: f32, w: f32, h: f32, role: Role, round: f32) -> Item {
    Item::Shape(Shape { x, y, w, h, outline: Outline::Rect { round }, role })
}

pub(super) fn circle(c: Point, r: f32, role: Role) -> Item {
    Item::Shape(Shape { x: c.x - r, y: c.y - r, w: 2.0 * r, h: 2.0 * r, outline: Outline::Circle, role })
}

pub(super) fn line(points: Vec<Point>, role: Role, dashed: bool) -> Item {
    Item::Line(Line { points, role, dashed })
}

/// The chart's title, above `y = 0`, centred on `x`.
pub(super) fn title(items: &mut Vec<Item>, title: Option<&str>, x: f32, m: &Metrics<'_>) {
    if let Some(t) = title {
        items.push(text(pt(x, -m.line_h()), t, Role::Title, Anchor::Middle, 1.2, true));
    }
}

/// The colour of the `k`-th section or series.
pub(super) fn slice(k: usize) -> Role {
    Role::Slice((k % usize::from(SLICE_COLORS)) as u8)
}

/// The same colour, for a line.
pub(super) fn series(k: usize) -> Role {
    Role::Series((k % usize::from(SLICE_COLORS)) as u8)
}

/// The same colour, for a flow.
pub(super) fn flow(k: usize) -> Role {
    Role::Flow((k % usize::from(SLICE_COLORS)) as u8)
}

/// What follows `word` at the start of `line` and a space or the end of it.
pub(super) fn after<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(word)?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

/// `text` without the quotes around it, if it has some.
pub(super) fn unquote(text: &str) -> &str {
    let t = text.trim();
    t.strip_prefix('"').and_then(|r| r.strip_suffix('"')).unwrap_or(t)
}

/// `text`'s words in lines at most `width` wide, at most `max` lines.
pub(super) fn wrap(text: &str, width: f32, max: usize, m: &Metrics<'_>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let tried = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if !line.is_empty() && (m.measure)(&tried) > width {
            out.push(std::mem::replace(&mut line, word.to_string()));
        } else {
            line = tried;
        }
    }
    if !line.is_empty() || out.is_empty() {
        out.push(line);
    }
    if out.len() > max {
        out.truncate(max);
        if let Some(last) = out.last_mut() {
            last.push('…');
        }
    }
    out
}

/// A smooth curve between two points leaving and arriving level, in `steps` pieces.
pub(super) fn curve(a: Point, b: Point, steps: usize) -> Vec<Point> {
    let mid = (a.x + b.x) / 2.0;
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps.max(1) as f32;
            let u = 1.0 - t;
            let x = u * u * u * a.x + 3.0 * u * u * t * mid + 3.0 * u * t * t * mid + t * t * t * b.x;
            let y = u * u * u * a.y + 3.0 * u * u * t * a.y + 3.0 * u * t * t * b.y + t * t * t * b.y;
            pt(x, y)
        })
        .collect()
}
