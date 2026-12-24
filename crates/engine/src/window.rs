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

/// What a `window.*` command asks of the desktop window (its own title bar's buttons run
/// them): the window does it on its next frame and clears it. Without a window, nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Request {
    /// Put it away.
    Minimize,
    /// Maximize, or restore a maximized window.
    ToggleMaximize,
    /// Close (the open note is saved first, as with the system's close button).
    Close,
}

/// Where the window was, for the next start to put it back. Kept for the user, not in a vault: it is about
/// the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    /// It filled the screen; the rest is what it goes back to.
    pub maximized: bool,
    /// Full screen (F11) when it closed; the place and size are the window's before it.
    pub fullscreen: bool,
    /// The window's outer top-left corner, in points (when known).
    pub x: Option<f32>,
    /// See `x`.
    pub y: Option<f32>,
    /// Its inner size, in points.
    pub width: f32,
    /// See `width`.
    pub height: f32,
    /// It is made see-through, to show a translucent window (`appearance.setTranslucent`):
    /// a window can only be made so when it is created.
    pub translucent: bool,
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

/// What the window system says about the window at one frame. Any of it may be unknown:
/// Wayland never tells a window where it is, so `inner_size` must come from the drawing area
/// when the window system's own rectangle is missing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Observed {
    /// It is put away.
    pub minimized: bool,
    /// It fills the screen, its bars in place.
    pub maximized: bool,
    /// It fills the screen, alone.
    pub fullscreen: bool,
    /// The drawing area's size, in points.
    pub inner_size: Option<(f32, f32)>,
    /// The outer top-left corner, in points (unknown on Wayland).
    pub outer_pos: Option<(f32, f32)>,
}

impl WindowState {
    /// The state to keep after a frame, from the one kept before: maximized or full screen
    /// keep the place and size from before, so the window comes back to them.
    pub fn follow(prev: Option<WindowState>, now: Observed) -> Option<WindowState> {
        if now.minimized {
            return prev;
        }
        let mut w = prev.unwrap_or_default();
        w.fullscreen = now.fullscreen;
        if !now.fullscreen {
            w.maximized = now.maximized;
        }
        // The size only while the window is neither maximized nor full screen, except for a
        // first size (a window opened maximized must still be remembered).
        let normal = !now.fullscreen && !now.maximized;
        if let Some((width, height)) = now.inner_size.filter(|_| normal || w.width <= 0.0) {
            w.width = width;
            w.height = height;
        }
        if normal && let Some((x, y)) = now.outer_pos {
            w.x = Some(x);
            w.y = Some(y);
        }
        if w.width > 0.0 { Some(w) } else { prev }
    }
}

/// The window as it was left; `None` when there is no file or it can't be used.
pub fn read(file: &Path) -> Option<WindowState> {
    io::read_json::<WindowState>(&FileAccess::Unrestricted, file, MAX_BYTES).ok()??.checked()
}

/// Keep it.
pub fn write(file: &Path, state: &WindowState) -> Result<(), CmdError> {
    io::write_json::<WindowState>(&FileAccess::Unrestricted, file, MAX_BYTES, state).map(|_| ())
}

/// The file in the user's cache folder, if there is one.
pub fn file() -> Option<std::path::PathBuf> {
    io::cache_dir().map(|d| d.join(FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Owner's bug « The window still doesn't open maximized »: under Wayland the window system never
    /// gives the window's position, egui then gives no window rectangle at all, and the size
    /// was read only from it: nothing was ever kept, `window.json` never written.
    #[test]
    fn the_window_is_followed_without_a_position() {
        let wayland = Observed { inner_size: Some((900.0, 600.0)), ..Observed::default() };
        let w = WindowState::follow(None, wayland).expect("followed");
        assert_eq!((w.width, w.height, w.x, w.maximized), (900.0, 600.0, None, false));
        // Maximized: kept as such, the size from before stays for when it is restored.
        let max = Observed { maximized: true, inner_size: Some((1920.0, 1080.0)), ..wayland };
        let m = WindowState::follow(Some(w), max).expect("followed");
        assert_eq!((m.width, m.maximized), (900.0, true));
        // Opened maximized the first time: still remembered.
        assert!(WindowState::follow(None, max).is_some_and(|w| w.maximized && w.width > 0.0));
        // Full screen keeps "maximized" from before; minimized changes nothing.
        let full = WindowState::follow(Some(m), Observed { fullscreen: true, ..max }).expect("followed");
        assert!(full.fullscreen && full.maximized);
        assert_eq!(WindowState::follow(Some(m), Observed { minimized: true, ..Observed::default() }), Some(m));
        // X11 tells the place too.
        let x11 = Observed { outer_pos: Some((10.0, 20.0)), ..wayland };
        assert_eq!(WindowState::follow(None, x11).and_then(|w| w.x), Some(10.0));
        assert_eq!(WindowState::follow(None, Observed::default()), None);
    }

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
            translucent: true,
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
