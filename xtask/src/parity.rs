//! `cargo xtask parity`: docs/parity-checklist.md from the live command registry compared with
//! the feature catalog (through `pyrite-cli parity --markdown`). `--check` fails when the
//! checked-in file is stale, so the numbers in the docs can never drift from the code.

use std::path::Path;

pub fn run(root: &Path, check: bool) -> Result<(), String> {
    let out = crate::cargo()
        .args(["run", "-q", "-p", "pyrite-cli", "--", "parity", "--markdown"])
        .output()
        .map_err(|e| format!("cargo run pyrite-cli: {e}"))?;
    if !out.status.success() {
        return Err(format!("pyrite-cli parity failed:\n{}", String::from_utf8_lossy(&out.stderr)));
    }
    let md = String::from_utf8_lossy(&out.stdout).to_string();
    let path = root.join("docs/parity-checklist.md");
    if check {
        let current = std::fs::read_to_string(&path).unwrap_or_default();
        if current != md {
            return Err("docs/parity-checklist.md is stale: run `cargo xtask parity` and commit it".into());
        }
        println!("parity: docs/parity-checklist.md is up to date");
        return Ok(());
    }
    std::fs::write(&path, &md).map_err(|e| format!("{}: {e}", path.display()))?;
    if let Some(line) = md.lines().find(|l| l.starts_with("**")) {
        println!("{line}");
    }
    println!("wrote {}", path.display());
    Ok(())
}
