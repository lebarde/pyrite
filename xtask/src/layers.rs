//! Dependency layering rules (docs/architecture.md § Layers).
//!
//! The rule engine works on a small model so it can be unit-tested; `from_metadata` builds that
//! model from `cargo metadata`. A crate may depend only on crates of strictly lower layers
//! (plus explicit intra-layer chains); nothing below L6 may use a UI toolkit; every workspace
//! crate must be registered in `TABLE` and take the workspace's lints (`[lints] workspace =
//! true`: the "never crash" denials).

use serde_json::Value;

/// Package-name prefix of the workspace's crates.
pub const PREFIX: &str = "pyrite-";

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
    ("i18n", Class::Layer(0)),
    ("icon", Class::Layer(0)),
    // The build's identifier: the apps only (see its crate's documentation).
    ("build", Class::Layer(0)),
    // L1: the document model and its edit primitives
    ("model", Class::Layer(1)),
    // L2: algorithms and file formats (layout, import/export)
    ("formats", Class::Layer(2)),
    ("style", Class::Layer(2)),
    // L3: rendering and export back ends (styled runs; later HTML, PDF)
    ("render", Class::Layer(3)),
    // L4: the engine: session, undo, command registry, catalog, I/O dispatch
    ("engine", Class::Layer(4)),
    // L5: integrations: control channel, MCP server
    ("agent", Class::Layer(5)),
    // a trial (branch essai/rig): the assistant, the only crate that knows Rig
    ("assistant", Class::Layer(5)),
    // L6: the user interface (swappable)
    ("ui", Class::Layer(6)),
    // apps and tooling
    ("pyrite", Class::Exempt),
    ("cli", Class::Exempt),
    ("web", Class::Exempt),
    ("android", Class::Exempt),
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
    Unregistered {
        krate: String,
    },
    Upward {
        krate: String,
        dep: String,
        from: u8,
        to: u8,
    },
    UiBelowMin {
        krate: String,
        dep: String,
        layer: u8,
    },
    /// Its manifest doesn't take the workspace's lints.
    NoLints {
        krate: String,
    },
    /// A file allows `unsafe_code` more often than [`UNSAFE_ALLOWED`] says (never, for most).
    Unsafe {
        file: String,
        found: usize,
        allowed: usize,
    },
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
            Violation::NoLints { krate } => {
                write!(f, "{krate}: its Cargo.toml lacks `[lints] workspace = true` (the never-crash lints)")
            }
            Violation::Unsafe { file, found, allowed } => write!(
                f,
                "{file}: allows `unsafe_code` {found} time(s), {allowed} allowed (AGENTS.md: no `unsafe`; UNSAFE_ALLOWED)"
            ),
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

/// Whether a crate's manifest takes the workspace's lints (the "never crash" denials live
/// there, once: `[workspace.lints.clippy]` in the root `Cargo.toml`).
pub fn inherits_lints(manifest: &str) -> bool {
    let mut in_lints = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_lints = line == "[lints]";
        } else if in_lints && line.replace(' ', "") == "workspace=true" {
            return true;
        }
    }
    false
}

/// The workspace crates whose manifest doesn't take the workspace's lints.
fn without_lints(meta: &Value) -> Vec<Violation> {
    let packages = meta.get("packages").and_then(Value::as_array).cloned().unwrap_or_default();
    packages
        .iter()
        .filter_map(|p| {
            let name = p.get("name")?.as_str()?;
            let manifest = std::fs::read_to_string(p.get("manifest_path")?.as_str()?).ok()?;
            (!inherits_lints(&manifest)).then(|| Violation::NoLints { krate: name.to_string() })
        })
        .collect()
}

/// Where `unsafe` is allowed, and how many times: the file (from the workspace's root) and its
/// number of `#[allow(unsafe_code)]`. The workspace denies `unsafe_code`, and only these may
/// lift it: Android's entry point, an exported `android_main` that `#[unsafe(no_mangle)]` makes
/// (the owner's decision, 2026-11-12).
pub const UNSAFE_ALLOWED: &[(&str, usize)] =
    &[("apps/pyrite-android/src/lib.rs", 1), ("apps/pyrite-android/src/java.rs", 2)];

/// How many attributes of `source` allow `unsafe_code` (`allow` or `expect`, on an item or a
/// whole module, through `cfg_attr` too).
pub fn unsafe_allowances(source: &str) -> usize {
    source
        .lines()
        .map(str::trim_start)
        .filter(|l| l.starts_with("#[") || l.starts_with("#!["))
        .filter(|l| (l.contains("allow(") || l.contains("expect(")) && l.contains("unsafe_code"))
        .count()
}

/// The files that allow `unsafe_code` more than [`UNSAFE_ALLOWED`] says: `found` is each file
/// with its count of allowances.
pub fn unsafe_violations(found: &[(String, usize)]) -> Vec<Violation> {
    found
        .iter()
        .filter_map(|(file, n)| {
            let allowed = UNSAFE_ALLOWED.iter().find(|(f, _)| f == file).map_or(0, |(_, a)| *a);
            (*n > allowed).then(|| Violation::Unsafe { file: file.clone(), found: *n, allowed })
        })
        .collect()
}

/// Each Rust file of the workspace's crates that allows `unsafe_code`, with its count.
fn unsafe_in_tree() -> Vec<(String, usize)> {
    let root = crate::root();
    let mut found = Vec::new();
    let mut folders: Vec<std::path::PathBuf> = ["crates", "apps", "xtask"].iter().map(|d| root.join(d)).collect();
    while let Some(dir) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n != "target") {
                    folders.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "rs")
                && let Ok(source) = std::fs::read_to_string(&path)
            {
                let n = unsafe_allowances(&source);
                if n > 0 {
                    let file = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                    found.push((file, n));
                }
            }
        }
    }
    found.sort();
    found
}

pub fn run() -> Result<(), String> {
    let meta = crate::metadata()?;
    let crates = from_metadata(&meta)?;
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
    let mut violations = check(&crates);
    violations.extend(without_lints(&meta));
    violations.extend(unsafe_violations(&unsafe_in_tree()));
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

    /// `unsafe` stays where the owner allowed it: Android's entry point, once.
    #[test]
    fn unsafe_is_allowed_only_where_listed() {
        let entry =
            "#[cfg(target_os = \"android\")]\n#[allow(unsafe_code)]\n#[unsafe(no_mangle)]\nfn android_main() {}\n";
        assert_eq!(unsafe_allowances(entry), 1);
        assert_eq!(unsafe_allowances("#![allow(unsafe_code)]\n  #[cfg_attr(x, expect(unsafe_code))]\n"), 2);
        assert_eq!(unsafe_allowances("// allow(unsafe_code) in a comment\nlet s = \"#[allow(unsafe_code)]\";\n"), 0);
        assert!(unsafe_violations(&[("apps/pyrite-android/src/lib.rs".into(), 1)]).is_empty());
        assert!(unsafe_violations(&[("apps/pyrite-android/src/java.rs".into(), 1)]).is_empty());
        let twice = unsafe_violations(&[("apps/pyrite-android/src/lib.rs".into(), 2)]);
        assert!(matches!(twice.as_slice(), [Violation::Unsafe { found: 2, allowed: 1, .. }]), "{twice:?}");
        let elsewhere = unsafe_violations(&[("crates/engine/src/io.rs".into(), 1)]);
        assert!(matches!(elsewhere.as_slice(), [Violation::Unsafe { allowed: 0, .. }]), "{elsewhere:?}");
    }

    #[test]
    fn lints_come_from_the_workspace() {
        assert!(inherits_lints("[package]\nname = \"x\"\n\n[lints]\nworkspace = true\n"));
        assert!(!inherits_lints("[package]\nname = \"x\"\n"));
        assert!(!inherits_lints("[lints]\n[dependencies]\nworkspace = true\n"));
    }

    #[test]
    fn clean_downward_graph_passes() {
        let g = [
            c("pyrite-geom", &[]),
            c("pyrite-model", &[("pyrite-geom", Normal, true), ("serde", Normal, false)]),
            c("pyrite-engine", &[("pyrite-model", Normal, true)]),
            c("pyrite-ui", &[("pyrite-engine", Normal, true), ("egui", Normal, false)]),
            c("pyrite-cli", &[("pyrite-ui", Normal, true)]),
        ];
        assert!(check(&g).is_empty(), "{:?}", check(&g));
    }

    #[test]
    fn upward_and_sideways_dependencies_are_flagged() {
        let v = check(&[c("pyrite-model", &[("pyrite-engine", Normal, true)])]);
        assert!(matches!(v[..], [Violation::Upward { from: 1, to: 4, .. }]));
        let v = check(&[c("pyrite-model", &[("pyrite-model2", Normal, true)])]);
        assert!(v.is_empty(), "an unregistered dependency is reported on its own entry");
    }

    #[test]
    fn upward_dev_dependency_is_flagged_too() {
        let v = check(&[c("pyrite-geom", &[("pyrite-model", Dev, true)])]);
        assert!(matches!(v[..], [Violation::Upward { .. }]));
    }

    #[test]
    fn ui_toolkits_below_l6_are_flagged() {
        for dep in ["egui", "eframe", "winit", "rfd", "bevy_ecs", "iced_core"] {
            let v = check(&[c("pyrite-engine", &[(dep, Normal, false)])]);
            assert!(matches!(v[..], [Violation::UiBelowMin { layer: 4, .. }]), "{dep}");
        }
        assert!(check(&[c("pyrite-engine", &[("eguilike_not", Normal, false)])]).is_empty());
    }

    #[test]
    fn unregistered_crate_is_an_error() {
        let v = check(&[c("pyrite-mystery", &[])]);
        assert!(matches!(&v[..], [Violation::Unregistered { .. }]));
        assert!(v[0].to_string().contains("register"));
    }

    #[test]
    fn apps_and_xtask_are_exempt() {
        for app in ["pyrite", "pyrite-cli", "pyrite-web", "xtask"] {
            assert!(check(&[c(app, &[("egui", Normal, false), ("pyrite-ui", Normal, true)])]).is_empty());
        }
    }

    #[test]
    fn metadata_parsing() {
        let meta: Value = serde_json::from_str(
            r#"{"packages":[
                {"name":"pyrite-model","dependencies":[
                    {"name":"pyrite-geom","kind":null,"path":"/x/crates/geom"},
                    {"name":"serde","kind":null},
                    {"name":"proptest","kind":"dev"}]},
                {"name":"pyrite-geom","dependencies":[]}
            ]}"#,
        )
        .unwrap();
        let g = from_metadata(&meta).unwrap();
        assert_eq!(g.len(), 2);
        let model = g.iter().find(|c| c.name == "pyrite-model").unwrap();
        assert!(model.deps[0].workspace && !model.deps[1].workspace);
        assert_eq!(model.deps[2].kind, Dev);
        assert!(check(&g).is_empty());
    }
}
