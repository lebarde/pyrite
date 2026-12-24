//! What a terminal shows, read out for a window to paint: each row of the view as runs of
//! cells that look the same (colours resolved, the selection's included), and the cursor. A
//! window draws a run with one text and fills its background where it isn't the terminal's.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::CursorShape;

use crate::palette::{Palette, Rgb};

/// How a run of cells looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Look {
    /// The text's colour, inverse, dim and hidden already applied.
    pub fg: Rgb,
    /// The background's, the selection already applied.
    pub bg: Rgb,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Underlined, whichever underline the program asked for.
    pub underline: bool,
    /// Struck through.
    pub strike: bool,
}

/// Cells side by side that look the same: a stretch of ASCII, a single other character (with
/// its combining marks), or drawn characters ([`Run::drawn`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// Its first cell's column, from 0.
    pub col: usize,
    /// How many cells it covers (a wide character covers two).
    pub cells: usize,
    /// Its characters, combining marks included.
    pub text: String,
    /// How they look.
    pub look: Look,
    /// Its characters are drawn as shapes ([`crate::glyphs`]: box drawing, blocks, braille),
    /// one a cell, not with the font. Such a run holds them alone.
    pub drawn: bool,
}

/// The cursor's shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A filled cell.
    Block,
    /// A block's outline: the terminal doesn't have the keyboard.
    Hollow,
    /// A bar before the character.
    Bar,
    /// A line under the character.
    Underline,
}

/// Where the cursor is in the view, and how it looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    /// Its line in the view, from 0.
    pub line: usize,
    /// Its column, from 0.
    pub col: usize,
    /// Its shape.
    pub shape: Shape,
    /// The program wants it to blink.
    pub blinking: bool,
    /// Its colour.
    pub color: Rgb,
}

/// The view: what the window paints.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Screen {
    /// How many cells a line has.
    pub cols: usize,
    /// One per line of the view, top to bottom.
    pub rows: Vec<Vec<Run>>,
    /// None when hidden, or scrolled out of the view.
    pub cursor: Option<Cursor>,
    /// Lines scrolled back into the history (0: the view shows the bottom).
    pub scrolled: usize,
    /// Lines in the history.
    pub history: usize,
}

impl Screen {
    /// Each row's text, its trailing blanks cut: for tests, and for a window that reads it.
    pub fn text(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|runs| {
                let mut line = String::new();
                for r in runs {
                    let at = line.chars().count();
                    line.extend(std::iter::repeat_n(' ', r.col.saturating_sub(at)));
                    line.push_str(&r.text);
                }
                line.trim_end().to_string()
            })
            .collect()
    }
}

/// Read the view of `term`, its colours from `palette`; `focused`: the cursor is solid.
pub(crate) fn read<T: alacritty_terminal::event::EventListener>(
    term: &Term<T>,
    palette: &Palette,
    focused: bool,
) -> Screen {
    let content = term.renderable_content();
    let (offset, lines, cols) = (content.display_offset, term.screen_lines(), term.columns());
    let mut rows: Vec<Vec<Run>> = vec![Vec::new(); lines];
    let selection = content.selection;
    for indexed in content.display_iter {
        let (point, cell) = (indexed.point, indexed.cell);
        if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        let Some(row) = usize::try_from(point.line.0.saturating_add(offset as i32)).ok().and_then(|r| rows.get_mut(r))
        else {
            continue;
        };
        let selected = selection.is_some_and(|s| s.contains_cell(&indexed, content.cursor.point, content.cursor.shape));
        let look = look_of(cell, palette, content.colors, selected);
        let wide = cell.flags.contains(Flags::WIDE_CHAR);
        let cells = if wide { 2 } else { 1 };
        let col = point.column.0;
        let mut ch = cell.c;
        if ch == '\0' || cell.flags.contains(Flags::HIDDEN) {
            ch = ' ';
        }
        let drawn = crate::glyphs::drawn(ch);
        // A wide character starts a run of its own and ends it: its glyph may not be exactly two
        // cells wide in the window's font, and the next run must start at its column anyway.
        // Drawn characters and the font's are never in one run. Only ASCII is written in runs
        // of several characters: the monospace font draws it a cell each, but a character from
        // another font (a symbol, a letter the font lacks) is rarely the cell's width, and the
        // rest of its run would drift off its cells; so each other character has a run of its
        // own, at its column.
        let joins = |last: &Run| {
            if drawn {
                last.drawn
            } else {
                ch.is_ascii() && !last.drawn && last.text.chars().next_back().is_some_and(|c| c.is_ascii())
            }
        };
        match row.last_mut() {
            Some(last)
                if last.look == look && joins(last) && !wide && !last_is_wide(last) && last.col + last.cells == col =>
            {
                last.text.push(ch);
                last.cells += 1;
            }
            _ => row.push(Run { col, cells, text: ch.to_string(), look, drawn }),
        }
        // A drawn run keeps one character a cell: a combining mark over a box line is dropped.
        if let Some(extra) = cell.zerowidth().filter(|_| !drawn)
            && let Some(last) = row.last_mut()
        {
            last.text.extend(extra.iter());
        }
    }
    let cursor = cursor(term, &content.cursor, offset, lines, palette, focused);
    Screen { cols, rows, cursor, scrolled: offset, history: term.grid().history_size() }
}

fn last_is_wide(run: &Run) -> bool {
    run.cells > run.text.chars().count()
}

fn look_of(
    cell: &alacritty_terminal::term::cell::Cell,
    palette: &Palette,
    changed: &alacritty_terminal::term::color::Colors,
    selected: bool,
) -> Look {
    let mut fg = palette.resolve(cell.fg, changed);
    let mut bg = palette.resolve(cell.bg, changed);
    if cell.flags.contains(Flags::DIM) {
        fg = palette.dim(fg);
    }
    if cell.flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    if cell.flags.contains(Flags::HIDDEN) {
        fg = bg;
    }
    if selected {
        bg = palette.selection;
    }
    Look {
        fg,
        bg,
        bold: cell.flags.contains(Flags::BOLD),
        italic: cell.flags.contains(Flags::ITALIC),
        underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
        strike: cell.flags.contains(Flags::STRIKEOUT),
    }
}

fn cursor<T>(
    term: &Term<T>,
    at: &alacritty_terminal::term::RenderableCursor,
    offset: usize,
    lines: usize,
    palette: &Palette,
    focused: bool,
) -> Option<Cursor> {
    let line = usize::try_from(at.point.line.0.saturating_add(offset as i32)).ok().filter(|l| *l < lines)?;
    let shape = match at.shape {
        CursorShape::Hidden => return None,
        _ if !focused => Shape::Hollow,
        CursorShape::Block => Shape::Block,
        CursorShape::HollowBlock => Shape::Hollow,
        CursorShape::Beam => Shape::Bar,
        CursorShape::Underline => Shape::Underline,
    };
    let blinking = term.cursor_style().blinking && !term.mode().contains(TermMode::VI);
    let color = changed_cursor(term).unwrap_or(palette.cursor);
    Some(Cursor { line, col: at.point.column.0, shape, blinking, color })
}

/// The cursor's colour, when the program set one (OSC 12).
fn changed_cursor<T>(term: &Term<T>) -> Option<Rgb> {
    term.colors()[alacritty_terminal::vte::ansi::NamedColor::Cursor].map(|c| [c.r, c.g, c.b])
}
