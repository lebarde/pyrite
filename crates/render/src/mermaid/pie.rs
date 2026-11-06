//! Pie charts: `pie` (`showData` shows the values), `title …`, then `"Label" : value` lines.
//! Slices go clockwise from 12 o'clock in source order, each with its share; a legend sits
//! on the right.

use super::{
    Anchor, Error, Geometry, Item, MAX_SLICES, Metrics, Outline, Role, SLICE_COLORS, Shape, Text, clip, label_lines, pt,
};

#[derive(Clone, Debug, PartialEq)]
/// A `pie`.
pub struct Pie {
    /// Its `title`.
    pub title: Option<String>,
    /// `showData`: the values are written beside the names.
    pub show_data: bool,
    /// Each slice's name and value.
    pub slices: Vec<(String, f64)>,
}

pub fn parse(lines: &[(usize, String)]) -> Result<Pie, Error> {
    let mut pie = Pie { title: None, show_data: false, slices: Vec::new() };
    let mut header = true;
    let mut last = 1;
    for (n, text) in lines {
        last = *n;
        let mut t = text.trim();
        if t.is_empty() {
            continue;
        }
        if header {
            header = false;
            t = t.strip_prefix("pie").unwrap_or(t).trim();
            if let Some(r) = t.strip_prefix("showData") {
                pie.show_data = true;
                t = r.trim();
            }
            if let Some(r) = t.strip_prefix("title") {
                pie.title = Some(clip(r.trim(), 200));
            }
            continue;
        }
        if let Some(r) = t.strip_prefix("title") {
            pie.title = Some(clip(r.trim(), 200));
            continue;
        }
        if t == "showData" {
            pie.show_data = true;
            continue;
        }
        if t.starts_with("accTitle") || t.starts_with("accDescr") {
            continue;
        }
        let Some((label, value)) = t.rsplit_once(':') else {
            return Err(Error::new(*n, "a slice is `\"Label\" : value`"));
        };
        let value: f64 = value
            .trim()
            .parse()
            .map_err(|_| Error::new(*n, format!("`{}` is not a number", clip(value.trim(), 30))))?;
        if !value.is_finite() || value < 0.0 {
            return Err(Error::new(*n, "a slice's value is a positive number"));
        }
        if pie.slices.len() >= MAX_SLICES {
            return Err(Error::new(*n, format!("more than {MAX_SLICES} slices")));
        }
        let label = label_lines(label.trim()).join(" ");
        pie.slices.push((label, value));
    }
    if pie.slices.is_empty() {
        return Err(Error::new(last, "the pie has no slices"));
    }
    Ok(pie)
}

/// A value as written in the legend: without trailing zeros.
pub(super) fn number(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{v:.0}")
    } else {
        format!("{v:.2}").trim_end_matches('0').to_string()
    }
}

pub fn layout(pie: &Pie, m: &Metrics<'_>) -> Geometry {
    let fs = m.fs();
    let lh = m.line_h();
    let r = fs * 7.0;
    let mut items = Vec::new();
    let mut top = 0.0;
    if let Some(t) = &pie.title {
        items.push(Item::Text(Text {
            at: pt(r, lh * 0.6),
            lines: vec![t.clone()],
            role: Role::Title,
            anchor: Anchor::Middle,
            size: 1.2,
            bold: true,
            width: 0.0,
        }));
        top = lh * 1.8;
    }
    let total: f64 = pie.slices.iter().map(|s| s.1).sum();
    let c = pt(r, top + r);
    let mut angle = 0.0f64;
    let tau = std::f64::consts::TAU;
    let mut texts = Vec::new();
    for (k, (_, v)) in pie.slices.iter().enumerate() {
        let share = if total > 0.0 { v / total } else { 0.0 };
        let role = Role::Slice((k % usize::from(SLICE_COLORS)) as u8);
        let (from, to) = (angle, angle + share * tau);
        angle = to;
        if share <= 0.0 {
            continue;
        }
        items.push(Item::Shape(Shape {
            x: c.x - r,
            y: c.y - r,
            w: 2.0 * r,
            h: 2.0 * r,
            outline: Outline::Wedge { from: from as f32, to: to as f32 },
            role,
        }));
        if share >= 0.04 {
            let mid = ((from + to) / 2.0) as f32 - std::f32::consts::FRAC_PI_2;
            let at = pt(c.x + r * 0.65 * mid.cos(), c.y + r * 0.65 * mid.sin());
            texts.push(Item::Text(Text {
                at,
                lines: vec![format!("{:.0}%", share * 100.0)],
                role,
                anchor: Anchor::Middle,
                size: 0.9,
                bold: false,
                width: 0.0,
            }));
        }
    }
    items.extend(texts);
    // The legend.
    let lx = 2.0 * r + fs * 2.0;
    let rows = pie.slices.len() as f32;
    let mut ly = c.y - rows * lh / 2.0 + lh / 2.0;
    for (k, (label, v)) in pie.slices.iter().enumerate() {
        let role = Role::Slice((k % usize::from(SLICE_COLORS)) as u8);
        let s = fs * 0.8;
        items.push(Item::Shape(Shape {
            x: lx,
            y: ly - s / 2.0,
            w: s,
            h: s,
            outline: Outline::Rect { round: 0.0 },
            role,
        }));
        let text = if pie.show_data { format!("{label} [{}]", number(*v)) } else { label.clone() };
        items.push(Item::Text(Text {
            at: pt(lx + s + fs * 0.5, ly),
            lines: vec![text],
            role: Role::Title,
            anchor: Anchor::Start,
            size: 1.0,
            bold: false,
            width: 0.0,
        }));
        ly += lh;
    }
    Geometry { items, ..Geometry::default() }
}
