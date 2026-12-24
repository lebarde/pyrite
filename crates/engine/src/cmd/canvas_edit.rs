//! Canvas commands on what is already on the board: colours, arrows, and several cards at once.
//! A group moves with what lies inside it, as the board shows it.

use serde_json::json;

use crate::canvas::{CanvasView, Edge, FAR, inside};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// Most cards in one call.
const MAX_IDS: usize = 10_000;

crate::choice! {
    /// What an end of an arrow shows.
    pub enum End {
        None = "none",
        Arrow = "arrow",
    }
}

params! {
    pub struct SetColor {
        /// Cards or arrows.
        ids: Vec<String>,
        /// "1"…"6", "#rrggbb", or "" for none.
        color: String,
    }
}

params! {
    pub struct EditArrow {
        /// The arrow.
        id: String,
        /// "": none.
        label: Option<String>,
        from_end: Option<End>,
        to_end: Option<End>,
        /// Another card to leave.
        from: Option<String>,
        /// Another card to reach.
        to: Option<String>,
        from_side: Option<super::canvas::Side>,
        to_side: Option<super::canvas::Side>,
        /// Swap its two ends.
        reverse: Option<bool>,
    }
}

params! {
    pub struct MoveCards {
        /// Card ids; a group takes what lies inside it along.
        ids: Vec<String>,
        dx: f64,
        dy: f64,
    }
}

params! {
    pub struct RemoveCards {
        /// Card ids; their arrows go too, what lies inside a group stays.
        ids: Vec<String>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("canvas.setColor", "Set Canvas Colour", "Canvas", set_color)
            .not_in_palette()
            .example(r#"{"ids": ["abc"], "color": "1"}"#)
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.editArrow", "Edit Arrow", "Canvas", edit_arrow)
            .not_in_palette()
            .example(r#"{"id": "abc", "label": "leads to", "fromEnd": "arrow"}"#)
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.moveCards", "Move Cards", "Canvas", move_cards)
            .not_in_palette()
            .note("one undo step; a group takes what lies inside it along")
            .example(r#"{"ids": ["abc"], "dx": 40, "dy": 0}"#)
            .when(super::canvas_arrange::editable)
            .keeps_document(),
        CommandSpec::new("canvas.removeCards", "Remove Cards", "Canvas", remove_cards)
            .not_in_palette()
            .example(r#"{"ids": ["abc"]}"#)
            .when(super::canvas_arrange::editable)
            .keeps_document(),
    ]
}

fn board(s: &mut Session) -> Result<&mut CanvasView, CmdError> {
    s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open".into()))
}

/// Whether a colour is one a canvas file holds.
fn is_color(c: &str) -> bool {
    matches!(c, "1" | "2" | "3" | "4" | "5" | "6") || crate::graph_view::settings::is_color(c)
}

fn no_arrow(id: &str) -> CmdError {
    CmdError::Params(format!("no arrow `{}`", id.chars().take(40).collect::<String>()))
}

fn set_color(s: &mut Session, v: SetColor) -> CmdResult {
    if v.ids.len() > MAX_IDS {
        return Err(CmdError::Params(format!("at most {MAX_IDS} cards")));
    }
    if !v.color.is_empty() && !is_color(&v.color) {
        return Err(CmdError::Params("a colour is \"1\" to \"6\", \"#rrggbb\" or \"\"".into()));
    }
    let color = (!v.color.is_empty()).then(|| v.color.clone());
    let access = s.access.clone();
    board(s)?.change(&access, |c| {
        for id in &v.ids {
            if let Some(card) = c.card_mut(id) {
                card.color.clone_from(&color);
            } else if let Some(e) = c.edges.iter_mut().find(|e| e.id == *id) {
                e.color.clone_from(&color);
            } else {
                return Err(CmdError::Params(format!(
                    "no card or arrow `{}`",
                    id.chars().take(40).collect::<String>()
                )));
            }
        }
        Ok(())
    })?;
    Ok(json!({"ids": v.ids}))
}

/// `new` if the board has that card.
fn existing(c: &crate::canvas::Canvas, new: Option<&String>, old: &str) -> Result<String, CmdError> {
    match new {
        Some(id) if c.card(id).is_none() => {
            Err(CmdError::Params(format!("no card `{}`", id.chars().take(40).collect::<String>())))
        }
        Some(id) => Ok(id.clone()),
        None => Ok(old.to_string()),
    }
}

fn apply_arrow(c: &crate::canvas::Canvas, e: &mut Edge, v: &EditArrow) -> Result<(), CmdError> {
    let from = existing(c, v.from.as_ref(), &e.from_node)?;
    let to = existing(c, v.to.as_ref(), &e.to_node)?;
    if from == to {
        return Err(CmdError::Params("an arrow joins two cards".into()));
    }
    (e.from_node, e.to_node) = (from, to);
    if let Some(l) = &v.label {
        e.label = (!l.is_empty()).then(|| l.chars().take(crate::canvas::MAX_LABEL).collect());
    }
    if let Some(end) = v.from_end {
        e.from_end = Some(end.as_str().to_string());
    }
    if let Some(end) = v.to_end {
        e.to_end = Some(end.as_str().to_string());
    }
    if let Some(side) = v.from_side {
        e.from_side = Some(side.as_str().to_string());
    }
    if let Some(side) = v.to_side {
        e.to_side = Some(side.as_str().to_string());
    }
    // Reversed, it goes the other way: what its ends show stays.
    if v.reverse == Some(true) {
        std::mem::swap(&mut e.from_node, &mut e.to_node);
        std::mem::swap(&mut e.from_side, &mut e.to_side);
    }
    Ok(())
}

fn edit_arrow(s: &mut Session, v: EditArrow) -> CmdResult {
    let access = s.access.clone();
    board(s)?.change(&access, |c| {
        let at = c.edges.iter().position(|e| e.id == v.id).ok_or_else(|| no_arrow(&v.id))?;
        let mut e = c.edges.get(at).cloned().ok_or_else(|| no_arrow(&v.id))?;
        apply_arrow(c, &mut e, &v)?;
        if let Some(slot) = c.edges.get_mut(at) {
            *slot = e;
        }
        Ok(())
    })?;
    Ok(json!({"id": v.id}))
}

fn move_cards(s: &mut Session, v: MoveCards) -> CmdResult {
    if v.ids.len() > MAX_IDS {
        return Err(CmdError::Params(format!("at most {MAX_IDS} cards")));
    }
    let bound = |d: f64| if d.is_finite() { d.round().clamp(-(FAR as f64), FAR as f64) as i64 } else { 0 };
    let (dx, dy) = (bound(v.dx), bound(v.dy));
    let access = s.access.clone();
    let moved = board(s)?.change(&access, |c| {
        let moving = inside(c, &v.ids);
        for id in &moving {
            let card = c
                .card_mut(id)
                .ok_or_else(|| CmdError::Params(format!("no card `{}`", id.chars().take(40).collect::<String>())))?;
            card.x = card.x.saturating_add(dx).clamp(-FAR, FAR);
            card.y = card.y.saturating_add(dy).clamp(-FAR, FAR);
        }
        Ok(moving)
    })?;
    Ok(json!({"moved": moved}))
}

fn remove_cards(s: &mut Session, v: RemoveCards) -> CmdResult {
    if v.ids.len() > MAX_IDS {
        return Err(CmdError::Params(format!("at most {MAX_IDS} cards")));
    }
    let access = s.access.clone();
    board(s)?.change(&access, |c| {
        c.nodes.retain(|n| !v.ids.contains(&n.id));
        c.edges.retain(|e| !v.ids.contains(&e.from_node) && !v.ids.contains(&e.to_node));
        Ok(())
    })?;
    Ok(json!({"removed": v.ids}))
}

#[cfg(test)]
mod tests {
    use crate::canvas::{Canvas, Card, inside};

    fn card(id: &str, kind: &str, x: i64, y: i64, w: i64, h: i64) -> Card {
        Card { id: id.into(), kind: kind.into(), x, y, width: w, height: h, ..Card::default() }
    }

    #[test]
    fn a_group_takes_what_lies_inside_it() {
        let board = Canvas {
            nodes: vec![
                card("g", "group", 0, 0, 100, 100),
                card("in", "text", 10, 10, 20, 20),
                card("half", "text", 90, 90, 20, 20),
                card("out", "text", 200, 0, 20, 20),
                card("inner", "group", 40, 40, 40, 40),
                card("deep", "text", 50, 50, 10, 10),
            ],
            ..Canvas::default()
        };
        let ids = |list: &[&str]| inside(&board, &list.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(ids(&["g"]), vec!["g", "in", "inner", "deep"], "a group's groups come too, once");
        assert_eq!(ids(&["in", "in", "out"]), vec!["in", "out"], "a card is moved once");
        assert_eq!(ids(&["g", "deep"]).len(), 4);
        assert_eq!(ids(&["nothing"]), vec!["nothing"], "the caller says what isn't there");
    }
}
