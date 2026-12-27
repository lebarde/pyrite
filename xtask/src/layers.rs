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
    // the values of properties and queries, with their dates
    ("value", Class::Layer(0)),
    ("icon", Class::Layer(0)),
    // The build's identifier: the apps only (see its crate's documentation).
    ("build", Class::Layer(0)),
    // L1: the document model and its edit primitives
    ("model", Class::Layer(1)),
    // L2: algorithms and file formats (layout, import/export)
    ("formats", Class::Layer(2)),
    // a small TeX, and Mermaid's diagrams: subjects of their own, re-exported by `render`
    ("math", Class::Layer(2)),
    ("mermaid", Class::Layer(2)),
    // texts laid out on a map by what they say: numbers in, places and names out, no file, no window
    ("atlas", Class::Layer(2)),
    // texts turned into vectors by a small language model: a model's files in, numbers out (NATIVE_ONLY)
    ("embed", Class::Layer(2)),
    ("style", Class::Layer(2)),
    // a terminal and the program it runs (a pseudo-terminal): a subject of its own, which needs
    // none of ours; below the engine, which keeps a terminal in a tab (NATIVE_ONLY: no web)
    ("terminal", Class::Layer(2)),
    // L3: rendering and export back ends (styled runs; later HTML, PDF)
    ("render", Class::Layer(3)),
    // what an extension is and may ask for, and Pyrite's own modules, which know nothing else of
    // it: below the engine, so that a module can only reach it through the contract
    ("extend", Class::Layer(3)),
    ("modules", Class::Layer(3)),
    // L4: the engine: session, undo, command registry, catalog, I/O dispatch
    ("engine", Class::Layer(4)),
    // the assistant's conversation, whatever runs the model; on the engine's layer so that
    // neither can know the other
    ("harness", Class::Layer(4)),
    // L5: integrations: control channel, MCP server
    ("agent", Class::Layer(5)),
    // Pyrite's side of the assistant (its tools), and the harness's engine, on Rig
    ("assistant", Class::Layer(5)),
    ("harness-rig", Class::Layer(5)),
    // L6: the user interface (swappable)
    ("ui", Class::Layer(6)),
    // apps and tooling
    ("pyrite", Class::Exempt),
    ("cli", Class::Exempt),
    ("web", Class::Exempt),
    ("android", Class::Exempt),
    ("ios", Class::Exempt),
    ("xtask", Class::Exempt),
];

/// Allowed orderings *inside* one layer: in each chain, a later crate may use an earlier one. (`atlas` uses `embed` in
/// its tests alone, to judge a map drawn by a model; more would break the web's build, which has no `embed`.)
pub const INTRA_LAYER_ORDER: &[&[&str]] = &[&["extend", "modules"], &["embed", "atlas"]];

/// External crates that are a UI toolkit or windowing dependency (`*` = prefix).
pub const UI_CRATES: &[&str] =
    &["egui", "eframe", "egui_kittest", "egui_extras", "winit", "rfd", "wgpu", "bevy*", "iced*", "slint*"];

/// External crates (`*` = prefix) that one workspace crate alone may name, binaries included: it
/// hides them behind an interface of ours, so that they can be replaced.
pub const CONFINED: &[(&str, &str)] =
    &[("rig", "harness-rig"), ("rig-*", "harness-rig"), ("candle-*", "embed"), ("tokenizers", "embed")];

/// Crates that plug one of those into such an interface: the binaries choose them, and no other
/// crate may depend on one.
pub const PLUGS: &[&str] = &["harness-rig"];

/// First layer allowed to use UI crates.
pub const UI_MIN_LAYER: u8 = 6;

/// Last layer that must build for wasm32 (the UI crate is added too).
pub const WASM_MAX_LAYER: u8 = 4;

/// Crates the web never builds: a page can't start a process, nor hold a language model. Those that use one name it for
/// the other targets only (`[target.'cfg(not(target_arch = "wasm32"))'.dependencies]`), and
/// switch off what it does on the web (the command says why).
pub const NATIVE_ONLY: &[&str] = &["terminal", "embed"];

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

fn matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => name == pattern,
    }
}

fn is_ui_crate(name: &str) -> bool {
    UI_CRATES.iter().any(|p| matches(p, name))
}

/// The dependencies of `c` that [`CONFINED`] or [`PLUGS`] keep for others.
fn out_of_bounds(c: &Crate, class: Class) -> impl Iterator<Item = Violation> {
    let ours = short_name(&c.name);
    c.deps.iter().filter_map(move |d| {
        let owner = CONFINED.iter().find(|(p, owner)| !d.workspace && matches(p, &d.name) && *owner != ours);
        let plug = d.workspace && class != Class::Exempt && PLUGS.contains(&short_name(&d.name)) && d.name != c.name;
        let (krate, dep) = (c.name.clone(), d.name.clone());
        match owner {
            Some((_, owner)) => Some(Violation::Confined { krate, dep, owner }),
            None => plug.then_some(Violation::Plug { krate, dep }),
        }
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
    /// An external crate that another of ours hides ([`CONFINED`]).
    Confined {
        krate: String,
        dep: String,
        owner: &'static str,
    },
    /// A crate for the binaries to choose ([`PLUGS`]).
    Plug {
        krate: String,
        dep: String,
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
            Violation::Confined { krate, dep, owner } => {
                write!(f, "{krate} depends on `{dep}`: only {PREFIX}{owner} may name it")
            }
            Violation::Plug { krate, dep } => {
                write!(f, "{krate} depends on {dep}: only a binary may choose it (depend on its interface)")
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
        out.extend(out_of_bounds(c, class));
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
        .filter(|c| !NATIVE_ONLY.contains(&short_name(&c.name)))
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
/// (the owner's decision, 2026-11-12), and the iOS keyboard's height from UIKit's notifications
/// (one objc2 observer, docs/ios.md), the iOS keyboard's Return (the view's `insertText:`) and the
/// share sheet (UIKit's `UIActivityViewController`, through objc2's messages), and glibc's
/// `malloc_trim`, which gives back the memory a model leaves (the owner's decision, 2026-12-26).
pub const UNSAFE_ALLOWED: &[(&str, usize)] = &[
    ("apps/pyrite-android/src/lib.rs", 1),
    ("apps/pyrite-android/src/java.rs", 2),
    ("apps/pyrite-ios/src/keyboard.rs", 1),
    ("apps/pyrite-ios/src/share.rs", 1),
    ("crates/embed/src/memory.rs", 1),
    ("crates/terminal/src/last_words.rs", 1),
];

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

    /// Rig can be replaced because one crate alone names it, and the binaries alone name that one.
    #[test]
    fn rig_stays_behind_its_interface() {
        let engine = c("pyrite-harness-rig", &[("pyrite-harness", Normal, true), ("rig-agent", Normal, false)]);
        let app = c("pyrite", &[("pyrite-harness-rig", Normal, true), ("pyrite-ui", Normal, true)]);
        assert!(check(&[engine, app]).is_empty());
        for krate in ["pyrite-harness", "pyrite-assistant", "pyrite-ui", "pyrite"] {
            for (dep, kind) in [("rig", Normal), ("rig-core", Normal), ("rig-agent", Dev)] {
                let v = check(&[c(krate, &[(dep, kind, false)])]);
                assert!(matches!(v[..], [Violation::Confined { .. }]), "{krate} {dep}: {v:?}");
            }
        }
        for krate in ["pyrite-harness", "pyrite-assistant", "pyrite-ui"] {
            for kind in [Normal, Dev] {
                let v = check(&[c(krate, &[("pyrite-harness-rig", kind, true)])]);
                assert!(v.iter().any(|v| matches!(v, Violation::Plug { .. })), "{krate}: {v:?}");
            }
        }
        assert!(check(&[c("pyrite-ui", &[("rigid", Normal, false)])]).is_empty(), "another crate");
    }

    /// The engine doesn't know there is an assistant, nor the harness that it is in Pyrite.
    #[test]
    fn the_engine_and_the_harness_ignore_each_other() {
        for (a, b) in [("pyrite-engine", "pyrite-harness"), ("pyrite-harness", "pyrite-engine")] {
            assert!(matches!(check(&[c(a, &[(b, Normal, true)])])[..], [Violation::Upward { .. }]));
        }
    }

    /// The web builds every crate up to the engine's layer, and the window, but not the terminal.
    #[test]
    fn the_wasm_check_leaves_the_native_crates_out() {
        let g = [c("pyrite-model", &[]), c("pyrite-terminal", &[]), c("pyrite-engine", &[]), c("pyrite-ui", &[])];
        assert_eq!(wasm_set(&g), ["pyrite-model", "pyrite-engine", "pyrite-ui"]);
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
