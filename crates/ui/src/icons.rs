//! Icons: the engine's SVG path data ([`pyrite_engine::icons`], original shapes on a 24 × 24
//! grid, no image files, nothing from another product). [`paint`] reads the path
//! (`M L H V C Q A Z`, absolute and relative) and strokes it in the theme's colour, scaled to
//! the button.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};

/// Bold is drawn with a heavier line.
fn weight(name: &str) -> f32 {
    if name == "bold" { 1.5 } else { 1.0 }
}

/// Curves are drawn as this many straight pieces.
const CURVE_STEPS: usize = 10;
/// Most points a path may make (paths are constants; this bounds a mistake).
const MAX_POINTS: usize = 4096;

/// A path's numbers and commands, in order.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tok {
    Cmd(char),
    Num(f32),
}

fn tokens(d: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut num = String::new();
    let flush = |num: &mut String, out: &mut Vec<Tok>| {
        if let Ok(x) = num.parse::<f32>()
            && x.is_finite()
        {
            out.push(Tok::Num(x));
        }
        num.clear();
    };
    for c in d.chars() {
        match c {
            '0'..='9' => num.push(c),
            // A second dot or a sign starts the next number (`1.5.5`, `2-3`).
            '.' if num.contains('.') => {
                flush(&mut num, &mut out);
                num.push(c);
            }
            '.' => num.push(c),
            '-' | '+' if num.ends_with(['e', 'E']) => num.push(c),
            '-' | '+' => {
                flush(&mut num, &mut out);
                num.push(c);
            }
            'e' | 'E' if !num.is_empty() => num.push(c),
            c if c.is_ascii_alphabetic() => {
                flush(&mut num, &mut out);
                out.push(Tok::Cmd(c));
            }
            _ => flush(&mut num, &mut out),
        }
    }
    flush(&mut num, &mut out);
    out
}

/// The path's subpaths, as polylines on the grid, each with whether it is closed.
pub fn outline(d: &str) -> Vec<(Vec<Pos2>, bool)> {
    let toks = tokens(d);
    let mut subpaths: Vec<(Vec<Pos2>, bool)> = Vec::new();
    let mut cur: Vec<Pos2> = Vec::new();
    let (mut pos, mut start) = (pos2(0.0, 0.0), pos2(0.0, 0.0));
    let mut cmd = 'M';
    let mut i = 0;
    let mut count = 0usize;
    // The next `n` numbers, if they are there.
    let take = |i: &mut usize, n: usize| -> Option<Vec<f32>> {
        let nums: Vec<f32> = toks
            .get(*i..i.saturating_add(n))?
            .iter()
            .map_while(|t| if let Tok::Num(x) = t { Some(*x) } else { None })
            .collect();
        (nums.len() == n).then(|| {
            *i += n;
            nums
        })
    };
    while i < toks.len() && count < MAX_POINTS {
        if let Some(Tok::Cmd(c)) = toks.get(i) {
            cmd = *c;
            i += 1;
            if matches!(cmd, 'Z' | 'z') {
                if cur.len() > 1 {
                    subpaths.push((std::mem::take(&mut cur), true));
                }
                cur.clear();
                pos = start;
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let base = |p: Pos2, x: f32, y: f32| if rel { pos2(p.x + x, p.y + y) } else { pos2(x, y) };
        let mut push = |cur: &mut Vec<Pos2>, p: Pos2| {
            cur.push(p);
            count += 1;
        };
        match cmd.to_ascii_uppercase() {
            'M' => {
                let Some(n) = take(&mut i, 2) else { break };
                if cur.len() > 1 {
                    subpaths.push((std::mem::take(&mut cur), false));
                }
                cur.clear();
                pos = base(pos, n.first().copied().unwrap_or(0.0), n.get(1).copied().unwrap_or(0.0));
                start = pos;
                push(&mut cur, pos);
                // Numbers after a move are lines.
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' => {
                let Some(n) = take(&mut i, 2) else { break };
                pos = base(pos, n.first().copied().unwrap_or(0.0), n.get(1).copied().unwrap_or(0.0));
                push(&mut cur, pos);
            }
            'H' => {
                let Some(n) = take(&mut i, 1) else { break };
                let x = n.first().copied().unwrap_or(0.0);
                pos = pos2(if rel { pos.x + x } else { x }, pos.y);
                push(&mut cur, pos);
            }
            'V' => {
                let Some(n) = take(&mut i, 1) else { break };
                let y = n.first().copied().unwrap_or(0.0);
                pos = pos2(pos.x, if rel { pos.y + y } else { y });
                push(&mut cur, pos);
            }
            'C' | 'Q' => {
                let cubic = cmd.eq_ignore_ascii_case(&'C');
                let Some(n) = take(&mut i, if cubic { 6 } else { 4 }) else { break };
                let pt = |k: usize| base(pos, n.get(k).copied().unwrap_or(0.0), n.get(k + 1).copied().unwrap_or(0.0));
                let (p0, c1) = (pos, pt(0));
                let (c2, end) = if cubic { (pt(2), pt(4)) } else { (c1, pt(2)) };
                for step in 1..=CURVE_STEPS {
                    let t = step as f32 / CURVE_STEPS as f32;
                    let u = 1.0 - t;
                    let p = if cubic {
                        p0.to_vec2() * u * u * u
                            + c1.to_vec2() * 3.0 * u * u * t
                            + c2.to_vec2() * 3.0 * u * t * t
                            + end.to_vec2() * t * t * t
                    } else {
                        p0.to_vec2() * u * u + c1.to_vec2() * 2.0 * u * t + end.to_vec2() * t * t
                    };
                    push(&mut cur, p.to_pos2());
                }
                pos = end;
            }
            'A' => {
                let Some(n) = take(&mut i, 7) else { break };
                let at = |k: usize| n.get(k).copied().unwrap_or(0.0);
                let end = base(pos, at(5), at(6));
                for p in arc(pos, at(0), at(1), at(3) != 0.0, at(4) != 0.0, end) {
                    push(&mut cur, p);
                }
                pos = end;
            }
            // An unknown command: skip its numbers.
            _ => i += 1,
        }
    }
    if cur.len() > 1 {
        subpaths.push((cur, false));
    }
    subpaths
}

/// The points of an elliptical arc from `p0` to `p1` (SVG's endpoint form, without rotation),
/// `p1` included. Degenerate arcs are a straight line.
fn arc(p0: Pos2, rx: f32, ry: f32, large: bool, sweep: bool, p1: Pos2) -> Vec<Pos2> {
    use std::f32::consts::TAU;
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-6 || ry < 1e-6 || p0 == p1 {
        return vec![p1];
    }
    let (x1, y1) = ((p0.x - p1.x) / 2.0, (p0.y - p1.y) / 2.0);
    let lambda = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    if den <= 0.0 {
        return vec![p1];
    }
    let sign = if large == sweep { -1.0 } else { 1.0 };
    let coef = sign * (num / den).max(0.0).sqrt();
    let (cx1, cy1) = (coef * rx * y1 / ry, -coef * ry * x1 / rx);
    let (cx, cy) = (cx1 + (p0.x + p1.x) / 2.0, cy1 + (p0.y + p1.y) / 2.0);
    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let (ux, uy) = ((x1 - cx1) / rx, (y1 - cy1) / ry);
    let (vx, vy) = ((-x1 - cx1) / rx, (-y1 - cy1) / ry);
    let start = angle(1.0, 0.0, ux, uy);
    let mut delta = angle(ux, uy, vx, vy);
    if !sweep && delta > 0.0 {
        delta -= TAU;
    } else if sweep && delta < 0.0 {
        delta += TAU;
    }
    if !delta.is_finite() || !start.is_finite() {
        return vec![p1];
    }
    let steps = ((delta.abs() / (TAU / 32.0)).ceil() as usize).clamp(2, 64);
    let mut out: Vec<Pos2> = (1..steps)
        .map(|k| {
            let t = start + delta * k as f32 / steps as f32;
            pos2(cx + rx * t.cos(), cy + ry * t.sin())
        })
        .collect();
    out.push(p1);
    out
}

/// Paint the icon named `name` ([`pyrite_engine::icons::ICONS`]) into `r` in colour `c`;
/// nothing for an unknown name.
pub fn paint(name: &str, p: &Painter, r: Rect, c: Color32) {
    let Some(d) = pyrite_engine::icons::path(name) else { return };
    let scale = r.width().min(r.height()) / 24.0;
    let origin = r.center() - egui::vec2(12.0, 12.0) * scale;
    let stroke = Stroke::new((1.9 * scale * weight(name)).clamp(1.0, 4.0), c);
    for (pts, closed) in outline(d) {
        let pts: Vec<Pos2> = pts.into_iter().map(|q| origin + q.to_vec2() * scale).collect();
        p.add(if closed { Shape::closed_line(pts, stroke) } else { Shape::line(pts, stroke) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_read_like_svg() {
        // Implicit lines after a move, relative commands, signs and dots between numbers.
        let o = outline("M1 2l3 0-1.5.5 M10 10h2v2H10z");
        assert_eq!(o.len(), 2);
        assert_eq!(o[0].0, vec![pos2(1.0, 2.0), pos2(4.0, 2.0), pos2(2.5, 2.5)]);
        assert!(!o[0].1);
        assert_eq!(o[1].0, vec![pos2(10.0, 10.0), pos2(12.0, 10.0), pos2(12.0, 12.0), pos2(10.0, 12.0)]);
        assert!(o[1].1);
        // A curve ends where it says.
        let c = outline("M0 0C0 10 10 10 10 0");
        assert_eq!(c[0].0.last(), Some(&pos2(10.0, 0.0)));
    }

    #[test]
    fn every_icon_is_a_drawable_path_on_the_grid() {
        for (name, d) in pyrite_engine::icons::ICONS {
            let o = outline(d);
            assert!(!o.is_empty(), "{name}");
            for (pts, _) in &o {
                for p in pts {
                    assert!((0.0..=24.0).contains(&p.x) && (0.0..=24.0).contains(&p.y), "{name}: {p:?}");
                }
            }
        }
    }

    #[test]
    fn arcs_make_circles() {
        // Two half circles of radius 5 around (12, 12).
        let o = outline("M7 12a5 5 0 1 0 10 0a5 5 0 1 0 -10 0");
        assert_eq!(o.len(), 1);
        for p in &o[0].0 {
            assert!((p.distance(pos2(12.0, 12.0)) - 5.0).abs() < 0.01, "{p:?}");
        }
        assert!(o[0].0.iter().any(|p| p.y > 16.9) && o[0].0.iter().any(|p| p.y < 7.1), "both halves");
    }

    #[test]
    fn broken_paths_never_panic() {
        for d in [
            "",
            "M",
            "M1",
            "L1 2",
            "C1 2 3",
            "Zz",
            "M1 2 x 3 4",
            "M1e 2",
            "M--1 2",
            "M1 2Q",
            "M0 0A",
            "M0 0A0 0 0 1 1 5 5",
            "M1 1A1e30 1e-30 0 0 1 1 1",
        ] {
            let _ = outline(d);
        }
    }
}
