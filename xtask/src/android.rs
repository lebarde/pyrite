//! `cargo xtask android`: Pyrite's APK, without Gradle. The app starts from Android's own
//! `NativeActivity` (`apps/pyrite-android`), with one small Java class over it for the soft
//! keyboard (`packaging/android/java`), so the APK is the manifest, the icon, that class and
//! the library, put together by the SDK's tools:
//!
//! 1. `cargo build` of `pyrite-android` for each ABI, linked by the NDK's `clang`;
//! 2. the library stripped (`llvm-strip`) into `lib/<abi>/`;
//! 3. the icon drawn at each density (`pyrite-icon`) and the theme
//!    (`packaging/android/res/values/themes.xml`), compiled by `aapt2 compile`;
//! 4. `aapt2 link`: the manifest (`packaging/android/AndroidManifest.xml`) and the icon; then
//!    the Java class compiled (`javac`, against the platform's `android.jar`) and made Dalvik
//!    code (`d8`, its jar run by `java`): `classes.dex`, added to the APK;
//! 5. the libraries added uncompressed (`zip -0`), so Android maps them in place;
//! 6. `zipalign -P 16`: aligned to 16 KiB pages (Android 15 and after);
//! 7. `apksigner` (its jar, run by `java`): signed with the debug key (`~/.android/debug.keystore`, made by `keytool`
//!    when missing), or the key `PYRITE_ANDROID_KEYSTORE` names (the owner's, never in the
//!    repository: its password is read from `PYRITE_ANDROID_KEYSTORE_PASS`).
//!
//! The tools come from `ANDROID_HOME` (or `ANDROID_SDK_ROOT`) and `ANDROID_NDK_HOME`, which
//! `nix develop path:nix/android` sets; `zip` and a JDK (`keytool`, `java`, `javac`) from `PATH`.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The app's identifier on Android (the owner's choice, 2026-11-12). It can't change once the
/// app is published.
pub const PACKAGE: &str = "fr.garamond.pyrite";
/// The oldest Android the APK installs on: 8.0 (API 26), as `android-activity` asks.
const MIN_SDK: u32 = 26;
/// The Android the app is made for, and the SDK's platform it is built against. Keep in step
/// with `nix/android/flake.nix`.
const PLATFORM: u32 = 35;
const BUILD_TOOLS: &str = "35.0.0";
/// The library's name, as `apps/pyrite-android/Cargo.toml` and the manifest call it.
const LIBRARY: &str = "pyrite_android";
/// The launcher icon's sizes, in pixels, at each density.
const DENSITIES: &[(&str, u32)] = &[("mdpi", 48), ("hdpi", 72), ("xhdpi", 96), ("xxhdpi", 144), ("xxxhdpi", 192)];

const USAGE: &str = "\
usage: cargo xtask android [--abi a,b] [--debug] [--install] [--check]

  --abi a,b    among arm64-v8a (phones and tablets, the default) and x86_64 (the emulator)
  --debug      Cargo's dev profile (faster to build, slower to run); release by default
  --install    install it on the device `adb` sees (`adb install -r`)
  --check      only clippy for Android's targets: needs Rust's Android targets, not the SDK
               (`nix develop path:nix/android#check`)

The APK is written to target/android/. Run it inside `nix develop path:nix/android`, or with
ANDROID_HOME and ANDROID_NDK_HOME set (docs/android.md).
";

/// An Android ABI and the Rust target that builds for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Abi {
    name: &'static str,
    target: &'static str,
}

const ABIS: &[Abi] = &[
    Abi { name: "arm64-v8a", target: "aarch64-linux-android" },
    Abi { name: "x86_64", target: "x86_64-linux-android" },
];

pub fn run(args: &[&str]) -> Result<(), String> {
    let mut abis = vec!["arm64-v8a"];
    let (mut release, mut install, mut check) = (true, false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match *a {
            "--abi" => abis = it.next().ok_or("--abi needs a list")?.split(',').collect(),
            "--debug" => release = false,
            "--install" => install = true,
            "--check" => check = true,
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(());
            }
            other => return Err(format!("unknown option `{other}`\n\n{USAGE}")),
        }
    }
    let abis = abis.iter().map(|n| abi(n)).collect::<Result<Vec<_>, _>>()?;
    if check {
        return clippy(&abis);
    }
    let sdk = Sdk::find()?;
    let apk = build(&sdk, &abis, release)?;
    println!("android: {}", apk.display());
    if install {
        let mut c = Command::new(sdk.home.join("platform-tools/adb"));
        c.arg("install").arg("-r").arg(&apk);
        crate::run(c, "adb install")?;
    }
    Ok(())
}

fn abi(name: &str) -> Result<Abi, String> {
    let known: Vec<&str> = ABIS.iter().map(|a| a.name).collect();
    ABIS.iter().copied().find(|a| a.name == name).ok_or(format!("unknown ABI `{name}` (known: {})", known.join(", ")))
}

/// Cargo as the shell gives it: not `crate::cargo()`, which puts the desktop toolchain's clippy
/// first, without Android's standard library.
fn cargo() -> Command {
    let mut c = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    c.current_dir(crate::root());
    c
}

/// `--check`: clippy for each ABI's target, the workspace's lints as errors.
fn clippy(abis: &[Abi]) -> Result<(), String> {
    for a in abis {
        let mut c = cargo();
        c.args(["clippy", "-p", "pyrite-android", "--target", a.target, "--", "-D", "warnings"]);
        crate::run(c, &format!("clippy for {}", a.target))?;
    }
    Ok(())
}

/// The SDK's folders and tools.
struct Sdk {
    home: PathBuf,
    ndk: PathBuf,
    build_tools: PathBuf,
    platform: PathBuf,
}

impl Sdk {
    fn find() -> Result<Sdk, String> {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let home = var("ANDROID_HOME").or_else(|| var("ANDROID_SDK_ROOT")).ok_or(
            "no Android SDK: set ANDROID_HOME, or run inside `nix develop path:nix/android` (docs/android.md)",
        )?;
        let ndk = var("ANDROID_NDK_HOME")
            .or_else(|| Some(home.join("ndk-bundle")).filter(|p| p.is_dir()))
            .or_else(|| newest(&home.join("ndk")))
            .ok_or("no Android NDK: set ANDROID_NDK_HOME")?;
        let build_tools = Some(home.join("build-tools").join(BUILD_TOOLS))
            .filter(|p| p.is_dir())
            .or_else(|| newest(&home.join("build-tools")))
            .ok_or(format!("no build-tools in {}", home.display()))?;
        let platform = home.join(format!("platforms/android-{PLATFORM}/android.jar"));
        if !platform.is_file() {
            return Err(format!("no {} (the SDK's platform {PLATFORM})", platform.display()));
        }
        Ok(Sdk { home, ndk, build_tools, platform })
    }

    /// The NDK's LLVM tools (`clang`, `llvm-strip`).
    fn llvm(&self) -> PathBuf {
        self.ndk.join("toolchains/llvm/prebuilt/linux-x86_64/bin")
    }
}

/// The last entry of a folder, by name (the newest version of a tool).
fn newest(dir: &Path) -> Option<PathBuf> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
    entries.sort();
    entries.pop()
}

/// The APK's version code: Android only compares numbers, so `MAJOR.MINOR.PATCH` (each below
/// 100, a pre-release ignored) becomes `MAJOR·10000 + MINOR·100 + PATCH`.
pub fn version_code(version: &str) -> Result<u32, String> {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    let parts: Vec<u32> = core
        .split('.')
        .map(|p| p.parse::<u32>().map_err(|_| format!("version `{version}`")))
        .collect::<Result<_, _>>()?;
    match parts.as_slice() {
        [major, minor, patch] if *minor < 100 && *patch < 100 => Ok(major * 10_000 + minor * 100 + patch),
        _ => Err(format!("version `{version}`: MAJOR.MINOR.PATCH, MINOR and PATCH below 100")),
    }
}

/// The manifest, its `{{…}}` filled.
pub fn manifest(template: &str, version: &str) -> Result<String, String> {
    Ok(template
        .replace("{{PACKAGE}}", PACKAGE)
        .replace("{{VERSION}}", version)
        .replace("{{VERSION_CODE}}", &version_code(version)?.to_string())
        .replace("{{MIN_SDK}}", &MIN_SDK.to_string())
        .replace("{{TARGET_SDK}}", &PLATFORM.to_string())
        .replace("{{LIBRARY}}", LIBRARY))
}

fn build(sdk: &Sdk, abis: &[Abi], release: bool) -> Result<PathBuf, String> {
    let root = crate::root();
    // xtask carries the workspace's version.
    let version = env!("CARGO_PKG_VERSION").to_string();
    let out = root.join("target/android");
    let work = out.join("work");
    let _ = std::fs::remove_dir_all(&work);
    let mkdir = |d: &Path| std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()));
    mkdir(&work)?;

    // 1–2: the library, for each ABI.
    let llvm = sdk.llvm();
    for a in abis {
        let env_target = a.target.to_uppercase().replace('-', "_");
        let clang = llvm.join(format!("{}{MIN_SDK}-clang", a.target));
        let mut c = cargo();
        c.args(["build", "-p", "pyrite-android", "--lib", "--target", a.target])
            .env(format!("CARGO_TARGET_{env_target}_LINKER"), &clang)
            .env(format!("CC_{}", a.target.replace('-', "_")), &clang)
            .env(format!("AR_{}", a.target.replace('-', "_")), llvm.join("llvm-ar"));
        if release {
            c.arg("--release");
        }
        crate::run(c, &format!("cargo build for {}", a.name))?;
        let profile = if release { "release" } else { "debug" };
        let built = root.join(format!("target/{}/{profile}/lib{LIBRARY}.so", a.target));
        let dest = work.join(format!("lib/{}", a.name));
        mkdir(&dest)?;
        let mut strip = Command::new(llvm.join("llvm-strip"));
        strip.arg("--strip-unneeded").arg("-o").arg(dest.join(format!("lib{LIBRARY}.so"))).arg(&built);
        crate::run(strip, &format!("llvm-strip {}", a.name))?;
    }

    // 3: the icon at each density: the crystal alone (before Android 8), and the adaptive
    // icon's foreground, 108 units for the 48 of the icon, which the launcher cuts to its
    // shape over the background colour (packaging/android/res/values/icon.xml).
    let res = work.join("res");
    for (density, size) in DENSITIES {
        let dir = res.join(format!("mipmap-{density}"));
        mkdir(&dir)?;
        let png = pyrite_icon::png(*size)?;
        std::fs::write(dir.join("ic_launcher.png"), png).map_err(|e| format!("icon: {e}"))?;
        let foreground = pyrite_icon::adaptive_png(size * 108 / 48)?;
        std::fs::write(dir.join("ic_launcher_foreground.png"), foreground).map_err(|e| format!("icon: {e}"))?;
    }
    let anydpi = res.join("mipmap-anydpi-v26");
    mkdir(&anydpi)?;
    let adaptive = root.join("packaging/android/res/mipmap-anydpi-v26/ic_launcher.xml");
    std::fs::copy(&adaptive, anydpi.join("ic_launcher.xml")).map_err(|e| format!("{}: {e}", adaptive.display()))?;
    // The theme and the icon's background (packaging/android/res/values/).
    let values = res.join("values");
    mkdir(&values)?;
    let colours = root.join("packaging/android/res/values/icon.xml");
    std::fs::copy(&colours, values.join("icon.xml")).map_err(|e| format!("{}: {e}", colours.display()))?;
    let theme = root.join("packaging/android/res/values/themes.xml");
    std::fs::copy(&theme, values.join("themes.xml")).map_err(|e| format!("{}: {e}", theme.display()))?;
    let compiled = work.join("res.zip");
    let mut c = Command::new(sdk.build_tools.join("aapt2"));
    c.arg("compile").arg("--dir").arg(&res).arg("-o").arg(&compiled);
    crate::run(c, "aapt2 compile")?;

    // 4: the manifest and the resources.
    let template = std::fs::read_to_string(root.join("packaging/android/AndroidManifest.xml"))
        .map_err(|e| format!("packaging/android/AndroidManifest.xml: {e}"))?;
    let manifest_file = work.join("AndroidManifest.xml");
    std::fs::write(&manifest_file, manifest(&template, &version)?).map_err(|e| format!("manifest: {e}"))?;
    let unsigned = work.join("unsigned.apk");
    let mut c = Command::new(sdk.build_tools.join("aapt2"));
    c.arg("link").arg("-o").arg(&unsigned).arg("-I").arg(&sdk.platform).arg("--manifest").arg(&manifest_file);
    c.arg("-R").arg(&compiled).arg("--auto-add-overlay");
    crate::run(c, "aapt2 link")?;

    // 4b: the Java class, as Dalvik code.
    dex(sdk, &root.join("packaging/android/java"), &work)?;
    let mut c = Command::new("zip");
    c.current_dir(&work).args(["-q"]).arg(&unsigned).arg("classes.dex");
    crate::run(c, "zip the Java code")?;

    // 5: the libraries, stored as they are.
    let mut c = Command::new("zip");
    c.current_dir(&work).args(["-0", "-r", "-q"]).arg(&unsigned).arg("lib");
    crate::run(c, "zip the libraries")?;

    // 6: aligned.
    let aligned = work.join("aligned.apk");
    let mut c = Command::new(sdk.build_tools.join("zipalign"));
    c.args(["-f", "-P", "16", "4"]).arg(&unsigned).arg(&aligned);
    crate::run(c, "zipalign")?;

    // 7: signed.
    let names: Vec<&str> = abis.iter().map(|a| a.name).collect();
    let apk = out.join(format!("pyrite-{version}-{}.apk", names.join("+")));
    sign(sdk, &aligned, &apk)?;
    Ok(apk)
}

/// The Java sources under `src` compiled into `work/classes.dex`.
fn dex(sdk: &Sdk, src: &Path, work: &Path) -> Result<(), String> {
    let mut sources = Vec::new();
    let mut dirs = vec![src.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?.flatten() {
            let path = e.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|x| x == "java") {
                sources.push(path);
            }
        }
    }
    sources.sort();
    let classes = work.join("classes");
    std::fs::create_dir_all(&classes).map_err(|e| format!("{}: {e}", classes.display()))?;
    // Java 11's language and class files, which d8 reads; Android's classes, not the JDK's.
    let mut c = Command::new("javac");
    c.args(["--release", "11", "-Xlint:all", "-Werror", "-encoding", "UTF-8", "-classpath"]);
    c.arg(&sdk.platform).arg("-d").arg(&classes).args(&sources);
    crate::run(c, "javac")?;
    let mut compiled = Vec::new();
    let mut dirs = vec![classes];
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?.flatten() {
            let path = e.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|x| x == "class") {
                compiled.push(path);
            }
        }
    }
    let mut c = Command::new("java");
    c.arg("-cp").arg(sdk.build_tools.join("lib").join("d8.jar")).arg("com.android.tools.r8.D8");
    c.args(["--release", "--min-api", &MIN_SDK.to_string(), "--lib"]).arg(&sdk.platform);
    c.arg("--output").arg(work).args(&compiled);
    crate::run(c, "d8")
}

/// Sign with the owner's key when `PYRITE_ANDROID_KEYSTORE` names one, else the debug key.
fn sign(sdk: &Sdk, input: &Path, apk: &Path) -> Result<(), String> {
    // Its jar, not the `apksigner` script beside it: the script starts with `#!/bin/bash`,
    // which NixOS doesn't have and Windows can't run.
    let mut c = Command::new("java");
    c.arg("-jar").arg(sdk.build_tools.join("lib").join("apksigner.jar")).arg("sign");
    match std::env::var_os("PYRITE_ANDROID_KEYSTORE").filter(|k| !k.is_empty()) {
        Some(keystore) => {
            // The password stays in the environment: apksigner reads it there, not from the
            // command line, which other users of the machine could see.
            c.arg("--ks").arg(keystore).args(["--ks-pass", "env:PYRITE_ANDROID_KEYSTORE_PASS"]);
            if let Some(alias) = std::env::var_os("PYRITE_ANDROID_KEY_ALIAS") {
                c.arg("--ks-key-alias").arg(alias);
            }
        }
        None => {
            let keystore = debug_keystore()?;
            c.arg("--ks").arg(keystore).args(["--ks-pass", "pass:android", "--key-pass", "pass:android"]);
        }
    }
    c.arg("--out").arg(apk).arg(input);
    crate::run(c, "apksigner")
}

/// Android's debug key (`~/.android/debug.keystore`), the one every Android tool uses, made
/// when missing. A device keeps the key an app was first installed with: `adb install -r`
/// refuses another, so the same file must sign every build.
fn debug_keystore() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("no HOME for the debug key")?;
    let keystore = home.join(".android/debug.keystore");
    if keystore.is_file() {
        return Ok(keystore);
    }
    if let Some(dir) = keystore.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut c = Command::new("keytool");
    c.args(["-genkeypair", "-keystore"]).arg(&keystore).args([
        "-storepass",
        "android",
        "-keypass",
        "android",
        "-alias",
        "androiddebugkey",
        "-keyalg",
        "RSA",
        "-keysize",
        "2048",
        "-validity",
        "10000",
        "-dname",
        "CN=Android Debug,O=Android,C=US",
    ]);
    crate::run(c, "keytool (the debug key)")?;
    Ok(keystore)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_code_grows_with_the_version() {
        assert_eq!(version_code("0.6.0"), Ok(600));
        assert_eq!(version_code("1.2.3"), Ok(10_203));
        assert_eq!(version_code("0.7.0-alpha.1"), Ok(700));
        assert!(version_code("0.6.0").unwrap() < version_code("0.6.1").unwrap());
        assert!(version_code("0.100.0").is_err());
        assert!(version_code("seven").is_err());
    }

    #[test]
    fn the_manifest_names_the_app_and_its_library() {
        let template = std::fs::read_to_string(crate::root().join("packaging/android/AndroidManifest.xml")).unwrap();
        let m = manifest(&template, "0.6.0").unwrap();
        assert!(!m.contains("{{"), "{m}");
        assert!(m.contains(r#"package="fr.garamond.pyrite""#), "{m}");
        assert!(m.contains(r#"android:versionCode="600""#), "{m}");
        assert!(m.contains(r#"android:value="pyrite_android""#), "{m}");
        // The network for the chat's assistant alone (AGENTS.md, the owner's decision of
        // 2026-12-11), and the storage's (a vault in the device's storage): nothing else.
        let permissions: Vec<&str> =
            m.split("<uses-permission android:name=\"").skip(1).filter_map(|p| p.split('"').next()).collect();
        assert_eq!(
            permissions,
            [
                "android.permission.INTERNET",
                "android.permission.MANAGE_EXTERNAL_STORAGE",
                "android.permission.WRITE_EXTERNAL_STORAGE",
                "android.permission.READ_EXTERNAL_STORAGE"
            ],
            "{m}"
        );
    }

    #[test]
    fn unknown_abis_are_refused() {
        assert_eq!(abi("x86_64").map(|a| a.target), Ok("x86_64-linux-android"));
        assert!(abi("mips").is_err());
    }
}
