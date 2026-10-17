//! `cargo xtask assets`: every non-code asset must be attributed in `ATTRIBUTION.md`
//! (`` `path` `` somewhere in the file, normally in a table row with author, source, licence).

use std::path::Path;
use std::process::Command;

const ASSET_EXT: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "ico", "icns", "svg", "pdf", "ai", "eps", "psd", "icc",
    "ttf", "otf", "woff", "woff2", "mp3", "wav", "ogg", "flac", "mp4", "webm", "mov", "docx", "xlsx", "pptx", "odt",
];
const ASSET_DIRS: &[&str] = &["assets/", "docs/images/", "examples/"];

pub fn is_asset(path: &str) -> bool {
    let ext = Path::new(path).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    ASSET_DIRS.iter().any(|d| path.starts_with(d)) || ASSET_EXT.contains(&ext.as_str())
}

pub fn missing(files: &[String], attribution: &str) -> Vec<String> {
    files.iter().filter(|f| is_asset(f) && !attribution.contains(&format!("`{f}`"))).cloned().collect()
}

/// `git ls-files -z`: NUL-separated, never quoted (non-ASCII names stay readable).
fn git_paths(stdout: &[u8]) -> Vec<String> {
    stdout.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect()
}

pub fn run(root: &Path) -> Result<(), String> {
    let out = Command::new("git")
        .current_dir(root)
        .args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"])
        .output()
        .map_err(|e| format!("git ls-files: {e}"))?;
    // A failed listing is no listing: read as empty, the check would pass with nothing checked.
    if !out.status.success() {
        return Err(format!("git ls-files failed ({}): {}", out.status, String::from_utf8_lossy(&out.stderr).trim()));
    }
    let files: Vec<String> = git_paths(&out.stdout).into_iter().filter(|f| root.join(f).exists()).collect();
    let md = std::fs::read_to_string(root.join("ATTRIBUTION.md")).map_err(|e| format!("ATTRIBUTION.md: {e}"))?;
    let miss = missing(&files, &md);
    if miss.is_empty() {
        println!(
            "assets: all {} asset file(s) attributed in ATTRIBUTION.md",
            files.iter().filter(|f| is_asset(f)).count()
        );
        Ok(())
    } else {
        Err(format!(
            "{} asset file(s) lack an ATTRIBUTION.md row (author, source, licence):\n  {}",
            miss.len(),
            miss.join("\n  ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_unattributed_assets() {
        let files = vec!["assets/icons/a.svg".to_string(), "crates/x/src/lib.rs".into(), "docs/images/b.png".into()];
        let md = "| `assets/icons/a.svg` | me | original | CC0 |";
        assert_eq!(missing(&files, md), vec!["docs/images/b.png".to_string()]);
        assert!(!is_asset("crates/x/src/lib.rs"));
        assert!(is_asset("assets/fonts/OFL.txt"));
    }

    #[test]
    fn reads_nul_separated_paths() {
        assert_eq!(git_paths(b"assets/\xc3\xa9.png\0x.svg\0"), vec!["assets/é.png".to_string(), "x.svg".into()]);
    }
}
