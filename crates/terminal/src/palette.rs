//! The colours a terminal paints with: the 16 ANSI colours, the text's, the background's, the
//! cursor's and the selection's, chosen by the window (from its theme, or the user's settings);
//! and how a cell's colour (named, one of the 256 indexed, or 24-bit) becomes one of them.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor};

/// A colour: red, green, blue.
pub type Rgb = [u8; 3];

/// What a terminal paints with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// Black, red, green, yellow, blue, magenta, cyan, white, then their bright forms.
    pub ansi: [Rgb; 16],
    /// Text the program gave no colour.
    pub foreground: Rgb,
    /// Behind it.
    pub background: Rgb,
    /// The cursor, until the program gives it another colour (OSC 12).
    pub cursor: Rgb,
    /// Behind selected text.
    pub selection: Rgb,
}

impl Default for Palette {
    /// A dark palette (xterm's colours), for a window that gives none.
    fn default() -> Palette {
        Palette {
            ansi: [
                [0x00, 0x00, 0x00],
                [0xcd, 0x00, 0x00],
                [0x00, 0xcd, 0x00],
                [0xcd, 0xcd, 0x00],
                [0x00, 0x00, 0xee],
                [0xcd, 0x00, 0xcd],
                [0x00, 0xcd, 0xcd],
                [0xe5, 0xe5, 0xe5],
                [0x7f, 0x7f, 0x7f],
                [0xff, 0x00, 0x00],
                [0x00, 0xff, 0x00],
                [0xff, 0xff, 0x00],
                [0x5c, 0x5c, 0xff],
                [0xff, 0x00, 0xff],
                [0x00, 0xff, 0xff],
                [0xff, 0xff, 0xff],
            ],
            foreground: [0xe5, 0xe5, 0xe5],
            background: [0x00, 0x00, 0x00],
            cursor: [0xe5, 0xe5, 0xe5],
            selection: [0x44, 0x44, 0x66],
        }
    }
}

/// The six levels of each primary in xterm's 6×6×6 colour cube (indices 16 to 231).
const CUBE: [u8; 6] = [0x00, 0x5f, 0x87, 0xaf, 0xd7, 0xff];

/// How much of the background a dim (faint) text takes, out of 3: it reads, but recedes.
const DIM_WEIGHT: u16 = 1;

impl Palette {
    /// ANSI colour `i` (0 to 15; another wraps).
    pub fn ansi(&self, i: usize) -> Rgb {
        self.ansi.get(i % 16).copied().unwrap_or(self.foreground)
    }

    /// Colour `i` of the 256: the 16 ANSI ones, the cube, then 24 greys.
    pub fn indexed(&self, i: u8) -> Rgb {
        match i {
            0..=15 => self.ansi(usize::from(i)),
            16..=231 => {
                let n = usize::from(i - 16);
                let level = |k: usize| CUBE.get(k % 6).copied().unwrap_or(0);
                [level(n / 36), level(n / 6), level(n)]
            }
            _ => {
                let grey = 8u8.saturating_add((i - 232).saturating_mul(10));
                [grey; 3]
            }
        }
    }

    /// The colour a cell names, the program's changes to the palette (OSC 4, 10, 11) first.
    pub(crate) fn resolve(&self, color: Color, changed: &Colors) -> Rgb {
        match color {
            Color::Spec(c) => [c.r, c.g, c.b],
            Color::Indexed(i) => changed_rgb(changed, usize::from(i)).unwrap_or_else(|| self.indexed(i)),
            Color::Named(n) => changed_rgb(changed, n as usize).unwrap_or_else(|| self.named(n)),
        }
    }

    fn named(&self, n: NamedColor) -> Rgb {
        let i = n as usize;
        match n {
            NamedColor::Foreground | NamedColor::BrightForeground => self.foreground,
            NamedColor::Background => self.background,
            NamedColor::Cursor => self.cursor,
            NamedColor::DimForeground => self.dim(self.foreground),
            // The dim colours follow the foreground (256) and background (257) and cursor (258).
            _ if i >= NamedColor::DimBlack as usize => {
                self.dim(self.ansi(i.saturating_sub(NamedColor::DimBlack as usize)))
            }
            _ => self.ansi(i),
        }
    }

    /// `c`, faint: a third of the way toward the background.
    pub fn dim(&self, c: Rgb) -> Rgb {
        let mix = |a: u8, b: u8| ((u16::from(a) * (3 - DIM_WEIGHT) + u16::from(b) * DIM_WEIGHT) / 3) as u8;
        [mix(c[0], self.background[0]), mix(c[1], self.background[1]), mix(c[2], self.background[2])]
    }
}

/// The colour a program set for slot `i` (only those of the 269 slots exist).
fn changed_rgb(changed: &Colors, i: usize) -> Option<Rgb> {
    if i >= alacritty_terminal::term::color::COUNT {
        return None;
    }
    changed[i].map(|c| [c.r, c.g, c.b])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_256_colours_are_the_ansi_ones_the_cube_then_greys() {
        let p = Palette::default();
        assert_eq!(p.indexed(1), p.ansi[1]);
        assert_eq!(p.indexed(16), [0, 0, 0]);
        assert_eq!(p.indexed(196), [0xff, 0, 0], "16 + 36×5: the reddest");
        assert_eq!(p.indexed(231), [0xff, 0xff, 0xff]);
        assert_eq!(p.indexed(232), [8, 8, 8]);
        assert_eq!(p.indexed(255), [238, 238, 238]);
    }

    #[test]
    fn named_colours_take_the_palettes_and_dim_ones_recede() {
        let p = Palette { foreground: [200, 200, 200], background: [20, 20, 20], ..Palette::default() };
        let none = Colors::default();
        assert_eq!(p.resolve(Color::Named(NamedColor::Foreground), &none), [200, 200, 200]);
        assert_eq!(p.resolve(Color::Named(NamedColor::BrightBlue), &none), p.ansi[12]);
        assert_eq!(p.resolve(Color::Named(NamedColor::DimForeground), &none), [140, 140, 140]);
        assert_eq!(p.resolve(Color::Named(NamedColor::DimRed), &none), p.dim(p.ansi[1]));
    }
}
