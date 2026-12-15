//! The text UIKit's keyboard hands the window (`insertText:`), split into the characters typed and
//! the presses of Return. A Return comes as a line break, which winit turns into a character that
//! egui drops: the window takes each Return from the view itself (`keyboard.rs`). Pure, so it is
//! tested on any system.

/// One part of a text the keyboard typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// Characters other than a line break, in order.
    Text(String),
    /// A press of Return (a line break: `\n`, or `\r` as one `\r\n`).
    Return,
}

/// The parts of `text`, in order: each run of characters, and each line break as a Return.
pub fn pieces(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut run = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                if !run.is_empty() {
                    out.push(Piece::Text(std::mem::take(&mut run)));
                }
                out.push(Piece::Return);
            }
            _ => run.push(c),
        }
    }
    if !run.is_empty() {
        out.push(Piece::Text(run));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Piece {
        Piece::Text(s.to_owned())
    }

    #[test]
    fn a_return_is_a_return_not_a_character() {
        assert_eq!(pieces("\n"), vec![Piece::Return]);
        assert_eq!(pieces("\r"), vec![Piece::Return]);
    }

    #[test]
    fn a_crlf_is_one_return() {
        assert_eq!(pieces("\r\n"), vec![Piece::Return]);
        assert_eq!(pieces("a\r\nb"), vec![text("a"), Piece::Return, text("b")]);
    }

    #[test]
    fn text_around_returns_keeps_its_order() {
        assert_eq!(pieces("a\n\nb"), vec![text("a"), Piece::Return, Piece::Return, text("b")]);
        assert_eq!(pieces("\nxy\n"), vec![Piece::Return, text("xy"), Piece::Return]);
    }

    #[test]
    fn text_without_returns_is_one_run() {
        assert_eq!(pieces("é"), vec![text("é")]);
        assert_eq!(pieces("hello"), vec![text("hello")]);
        assert!(pieces("").is_empty());
    }
}
