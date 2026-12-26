//! Workspace tooling: `cargo xtask <command>`.
//!
//! Pure Rust (std + serde_json; `pyrite-icon` draws the packages' icons). External tools (`cargo`, `git`) run through
//! `std::process::Command`. Tooling may fail loudly, but through `Result`, never a panic.

mod android;
mod assets;
mod bench;
mod comments;
mod docs;
mod i18n;
mod ios;
mod layers;
mod package;
mod parity;
mod release_notes;
mod stats;
mod visits;

use std::path::PathBuf;
use std::process::{Command, ExitCode};

const USAGE: &str = "\
usage: cargo xtask <command>

commands:
  ci [--skip a,b]   fmt, clippy, test, assets, layers, docs, i18n, parity, wasm (stops at the first failure)
  layers            enforce the crate layering (xtask/src/layers.rs)
  assets            every asset file is attributed in ATTRIBUTION.md
  docs              progress docs have a status line; relative links resolve,
                    and `cargo doc`, the code's own book, builds without a broken link
  i18n              every text the code translates (tr, trc, trn) is in each catalog
  parity [--check]  regenerate docs/parity-checklist.md (--check: fail if it is stale)
  wasm              cargo check --target wasm32-unknown-unknown for the wasm-safe crates
  stats [--comments] [--functions]
                    lines, tests and commands per crate; how much of the code is commented
                    (per crate, then the least commented files); the longest functions
  package [--target T] [--formats a,b] [--out DIR] [--no-build]
                    the packages for a target: tar, deb, rpm, appimage (Linux), zip and an
                    installer (Windows), dmg (macOS), the sources; `package --help`
  android [--abi a,b] [--debug] [--install] [--check]
                    the Android APK (no Gradle): inside `nix develop path:nix/android`;
                    `android --help`
  ios [--sim|--device] [--release] [--out DIR]
                    the iPhone and iPad app (a Mac only): the .app bundle for the simulator
                    (ad-hoc signed) or a device, and for a device the unsigned .ipa; `ios --help`
  release-notes --version X.Y.Z --repo OWNER/NAME [--previous vA.B.C] [--commits FILE]
                    a release's text on GitHub: packaging/release-notes.md, « What's Changed »
                    (the commits and their authors) and the comparison link; `release-notes --help`
  bench [FILTER]    the performance benchmarks in release (colossal vaults, notes, canvases,
                    window frames): one table, medians over budget marked; not a CI gate
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    let result = match args.first().map(String::as_str) {
        Some("ci") => cmd_ci(&rest),
        Some("layers") => layers::run(),
        Some("assets") => assets::run(&root()),
        Some("docs") => docs::run(&root()),
        Some("i18n") => i18n::run(&root()),
        Some("parity") => parity::run(&root(), rest.contains(&"--check")),
        Some("wasm") => cmd_wasm(),
        Some("stats") => stats::run(&root(), &rest),
        Some("bench") => bench::run(&rest),
        Some("package") => package::run_package(&rest),
        Some("android") => android::run(&rest),
        Some("ios") => ios::run(&rest),
        Some("release-notes") => release_notes::run(&root(), &rest),
        Some("-h" | "--help" | "help") | None => {
            print!("{USAGE}");
            Ok(())
        }
        Some(other) => Err(format!("unknown command `{other}`\n\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Workspace root: the parent of the xtask crate.
pub fn root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().map(PathBuf::from).unwrap_or(manifest)
}

/// Cargo, from the workspace's root: the one that runs this, so that both are of one toolchain.
pub fn cargo() -> Command {
    let mut c = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    c.current_dir(root());
    c
}

/// Run a command to its end, saying it first (`what`), as a person would type it.
pub fn run(mut cmd: Command, what: &str) -> Result<(), String> {
    eprintln!("$ {what}");
    let status = cmd.status().map_err(|e| format!("{what}: failed to spawn: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{what}: exited with {status}")) }
}

/// What Cargo knows of the workspace's packages.
pub fn metadata() -> Result<serde_json::Value, String> {
    let out = cargo()
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(format!("cargo metadata failed:\n{}", String::from_utf8_lossy(&out.stderr)));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo metadata: bad JSON: {e}"))
}

fn cmd_wasm() -> Result<(), String> {
    let mut set = layers::wasm_set(&layers::from_metadata(&metadata()?)?);
    // The web app itself (built by `trunk`, see `apps/pyrite-web`).
    set.push("pyrite-web".to_string());
    // All at once: one by one, what they stand on is built again for each set of its features.
    let mut c = cargo();
    c.args(["check", "--keep-going", "--target", "wasm32-unknown-unknown"]);
    c.args(set.iter().flat_map(|pkg| ["-p", pkg]));
    run(c, &format!("cargo check --target wasm32-unknown-unknown ({} crates)", set.len()))
        .map_err(|e| format!("{e} (is the target installed? `rustup target add wasm32-unknown-unknown`)"))?;
    println!("wasm: {} crate(s) build for wasm32-unknown-unknown", set.len());
    Ok(())
}

/// Where Cargo puts what it builds.
pub fn target_dir() -> Result<PathBuf, String> {
    let meta = metadata()?;
    let dir = meta.get("target_directory").and_then(|d| d.as_str());
    dir.map(PathBuf::from).ok_or_else(|| "cargo metadata: no target directory".into())
}

/// rustdoc adds to its search index each time and takes nothing from it: at 48 MB, the step took 31 s rather than 5.
/// Past 20 MB (8 when new), the generated pages are deleted, and made again.
fn forget_a_grown_index() -> Result<(), String> {
    const TOO_BIG: u64 = 20 << 20;
    let doc = target_dir()?.join("doc");
    if size_of_folder(&doc.join("search.index")) > TOO_BIG {
        std::fs::remove_dir_all(&doc).map_err(|e| format!("{}: {e}", doc.display()))?;
    }
    Ok(())
}

/// The bytes of a folder's files, those of its folders too; 0 for one that isn't there.
fn size_of_folder(dir: &std::path::Path) -> u64 {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .filter_map(|e| Some((e.metadata().ok()?, e.path())))
        .map(|(m, path)| if m.is_dir() { size_of_folder(&path) } else { m.len() })
        .sum()
}

fn cmd_ci(rest: &[&str]) -> Result<(), String> {
    let skip: Vec<String> = rest
        .iter()
        .position(|a| *a == "--skip")
        .and_then(|i| rest.get(i + 1))
        .map(|s| s.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    type Step = (&'static str, fn() -> Result<(), String>);
    let steps: [Step; 9] = [
        ("fmt", || {
            let mut c = cargo();
            c.args(["fmt", "--all", "--", "--check"]);
            run(c, "cargo fmt --all -- --check")
        }),
        ("clippy", || {
            let mut c = cargo();
            c.args(["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]);
            run(c, "cargo clippy --workspace --all-targets -- -D warnings")
        }),
        ("test", || {
            let mut c = cargo();
            c.args(["test", "--workspace"]);
            run(c, "cargo test --workspace")
        }),
        ("assets", || assets::run(&root())),
        ("layers", layers::run),
        ("docs", || {
            docs::run(&root())?;
            forget_a_grown_index()?;
            let mut c = cargo();
            c.args(["doc", "--workspace", "--no-deps", "--document-private-items"]);
            c.env("RUSTDOCFLAGS", "-D warnings");
            run(c, "cargo doc --workspace --no-deps --document-private-items")
        }),
        ("i18n", || i18n::run(&root())),
        ("parity", || parity::run(&root(), true)),
        ("wasm", cmd_wasm),
    ];
    if let Some(unknown) = skip.iter().find(|s| !steps.iter().any(|(n, _)| n == s)) {
        return Err(format!("--skip: unknown step `{unknown}`"));
    }
    let mut report = Vec::new();
    for (name, f) in &steps {
        if skip.iter().any(|s| s == name) {
            report.push(format!("  SKIP  {name} (local only: CI never skips)"));
            continue;
        }
        eprintln!("\n=== ci: {name} ===");
        if let Err(e) = f() {
            report.push(format!("  FAIL  {name}: {e}"));
            println!("\nCI summary:\n{}", report.join("\n"));
            return Err(format!("ci failed at `{name}`"));
        }
        report.push(format!("  ok    {name}"));
    }
    println!("\nCI summary:\n{}", report.join("\n"));
    Ok(())
}
