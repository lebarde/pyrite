//! Which program a terminal runs when the user named none: each system's own.
//!
//! - Linux and the BSDs: the user's shell (`$SHELL`, else the one their account names);
//! - macOS: the same, as a login shell, through `/usr/bin/login` (as Terminal.app does, so
//!   that `.zprofile` is read): `alacritty_terminal`'s own way, kept;
//! - Windows: PowerShell, the newer `pwsh` when it is installed, else Windows PowerShell;
//! - Android: the system's `/system/bin/sh` (an app has no login shell).

/// The program a terminal runs by default, and its arguments; `None`: the system's way of
/// starting the user's shell (Linux, the BSDs, macOS), which `alacritty_terminal` knows.
pub fn default_program() -> Option<(String, Vec<String>)> {
    if cfg!(target_os = "android") {
        Some(("/system/bin/sh".into(), Vec::new()))
    } else if cfg!(windows) {
        Some((WINDOWS_SHELLS.first().copied().unwrap_or("powershell").into(), Vec::new()))
    } else {
        None
    }
}

/// The shells tried on Windows, in order, when the user named none: PowerShell 7 (`pwsh`), which
/// may not be installed, then Windows PowerShell, which always is.
pub const WINDOWS_SHELLS: &[&str] = &["pwsh", "powershell"];

/// How the default program is named to the user (a settings field's placeholder).
pub fn default_name() -> String {
    if cfg!(target_os = "android") {
        "/system/bin/sh".into()
    } else if cfg!(windows) {
        "pwsh / powershell".into()
    } else {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into())
    }
}

/// A program's name for a tab: its file's name without folders or `.exe`.
pub fn program_name(program: &str) -> String {
    let file = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let name = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file);
    name.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_programs_name_is_its_files() {
        assert_eq!(program_name("/usr/bin/fish"), "fish");
        assert_eq!(program_name(r"C:\Windows\System32\cmd.exe"), "cmd");
        assert_eq!(program_name("pwsh"), "pwsh");
    }
}
