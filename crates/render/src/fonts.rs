//! The fonts Pyrite ships (SIL OFL 1.1, see ATTRIBUTION.md), in one place: the window paints
//! with them and the PDF embeds them, from the same bytes (included once in the binary).
//!
//! - Liberation Sans 2.1.5: the interface and the notes' text by default.
//! - Libertinus Serif and Libertinus Sans Bold 7.051: a book's text and headings (the PDF's
//!   default; a text font in the window).
//! - Liberation Mono 2.1.5: code.
//! - STIX Two Math 2.13: formulas ([`crate::math::FONT`]).
//! - Noto Sans Arabic 2.013: Arabic.

/// Liberation Sans, the default of the interface and of the text.
pub static SANS: &[u8] = include_bytes!("../../../assets/fonts/LiberationSans-Regular.ttf");
/// Its bold.
pub static SANS_BOLD: &[u8] = include_bytes!("../../../assets/fonts/LiberationSans-Bold.ttf");
/// Its italic.
pub static SANS_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/LiberationSans-Italic.ttf");
/// Its bold italic.
pub static SANS_BOLD_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/LiberationSans-BoldItalic.ttf");
/// Libertinus Serif, a book's text.
pub static SERIF: &[u8] = include_bytes!("../../../assets/fonts/LibertinusSerif-Regular.otf");
/// Its bold.
pub static SERIF_BOLD: &[u8] = include_bytes!("../../../assets/fonts/LibertinusSerif-Bold.otf");
/// Its italic.
pub static SERIF_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/LibertinusSerif-Italic.otf");
/// Its bold italic.
pub static SERIF_BOLD_ITALIC: &[u8] = include_bytes!("../../../assets/fonts/LibertinusSerif-BoldItalic.otf");
/// Libertinus Sans Bold: a serif page's headings.
pub static SERIF_HEADING: &[u8] = include_bytes!("../../../assets/fonts/LibertinusSans-Bold.otf");
/// Liberation Mono, for code.
pub static MONO: &[u8] = include_bytes!("../../../assets/fonts/LiberationMono-Regular.ttf");
/// Its bold.
pub static MONO_BOLD: &[u8] = include_bytes!("../../../assets/fonts/LiberationMono-Bold.ttf");
/// Noto Sans Arabic 2.013: the Arabic script (Liberation draws Hebrew, not Arabic), after the
/// text's own font in every family.
pub static ARABIC: &[u8] = include_bytes!("../../../assets/fonts/NotoSansArabic-Regular.ttf");
/// Its bold.
pub static ARABIC_BOLD: &[u8] = include_bytes!("../../../assets/fonts/NotoSansArabic-Bold.ttf");
