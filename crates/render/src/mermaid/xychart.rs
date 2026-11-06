//! XY charts (`xychart-beta`): `title "…"`, `x-axis "Name" [a, b, c]` or `x-axis "Name" 0 --> 10`,
//! `y-axis "Name" 0 --> 100`, then `bar [1, 2, 3]` and `line [1, 2, 3]`. `horizontal` is read and
//! drawn upright.

use super::draw::{after, circle, line, rect, series, slice, text, title, unquote};
use super::pie::number;
use super::{Anchor, Error, Geometry, Item, MAX_NODES, MAX_SLICES, Metrics, Role, clip, pt};

/// The plot's size and the gridlines' number.
const PLOT: (f32, f32) = (32.0, 20.0);
const GRID: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub bar: bool,
    pub values: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
/// An `xychart-beta` chart.
pub struct XyChart {
    /// Its `title`.
    pub title: Option<String>,
    /// The horizontal axis's name.
    pub x_name: Option<String>,
    /// The vertical axis's name.
    pub y_name: Option<String>,
    /// The horizontal axis's categories, when it has some.
    pub categories: Vec<String>,
    /// The horizontal axis's range, when it has one.
    pub x_range: Option<(f64, f64)>,
    /// The vertical axis's range; without one, the series' own.
    pub y_range: Option<(f64, f64)>,
    /// The bars and lines, in order.
    pub series: Vec<Series>,
}

/// `"Name"` at the start of an axis, and what follows.
fn axis_name(r: &str) -> (Option<String>, &str) {
    let r = r.trim();
    if let Some(q) = r.strip_prefix('"')
        && let Some((name, rest)) = q.split_once('"')
    {
        return (Some(clip(name, 120)), rest.trim());
    }
    if r.starts_with('[') || r.contains("-->") && r.split_whitespace().next().is_some_and(|w| w.parse::<f64>().is_ok())
    {
        return (None, r);
    }
    match r.split_once(char::is_whitespace) {
        Some((name, rest)) => (Some(clip(name, 120)), rest.trim()),
        None => (Some(clip(r, 120)), ""),
    }
}

fn range(r: &str) -> Option<(f64, f64)> {
    let (a, b) = r.split_once("-->")?;
    let (a, b) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
    (a.is_finite() && b.is_finite() && a < b).then_some((a, b))
}

/// `[a, b, c]` as its items.
fn list(r: &str) -> Option<Vec<&str>> {
    let inner = r.trim().strip_prefix('[')?.strip_suffix(']')?;
    Some(inner.split(',').map(str::trim).collect())
}

pub fn parse(lines: &[(usize, String)]) -> Result<XyChart, Error> {
    let mut c = XyChart::default();
    let mut last = 1;
    for (n, t) in lines.iter().filter(|(_, t)| !t.is_empty()).skip(1) {
        last = *n;
        if let Some(r) = after(t, "title") {
            c.title = Some(clip(unquote(r), 200));
        } else if let Some(r) = after(t, "x-axis") {
            let (name, rest) = axis_name(r);
            c.x_name = name;
            c.x_range = range(rest);
            let items = list(rest).unwrap_or_default();
            c.categories = items.iter().take(MAX_NODES).map(|i| clip(unquote(i), 40)).collect();
        } else if let Some(r) = after(t, "y-axis") {
            let (name, rest) = axis_name(r);
            c.y_name = name;
            c.y_range = range(rest);
        } else if let Some((bar, r)) =
            after(t, "bar").map(|r| (true, r)).or_else(|| after(t, "line").map(|r| (false, r)))
        {
            // (A series' name isn't drawn: Mermaid's legend is off by default.)
            let at = r.find('[').unwrap_or(0);
            let items = r.get(at..).and_then(list).ok_or_else(|| Error::new(*n, "a series is `bar [1, 2, 3]`"))?;
            let values: Option<Vec<f64>> =
                items.iter().map(|i| i.parse().ok().filter(|v: &f64| v.is_finite())).collect();
            let values = values.ok_or_else(|| Error::new(*n, "a series holds numbers"))?;
            if values.len() > MAX_NODES || c.series.len() >= MAX_SLICES {
                return Err(Error::new(*n, format!("more than {MAX_SLICES} series or {MAX_NODES} values")));
            }
            c.series.push(Series { bar, values });
        } else if !t.starts_with("accTitle") && !t.starts_with("accDescr") {
            return Err(Error::new(*n, format!("`{}` isn't part of an XY chart", clip(t, 40))));
        }
    }
    if c.series.iter().all(|s| s.values.is_empty()) {
        return Err(Error::new(last, "the chart has no values"));
    }
    Ok(c)
}

pub fn layout(c: &XyChart, m: &Metrics<'_>) -> Geometry {
    let fs = m.fs();
    let (w, h) = (PLOT.0 * fs, PLOT.1 * fs);
    let count = c.series.iter().map(|s| s.values.len()).max().unwrap_or(1).max(1);
    let values = c.series.iter().flat_map(|s| s.values.iter().copied());
    let (low, high) = c.y_range.unwrap_or_else(|| {
        let (a, b) = values.fold((0.0f64, 0.0f64), |(a, b), v| (a.min(v), b.max(v)));
        (a, if b > a { b } else { a + 1.0 })
    });
    let y_of = |v: f64| h - (((v - low) / (high - low)).clamp(0.0, 1.0) as f32) * h;
    let slot = w / count as f32;
    let mut items: Vec<Item> = Vec::new();
    title(&mut items, c.title.as_deref(), w / 2.0, m);
    for g in 0..=GRID {
        let v = low + (high - low) * g as f64 / GRID as f64;
        let y = y_of(v);
        items.push(line(vec![pt(0.0, y), pt(w, y)], Role::Lifeline, g != 0));
        let label = number(v);
        let at = pt(-fs * 0.5 - (m.measure)(&label) * 0.85, y);
        items.push(text(at, label, Role::Title, Anchor::Start, 0.85, false));
    }
    items.push(line(vec![pt(0.0, 0.0), pt(0.0, h)], Role::Edge, false));
    for k in 0..count {
        let x = slot * (k as f32 + 0.5);
        let label = c.categories.get(k).cloned().or_else(|| {
            let (a, b) = c.x_range?;
            Some(number(a + (b - a) * k as f64 / count.saturating_sub(1).max(1) as f64))
        });
        if let Some(label) = label {
            items.push(text(pt(x, h + m.line_h()), label, Role::Title, Anchor::Middle, 0.85, false));
        }
    }
    if let Some(name) = &c.x_name {
        items.push(text(pt(w / 2.0, h + m.line_h() * 2.2), name.clone(), Role::Title, Anchor::Middle, 0.95, true));
    }
    if let Some(name) = &c.y_name {
        items.push(text(pt(0.0, -m.line_h() * 0.8), name.clone(), Role::Title, Anchor::Start, 0.95, true));
    }
    let bars = c.series.iter().filter(|s| s.bar).count().max(1);
    let bar_w = slot * 0.8 / bars as f32;
    let mut bar_k = 0usize;
    for (i, s) in c.series.iter().enumerate() {
        if s.bar {
            for (k, v) in s.values.iter().enumerate() {
                let (top, base) = (y_of(*v), y_of(low.max(0.0)));
                let x = slot * (k as f32 + 0.1) + bar_w * bar_k as f32;
                items.push(rect(x, top.min(base), bar_w, (base - top).abs(), slice(i), 0.0));
            }
            bar_k = bar_k.saturating_add(1);
        } else {
            let at = |(k, v): (usize, &f64)| pt(slot * (k as f32 + 0.5), y_of(*v));
            let points: Vec<_> = s.values.iter().enumerate().map(at).collect();
            items.push(line(points.clone(), series(i), false));
            items.extend(points.into_iter().map(|p| circle(p, fs * 0.2, slice(i))));
        }
    }
    Geometry { items, ..Geometry::default() }
}
