//! Keymaps from the outside ([`crate::keymap`], `docs/keymaps.md`): choosing one, and pressing
//! keys in it. The window sends the note's keys to `keys.press` while a keymap is on; the
//! command line and agents press keys the same way (`keys.press {"keys": "d2w"}`).

use serde_json::json;

use crate::keymap::{self, Keymap, Mode, keys};
use crate::shows::Shows;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

params! {
    pub struct SetKeymap {
        keymap: Keymap,
    }
}

params! {
    pub struct Press {
        /// Keys in Vim's notation: `d2w`, `ciwnew<Esc>`, `<C-r>`, `<lt>` for `<`.
        keys: String,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("editor.setKeymap", "Keymap", "Settings › Editor", set_keymap)
            .note("Vim's modes, or the editor's own keys; saved with the vault")
            .example(r#"{"keymap": "vim"}"#)
            .keeps_document(),
        CommandSpec::new("keys.press", "Press Keys", "Keyboard", press)
            .not_in_palette()
            .shows(Shows::Clipboard)
            .no_history()
            .note("one step of undo per command that changes the note; answers the mode and the keys still waiting")
            .example(r#"{"keys": "dw"}"#)
            .when(|s| match s.options.keymap {
                Keymap::Default => Some("no keymap is chosen (Settings › Editor › Keymap)"),
                Keymap::Vim => None,
            }),
    ]
}

/// A new keymap starts in its first mode, with nothing waiting.
fn set_keymap(s: &mut Session, v: SetKeymap) -> CmdResult {
    s.options.keymap = v.keymap;
    s.keys.mode = Mode::Normal;
    s.keys.pending.clear();
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    Ok(json!({"keymap": v.keymap, "settings": report}))
}

fn press(s: &mut Session, v: Press) -> CmdResult {
    let pressed = keys::parse(&v.keys).map_err(|e| CmdError::Params(format!("`keys`: {e}")))?;
    let mut state = std::mem::take(&mut s.keys);
    let mode = state.mode;
    let done = keymap::vim::press(s, &mut state, &pressed);
    if done.is_err() {
        // The note goes back as it was (`Session::run`): the mode does too.
        state.mode = mode;
        state.pending.clear();
    }
    s.keys = state;
    let pressed = done?;
    let mut answer = keymap::vim::status(&s.keys);
    if let Some(o) = answer.as_object_mut() {
        o.insert("handled".into(), json!(pressed.handled));
        if let Some(text) = pressed.copied {
            // The session's clipboard too: the command line and agents read that one.
            s.clipboard = text.clone();
            o.insert("text".into(), json!(text));
        }
    }
    Ok(answer)
}
