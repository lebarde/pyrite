//! Desktop integration on Linux and the BSDs. Under Wayland a window can't hand its icon to
//! the window manager: GNOME and KDE find it through the desktop entry named after the
//! window's app id (`pyrite.desktop`, `Icon=pyrite`). `pyrite --install-desktop` writes that
//! entry and the icon in the user's data folder (`$XDG_DATA_HOME`, else `~/.local/share`); it
//! also puts Pyrite in the applications menu. Nothing is written unless asked.

use std::path::{Path, PathBuf};

use crate::{CmdError, FileAccess, io};

/// The window's app id, the entry's and the icon's name.
pub const APP_ID: &str = "pyrite";
/// The application icon (the owner's design; `ATTRIBUTION.md`).
pub const ICON_SVG: &str = include_str!("../../../assets/pyrite.svg");

/// Whether the system has a program to hand a file to and a file manager to show a folder in
/// (`file.openInDefaultApp`, `file.showInSystemExplorer`): not on a phone, where an app
/// reaches them through Java.
pub const SYSTEM_APPS: bool = cfg!(not(any(target_os = "android", target_os = "ios")));

/// Whether the system has a share sheet, handing a note's text to another app (`file.share`):
/// Android's, which the app reaches through Java, and iOS's (UIKit's activity sheet).
pub const SHARE_SHEET: bool = cfg!(any(target_os = "android", target_os = "ios"));

/// Whether the system's keyboard is one on the screen, which shows and hides
/// (`workspace.toggleKeyboard`): a phone's.
pub const SOFT_KEYBOARD: bool = cfg!(any(target_os = "android", target_os = "ios"));

/// Whether the system lets an app start programs, so that the window has terminals
/// (`terminal.open`): not iOS, which forbids it (Android's terminals run its own shell).
pub const TERMINAL: bool = cfg!(not(target_os = "ios"));

/// Whether the system lists its keyboards for the user to pick the one that types
/// (`workspace.changeKeyboard`): Android's, which the app reaches through Java. An app can't
/// change the keyboard itself; the user picks it there (one made for terminals, in a terminal).
pub const KEYBOARD_CHOOSER: bool = cfg!(target_os = "android");

/// The most of a note's text handed to a share sheet, in bytes: Android carries it to the other
/// app in a parcel of at most a megabyte, which a longer text overflows (the app would get
/// nothing). A longer note goes cut at a line's end.
pub const SHARE_MAX: usize = 400 * 1024;

/// The user's data folder: `$XDG_DATA_HOME` when absolute, else `~/.local/share`.
pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .filter(|d| d.is_absolute())
        .or_else(|| io::home().filter(|h| !h.as_os_str().is_empty()).map(|h| h.join(".local/share")))
}

/// Show a folder in the system's file manager. It runs on its own: this doesn't wait for it.
pub fn open_folder(folder: &Path) -> Result<(), CmdError> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    let spawned = std::process::Command::new(opener).arg(folder).spawn();
    spawned.map(|_| ()).map_err(|e| CmdError::Failed(format!("{opener}: {e}")))
}

/// The desktop entry launching `exe`. Paths with characters the entry's `Exec` key would need
/// to escape (quotes, `$`, `` ` ``, `\`, line breaks) are refused rather than half escaped.
pub fn entry(exe: &Path) -> Result<String, CmdError> {
    let exe = exe.to_str().ok_or_else(|| CmdError::Params("the program's path is not UTF-8".into()))?;
    if exe.contains(['"', '$', '`', '\\', '\n', '\r']) {
        return Err(CmdError::Params(format!("the program's path can't go in a desktop entry: {exe}")));
    }
    Ok(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Pyrite\n\
         Comment=Linked notes in Markdown\n\
         Exec=\"{exe}\" %U\n\
         Icon={APP_ID}\n\
         Terminal=false\n\
         Categories=Office;\n\
         MimeType=text/markdown;x-scheme-handler/pyrite;\n\
         StartupWMClass={APP_ID}\n"
    ))
}

/// The user's hicolor icon theme under `data`, where the icon goes.
pub fn icon_theme(data: &Path) -> PathBuf {
    data.join("icons/hicolor")
}

/// The theme's icon cache, when another program left one: GTK and GNOME trust it while the
/// theme's folder is no newer, so it hides an icon added later. It must be rebuilt or removed.
pub fn icon_cache(data: &Path) -> Option<PathBuf> {
    Some(icon_theme(data).join("icon-theme.cache")).filter(|c| io::exists(&FileAccess::Unrestricted, c))
}

/// Write the desktop entry for `exe` and the icon under `data` (see [`data_dir`]); returns the
/// files written.
pub fn install(data: &Path, exe: &Path) -> Result<Vec<PathBuf>, CmdError> {
    let access = FileAccess::Unrestricted;
    let entry = entry(exe)?;
    let apps = data.join("applications");
    let icons = icon_theme(data).join("scalable/apps");
    io::ensure_folder(&access, &apps)?;
    io::ensure_folder(&access, &icons)?;
    Ok(vec![
        io::write_text(&access, &apps.join(format!("{APP_ID}.desktop")), &entry)?,
        io::write_text(&access, &icons.join(format!("{APP_ID}.svg")), ICON_SVG)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Owner's bug « App icon not shown under GNOME »: under Wayland the icon comes from
    /// the desktop entry named after the app id; installing writes it and the icon.
    /// The packages (#10) carry `packaging/linux/pyrite.desktop`: the entry that
    /// `--install-desktop` writes, for the program found on the `PATH`.
    #[test]
    fn the_packaged_entry_is_the_installed_one() {
        let packaged = include_str!("../../../packaging/linux/pyrite.desktop");
        // (Checked out on Windows, its lines may end in `\r\n`.)
        assert_eq!(entry(Path::new("pyrite")).unwrap(), packaged.replace("\r\n", "\n"));
    }

    #[test]
    fn the_desktop_entry_names_the_icon_and_the_program() {
        let dir = std::env::temp_dir().join(format!("pyrite-desktop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let written = install(&dir, Path::new("/opt/my apps/pyrite")).unwrap();
        assert_eq!(written.len(), 2);
        let entry = std::fs::read_to_string(dir.join("applications/pyrite.desktop")).unwrap();
        assert!(entry.starts_with("[Desktop Entry]\n"));
        assert!(entry.contains("\nExec=\"/opt/my apps/pyrite\" %U\n"));
        assert!(entry.contains("x-scheme-handler/pyrite;"), "it receives pyrite:// links");
        assert!(entry.contains("\nIcon=pyrite\n") && entry.contains("\nStartupWMClass=pyrite\n"));
        let icon = std::fs::read_to_string(dir.join("icons/hicolor/scalable/apps/pyrite.svg")).unwrap();
        assert!(icon.starts_with("<svg"));
        // Installing again replaces the files.
        assert!(install(&dir, Path::new("/usr/bin/pyrite")).is_ok());
        assert!(std::fs::read_to_string(dir.join("applications/pyrite.desktop")).unwrap().contains("/usr/bin/pyrite"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Owner's bug « App icon under GNOME (Alt+Tab) »: an icon cache left by another
    /// program hid Pyrite's icon; it is found so it can be rebuilt.
    #[test]
    fn an_icon_cache_left_in_the_theme_is_found() {
        let dir = std::env::temp_dir().join(format!("pyrite-icon-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        install(&dir, Path::new("/usr/bin/pyrite")).unwrap();
        assert_eq!(icon_cache(&dir), None);
        std::fs::write(dir.join("icons/hicolor/icon-theme.cache"), b"stale").unwrap();
        assert_eq!(icon_cache(&dir), Some(dir.join("icons/hicolor/icon-theme.cache")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn paths_the_entry_cant_hold_are_refused() {
        for bad in ["/a/\"b", "/a/$HOME", "/a/`x`", "/a\\b", "/a\nb"] {
            assert!(entry(Path::new(bad)).is_err(), "{bad:?}");
        }
    }
}
