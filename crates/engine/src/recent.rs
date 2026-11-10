//! The vaults opened lately, most recent first: the app and the CLI reopen the first one at
//! launch. The list is the user's, not a vault's: it lives in the platform's cache folder
//! ([`crate::io::cache_dir`]), in `vaults.json`. A session keeps it only when its binary asks
//! ([`crate::Session::remember_vaults`]): tests and embedders leave the user's list alone.
//!
//! The commands run lately from the palette live beside it, in `commands.json`
//! ([`crate::Session::remember_commands`]), and this device's settings folder for each vault
//! that has another than `.pyrite`, in `config-folders.json` (Override config folder: the
//! choice belongs to the device, not to the vault, whose other devices keep theirs).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{CmdError, FileAccess, io};

/// The file in the cache folder.
pub const FILE: &str = "vaults.json";
/// At most this many vaults are remembered.
pub const MAX_RECENT: usize = 20;
const MAX_BYTES: usize = 64 * 1024;
/// The file of the commands run lately, in the cache folder.
pub const COMMANDS_FILE: &str = "commands.json";
/// At most this many commands are remembered: those the palette lists first.
pub const MAX_COMMANDS: usize = 5;
/// The file of the vaults' settings folders on this device, in the cache folder.
pub const CONFIG_FOLDERS_FILE: &str = "config-folders.json";
/// At most this many vaults keep a settings folder of their own.
const MAX_CONFIG_FOLDERS: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct List {
    /// Most recent first.
    vaults: Vec<PathBuf>,
}

/// The remembered vaults, most recent first. A missing file is an empty list; an unreadable
/// one is an error (it is never overwritten blindly: see [`record`]).
pub fn read(file: &Path) -> Result<Vec<PathBuf>, CmdError> {
    let access = FileAccess::Unrestricted;
    if !io::exists(&access, file) {
        return Ok(Vec::new());
    }
    let text = io::read_text(&access, file, MAX_BYTES)?;
    let list: List = serde_json::from_str(&text).map_err(|e| CmdError::Failed(format!("{}: {e}", file.display())))?;
    let mut out: Vec<PathBuf> = Vec::new();
    for v in list.vaults.into_iter().filter(|v| v.is_absolute()) {
        if !out.contains(&v) && out.len() < MAX_RECENT {
            out.push(v);
        }
    }
    Ok(out)
}

fn write(file: &Path, vaults: Vec<PathBuf>) -> Result<(), CmdError> {
    let text = serde_json::to_string_pretty(&List { vaults })
        .map_err(|e| CmdError::Failed(format!("couldn't write the recent vaults: {e}")))?;
    io::write_text(&FileAccess::Unrestricted, file, &text).map(|_| ())
}

/// `vault` becomes the most recent. An unreadable list starts over (it only held paths).
pub fn record(file: &Path, vault: &Path) -> Result<(), CmdError> {
    let mut vaults = read(file).unwrap_or_default();
    vaults.retain(|v| v != vault);
    vaults.insert(0, vault.to_path_buf());
    vaults.truncate(MAX_RECENT);
    write(file, vaults)
}

/// Drop `vault` from the list (its folder stays). Whether it was there.
pub fn forget(file: &Path, vault: &Path) -> Result<bool, CmdError> {
    let mut vaults = read(file)?;
    let before = vaults.len();
    vaults.retain(|v| v != vault);
    if vaults.len() == before {
        return Ok(false);
    }
    write(file, vaults)?;
    Ok(true)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Commands {
    /// Most recent first.
    commands: Vec<String>,
}

/// The commands remembered, most recent first. Only a convenience: a missing or unreadable
/// file is an empty list.
pub fn read_commands(file: &Path) -> Vec<String> {
    let access = FileAccess::Unrestricted;
    let Ok(text) = io::read_text(&access, file, MAX_BYTES) else { return Vec::new() };
    let mut list = serde_json::from_str::<Commands>(&text).map_or_else(|_| Vec::new(), |c| c.commands);
    list.truncate(MAX_COMMANDS);
    list
}

/// Save the commands remembered, most recent first.
pub fn write_commands(file: &Path, commands: &[String]) -> Result<(), CmdError> {
    let text = serde_json::to_string_pretty(&Commands { commands: commands.to_vec() })
        .map_err(|e| CmdError::Failed(format!("couldn't write the recent commands: {e}")))?;
    io::write_text(&FileAccess::Unrestricted, file, &text).map(|_| ())
}

/// Each vault's settings folder on this device, when it isn't `.pyrite`. Only a convenience:
/// a missing or unreadable file is an empty map.
pub fn read_config_folders(file: &Path) -> std::collections::BTreeMap<PathBuf, String> {
    let access = FileAccess::Unrestricted;
    let Ok(text) = io::read_text(&access, file, MAX_BYTES) else { return Default::default() };
    let map: std::collections::BTreeMap<PathBuf, String> = serde_json::from_str(&text).unwrap_or_default();
    map.into_iter().filter(|(_, f)| crate::cmd::explorer::config_folder_name(f).is_ok()).collect()
}

/// `vault`'s settings folder becomes `folder` (`None`: `.pyrite` again).
pub fn write_config_folder(file: &Path, vault: &Path, folder: Option<&str>) -> Result<(), CmdError> {
    let mut map = read_config_folders(file);
    match folder {
        Some(f) => {
            map.insert(vault.to_path_buf(), f.to_string());
        }
        None => {
            map.remove(vault);
        }
    }
    if map.len() > MAX_CONFIG_FOLDERS {
        return Err(CmdError::Failed(format!("at most {MAX_CONFIG_FOLDERS} vaults have their own settings folder")));
    }
    let text = serde_json::to_string_pretty(&map)
        .map_err(|e| CmdError::Failed(format!("couldn't write the settings folders: {e}")))?;
    io::write_text(&FileAccess::Unrestricted, file, &text).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pyrite-recent-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join(FILE)
    }

    #[test]
    fn the_last_opened_comes_first_once() {
        let f = temp("order");
        assert_eq!(read(&f).unwrap(), Vec::<PathBuf>::new());
        let (a, b) = (std::env::temp_dir().join("a"), std::env::temp_dir().join("b"));
        record(&f, &a).unwrap();
        record(&f, &b).unwrap();
        record(&f, &a).unwrap();
        assert_eq!(read(&f).unwrap(), vec![a.clone(), b.clone()]);
        assert!(forget(&f, &a).unwrap());
        assert!(!forget(&f, &a).unwrap());
        assert_eq!(read(&f).unwrap(), vec![b]);
        for i in 0..MAX_RECENT + 5 {
            record(&f, &std::env::temp_dir().join(format!("v{i}"))).unwrap();
        }
        assert_eq!(read(&f).unwrap().len(), MAX_RECENT);
        let _ = std::fs::remove_dir_all(f.parent().unwrap());
    }

    /// The file is the user's to edit: junk in it is an error, never a panic, and relative
    /// paths or duplicates are dropped.
    #[test]
    fn a_hostile_list_never_panics() {
        let f = temp("hostile");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        for junk in ["", "[]", "{\"vaults\": 5}", "\u{0}", "{\"vaults\": [\"rel\", \"/x\", \"/x\"]}"] {
            std::fs::write(&f, junk).unwrap();
            if let Ok(v) = read(&f) {
                assert!(v.len() <= 1, "{junk:?}: {v:?}");
            }
        }
        std::fs::write(&f, "garbage").unwrap();
        let v = std::env::temp_dir().join("v");
        record(&f, &v).unwrap();
        assert_eq!(read(&f).unwrap(), vec![v]);
        let _ = std::fs::remove_dir_all(f.parent().unwrap());
    }
}
