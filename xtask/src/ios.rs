//! `cargo xtask ios`: Pyrite's app for iPhone and iPad (`apps/pyrite-ios`), as a `.app` bundle,
//! without an Xcode project: the program built for the iOS simulator (`--sim`, the default) or
//! for an iPhone or iPad (`--device`), the description (`packaging/ios/Info.plist`, its version
//! filled in), the icons drawn by `pyrite-icon`, and, for the simulator, an ad-hoc signature
//! (`codesign --sign -`: Apple Silicon's simulators run only signed code).
//!
//! Apple's tools exist on a Mac alone: `cargo xtask ios` says so and stops elsewhere. The CI
//! builds, runs and screenshots the app in a simulator (`.github/workflows/ios.yml`).

use std::path::{Path, PathBuf};
use std::process::Command;

/// The icon files the bundle names (`packaging/ios/Info.plist`), at their pixel sizes.
const ICONS: &[(&str, u32)] = &[
    ("AppIcon60x60@2x.png", 120),
    ("AppIcon60x60@3x.png", 180),
    ("AppIcon76x76@2x~ipad.png", 152),
    ("AppIcon83.5x83.5@2x~ipad.png", 167),
];
/// The App Store's icon, beside the bundle (the store takes it later; not in the bundle).
const STORE_ICON: u32 = 1024;

const USAGE: &str = "\
usage: cargo xtask ios [--sim|--device] [--release] [--out DIR]

  --sim        for the iOS simulator, aarch64-apple-ios-sim (the default), ad-hoc signed
  --device     for an iPhone or iPad, aarch64-apple-ios (not signed here)
  --release    Cargo's release profile; the dev profile by default
  --out DIR    where Pyrite.app goes (target/ios by default)

Needs a Mac (Xcode's command line tools: codesign, the iOS SDK) and the Rust target
(`rustup target add aarch64-apple-ios-sim`). Off macOS it stops with an error.
";

pub fn run(args: &[&str]) -> Result<(), String> {
    let (mut target, mut release, mut out) = (Target::Sim, false, None::<PathBuf>);
    let mut it = args.iter();
    let mut chosen = false;
    while let Some(a) = it.next() {
        match *a {
            "--sim" | "--device" => {
                let t = if *a == "--sim" { Target::Sim } else { Target::Device };
                if chosen && t != target {
                    return Err("--sim and --device are one choice".into());
                }
                target = t;
                chosen = true;
            }
            "--release" => release = true,
            "--out" => out = Some(PathBuf::from(it.next().ok_or("--out needs a folder")?)),
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(());
            }
            other => return Err(format!("unknown option `{other}`\n\n{USAGE}")),
        }
    }
    if std::env::consts::OS != "macos" {
        return Err(format!(
            "cargo xtask ios needs a Mac (Apple's tools: the iOS SDK and codesign), this machine runs {}; \
             the CI builds the app on macOS (.github/workflows/ios.yml)",
            std::env::consts::OS
        ));
    }
    let root = crate::root();
    let out = out.unwrap_or_else(|| root.join("target/ios"));
    let app = bundle(&root, target, release, &out)?;
    println!("ios: {}", app.display());
    Ok(())
}

/// The two iOS targets Pyrite builds for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Sim,
    Device,
}

impl Target {
    fn triple(self) -> &'static str {
        match self {
            Target::Sim => "aarch64-apple-ios-sim",
            Target::Device => "aarch64-apple-ios",
        }
    }
}

/// The bundle's description with its version filled in. Any other `{{…}}` left is an error:
/// the template and this function must agree.
pub fn info_plist(template: &str, version: &str) -> Result<String, String> {
    let filled = template.replace("{{VERSION}}", version);
    match filled.find("{{") {
        Some(at) => Err(format!("Info.plist: unknown placeholder at `{}`", filled.get(at..).unwrap_or(""))),
        None => Ok(filled),
    }
}

/// Builds the program and assembles `<out>/Pyrite.app`; returns the bundle's path.
fn bundle(root: &Path, target: Target, release: bool, out: &Path) -> Result<PathBuf, String> {
    let triple = target.triple();
    let mut c = crate::cargo();
    c.args(["build", "-p", "pyrite-ios", "--target", triple]);
    if release {
        c.arg("--release");
    }
    crate::run(c, &format!("cargo build -p pyrite-ios --target {triple}"))?;
    let profile = if release { "release" } else { "debug" };
    // Named `pyrite-ios` here (a binary `pyrite` would clash with the desktop app's on the same
    // target directory); the bundle's executable is `pyrite`, as its Info.plist names it.
    let built = root.join("target").join(triple).join(profile).join("pyrite-ios");
    if !built.is_file() {
        return Err(format!("no program at {}", built.display()));
    }

    let app = out.join("Pyrite.app");
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(&app).map_err(|e| format!("{}: {e}", app.display()))?;
    copy(&built, &app.join("pyrite"))?;

    let template = std::fs::read_to_string(root.join("packaging/ios/Info.plist"))
        .map_err(|e| format!("packaging/ios/Info.plist: {e}"))?;
    write(&app.join("Info.plist"), info_plist(&template, env!("CARGO_PKG_VERSION"))?.as_bytes())?;
    for (name, size) in ICONS {
        write(&app.join(name), &pyrite_icon::png(*size)?)?;
    }
    write(&out.join("AppIcon-1024.png"), &pyrite_icon::png(STORE_ICON)?)?;

    if target == Target::Sim {
        // Apple Silicon's simulators run only signed code; `-` is the ad-hoc signature.
        let mut c = Command::new("codesign");
        c.args(["--force", "--sign", "-"]).arg(&app);
        crate::run(c, "codesign (ad-hoc, for the simulator)")?;
    }
    Ok(app)
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::copy(from, to).map(|_| ()).map_err(|e| format!("{} -> {}: {e}", from.display(), to.display()))
}

fn write(to: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(to, bytes).map_err(|e| format!("{}: {e}", to.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template() -> String {
        std::fs::read_to_string(crate::root().join("packaging/ios/Info.plist")).unwrap()
    }

    #[test]
    fn the_description_names_the_app_and_its_version() {
        let plist = info_plist(&template(), "0.7.6").unwrap();
        assert!(!plist.contains("{{"), "{plist}");
        assert!(plist.contains("<string>fr.garamond.pyrite</string>"), "{plist}");
        assert!(plist.contains("<key>CFBundleShortVersionString</key>\n  <string>0.7.6</string>"), "{plist}");
        assert!(plist.contains("<key>CFBundleVersion</key>\n  <string>0.7.6</string>"), "{plist}");
        assert!(plist.contains("<key>MinimumOSVersion</key>\n  <string>16.0</string>"), "{plist}");
        assert!(plist.contains("<key>UILaunchScreen</key>\n  <dict/>"), "{plist}");
    }

    #[test]
    fn the_description_names_every_icon_it_is_given() {
        let plist = info_plist(&template(), "0.7.6").unwrap();
        for (name, _) in ICONS {
            assert!(plist.contains(&format!("<string>{name}</string>")), "{name} missing");
        }
    }

    #[test]
    fn an_unknown_placeholder_is_refused() {
        assert!(info_plist("<string>{{BUNDLE}}</string>", "0.7.6").is_err());
    }

    #[test]
    fn the_targets_are_the_simulator_and_the_device() {
        assert_eq!(Target::Sim.triple(), "aarch64-apple-ios-sim");
        assert_eq!(Target::Device.triple(), "aarch64-apple-ios");
    }
}
