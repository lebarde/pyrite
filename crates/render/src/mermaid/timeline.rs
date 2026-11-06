//! Timelines (`timeline`): `title …`, `section …`, then `period : event : event` lines; a line
//! starting with `:` adds events to the period before. Periods go left to right on an axis,
//! their events stacked under them.

use super::draw::{after, block, line, rect, slice, text, title, wrap};
use super::{Anchor, Error, Geometry, MAX_NODES, Metrics, Role, clip, label_lines, pt};

/// A column, in font sizes.
const COLUMN: f32 = 11.0;
/// The most lines of an event.
const EVENT_LINES: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct Period {
    pub name: String,
    pub events: Vec<String>,
    pub section: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
/// A `timeline`.
pub struct Timeline {
    /// Its `title`.
    pub title: Option<String>,
    /// Its sections, in order.
    pub sections: Vec<String>,
    /// Its periods, in order.
    pub periods: Vec<Period>,
}

pub fn parse(lines: &[(usize, String)]) -> Result<Timeline, Error> {
    let mut tl = Timeline::default();
    let mut count = 0usize;
    let mut last = 1;
    for (n, t) in lines.iter().filter(|(_, t)| !t.is_empty()).skip(1) {
        last = *n;
        if let Some(r) = after(t, "title") {
            tl.title = Some(clip(r, 200));
            continue;
        }
        if let Some(r) = after(t, "section") {
            tl.sections.push(clip(r, 200));
            continue;
        }
        if t.starts_with("accTitle") || t.starts_with("accDescr") {
            continue;
        }
        let mut parts = t.split(':').map(|p| label_lines(p).join(" "));
        let first = parts.next().unwrap_or_default();
        if !t.starts_with(':') {
            let section = tl.sections.len().checked_sub(1);
            tl.periods.push(Period { name: first, events: Vec::new(), section });
        }
        let Some(period) = tl.periods.last_mut() else {
            return Err(Error::new(*n, "an event needs a period before it"));
        };
        for e in parts.filter(|e| !e.is_empty()) {
            count = count.saturating_add(1);
            if count > MAX_NODES {
                return Err(Error::new(*n, format!("more than {MAX_NODES} events")));
            }
            period.events.push(e);
        }
    }
    if tl.periods.is_empty() {
        return Err(Error::new(last, "the timeline has no periods"));
    }
    Ok(tl)
}

pub fn layout(tl: &Timeline, m: &Metrics<'_>) -> Geometry {
    let (fs, lh) = (m.fs(), m.line_h());
    let cw = COLUMN * fs;
    let width = cw * tl.periods.len() as f32;
    let mut items = Vec::new();
    title(&mut items, tl.title.as_deref(), width / 2.0, m);
    let mut top = 0.0;
    if !tl.sections.is_empty() {
        let band = lh * 1.5;
        let mut start = 0;
        for (i, p) in tl.periods.iter().enumerate() {
            if tl.periods.get(i + 1).is_none_or(|n| n.section != p.section) {
                if let Some(s) = p.section {
                    let (x, w) = (start as f32 * cw, (i + 1 - start) as f32 * cw - fs * 0.25);
                    items.push(rect(x, 0.0, w, band, slice(s), 3.0));
                    let name = tl.sections.get(s).cloned().unwrap_or_default();
                    items.push(text(pt(x + w / 2.0, band / 2.0), name, slice(s), Anchor::Middle, 1.0, true));
                }
                start = i + 1;
            }
        }
        top = band + fs * 0.5;
    }
    let period_h = lh * 1.6;
    let axis = top + period_h + fs;
    items.push(line(vec![pt(0.0, axis), pt(width, axis)], Role::Thick, false));
    for (i, p) in tl.periods.iter().enumerate() {
        let x = i as f32 * cw;
        let colour = p.section.unwrap_or(i);
        items.push(rect(x + fs * 0.25, top, cw - fs * 0.5, period_h, slice(colour), 3.0));
        let name = wrap(&p.name, cw - fs, 1, m).join(" ");
        items.push(text(pt(x + cw / 2.0, top + period_h / 2.0), name, slice(colour), Anchor::Middle, 1.0, true));
        let mut y = axis + fs;
        let mut boxes = Vec::new();
        for e in &p.events {
            let lines = wrap(e, cw - fs * 1.5, EVENT_LINES, m);
            let h = lines.len() as f32 * lh + fs * 0.6;
            let c = pt(x + cw / 2.0, y + h / 2.0);
            boxes.push(rect(x + fs * 0.25, y, cw - fs * 0.5, h, Role::Node, 3.0));
            boxes.push(block(c, lines, Role::Node));
            y += h + fs * 0.5;
        }
        items.push(line(vec![pt(x + cw / 2.0, top + period_h), pt(x + cw / 2.0, y - fs * 0.5)], Role::Lifeline, true));
        items.extend(boxes);
    }
    Geometry { items, ..Geometry::default() }
}
