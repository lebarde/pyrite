//! The typing check of the simulator's CI (`PYRITE_IOS_SELFTEST`, docs/ios.md): the app types a
//! line into its note, presses Return and types a letter that Backspace deletes, then saves; this
//! is what the saved note must hold. Pure, so it is tested on any system.

/// The text typed at the end of the note.
pub const TYPED: &str = "Typed on iOS";
/// A letter typed on the line after Return, and deleted with Backspace.
pub const DELETED: &str = "Q";
/// Typed after the last save, then left unsaved: the app saves it when it leaves the screen
/// (the CI backgrounds the app and reads the note).
#[cfg_attr(not(target_os = "ios"), allow(dead_code))] // typed on iOS only
pub const LEFT: &str = "Saved on leaving";

/// Whether the saved note holds the typed text on its own line, and not the deleted letter.
pub fn verdict(note: &str) -> Result<(), String> {
    let line = format!("{TYPED}\n");
    if !note.contains(TYPED) {
        return Err(format!("the note has no \"{TYPED}\""));
    }
    if !note.contains(&line) {
        return Err("Return made no new line after the text".into());
    }
    if !note.contains(&format!("\n{line}")) {
        return Err("the text is not on a line of its own".into());
    }
    if note.contains(&format!("{line}{DELETED}")) {
        return Err("Backspace did not delete the letter".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_on_its_own_line_passes() {
        assert_eq!(verdict(&format!("# Title\n\nSome text.\n{TYPED}\n")), Ok(()));
    }

    #[test]
    fn missing_text_fails() {
        assert!(verdict("# Title\n").is_err());
    }

    #[test]
    fn no_new_line_after_the_text_fails() {
        assert!(verdict(&format!("# Title\n{TYPED}")).is_err());
    }

    #[test]
    fn text_joined_to_the_line_before_fails() {
        assert!(verdict(&format!("# Title\nSome text.{TYPED}\n")).is_err());
    }

    #[test]
    fn a_letter_kept_after_return_fails() {
        assert!(verdict(&format!("# Title\n{TYPED}\n{DELETED}")).is_err());
    }
}
