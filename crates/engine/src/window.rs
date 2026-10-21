//! Where the desktop window was when it closed: maximized, or its position and size, so the
//! app opens it the same way. The user's, not a vault's: `window.json` in the platform's cache
//! folder ([`crate::io::cache_dir`]), next to the recent vaults. Only the desktop app reads and
//! writes it; the values are checked (a hostile or stale file never makes an unusable window).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{CmdError, FileAccess, io};

/// The file in the cache folder.
pub const FILE: &str = "window.json";
const MAX_BYTES: usize = 4 * 1024;
/// The smallest window restored, in points.
pub const MIN_SIZE: f32 = 320.0;
/// The largest coordinate or size believed (bigger: the file is wrong).
pub const MAX_COORD: f32 = 100_000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    pub maximized: bool,
    /// Full screen (F11) when it closed; the place and size are the window's before it.
    pub fullscreen: bool,
    /// The window's outer top-left corner, in points (when known).
    pub x: Option<f32>,
    pub y: Option<f32>,
    /// Its inner size, in points.
    pub width: f32,
    pub height: f32,
}

impl WindowState {
    /// The state with hostile numbers dropped: no position off by miles, no tiny or huge size.
    pub fn checked(mut self) -> Option<WindowState> {
        let ok = |v: f32| v.is_finite() && v.abs() <= MAX_COORD;
        if !ok(self.width) || !ok(self.height) {
            return None;
        }
        self.width = self.width.max(MIN_SIZE);
        self.height = self.height.max(MIN_SIZE);
        if !self.x.is_some_and(ok) || !self.y.is_some_and(ok) {
            self.x = None;
            self.y = None;
        }
        Some(self)
    }
}

/// The window as it was left; `None` when there is no file or it can't be used.
pub fn read(file: &Path) -> Option<WindowState> {
    let access = FileAccess::Unrestricted;
    if !io::exists(&access, file) {
        return None;
    }
    let text = io::read_text(&access, file, MAX_BYTES).ok()?;
    serde_json::from_str::<WindowState>(&text).ok()?.checked()
}

pub fn write(file: &Path, state: &WindowState) -> Result<(), CmdError> {
    let text = serde_json::to_string_pretty(state)
        .map_err(|e| CmdError::Failed(format!("couldn't write the window's place: {e}")))?;
    io::write_text(&FileAccess::Unrestricted, file, &text).map(|_| ())
}

/// The file in the user's cache folder, if there is one.
pub fn file() -> Option<std::path::PathBuf> {
    io::cache_dir().map(|d| d.join(FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_comes_back_where_it_was_and_hostile_files_are_ignored() {
        let dir = std::env::temp_dir().join(format!("pyrite-window-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join(FILE);
        assert_eq!(read(&f), None);
        let w = WindowState {
            maximized: false,
            fullscreen: false,
            x: Some(40.0),
            y: Some(-20.0),
            width: 1100.0,
            height: 700.0,
        };
        write(&f, &w).unwrap();
        assert_eq!(read(&f), Some(w));
        let m = WindowState { maximized: true, ..w };
        write(&f, &m).unwrap();
        assert!(read(&f).unwrap().maximized);
        // Full screen comes back too (owner's request, 2026-10-21).
        let full = WindowState { fullscreen: true, ..w };
        write(&f, &full).unwrap();
        assert!(read(&f).unwrap().fullscreen);
        for bad in [r#"{"width": 1e30, "height": 500}"#, r#"{"width": "wide"}"#, "not json", r#"{"width": NaN}"#] {
            std::fs::write(&f, bad).unwrap();
            assert_eq!(read(&f), None, "{bad}");
        }
        std::fs::write(&f, r#"{"x": 1e9, "y": 3, "width": 10, "height": 20}"#).unwrap();
        assert_eq!(
            read(&f),
            Some(WindowState { x: None, y: None, width: MIN_SIZE, height: MIN_SIZE, ..WindowState::default() })
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
