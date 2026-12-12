//! User journeys (`journey`): `title …`, `section …`, then `Task: score: Actor, Actor` lines,
//! a score from 1 to 5. Tasks go left to right under their sections; each one's score sits at
//! its height on a scale, joined to the next.

use super::draw::{block, circle, line, rect, slice, text, title, wrap};
use super::{Anchor, Error, Geometry, Item, MAX_NODES, Metrics, Role, clip, label_lines, pt};

/// A column and the scale, in font sizes.
const COLUMN: f32 = 9.0;
const SCORE_STEP: f32 = 2.0;
/// The most lines of a task's name.
const NAME_LINES: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub name: String,
    pub score: u8,
    pub actors: String,
    pub section: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
/// A `journey`.
pub struct Journey {
    /// Its `title`.
    pub title: Option<String>,
    /// Its sections, in order.
    pub sections: Vec<String>,
    /// Its tasks, in order.
    pub tasks: Vec<Task>,
}

pub fn parse(lines: &[(usize, String)]) -> Result<Journey, Error> {
    let mut j = Journey::default();
    let mut last = 1;
    for (n, t) in lines.iter().filter(|(_, t)| !t.is_empty()).skip(1) {
        last = *n;
        if let Some(r) = super::draw::after(t, "title") {
            j.title = Some(clip(r, 200));
        } else if let Some(r) = super::draw::after(t, "section") {
            j.sections.push(clip(r, 200));
        } else if !t.starts_with("accTitle") && !t.starts_with("accDescr") {
            let mut parts = t.splitn(3, ':');
            let (name, score, actors) = (parts.next(), parts.next(), parts.next());
            let score = score.and_then(|s| s.trim().parse::<u8>().ok()).filter(|s| (1..=5).contains(s));
            let (Some(name), Some(score)) = (name, score) else {
                return Err(Error::new(*n, "a task is `Name: score: Actor, Actor`, its score from 1 to 5"));
            };
            if j.tasks.len() >= MAX_NODES {
                return Err(Error::new(*n, format!("more than {MAX_NODES} tasks")));
            }
            let section = j.sections.len().saturating_sub(1);
            let actors = clip(actors.unwrap_or("").trim(), 120);
            j.tasks.push(Task { name: label_lines(name).join(" "), score, actors, section });
        }
    }
    if j.tasks.is_empty() {
        return Err(Error::new(last, "the journey has no tasks"));
    }
    Ok(j)
}

pub fn layout(j: &Journey, m: &Metrics<'_>) -> Geometry {
    let (fs, lh) = (m.fs(), m.line_h());
    let cw = COLUMN * fs;
    let mut items = Vec::new();
    title(&mut items, j.title.as_deref(), cw * j.tasks.len() as f32 / 2.0, m);
    let band_h = lh * 1.5;
    let name_h = NAME_LINES as f32 * lh + fs;
    let scale_top = band_h + name_h + fs * 2.0;
    let mut dots: Vec<super::Point> = Vec::new();
    // A section's band, over its run of tasks.
    let mut start = 0;
    for (i, t) in j.tasks.iter().enumerate() {
        if j.tasks.get(i + 1).is_none_or(|n| n.section != t.section) {
            let (x, w) = (start as f32 * cw, (i + 1 - start) as f32 * cw - fs * 0.25);
            items.push(rect(x, 0.0, w, band_h, slice(t.section), 3.0));
            if let Some(name) = j.sections.get(t.section) {
                items.push(text(
                    pt(x + w / 2.0, band_h / 2.0),
                    name.clone(),
                    slice(t.section),
                    Anchor::Middle,
                    1.0,
                    true,
                ));
            }
            start = i + 1;
        }
    }
    for (i, t) in j.tasks.iter().enumerate() {
        let x = i as f32 * cw;
        let top = band_h + fs * 0.25;
        items.push(rect(x, top, cw - fs * 0.25, name_h, Role::Node, 3.0));
        let lines = wrap(&t.name, cw - fs * 1.2, NAME_LINES, m);
        items.push(block(pt(x + cw / 2.0, top + name_h / 2.0), lines, Role::Node));
        let y = scale_top + f32::from(5 - t.score) * SCORE_STEP * fs;
        let c = pt(x + cw / 2.0, y);
        items.push(line(vec![pt(c.x, top + name_h), c], Role::Lifeline, true));
        dots.push(c);
    }
    items.push(line(dots.clone(), Role::Edge, false));
    let bottom = scale_top + 4.0 * SCORE_STEP * fs + lh * 1.5;
    for (c, t) in dots.iter().zip(&j.tasks) {
        items.push(circle(*c, fs * 0.9, slice(t.section)));
        items.push(text(*c, t.score.to_string(), slice(t.section), Anchor::Middle, 0.9, true));
        items.push(text(pt(c.x, bottom), t.actors.clone(), Role::Title, Anchor::Middle, 0.85, false));
    }
    let items: Vec<Item> = items;
    Geometry { items, ..Geometry::default() }
}
