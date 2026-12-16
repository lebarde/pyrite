//! `cargo xtask ios`: Pyrite's app for iPhone and iPad (`apps/pyrite-ios`), as a `.app` bundle,
//! without an Xcode project: the program built for the iOS simulator (`--sim`, the default) or
//! for an iPhone or iPad (`--device`), the description (`packaging/ios/Info.plist`, its version
//! filled in), the icons drawn by `pyrite-icon`, and, for the simulator, an ad-hoc signature
//! (`codesign --sign -`: Apple Silicon's simulators run only signed code). The device build is
//! not signed: a sideloading tool signs it with the user's own Apple ID, so `--device` also packs
//! it as `pyrite-<version>-ios.ipa`, the zip sideloading tools open.
//!
//! Apple's tools exist on a Mac alone: `cargo xtask ios` says so and stops elsewhere. The CI
//! builds, runs and screenshots the app in a simulator (`.github/workflows/ios.yml`), and builds
//! the `.ipa` of each release (`.github/workflows/release.yml`).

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
  --device     for an iPhone or iPad, aarch64-apple-ios (not signed here), and the
               unsigned pyrite-<version>-ios.ipa beside Pyrite.app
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
    if target == Target::Device {
        let ipa = pack(&app, &out, env!("CARGO_PKG_VERSION"))?;
        println!("ios: {}", ipa.display());
    }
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
    let plist = info_plist(&template, env!("CARGO_PKG_VERSION"))?;
    check_description(&plist, env!("CARGO_PKG_VERSION"))?;
    write(&app.join("Info.plist"), plist.as_bytes())?;
    for (name, size) in ICONS {
        write(&app.join(name), &pyrite_icon::png(*size)?)?;
    }
    write(&out.join("AppIcon-1024.png"), &pyrite_icon::png(STORE_ICON)?)?;

    check_executable(&app.join("pyrite"))?;

    if target == Target::Sim {
        // Apple Silicon's simulators run only signed code; `-` is the ad-hoc signature.
        let mut c = Command::new("codesign");
        c.args(["--force", "--sign", "-"]).arg(&app);
        crate::run(c, "codesign (ad-hoc, for the simulator)")?;
    }
    Ok(app)
}

/// The keys a sideloading tool and iOS read before they start the app, with the values the
/// bundle must hold (`None`: any value, but present).
const REQUIRED: &[(&str, Option<&str>)] = &[
    ("CFBundleIdentifier", None),
    ("CFBundleExecutable", Some("pyrite")),
    ("CFBundleShortVersionString", None),
    ("CFBundleVersion", None),
    ("MinimumOSVersion", None),
];

/// The text of the first `<string>` after `<key>key</key>` in a plist written by hand.
fn string_of<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
    let after = plist.split_once(&format!("<key>{key}</key>"))?.1;
    let inner = after.split_once("<string>")?.1;
    Some(inner.split_once("</string>")?.0)
}

/// Refuses a description that lacks a key of `REQUIRED`, or whose executable or versions are
/// wrong: the `.ipa` would install and not start, or be refused by the tool.
pub fn check_description(plist: &str, version: &str) -> Result<(), String> {
    for (key, want) in REQUIRED {
        let value = string_of(plist, key).ok_or_else(|| format!("Info.plist has no {key}"))?;
        if value.is_empty() {
            return Err(format!("Info.plist: {key} is empty"));
        }
        if let Some(want) = want
            && value != *want
        {
            return Err(format!("Info.plist: {key} is `{value}`, not `{want}`"));
        }
    }
    for key in ["CFBundleShortVersionString", "CFBundleVersion"] {
        if string_of(plist, key) != Some(version) {
            return Err(format!("Info.plist: {key} is not {version}"));
        }
    }
    Ok(())
}

/// The program must be executable: the sideloading tools copy the bundle as it is.
#[cfg(unix)]
fn check_executable(program: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(program).map_err(|e| format!("{}: {e}", program.display()))?.permissions().mode();
    if mode & 0o111 == 0 {
        return Err(format!("{} is not executable", program.display()));
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_executable(_program: &Path) -> Result<(), String> {
    Ok(())
}

/// The file name of the `.ipa` for a version: `pyrite-0.7.6-ios.ipa`.
pub fn ipa_name(version: &str) -> String {
    format!("pyrite-{version}-ios.ipa")
}

/// Packs the bundle as `<out>/pyrite-<version>-ios.ipa`: a zip whose only folder is `Payload`,
/// holding `Pyrite.app`, the layout every sideloading tool opens. The zip keeps the executable's
/// mode; `Pyrite.app` stays beside it.
fn pack(app: &Path, out: &Path, version: &str) -> Result<PathBuf, String> {
    let file = std::path::absolute(out.join(ipa_name(version))).map_err(|e| format!("{}: {e}", out.display()))?;
    let work = out.join("ipa");
    let _ = std::fs::remove_dir_all(&work);
    let payload = work.join("Payload");
    std::fs::create_dir_all(&payload).map_err(|e| format!("{}: {e}", payload.display()))?;
    let mut c = Command::new("cp");
    c.arg("-R").arg(app).arg(&payload);
    crate::run(c, "cp -R Pyrite.app Payload")?;
    let mut c = Command::new("zip");
    c.args(["-qryX"]).arg(&file).arg("Payload").current_dir(&work);
    crate::run(c, "zip Payload")?;
    let _ = std::fs::remove_dir_all(&work);
    Ok(file)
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

    /// The template as the repository holds it: a Windows checkout may give it CRLF lines.
    fn template() -> String {
        std::fs::read_to_string(crate::root().join("packaging/ios/Info.plist")).unwrap().replace("\r\n", "\n")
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
    fn the_ipa_is_named_by_its_version() {
        assert_eq!(ipa_name("0.7.6"), "pyrite-0.7.6-ios.ipa");
    }

    #[test]
    fn the_real_description_passes_the_check() {
        let plist = info_plist(&template(), "0.7.6").unwrap();
        assert_eq!(check_description(&plist, "0.7.6"), Ok(()));
    }

    #[test]
    fn a_description_missing_a_required_key_is_refused() {
        let plist = info_plist(&template(), "0.7.6").unwrap();
        let without = plist.replace("<key>MinimumOSVersion</key>", "<key>Minimum</key>");
        assert!(check_description(&without, "0.7.6").unwrap_err().contains("MinimumOSVersion"));
    }

    #[test]
    fn a_description_naming_another_executable_is_refused() {
        let plist = info_plist(&template(), "0.7.6").unwrap();
        let other = plist.replace("<string>pyrite</string>", "<string>pyrite-ios</string>");
        assert!(check_description(&other, "0.7.6").unwrap_err().contains("CFBundleExecutable"));
    }

    #[test]
    fn a_description_with_another_version_is_refused() {
        let plist = info_plist(&template(), "0.7.6").unwrap();
        assert!(check_description(&plist, "0.7.7").unwrap_err().contains("CFBundleShortVersionString"));
    }

    #[test]
    fn the_targets_are_the_simulator_and_the_device() {
        assert_eq!(Target::Sim.triple(), "aarch64-apple-ios-sim");
        assert_eq!(Target::Device.triple(), "aarch64-apple-ios");
    }
}
