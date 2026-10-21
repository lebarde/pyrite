//! Icons as SVG path data in the code: original shapes on a 24 × 24 grid, no image files,
//! nothing from another product. [`paint`] reads the path (`M L H V C Q Z`, absolute and
//! relative) and strokes it in the theme's colour, scaled to the button.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    New,
    Undo,
    Redo,
    Commands,
    Settings,
    Read,
    Edit,
    Bold,
    Italic,
    Strikethrough,
    Highlight,
    Code,
    Heading,
    Quote,
    BulletList,
    NumberedList,
    TaskList,
    CodeBlock,
    Wikilink,
    Graph,
}

impl Icon {
    /// The icon's SVG path, on a 24 × 24 grid.
    pub fn path(self) -> &'static str {
        match self {
            // A sheet with a folded corner.
            Icon::New => "M6 3h8l4 4v14H6z M14 3v4h4",
            // A hooked arrow; Redo is its mirror image.
            Icon::Undo => "M9 7L5 11l4 4 M5 11h9C17 11 19 13 19 15.5C19 18 17 20 14 20h-3",
            Icon::Redo => "M15 7l4 4-4 4 M19 11h-9C7 11 5 13 5 15.5C5 18 7 20 10 20h3",
            // A prompt in a window.
            Icon::Commands => "M3 4h18v16H3z M7 9l3 3-3 3 M12 15h5",
            // A toothed wheel: a ring, a hub, eight teeth.
            Icon::Settings => {
                "M18 12C18 15.3 15.3 18 12 18C8.7 18 6 15.3 6 12C6 8.7 8.7 6 12 6C15.3 6 18 8.7 18 12z \
                 M14.5 12C14.5 13.4 13.4 14.5 12 14.5C10.6 14.5 9.5 13.4 9.5 12C9.5 10.6 10.6 9.5 12 9.5C13.4 9.5 14.5 10.6 14.5 12z \
                 M12 3v3 M12 18v3 M3 12h3 M18 12h3 M5.6 5.6l2.2 2.2 M16.2 16.2l2.2 2.2 M5.6 18.4l2.2-2.2 M16.2 7.8l2.2-2.2"
            }
            // An open book.
            Icon::Read => "M3 5C6 4 9 4 12 6v14C9 18 6 18 3 19z M21 5C18 4 15 4 12 6v14C15 18 18 18 21 19z",
            // A pencil.
            Icon::Edit => "M4 20l1-5L15 5l4 4L9 19z M13 7l4 4 M5 15l4 4",
            Icon::Bold => {
                "M7 4h6C15.2 4 17 5.6 17 7.75C17 9.9 15.2 11.5 13 11.5H7z M7 11.5h7C16.2 11.5 18 13.3 18 15.75C18 18.2 16.2 20 14 20H7z"
            }
            Icon::Italic => "M10 4h8 M6 20h8 M15 4L9 20",
            Icon::Strikethrough => {
                "M4 12h16 M16.5 7C16 5 14.2 4 12 4C9.2 4 7.5 5.5 7.5 7.5C7.5 9.3 8.8 10.4 11 11 \
                 M7.5 17C8 19 10 20 12 20C14.8 20 16.5 18.5 16.5 16.5C16.5 15.4 16 14.6 15 14"
            }
            // A marker over a line.
            Icon::Highlight => "M9 15l8-8 3 3-8 8z M9 15l-3 3h5l1-1 M4 21h16",
            Icon::Code => "M9 7l-5 5 5 5 M15 7l5 5-5 5",
            Icon::Heading => "M6 4v16 M18 4v16 M6 12h12",
            Icon::Quote => "M5 5v14 M10 8h9 M10 12h9 M10 16h6",
            Icon::BulletList => "M4 5h2v2H4z M4 11h2v2H4z M4 17h2v2H4z M10 6h10 M10 12h10 M10 18h10",
            Icon::NumberedList => {
                "M4 5l1.5-1v5 M3.5 15C3.5 14 4.3 13.5 5 13.5C5.8 13.5 6.5 14 6.5 14.8C6.5 15.8 3.5 17 3.5 18.5h3 \
                 M10 6h10 M10 12h10 M10 18h10"
            }
            Icon::TaskList => "M3 4h5v5H3z M4.3 6.6l1.2 1.2 2-2.6 M3 15h5v5H3z M11 6.5h10 M11 17.5h10",
            Icon::CodeBlock => "M3 4h18v16H3z M9 10l-2 2 2 2 M15 10l2 2-2 2 M13 9l-2 6",
            // Double brackets: `[[ ]]`.
            Icon::Wikilink => "M5 5H3v14h2 M8 5H6v14h2 M16 5h2v14h-2 M19 5h2v14h-2",
            // Three dots, linked.
            Icon::Graph => {
                "M14.5 5.5C14.5 6.9 13.4 8 12 8C10.6 8 9.5 6.9 9.5 5.5C9.5 4.1 10.6 3 12 3C13.4 3 14.5 4.1 14.5 5.5z \
                 M8.5 18C8.5 19.4 7.4 20.5 6 20.5C4.6 20.5 3.5 19.4 3.5 18C3.5 16.6 4.6 15.5 6 15.5C7.4 15.5 8.5 16.6 8.5 18z \
                 M20.5 16C20.5 17.4 19.4 18.5 18 18.5C16.6 18.5 15.5 17.4 15.5 16C15.5 14.6 16.6 13.5 18 13.5C19.4 13.5 20.5 14.6 20.5 16z \
                 M10.8 7.7L7.2 15.8 M13.3 7.7l3.4 6 M8.5 17.6l7-1.2"
            }
        }
    }

    /// Bold is drawn with a heavier line.
    fn weight(self) -> f32 {
        if self == Icon::Bold { 1.5 } else { 1.0 }
    }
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
            // An unknown command: skip its numbers.
            _ => i += 1,
        }
    }
    if cur.len() > 1 {
        subpaths.push((cur, false));
    }
    subpaths
}

/// Paint `icon` into `r` in colour `c`.
pub fn paint(icon: Icon, p: &Painter, r: Rect, c: Color32) {
    let scale = r.width().min(r.height()) / 24.0;
    let origin = r.center() - egui::vec2(12.0, 12.0) * scale;
    let stroke = Stroke::new((1.9 * scale * icon.weight()).clamp(1.0, 4.0), c);
    for (pts, closed) in outline(icon.path()) {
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
        use Icon::*;
        let all = [
            New,
            Undo,
            Redo,
            Commands,
            Settings,
            Read,
            Edit,
            Bold,
            Italic,
            Strikethrough,
            Highlight,
            Code,
            Heading,
            Quote,
            BulletList,
            NumberedList,
            TaskList,
            CodeBlock,
            Wikilink,
            Graph,
        ];
        for icon in all {
            let o = outline(icon.path());
            assert!(!o.is_empty(), "{icon:?}");
            for (pts, _) in &o {
                for p in pts {
                    assert!((0.0..=24.0).contains(&p.x) && (0.0..=24.0).contains(&p.y), "{icon:?}: {p:?}");
                }
            }
        }
    }

    #[test]
    fn broken_paths_never_panic() {
        for d in ["", "M", "M1", "L1 2", "C1 2 3", "Zz", "M1 2 x 3 4", "M1e 2", "M--1 2", "M1 2Q"] {
            let _ = outline(d);
        }
    }
}
