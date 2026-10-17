# 02 · `xtask` : l'outillage du projet en Rust

Tout l'outillage du projet est un binaire Rust du workspace, lancé par `cargo xtask <commande>`
(alias défini dans `.cargo/config.toml`). Pas de Makefile, pas de scripts shell ou Python à
maintenir par OS : la même commande marche sur macOS, Windows, Linux et en CI. Voir
[`../doc/09-outillage-xtask-ci.md`](../doc/09-outillage-xtask-ci.md).

| Commande | Ce qu'elle garantit |
|---|---|
| `cargo xtask ci [--skip a,b]` | La porte avant chaque commit : fmt, clippy `-D warnings`, tests, assets, layers, docs, parity, wasm. S'arrête au premier échec et affiche un résumé. |
| `cargo xtask layers` | Le graphe des crates respecte les couches ; aucune crate sous L6 ne dépend d'une boîte à outils d'interface ; toute crate est enregistrée. |
| `cargo xtask assets` | Chaque fichier d'actif (image, police, son…) a sa ligne dans `ATTRIBUTION.md`. |
| `cargo xtask docs` | Chaque doc de progression a sa ligne de statut et son historique ; aucun lien relatif cassé. |
| `cargo xtask parity [--check]` | Régénère `docs/parity-checklist.md` depuis le catalogue et le registre ; `--check` échoue s'il n'est pas à jour. |
| `cargo xtask wasm` | Les crates L0–L4 (et l'interface) compilent pour `wasm32-unknown-unknown`. |
| `cargo xtask stats` | Lignes, tests et commandes par crate : les chiffres des docs de progression. |

`--skip` existe pour un poste sans cible wasm, **jamais** pour la CI : la CI passe tout.

<!-- file: xtask/Cargo.toml -->
````toml
[package]
name = "xtask"
version.workspace = true
edition.workspace = true
license.workspace = true
publish = false

[dependencies]
serde_json = { workspace = true }

[lints]
workspace = true
````

<!-- file: xtask/src/main.rs -->
````rust
//! Workspace tooling: `cargo xtask <command>`.
//!
//! Pure Rust (std + serde_json). External tools (`cargo`, `git`) run through
//! `std::process::Command`. Tooling may fail loudly, but through `Result`, never a panic.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod assets;
mod docs;
mod layers;
mod parity;
mod stats;

use std::path::PathBuf;
use std::process::{Command, ExitCode};

const USAGE: &str = "\
usage: cargo xtask <command>

commands:
  ci [--skip a,b]   fmt, clippy, test, assets, layers, docs, parity, wasm (stops at the first failure)
  layers            enforce the crate layering (xtask/src/layers.rs)
  assets            every asset file is attributed in ATTRIBUTION.md
  docs              progress docs have a status line and a revision history; relative links resolve
  parity [--check]  regenerate docs/parity-checklist.md (--check: fail if it is stale)
  wasm              cargo check --target wasm32-unknown-unknown for the wasm-safe crates
  stats             lines, tests and commands per crate
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    let result = match args.first().map(String::as_str) {
        Some("ci") => cmd_ci(&rest),
        Some("layers") => layers::run(),
        Some("assets") => assets::run(&root()),
        Some("docs") => docs::run(&root()),
        Some("parity") => parity::run(&root(), rest.contains(&"--check")),
        Some("wasm") => cmd_wasm(),
        Some("stats") => stats::run(&root()),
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

pub fn cargo() -> Command {
    let mut c = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    c.current_dir(root());
    c
}

pub fn run(mut cmd: Command, what: &str) -> Result<(), String> {
    eprintln!("$ {what}");
    let status = cmd.status().map_err(|e| format!("{what}: failed to spawn: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{what}: exited with {status}")) }
}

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
    let set = layers::wasm_set(&layers::from_metadata(&metadata()?)?);
    let mut failed = Vec::new();
    for pkg in &set {
        let mut c = cargo();
        c.args(["check", "--target", "wasm32-unknown-unknown", "-p", pkg]);
        if run(c, &format!("cargo check --target wasm32-unknown-unknown -p {pkg}")).is_err() {
            failed.push(pkg.clone());
        }
    }
    if failed.is_empty() {
        println!("wasm: {} crate(s) build for wasm32-unknown-unknown", set.len());
        Ok(())
    } else {
        Err(format!(
            "{} crate(s) failed the wasm check: {} (is the target installed? `rustup target add wasm32-unknown-unknown`)",
            failed.len(),
            failed.join(", ")
        ))
    }
}

fn cmd_ci(rest: &[&str]) -> Result<(), String> {
    let skip: Vec<String> = rest
        .iter()
        .position(|a| *a == "--skip")
        .and_then(|i| rest.get(i + 1))
        .map(|s| s.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    type Step = (&'static str, fn() -> Result<(), String>);
    let steps: [Step; 8] = [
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
        ("docs", || docs::run(&root())),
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
````

<!-- file: xtask/src/layers.rs -->
````rust
//! Dependency layering rules (docs/architecture.md § Layers).
//!
//! The rule engine works on a small model so it can be unit-tested; `from_metadata` builds that
//! model from `cargo metadata`. A crate may depend only on crates of strictly lower layers
//! (plus explicit intra-layer chains); nothing below L6 may use a UI toolkit; every workspace
//! crate must be registered in `TABLE`.

use serde_json::Value;

/// Package-name prefix of the workspace's crates.
pub const PREFIX: &str = "{{app}}-";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// A regular layered crate.
    Layer(u8),
    /// Binaries and tooling: exempt from the rules (they assemble the layers).
    Exempt,
}

/// The layering table: package names without `PREFIX`. Register every new crate here.
pub const TABLE: &[(&str, Class)] = &[
    // L0: foundations (units, geometry, small pure helpers)
    ("geom", Class::Layer(0)),
    // L1: the document model and its edit primitives
    ("model", Class::Layer(1)),
    // L2: algorithms and file formats (layout, import/export)
    ("formats", Class::Layer(2)),
    // L3: rendering and export back ends (raster, PDF…) — add yours here
    // L4: the engine: session, undo, command registry, catalog, I/O dispatch
    ("engine", Class::Layer(4)),
    // L5: integrations: control channel, MCP server
    ("agent", Class::Layer(5)),
    // L6: the user interface (swappable)
    ("ui", Class::Layer(6)),
    // apps and tooling
    ("{{app}}", Class::Exempt),
    ("cli", Class::Exempt),
    ("web", Class::Exempt),
    ("xtask", Class::Exempt),
];

/// Allowed orderings *inside* one layer: in each chain, a later crate may use an earlier one.
pub const INTRA_LAYER_ORDER: &[&[&str]] = &[];

/// External crates that are a UI toolkit or windowing dependency (`*` = prefix).
pub const UI_CRATES: &[&str] =
    &["egui", "eframe", "egui_kittest", "egui_extras", "winit", "rfd", "wgpu", "bevy*", "iced*", "slint*"];

/// First layer allowed to use UI crates.
pub const UI_MIN_LAYER: u8 = 6;

/// Last layer that must build for wasm32 (the UI crate is added too).
pub const WASM_MAX_LAYER: u8 = 4;

pub fn short_name(pkg: &str) -> &str {
    pkg.strip_prefix(PREFIX).unwrap_or(pkg)
}

pub fn classify(pkg: &str) -> Option<Class> {
    let s = short_name(pkg);
    TABLE.iter().find(|(n, _)| *n == s).map(|(_, c)| *c)
}

fn intra_layer_allowed(from: &str, to: &str) -> bool {
    let (from, to) = (short_name(from), short_name(to));
    INTRA_LAYER_ORDER.iter().any(|chain| {
        match (chain.iter().position(|n| *n == from), chain.iter().position(|n| *n == to)) {
            (Some(f), Some(t)) => t < f,
            _ => false,
        }
    })
}

fn is_ui_crate(name: &str) -> bool {
    UI_CRATES.iter().any(|p| match p.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => name == *p,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepKind {
    Normal,
    Dev,
    Build,
}

#[derive(Debug, Clone)]
pub struct Dep {
    pub name: String,
    pub kind: DepKind,
    pub workspace: bool,
}

#[derive(Debug, Clone)]
pub struct Crate {
    pub name: String,
    pub deps: Vec<Dep>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    Unregistered { krate: String },
    Upward { krate: String, dep: String, from: u8, to: u8 },
    UiBelowMin { krate: String, dep: String, layer: u8 },
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Violation::Unregistered { krate } => {
                write!(f, "{krate}: unknown workspace crate; register it in xtask/src/layers.rs TABLE")
            }
            Violation::Upward { krate, dep, from, to } => {
                write!(f, "{krate} (L{from}) -> {dep} (L{to}): a crate may only depend on strictly lower layers")
            }
            Violation::UiBelowMin { krate, dep, layer } => {
                write!(
                    f,
                    "{krate} (L{layer}) depends on UI crate `{dep}`: UI toolkits are only allowed in L{UI_MIN_LAYER}+"
                )
            }
        }
    }
}

/// Check every rule; violations sorted for stable output.
pub fn check(crates: &[Crate]) -> Vec<Violation> {
    let mut out = Vec::new();
    for c in crates {
        let Some(class) = classify(&c.name) else {
            out.push(Violation::Unregistered { krate: c.name.clone() });
            continue;
        };
        let Class::Layer(layer) = class else { continue };
        for d in &c.deps {
            if d.name == c.name {
                continue; // a self dev-dependency (features in tests) is fine
            }
            if d.workspace {
                match classify(&d.name) {
                    None | Some(Class::Exempt) if d.kind == DepKind::Dev => {}
                    None => {} // reported on its own entry
                    Some(Class::Exempt) => {
                        out.push(Violation::Upward { krate: c.name.clone(), dep: d.name.clone(), from: layer, to: 7 })
                    }
                    Some(Class::Layer(to))
                        if to >= layer && !(to == layer && intra_layer_allowed(&c.name, &d.name)) =>
                    {
                        out.push(Violation::Upward { krate: c.name.clone(), dep: d.name.clone(), from: layer, to });
                    }
                    Some(Class::Layer(_)) => {}
                }
            } else if layer < UI_MIN_LAYER && is_ui_crate(&d.name) {
                out.push(Violation::UiBelowMin { krate: c.name.clone(), dep: d.name.clone(), layer });
            }
        }
    }
    out.sort_by_key(|v| v.to_string());
    out.dedup();
    out
}

/// Build the model from `cargo metadata --format-version 1 --no-deps`.
pub fn from_metadata(meta: &Value) -> Result<Vec<Crate>, String> {
    let pkgs = meta.get("packages").and_then(Value::as_array).ok_or("metadata: no packages array")?;
    let members: Vec<&str> = pkgs.iter().filter_map(|p| p.get("name").and_then(Value::as_str)).collect();
    let mut out = Vec::new();
    for p in pkgs {
        let name = p.get("name").and_then(Value::as_str).ok_or("package without a name")?.to_owned();
        let mut deps = Vec::new();
        for d in p.get("dependencies").and_then(Value::as_array).into_iter().flatten() {
            let dname = d.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
            let kind = match d.get("kind").and_then(Value::as_str) {
                Some("dev") => DepKind::Dev,
                Some("build") => DepKind::Build,
                _ => DepKind::Normal,
            };
            let workspace = members.contains(&dname.as_str()) || d.get("path").is_some_and(Value::is_string);
            deps.push(Dep { name: dname, kind, workspace });
        }
        out.push(Crate { name, deps });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Packages that must build for wasm32.
pub fn wasm_set(crates: &[Crate]) -> Vec<String> {
    crates
        .iter()
        .filter(|c| match classify(&c.name) {
            Some(Class::Layer(l)) => l <= WASM_MAX_LAYER || short_name(&c.name) == "ui",
            _ => false,
        })
        .map(|c| c.name.clone())
        .collect()
}

pub fn run() -> Result<(), String> {
    let crates = from_metadata(&crate::metadata()?)?;
    println!("{:<28} {:<8} workspace deps", "crate", "layer");
    for c in &crates {
        let layer = match classify(&c.name) {
            Some(Class::Layer(l)) => format!("L{l}"),
            Some(Class::Exempt) => "exempt".into(),
            None => "UNREGISTERED".into(),
        };
        let ws: Vec<&str> = c.deps.iter().filter(|d| d.workspace).map(|d| short_name(&d.name)).collect();
        println!("{:<28} {:<8} {}", c.name, layer, ws.join(", "));
    }
    let violations = check(&crates);
    if violations.is_empty() {
        println!("\nlayers: OK, {} crates, no violation", crates.len());
        Ok(())
    } else {
        for v in &violations {
            println!("  - {v}");
        }
        Err(format!("{} layering violation(s)", violations.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DepKind::*;

    fn c(name: &str, deps: &[(&str, DepKind, bool)]) -> Crate {
        Crate {
            name: name.into(),
            deps: deps.iter().map(|(n, k, w)| Dep { name: (*n).into(), kind: *k, workspace: *w }).collect(),
        }
    }

    #[test]
    fn clean_downward_graph_passes() {
        let g = [
            c("{{app}}-geom", &[]),
            c("{{app}}-model", &[("{{app}}-geom", Normal, true), ("serde", Normal, false)]),
            c("{{app}}-engine", &[("{{app}}-model", Normal, true)]),
            c("{{app}}-ui", &[("{{app}}-engine", Normal, true), ("egui", Normal, false)]),
            c("{{app}}-cli", &[("{{app}}-ui", Normal, true)]),
        ];
        assert!(check(&g).is_empty(), "{:?}", check(&g));
    }

    #[test]
    fn upward_and_sideways_dependencies_are_flagged() {
        let v = check(&[c("{{app}}-model", &[("{{app}}-engine", Normal, true)])]);
        assert!(matches!(v[..], [Violation::Upward { from: 1, to: 4, .. }]));
        let v = check(&[c("{{app}}-model", &[("{{app}}-model2", Normal, true)])]);
        assert!(v.is_empty(), "an unregistered dependency is reported on its own entry");
    }

    #[test]
    fn upward_dev_dependency_is_flagged_too() {
        let v = check(&[c("{{app}}-geom", &[("{{app}}-model", Dev, true)])]);
        assert!(matches!(v[..], [Violation::Upward { .. }]));
    }

    #[test]
    fn ui_toolkits_below_l6_are_flagged() {
        for dep in ["egui", "eframe", "winit", "rfd", "bevy_ecs", "iced_core"] {
            let v = check(&[c("{{app}}-engine", &[(dep, Normal, false)])]);
            assert!(matches!(v[..], [Violation::UiBelowMin { layer: 4, .. }]), "{dep}");
        }
        assert!(check(&[c("{{app}}-engine", &[("eguilike_not", Normal, false)])]).is_empty());
    }

    #[test]
    fn unregistered_crate_is_an_error() {
        let v = check(&[c("{{app}}-mystery", &[])]);
        assert!(matches!(&v[..], [Violation::Unregistered { .. }]));
        assert!(v[0].to_string().contains("register"));
    }

    #[test]
    fn apps_and_xtask_are_exempt() {
        for app in ["{{app}}", "{{app}}-cli", "{{app}}-web", "xtask"] {
            assert!(check(&[c(app, &[("egui", Normal, false), ("{{app}}-ui", Normal, true)])]).is_empty());
        }
    }

    #[test]
    fn metadata_parsing() {
        let meta: Value = serde_json::from_str(
            r#"{"packages":[
                {"name":"{{app}}-model","dependencies":[
                    {"name":"{{app}}-geom","kind":null,"path":"/x/crates/geom"},
                    {"name":"serde","kind":null},
                    {"name":"proptest","kind":"dev"}]},
                {"name":"{{app}}-geom","dependencies":[]}
            ]}"#,
        )
        .unwrap();
        let g = from_metadata(&meta).unwrap();
        assert_eq!(g.len(), 2);
        let model = g.iter().find(|c| c.name == "{{app}}-model").unwrap();
        assert!(model.deps[0].workspace && !model.deps[1].workspace);
        assert_eq!(model.deps[2].kind, Dev);
        assert!(check(&g).is_empty());
    }
}
````

<!-- file: xtask/src/assets.rs -->
````rust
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
````

<!-- file: xtask/src/docs.rs -->
````rust
//! `cargo xtask docs`: the progress-docs standard, checked.
//!
//! - every progress doc (ROADMAP.md and docs/*.md, except generated ones) starts with a status
//!   line `> **Last reviewed:** … · **Last updated:** … · **Change:** …` and ends with a
//!   `## Revision history` table;
//! - every relative Markdown link in README.md, AGENTS.md, ROADMAP.md, ATTRIBUTION.md and docs/
//!   points to a file that exists.

use std::path::{Path, PathBuf};

/// Generated files: no status line required (their generator owns them).
const GENERATED: &[&str] = &["docs/parity-checklist.md"];

pub fn status_problems(rel: &str, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    if GENERATED.contains(&rel) {
        return out;
    }
    let head: Vec<&str> = text.lines().take(12).collect();
    let status = head.iter().find(|l| l.starts_with("> **Last reviewed:**"));
    match status {
        None => out.push(format!("{rel}: no `> **Last reviewed:** …` status line in the first 12 lines")),
        Some(l) => {
            for part in ["**Last updated:**", "**Change:**"] {
                if !l.contains(part) {
                    out.push(format!("{rel}: the status line lacks {part}"));
                }
            }
        }
    }
    if !text.lines().any(|l| l.trim() == "## Revision history") {
        out.push(format!("{rel}: no `## Revision history` section"));
    }
    out
}

/// Relative link targets of `](target)` in a Markdown text (no URLs, no pure anchors).
pub fn relative_links(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_code = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let mut rest = line;
        while let Some(i) = rest.find("](") {
            let after = rest.get(i + 2..).unwrap_or("");
            let Some(end) = after.find(')') else { break };
            let target = after.get(..end).unwrap_or("").split_whitespace().next().unwrap_or("");
            let target = target.split('#').next().unwrap_or("");
            let external = target.contains("://") || target.starts_with("mailto:");
            if !target.is_empty() && !external {
                out.push(target.to_string());
            }
            rest = after.get(end..).unwrap_or("");
        }
    }
    out
}

fn md_files(root: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = ["README.md", "AGENTS.md", "ROADMAP.md", "ATTRIBUTION.md"]
        .iter()
        .map(|f| root.join(f))
        .filter(|p| p.exists())
        .collect();
    if let Ok(dir) = std::fs::read_dir(root.join("docs")) {
        let mut docs: Vec<PathBuf> =
            dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "md")).collect();
        docs.sort();
        files.extend(docs);
    }
    files
}

pub fn run(root: &Path) -> Result<(), String> {
    let mut problems = Vec::new();
    let files = md_files(root);
    for path in &files {
        let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(path).map_err(|e| format!("{rel}: {e}"))?;
        if rel == "ROADMAP.md" || rel.starts_with("docs/") {
            problems.extend(status_problems(&rel, &text));
        }
        let base = path.parent().unwrap_or(root);
        for link in relative_links(&text) {
            if !base.join(&link).exists() {
                problems.push(format!("{rel}: broken link `{link}`"));
            }
        }
    }
    if problems.is_empty() {
        println!("docs: {} file(s) checked, status lines, histories and links OK", files.len());
        Ok(())
    } else {
        Err(format!("{} docs problem(s):\n  {}", problems.len(), problems.join("\n  ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_line_and_history_are_required() {
        let ok = "# T\n\n> **Last reviewed:** 2026-01-01 · **Last updated:** 2026-01-02 · **Change:** minor (x)\n\n## Revision history\n";
        assert!(status_problems("docs/x.md", ok).is_empty());
        assert_eq!(status_problems("docs/x.md", "# T\n").len(), 2);
        assert!(status_problems("docs/parity-checklist.md", "# generated").is_empty());
    }

    #[test]
    fn finds_relative_links_only() {
        let t = "[a](gaps.md) [b](https://x.y) [c](#top) [d](../ROADMAP.md#numbers)\n```\n[e](nope.md)\n```\n";
        assert_eq!(relative_links(t), vec!["gaps.md".to_string(), "../ROADMAP.md".into()]);
    }
}
````

<!-- file: xtask/src/parity.rs -->
````rust
//! `cargo xtask parity`: docs/parity-checklist.md from the live command registry compared with
//! the feature catalog (through `{{app}}-cli parity --markdown`). `--check` fails when the
//! checked-in file is stale, so the numbers in the docs can never drift from the code.

use std::path::Path;

pub fn run(root: &Path, check: bool) -> Result<(), String> {
    let out = crate::cargo()
        .args(["run", "-q", "-p", "{{app}}-cli", "--", "parity", "--markdown"])
        .output()
        .map_err(|e| format!("cargo run {{app}}-cli: {e}"))?;
    if !out.status.success() {
        return Err(format!("{{app}}-cli parity failed:\n{}", String::from_utf8_lossy(&out.stderr)));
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
````

<!-- file: xtask/src/stats.rs -->
````rust
//! `cargo xtask stats`: lines of Rust, `#[test]` functions and registered commands per crate.
//! These are the "measured" numbers of ROADMAP.md (never estimate what you can count).

use std::path::Path;

#[derive(Default)]
struct Count {
    lines: usize,
    tests: usize,
    commands: usize,
}

fn walk(dir: &Path, c: &mut Count, depth: usize) {
    if depth > 32 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            walk(&p, c, depth + 1);
        } else if p.extension().is_some_and(|x| x == "rs")
            && let Ok(text) = std::fs::read_to_string(&p)
        {
            c.lines += text.lines().count();
            c.tests += text.matches("#[test]").count();
            c.commands += text.matches("CommandSpec::new(").count();
        }
    }
}

pub fn run(root: &Path) -> Result<(), String> {
    let mut rows = Vec::new();
    for group in ["crates", "apps"] {
        let Ok(entries) = std::fs::read_dir(root.join(group)) else { continue };
        let mut dirs: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for d in dirs {
            let mut c = Count::default();
            walk(&d, &mut c, 0);
            rows.push((format!("{group}/{}", d.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()), c));
        }
    }
    let mut x = Count::default();
    walk(&root.join("xtask"), &mut x, 0);
    rows.push(("xtask".into(), x));
    println!("{:<28} {:>8} {:>7} {:>9}", "crate", "lines", "tests", "commands");
    let (mut l, mut t, mut k) = (0, 0, 0);
    for (name, c) in &rows {
        println!("{:<28} {:>8} {:>7} {:>9}", name, c.lines, c.tests, c.commands);
        l += c.lines;
        t += c.tests;
        k += c.commands;
    }
    println!("{:<28} {:>8} {:>7} {:>9}", "total", l, t, k);
    Ok(())
}
````
