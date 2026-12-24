//! What lies under the pointer: a link, a checkbox, a callout's fold, a footnote, a box; and
//! the line and offset a click lands on.

use egui::epaint::text::cursor::CCursor;
use egui::{Pos2, Rect, Vec2, pos2};
use pyrite_engine::model::{Document, Pos};
use pyrite_engine::render::Mode;
use pyrite_engine::render::footnote::Footnotes;

use super::layout::{Icon, Line};
use super::pieces::IconRole;

/// A clickable thing under the pointer.
pub(super) enum Target {
    Box(usize),
    /// A foldable callout's title.
    Fold(usize),
    /// A footnote's reference or its way back: the line to go to.
    Jump(usize),
    /// A link: a click follows it, Mod+click in a new tab.
    Link(Pos),
    /// A note listed by an embedded search.
    Note(String),
    /// A place of something a module drew.
    Widget(crate::widgets::Act),
    /// Reading view: a line's picture (its `nth`), shown full screen on a click.
    Picture(usize, usize),
    /// A sound's bar, where it is, and the point on it.
    Sound(std::sync::Arc<crate::sound::Bar>, Rect, Pos2),
}

/// Where an icon is painted on screen: a square over its em space.
pub(super) fn icon_rect(line: &Line, ic: &Icon) -> Rect {
    let g = line.galley();
    let r0 = g.pos_from_cursor(CCursor::new(ic.at));
    let r1 = g.pos_from_cursor(CCursor::new(ic.at.saturating_add(1)));
    let em = ic.style.font_size.max(4.0);
    let w = if (r1.top() - r0.top()).abs() < 0.5 && r1.left() > r0.left() { r1.left() - r0.left() } else { em };
    let size = (em * 1.1).min(w.max(8.0) * 1.1);
    let mid = super::paint::text_middle(g, ic.at, em).unwrap_or(r0.center().y);
    Rect::from_center_size(pos2(r0.left() + w / 2.0, mid), Vec2::splat(size)).translate(line.origin.to_vec2())
}

/// The line under a screen point. A line that goes on with a paragraph (strict line breaks)
/// shares its first row with the line before: it owns the row from where its text starts.
pub(super) fn line_at(lines: &[Line], p: Pos2) -> Option<&Line> {
    lines.iter().rev().find(|l| {
        let first = l.galley().rows.first().map(|r| r.rect().translate(l.origin.to_vec2()));
        let before_text =
            l.layout.lead > 0.0 && first.is_some_and(|r| r.y_range().contains(p.y)) && p.x < l.origin.x + l.layout.lead;
        l.frame.contains(p) && !before_text
    })
}

/// What a click at `p` acts on, if not the text itself (`command`: Mod is held).
pub(super) fn target_at(
    lines: &[Line],
    doc: &Document,
    p: Pos2,
    command: bool,
    mode: Mode,
    notes: Option<&Footnotes>,
) -> Option<Target> {
    let line = line_at(lines, p)?;
    let note = line.embeds.iter().find_map(|(r, shown)| match shown {
        crate::embeds::Shown::Query(results, _) => results.note_at(*r, p),
        _ => None,
    });
    if let Some(note) = note {
        return Some(Target::Note(note.to_string()));
    }
    let widget = line.embeds.iter().find_map(|(r, shown)| match shown {
        crate::embeds::Shown::Widget(shot) => shot.hit(p - r.min.to_vec2()),
        _ => None,
    });
    if let Some(act) = widget {
        return Some(Target::Widget(act));
    }
    let sound = line.embeds.iter().find_map(|(r, shown)| match shown {
        crate::embeds::Shown::Sound(bar, _) | crate::embeds::Shown::Video(bar, _) if r.contains(p) => {
            Some(Target::Sound(bar.clone(), *r, p))
        }
        _ => None,
    });
    if sound.is_some() {
        return sound;
    }
    if mode == Mode::Reading {
        let mut pictures = line.embeds.iter().filter(|(_, shown)| matches!(shown, crate::embeds::Shown::Image(..)));
        if let Some(nth) = pictures.position(|(r, _)| r.contains(p)) {
            return Some(Target::Picture(line.block, nth));
        }
    }
    // A foldable callout's title: its icons, or the whole line but its links (below).
    let foldable = line.layout.icons.iter().any(|ic| ic.role == IconRole::Fold);
    for ic in &line.layout.icons {
        if !icon_rect(line, ic).expand(3.0).contains(p) {
            continue;
        }
        match ic.role {
            IconRole::Back => {
                let note = notes.and_then(|n| n.defined_at(line.block));
                return note.map(|n| Target::Jump(n.first_ref.0));
            }
            _ if foldable => return Some(Target::Fold(line.block)),
            _ => {}
        }
    }
    let c = line.char_at(p);
    // Reading view: a footnote's number leads to its definition at the end.
    if let Some(n) = notes.filter(|_| mode == Mode::Reading) {
        let text = doc.block(line.block).map_or("", |b| b.text.as_str());
        if let Some(def) = n.ref_at(text, line.offset_of(text, c)) {
            return Some(Target::Jump(def));
        }
    }
    // A box spans its placeholder: the click lands on either side of its first character.
    if line.layout.boxes.iter().any(|b| c >= b.shown.start && c <= b.shown.end) {
        return Some(Target::Box(line.block));
    }
    // A link being edited is text: only Mod+click follows it (the owner's rule, 2026-12-21).
    let text = doc.block(line.block).map_or("", |b| b.text.as_str());
    let Some((link, off)) = line.link_under(text, p) else {
        return foldable.then_some(Target::Fold(line.block));
    };
    (command || !line.edits(link)).then(|| Target::Link(Pos::new(line.block, off)))
}

/// The source position under a screen point: the line whose box is nearest vertically; below
/// the note's last line, the note's end (as in Obsidian: a short note's blank room under it,
/// touched, writes at its end).
pub(super) fn hit_lines(lines: &[Line], doc: &Document, p: Pos2) -> Option<Pos> {
    let lowest = lines.iter().max_by(|a, b| a.rect().bottom().total_cmp(&b.rect().bottom()));
    if lowest.is_some_and(|l| l.block + 1 == doc.blocks.len() && p.y > l.rect().bottom()) {
        return Some(doc.end());
    }
    let line = line_at(lines, p).or_else(|| {
        lines.iter().min_by(|a, b| {
            let d = |l: &Line| {
                let r = l.rect();
                if p.y < r.top() {
                    r.top() - p.y
                } else if p.y > r.bottom() {
                    p.y - r.bottom()
                } else {
                    0.0
                }
            };
            d(a).total_cmp(&d(b))
        })
    })?;
    let text = doc.block(line.block).map_or("", |b| b.text.as_str());
    let off = line.hit(text, p);
    Some(doc.clamp(Pos::new(line.block, off)))
}
