//! Theme tokens: the only place colours are defined. Widgets ask for `t.text`, never for a
//! literal colour, so light/dark (and future themes) are one table.

use egui::Color32;

#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub canvas: Color32,
    pub chrome: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub hover: Color32,
    pub accent: Color32,
}

impl Tokens {
    pub const LIGHT: Tokens = Tokens {
        canvas: Color32::from_rgb(0xf4, 0xf3, 0xef),
        chrome: Color32::from_rgb(0xe6, 0xe4, 0xde),
        text: Color32::from_rgb(0x1f, 0x1e, 0x1c),
        muted: Color32::from_rgb(0x6b, 0x68, 0x62),
        hover: Color32::from_rgb(0xd6, 0xd3, 0xcb),
        accent: Color32::from_rgb(0x2f, 0x6f, 0x5e),
    };
    pub const DARK: Tokens = Tokens {
        canvas: Color32::from_rgb(0x1d, 0x1e, 0x20),
        chrome: Color32::from_rgb(0x2a, 0x2b, 0x2e),
        text: Color32::from_rgb(0xe8, 0xe6, 0xe1),
        muted: Color32::from_rgb(0x9a, 0x97, 0x90),
        hover: Color32::from_rgb(0x3a, 0x3b, 0x3f),
        accent: Color32::from_rgb(0x6f, 0xc2, 0xa8),
    };

    pub fn get(dark: bool) -> Tokens {
        if dark { Self::DARK } else { Self::LIGHT }
    }
}
