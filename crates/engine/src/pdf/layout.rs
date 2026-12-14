//! A note's lines as paragraphs of styled spans (as in Reading view), then broken into lines
//! that fit the page's width.

use pyrite_model::{Block, BlockKind, line};
use pyrite_render::math::{self, MathLayout};
use pyrite_render::{Display, Mode, code, footnote, render_code_line, render_line};

use super::fonts::{FontKey, Fonts};
use super::theme::Palette;
use super::{CODE_BG, LINK, MATH_INLINE, MUTED, RULE, Rgb, TEXT};

/// A piece of text with one look.
#[derive(Clone, Debug)]
pub(super) struct Span {
    pub(super) text: String,
    pub(super) font: FontKey,
    pub(super) color: Rgb,
    pub(super) strike: bool,
    pub(super) mark: bool,
    /// Raised and smaller (a footnote's number).
    pub(super) rise: bool,
    /// Inline math: drawn from its layout (the span's text is its linear form).
    pub(super) math: Option<std::sync::Arc<MathLayout>>,
    /// Drawn in place of text, [`GLYPH_EM`] wide: a task's box, a bullet, a callout's icon.
    pub(super) glyph: Option<Glyph>,
}

/// What a span draws instead of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Glyph {
    /// A task's box, ticked when done.
    Task(bool),
    /// A list item's bullet, where a task's box is (their texts start together).
    Bullet,
    /// An icon of [`crate::icons`], by name (a callout's type).
    Icon(&'static str),
}

/// The width of a [`Glyph`] and the room after it, in ems.
pub(super) const GLYPH_EM: f32 = 1.35;

/// A list level's indent, in points.
pub(super) const LIST_INDENT: f32 = 14.0;

/// How a block is laid out.
#[derive(Clone, Debug)]
pub(super) struct Para {
    pub(super) spans: Vec<Span>,
    pub(super) size: f32,
    /// Left indent, in points.
    pub(super) indent: f32,
    pub(super) space_before: f32,
    pub(super) space_after: f32,
    /// A bar on the left (quotes; a callout's in its colour).
    pub(super) bar: Option<Rgb>,
    /// A background behind each line (code blocks).
    pub(super) background: Option<Rgb>,
    /// A horizontal rule instead of text.
    pub(super) rule: bool,
    /// A Mermaid diagram instead of text.
    pub(super) figure: Option<pyrite_render::mermaid::Geometry>,
    /// A `$$` block's formula instead of text, centred.
    pub(super) math: Option<MathLayout>,
    /// A picture instead of text: its target, and the width asked for (pixels).
    pub(super) picture: Option<(String, Option<f32>)>,
    /// Its lines fill the measure (prose; the last line stays ragged): see [`justify`].
    pub(super) justify: bool,
    /// A table instead of text: its rows, set in columns.
    pub(super) table: Option<TableRows>,
}

/// A table's rows (each a header or not, then its cells' spans) and its columns' alignments.
#[derive(Clone, Debug)]
pub(super) struct TableRows {
    pub(super) rows: Vec<(bool, Vec<Vec<Span>>)>,
    pub(super) aligns: Vec<pyrite_render::table::Align>,
}

/// Most columns a printed table has.
const MAX_COLUMNS: usize = pyrite_render::table::MAX_COLUMNS;

impl Span {
    /// Text in one font and colour, nothing else about it.
    pub(super) fn plain(text: String, font: FontKey, color: Rgb) -> Span {
        Span { text, font, color, strike: false, mark: false, rise: false, math: None, glyph: None }
    }
}

impl Para {
    /// A paragraph with nothing in it yet, of this size and room above and below.
    pub(super) fn empty(size: f32, space_before: f32, space_after: f32) -> Para {
        Para {
            spans: Vec::new(),
            size,
            indent: 0.0,
            space_before,
            space_after,
            bar: None,
            background: None,
            rule: false,
            justify: false,
            figure: None,
            math: None,
            picture: None,
            table: None,
        }
    }
}

/// How a block is read: a plain line, a callout's (type, first line), a highlighted code
/// line, a footnote gathered at the end.
#[derive(Clone, Copy, Debug)]
pub(super) enum Role {
    Line,
    Callout(pyrite_render::callout::CalloutType, bool),
    Code(code::CodeLine),
    Footnote,
    /// A table's row (its delimiter row prints nothing).
    Row(pyrite_render::table::Role),
}

/// A block as a paragraph.
pub(super) fn para_of(
    block: &Block,
    base: f32,
    role: Role,
    notes: &footnote::Footnotes,
    palette: &Palette,
    serif: bool,
) -> Option<Para> {
    let text = block.text.as_str();
    let trimmed = text.trim();
    let mut p = Para {
        spans: Vec::new(),
        size: base,
        indent: 0.0,
        space_before: 0.0,
        space_after: base * 0.45,
        bar: None,
        background: None,
        rule: false,
        figure: None,
        math: None,
        picture: None,
        justify: false,
        table: None,
    };
    if block.kind == BlockKind::Normal && matches!(trimmed, "---" | "***" | "___") {
        p.rule = true;
        p.space_before = base * 0.4;
        p.space_after = base * 0.8;
        return Some(p);
    }
    let mut rl = match role {
        Role::Callout(kind, title) => pyrite_render::render_callout_line(block, kind, title, Mode::Reading, false),
        Role::Code(c) => render_code_line(block, c),
        Role::Footnote => footnote::render_footnote(block, notes),
        Role::Line => render_line(block, Mode::Reading, false),
        Role::Row(pyrite_render::table::Role::Delimiter) => return None,
        Role::Row(r) => pyrite_render::render_table_row(block, r, Mode::Reading, false),
    };
    footnote::renumber(&mut rl, text, notes);
    let heading = block.kind.heading_level();
    let (mut bold_line, mut mono_line, mut color_line) = (false, false, TEXT);
    if let Some(level) = heading {
        p.size =
            base * [2.0, 1.6, 1.35, 1.18, 1.05, 1.0].get(usize::from(level).saturating_sub(1)).copied().unwrap_or(1.0);
        p.space_before = p.size * 0.7;
        p.space_after = p.size * 0.35;
        bold_line = true;
    }
    match rl.elem.tag {
        "blockquote" => {
            p.bar = Some(RULE);
            p.indent = 14.0;
            color_line = MUTED;
            // A callout: its colour's bar and tint, its title bold in its colour.
            let title = rl.elem.classes.contains(&"callout-title");
            bold_line = title;
            if let Some((c, tint)) = rl.elem.classes.iter().find_map(|c| palette.callout(c)) {
                p.bar = Some(c);
                p.background = Some(tint);
                p.space_after = 0.0;
                color_line = if title { c } else { TEXT };
            }
        }
        "pre" => {
            if rl.elem.classes.contains(&"fence") {
                return None;
            }
            mono_line = true;
            p.size = base * 0.88;
            p.background = Some(CODE_BG);
            p.indent = 6.0;
            p.space_after = 0.0;
        }
        // A header row is bold; the rows of a table follow each other.
        "tr" => {
            bold_line = rl.elem.classes.contains(&"head");
            p.space_after = 0.0;
        }
        "li" => {
            let info = line::classify(text);
            let depth = text
                .get(..info.indent)
                .map_or(0, |s| s.chars().map(|c| if c == '\t' { 2 } else { 1 }).sum::<usize>() / 2);
            p.indent = LIST_INDENT * (depth.min(8) as f32 + 1.0);
            p.space_after = base * 0.2;
            if rl.elem.classes.contains(&"done") {
                color_line = MUTED;
            }
        }
        _ => {}
    }
    // Prose fills the measure, as in a book: paragraphs, list items, quotes; not headings or
    // code.
    p.justify = heading.is_none() && matches!(rl.elem.tag, "p" | "li" | "blockquote");
    let look = RunLook {
        bold: bold_line,
        mono: mono_line,
        color: color_line,
        heading: heading.is_some(),
        serif,
        done: rl.elem.classes.contains(&"done"),
        footnote_def: rl.elem.classes == ["footnote-def"],
    };
    // A table's row: its cells' spans, set in the table's columns (see `Pager::table`).
    if let Role::Row(_) = role {
        let n = rl.runs.iter().filter_map(|r| r.cell).max().map_or(0, |m| m.saturating_add(1)).min(MAX_COLUMNS);
        let cells = (0..n)
            .map(|k| spans_of(rl.runs.iter().filter(|r| r.cell == Some(k)), text, role, &look, palette))
            .collect();
        p.table = Some(TableRows { rows: vec![(look.bold, cells)], aligns: Vec::new() });
        return Some(p);
    }
    p.spans = spans_of(rl.runs.iter(), text, role, &look, palette);
    // A list item's indentation is its indent, not text (a tab has no glyph: it would print as
    // `?`, at the end of a right-to-left item).
    if rl.elem.tag == "li" {
        let lead =
            p.spans.iter().take_while(|s| s.glyph.is_none() && s.math.is_none() && s.text.trim().is_empty()).count();
        p.spans.drain(..lead);
    }
    if p.spans.iter().all(|s| s.text.trim().is_empty() && s.glyph.is_none()) && p.background.is_none() {
        // An empty line: a little space.
        p.spans.clear();
        p.space_after = base * 0.5;
    }
    Some(p)
}

/// A span's text size (a raised footnote number is smaller).
pub(super) fn span_size(p: &Para, s: &Span) -> f32 {
    // Code inside prose: monospace looks larger than text at the same size.
    let inline_code = matches!(s.font, FontKey::Mono | FontKey::MonoBold) && p.background.is_none();
    if s.rise {
        p.size * 0.7
    } else if inline_code {
        p.size * 0.88
    } else {
        p.size
    }
}

/// `'` between letters becomes the typographic apostrophe `’`.
pub(super) fn apostrophes(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    chars
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let between = |k: Option<usize>| k.and_then(|k| chars.get(k)).is_some_and(|c| c.is_alphanumeric());
            if c == '\'' && between(i.checked_sub(1)) && between(i.checked_add(1)) { '’' } else { c }
        })
        .collect()
}

/// The most a gap between words grows when a line is justified, in ems: a line with too few
/// words for that stays ragged rather than torn apart.
const MAX_STRETCH: f32 = 0.6;

/// Spread a line's words over `width`: each gap between words (a piece ending with a space)
/// grows by the same amount, unless that would pass [`MAX_STRETCH`].
pub(super) fn justify(line: &mut PlacedLine, fonts: &mut Fonts, p: &Para, width: f32) {
    let Some((x, last, _)) = line.pieces.last() else { return };
    let end = x + fonts.width(last.font, last.text.trim_end(), span_size(p, last));
    let gaps = line.pieces.iter().rev().skip(1).filter(|(_, s, _)| s.text.ends_with(' ')).count();
    if gaps == 0 || end >= width {
        return;
    }
    let extra = (width - end) / gaps as f32;
    if extra > p.size * MAX_STRETCH {
        return;
    }
    let mut shift = 0.0;
    for (x, s, _) in &mut line.pieces {
        *x += shift;
        if s.text.ends_with(' ') {
            shift += extra;
        }
    }
}

/// One placed line of a paragraph: its pieces (x from the indent, span) and height.
pub(super) struct PlacedLine {
    pub(super) pieces: Vec<(f32, Span, f32)>,
}

/// Text of `spans` goes right to left (its first strong letter is Arabic or Hebrew, as
/// Unicode's bidirectional algorithm finds a paragraph's way).
pub(super) fn goes_rtl(spans: &[Span]) -> bool {
    let all: String = spans.iter().map(|s| s.text.as_str()).collect();
    pyrite_render::shape::direction(&all, line::Direction::Ltr) == line::Direction::Rtl
}

/// Break a paragraph into lines no wider than `width` (words stay whole unless longer).
pub(super) fn break_lines(fonts: &mut Fonts, p: &Para, width: f32) -> Vec<PlacedLine> {
    let mut lines: Vec<PlacedLine> = Vec::new();
    let mut cur: Vec<(f32, Span, f32)> = Vec::new();
    let mut x = 0.0f32;
    let spans = by_face(fonts, &p.spans);
    for span in &spans {
        let size = span_size(p, span);
        if span.glyph.is_some() {
            // A glyph is one word.
            let w = size * GLYPH_EM;
            if x + w > width && x > 0.0 {
                lines.push(PlacedLine { pieces: std::mem::take(&mut cur) });
                x = 0.0;
            }
            cur.push((x, span.clone(), w));
            x += w;
            continue;
        }
        if let Some(m) = &span.math {
            // A formula is one word.
            let w = m.width * size * MATH_INLINE;
            if x + w > width && x > 0.0 {
                lines.push(PlacedLine { pieces: std::mem::take(&mut cur) });
                x = 0.0;
            }
            cur.push((x, span.clone(), w));
            x += w;
            continue;
        }
        // Words with the spaces that follow them.
        let mut word = String::new();
        let mut words: Vec<String> = Vec::new();
        for c in span.text.chars() {
            word.push(c);
            if c == ' ' {
                words.push(std::mem::take(&mut word));
            }
        }
        if !word.is_empty() {
            words.push(word);
        }
        for w in words {
            let ww = fonts.width(span.font, &w, size);
            let visible = fonts.width(span.font, w.trim_end(), size);
            if x + visible > width && x > 0.0 {
                lines.push(PlacedLine { pieces: std::mem::take(&mut cur) });
                x = 0.0;
                if w.trim().is_empty() {
                    continue;
                }
            }
            if visible > width {
                // A word longer than the line: cut it by characters.
                let mut piece = String::new();
                let mut pw = 0.0;
                for c in w.chars() {
                    let cw = fonts.glyph(span.font, c, size).1;
                    if x + pw + cw > width && !piece.is_empty() {
                        cur.push((x, Span { text: std::mem::take(&mut piece), ..span.clone() }, pw));
                        lines.push(PlacedLine { pieces: std::mem::take(&mut cur) });
                        x = 0.0;
                        pw = 0.0;
                    }
                    piece.push(c);
                    pw += cw;
                }
                cur.push((x, Span { text: piece, ..span.clone() }, pw));
                x += pw;
                continue;
            }
            cur.push((x, Span { text: w, ..span.clone() }, ww));
            x += ww;
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(PlacedLine { pieces: cur });
    }
    // Right-to-left words in the order they show; a right-to-left paragraph from the right.
    let all: String = spans.iter().map(|s| s.text.as_str()).collect();
    let base = pyrite_render::shape::direction(&all, line::Direction::Ltr);
    for l in &mut lines {
        in_order(l, base, width);
    }
    // Every line but the paragraph's last fills the measure.
    if p.justify && base == line::Direction::Ltr {
        let n = lines.len();
        for l in lines.iter_mut().take(n.saturating_sub(1)) {
            justify(l, fonts, p, width);
        }
    }
    lines
}

/// `spans` with what their face lacks set in the Arabic face (the rest of the text keeps its
/// own: spaces and punctuation stay with the letters before them).
fn by_face(fonts: &mut Fonts, spans: &[Span]) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::with_capacity(spans.len());
    for span in spans {
        if span.glyph.is_some() || span.math.is_some() || !pyrite_render::shape::has_rtl(&span.text) {
            out.push(span.clone());
            continue;
        }
        let mut run = Span { text: String::new(), ..span.clone() };
        for c in span.text.chars() {
            let face = if c.is_alphanumeric() { fonts.face_for(span.font, c) } else { run.font };
            if face != run.font && !run.text.is_empty() {
                out.push(std::mem::replace(&mut run, Span { text: String::new(), font: face, ..span.clone() }));
            }
            run.font = face;
            run.text.push(c);
        }
        if !run.text.is_empty() {
            out.push(run);
        }
    }
    out
}

/// A placed line's pieces in the order they show, by Unicode's bidirectional algorithm on a
/// paragraph going `base` (a right-to-left word's pieces from the right, a right-to-left
/// paragraph's line against the right of `width`). A line without right-to-left text, in a
/// paragraph going left to right, stays as it is.
fn in_order(l: &mut PlacedLine, base: line::Direction, width: f32) {
    let rtl = base == line::Direction::Rtl;
    if !rtl && !l.pieces.iter().any(|(_, s, _)| pyrite_render::shape::has_rtl(&s.text)) {
        return;
    }
    // The line's text, a glyph or a formula standing as one neutral character.
    let mut text = String::new();
    let mut starts = Vec::with_capacity(l.pieces.len());
    for (_, s, _) in &l.pieces {
        let own = if s.glyph.is_some() || s.math.is_some() { "\u{fffc}" } else { s.text.as_str() };
        // Where the piece shows: at its first character that isn't a space.
        let lead = own.len() - own.trim_start().len();
        starts.push(text.len() + if lead < own.len() { lead } else { 0 });
        text.push_str(own);
    }
    // Each character's rank from the left.
    let mut rank = vec![usize::MAX; text.len().saturating_add(1)];
    let mut k = 0usize;
    for (r, run_rtl) in pyrite_render::shape::visual_runs(&text, Some(base)) {
        let chars: Vec<usize> =
            text.get(r.clone()).map_or(Vec::new(), |t| t.char_indices().map(|(i, _)| r.start + i).collect());
        let ordered: Box<dyn Iterator<Item = &usize>> =
            if run_rtl { Box::new(chars.iter().rev()) } else { Box::new(chars.iter()) };
        for b in ordered {
            if let Some(slot) = rank.get_mut(*b) {
                *slot = k;
            }
            k = k.saturating_add(1);
        }
    }
    // A word going the other way than the paragraph keeps its space on the side of the word
    // after it: its trailing spaces come first.
    for (_, s, _) in &mut l.pieces {
        let trimmed = s.text.trim_end_matches(' ');
        if trimmed.len() < s.text.len() && pyrite_render::shape::has_rtl(&s.text) != rtl && s.glyph.is_none() {
            s.text = format!("{}{trimmed}", " ".repeat(s.text.len() - trimmed.len()));
        }
    }
    let mut order: Vec<usize> = (0..l.pieces.len()).collect();
    order.sort_by_key(|i| starts.get(*i).and_then(|b| rank.get(*b)).copied().unwrap_or(usize::MAX));
    let mut pieces: Vec<Option<(f32, Span, f32)>> = std::mem::take(&mut l.pieces).into_iter().map(Some).collect();
    let mut x = 0.0f32;
    for i in order {
        if let Some((_, s, w)) = pieces.get_mut(i).and_then(Option::take) {
            l.pieces.push((x, s, w));
            x += w;
        }
    }
    if rtl && width.is_finite() {
        let shift = (width - x).max(0.0);
        for (px, _, _) in &mut l.pieces {
            *px += shift;
        }
    }
}

/// How a line's runs look before their own elements: its weight, face and colour, and what
/// its kind changes (a heading's face, a task done, a footnote's definition).
struct RunLook {
    bold: bool,
    mono: bool,
    color: Rgb,
    heading: bool,
    serif: bool,
    done: bool,
    footnote_def: bool,
}

/// A line's runs as spans: their text in their face and colour, glyphs for what the screen
/// draws (a task's box, a bullet, a callout's icon), formulas laid out.
fn spans_of<'r>(
    runs: impl Iterator<Item = &'r pyrite_render::Run>,
    text: &str,
    role: Role,
    look: &RunLook,
    palette: &Palette,
) -> Vec<Span> {
    let mut out = Vec::new();
    for r in runs {
        // What the screen draws in code: a task's box and a callout's icon are drawn here too;
        // a callout's chevron and a footnote's way back mean nothing on paper.
        let class = |c: &str| r.nodes.iter().any(|n| n.classes.contains(&c));
        let glyph = match role {
            _ if r.display == Display::Hidden => None,
            _ if class("checkbox") => Some(Glyph::Task(look.done)),
            _ if class("bullet") && matches!(r.display, Display::Replace(_)) => Some(Glyph::Bullet),
            Role::Callout(kind, _) if class("callout-icon") => {
                crate::icons::path(kind.class).map(|_| Glyph::Icon(kind.class))
            }
            _ => None,
        };
        if let Some(g) = glyph {
            out.push(Span { glyph: Some(g), ..Span::plain(String::new(), FontKey::text(look.serif), look.color) });
            continue;
        }
        if class("callout-icon") || class("callout-fold") || class("footnote-backref") {
            continue;
        }
        let piece = match r.display {
            Display::Hidden => continue,
            Display::Text => text.get(r.range.clone()).unwrap_or("").to_string(),
            Display::Replace(s) => s.to_string(),
            Display::Math => {
                let tex = text.get(r.range.clone()).unwrap_or("");
                let layout = math::layout(tex, math::display_inline(text, &r.range));
                out.push(Span {
                    text: math::linear(tex),
                    font: FontKey::Math,
                    color: look.color,
                    strike: false,
                    mark: false,
                    rise: false,
                    math: Some(std::sync::Arc::new(layout)),
                    glyph: None,
                });
                continue;
            }
        };
        if piece.is_empty() {
            continue;
        }
        let (mut bold, mut italic, mut mono, mut color, mut strike, mut mark, mut rise) =
            (look.bold, false, look.mono, look.color, false, false, false);
        for n in &r.nodes {
            match n.tag {
                "strong" => bold = true,
                "em" => italic = true,
                "code" => mono = true,
                "del" => strike = true,
                "mark" => mark = true,
                "a" => color = LINK,
                "span" if n.classes.contains(&"tag") => color = LINK,
                "span" if n.classes.contains(&"comment") => continue,
                "span" if n.classes.contains(&"footnote") => {
                    color = LINK;
                    rise = !look.footnote_def;
                }
                "span" => {
                    if let Some(c) = n.classes.first().and_then(|c| palette.code(c)) {
                        color = c;
                    }
                    italic |= n.classes.contains(&"code-comment");
                }
                _ => {}
            }
        }
        // Liberation Mono has no italic: a code comment stays upright there.
        let italic = italic && !mono;
        // Prose takes the typographic apostrophe (`l'été` → `l’été`); code stays as typed.
        let piece = if mono { piece } else { apostrophes(&piece) };
        // A serif page's headings are in its sans (Libertinus Sans Bold).
        let font = if look.heading && look.serif && !mono {
            FontKey::Heading
        } else {
            FontKey::of(bold, italic, mono, look.serif)
        };
        out.push(Span { text: piece, font, color, strike, mark, rise, math: None, glyph: None });
    }
    out
}
