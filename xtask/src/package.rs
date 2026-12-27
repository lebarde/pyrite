//! `cargo xtask package`: Pyrite's packages, made the same way on a developer's machine and on
//! GitHub's (`.github/workflows/release.yml`, [docs/packaging.md](../../docs/packaging.md)).
//!
//! One build of `pyrite` and `pyrite-cli` for a target, then one tree of files laid out as the
//! system expects them, then each format wraps that tree with the system's usual tool:
//!
//! | System | Formats | Tool |
//! |---|---|---|
//! | Linux | `tar` (portable archive), `deb`, `rpm`, `appimage` | `tar`, `dpkg-deb`, `rpmbuild`, `appimagetool` |
//! | FreeBSD | `tar` | `tar` |
//! | Windows | `zip` (portable), `setup` (installer) | `tar`/`zip`, NSIS's `makensis` |
//! | macOS | `dmg` (one app for Apple Silicon and Intel) | `lipo`, `codesign`, `hdiutil` |
//! | any | `source` (the sources at `HEAD`, `.tar.gz` and `.zip`) | `git archive` |
//!
//! The files the packages carry beyond the programs come from `packaging/` and `assets/`; the
//! icons from `pyrite-icon`; the Bash completion from the programs themselves.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{cargo, root, run};

/// Who answers for the packages (their `Maintainer` and `Vendor`).
const MAINTAINER: &str = "Pyrite Team <pyrite@garamond.fr>";
/// The macOS bundle's identifier: under `garamond.fr`, the project's domain, as on Android.
const BUNDLE_ID: &str = "fr.garamond.pyrite";
/// The one-line description.
const SUMMARY: &str = "Linked notes in Markdown";
/// The longer one, for package managers.
const DESCRIPTION: &str = "Pyrite keeps your notes as plain Markdown files in a folder, the vault, and saves them byte \
for byte. Notes link to each other with wikilinks; backlinks, a graph view, canvases, properties, search and a \
command palette help you find your way through them. Every action is a command with an id: the same commands \
drive the window, the shortcuts, a command line and a server for AI agents.";
/// The PNG sizes put in Linux's icon theme (the SVG covers the rest).
const PNG_SIZES: [u32; 7] = [16, 32, 48, 64, 128, 256, 512];

const USAGE: &str = "\
usage: cargo xtask package [--target TRIPLE] [--formats a,b] [--out DIR] [--no-build] [--no-sound]

  --target TRIPLE  what to build for (default: this machine). Examples: x86_64-unknown-linux-gnu,
                   aarch64-unknown-linux-gnu, armv7-unknown-linux-gnueabihf,
                   riscv64gc-unknown-linux-gnu, i686-unknown-linux-gnu,
                   x86_64-unknown-freebsd, x86_64-pc-windows-msvc, aarch64-pc-windows-msvc,
                   i686-pc-windows-msvc, universal-apple-darwin (Apple Silicon and Intel)
  --formats a,b    among tar, deb, rpm, appimage, zip, setup, dmg, source
                   (default: every format of the target's system)
  --out DIR        where the packages go (default: target/dist)
  --no-build       use the programs already built in release for the target
  --no-sound       without the system's sound output (for a processor whose ALSA library
                   the build machine lacks): sounds don't play, the packages don't ask for it
";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Os {
    Linux,
    FreeBsd,
    Windows,
    Mac,
}

/// What a package is built for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    triple: String,
    os: Os,
    /// The processor, as Pyrite's file names say it: x86_64, i686, aarch64, armv7, riscv64,
    /// universal.
    arch: String,
}

impl Target {
    fn parse(triple: &str) -> Result<Target, String> {
        if triple == "universal-apple-darwin" {
            return Ok(Target { triple: triple.into(), os: Os::Mac, arch: "universal".into() });
        }
        let first = triple.split('-').next().unwrap_or_default();
        let arch = match first {
            "x86_64" | "i686" | "aarch64" | "armv7" => first,
            "riscv64gc" => "riscv64",
            _ => return Err(format!("unknown processor in `{triple}`\n\n{USAGE}")),
        };
        let os = if triple.contains("-linux-") {
            Os::Linux
        } else if triple.ends_with("-freebsd") {
            Os::FreeBsd
        } else if triple.contains("-windows-") {
            Os::Windows
        } else if triple.ends_with("-apple-darwin") {
            Os::Mac
        } else {
            return Err(format!("unknown system in `{triple}`\n\n{USAGE}"));
        };
        Ok(Target { triple: triple.into(), os, arch: arch.into() })
    }

    /// The formats made when none are asked.
    fn default_formats(&self) -> Vec<Format> {
        match self.os {
            // No AppImage runtime exists for RISC-V.
            Os::Linux if self.arch == "riscv64" => vec![Format::Tar, Format::Deb, Format::Rpm],
            Os::Linux => vec![Format::Tar, Format::Deb, Format::Rpm, Format::AppImage],
            Os::FreeBsd => vec![Format::Tar],
            Os::Windows => vec![Format::Zip, Format::Setup],
            Os::Mac => vec![Format::Dmg],
        }
    }

    fn exe(&self, name: &str) -> String {
        if self.os == Os::Windows { format!("{name}.exe") } else { name.to_string() }
    }

    fn os_name(&self) -> &'static str {
        match self.os {
            Os::Linux => "linux",
            Os::FreeBsd => "freebsd",
            Os::Windows => "windows",
            Os::Mac => "macos",
        }
    }

    /// Debian's name of the processor.
    fn deb_arch(&self) -> &str {
        match self.arch.as_str() {
            "x86_64" => "amd64",
            "i686" => "i386",
            "aarch64" => "arm64",
            "armv7" => "armhf",
            other => other,
        }
    }

    /// RPM's name of the processor.
    fn rpm_arch(&self) -> &str {
        match self.arch.as_str() {
            "armv7" => "armv7hl",
            other => other,
        }
    }

    /// AppImage's name of the processor (its runtimes' names).
    fn appimage_arch(&self) -> &str {
        match self.arch.as_str() {
            "armv7" => "armhf",
            other => other,
        }
    }

    fn is_64_bit(&self) -> bool {
        !matches!(self.arch.as_str(), "i686" | "armv7")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Tar,
    Deb,
    Rpm,
    AppImage,
    Zip,
    Setup,
    Dmg,
    Source,
}

impl Format {
    const ALL: [(&'static str, Format); 8] = [
        ("tar", Format::Tar),
        ("deb", Format::Deb),
        ("rpm", Format::Rpm),
        ("appimage", Format::AppImage),
        ("zip", Format::Zip),
        ("setup", Format::Setup),
        ("dmg", Format::Dmg),
        ("source", Format::Source),
    ];

    fn parse(name: &str) -> Result<Format, String> {
        Self::ALL
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, f)| *f)
            .ok_or_else(|| format!("unknown format `{name}`\n\n{USAGE}"))
    }

    /// Whether the format fits the system.
    fn fits(self, os: Os) -> bool {
        match self {
            Format::Tar => matches!(os, Os::Linux | Os::FreeBsd),
            Format::Deb | Format::Rpm | Format::AppImage => os == Os::Linux,
            Format::Zip | Format::Setup => os == Os::Windows,
            Format::Dmg => os == Os::Mac,
            Format::Source => true,
        }
    }
}

/// What one run makes, and from what.
struct Job {
    target: Target,
    version: String,
    /// The last commit's time, for files that must not depend on when they were made.
    epoch: String,
    /// The last commit's day (`YYYY-MM-DD`), for the AppStream release.
    date: String,
    /// The target's own work folder under `target/package/`.
    work: PathBuf,
    out: PathBuf,
    /// Built with the system's sound output (`--no-sound`: without it, for a processor whose
    /// ALSA library the build machine lacks): the packages then ask for it.
    sound: bool,
}

pub fn run_package(rest: &[&str]) -> Result<(), String> {
    let mut target = None;
    let mut formats = None;
    let mut out = None;
    let mut build = true;
    let mut sound = true;
    let mut args = rest.iter();
    while let Some(arg) = args.next() {
        match *arg {
            "--target" => target = Some(args.next().ok_or("--target needs a triple")?.to_string()),
            "--formats" => {
                let list = args.next().ok_or("--formats needs a list")?;
                formats = Some(list.split(',').map(Format::parse).collect::<Result<Vec<_>, _>>()?);
            }
            "--out" => out = Some(PathBuf::from(args.next().ok_or("--out needs a folder")?)),
            "--no-build" => build = false,
            "--no-sound" => sound = false,
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(());
            }
            other => return Err(format!("unknown option `{other}`\n\n{USAGE}")),
        }
    }
    let target = Target::parse(&match target {
        Some(t) => t,
        None => host_triple()?,
    })?;
    let formats = formats.unwrap_or_else(|| target.default_formats());
    if let Some(f) = formats.iter().find(|f| !f.fits(target.os)) {
        return Err(format!("{f:?} packages aren't made for {}", target.os_name()));
    }
    let meta = crate::metadata()?;
    let target_dir = target_dir(&meta);
    let version = meta
        .get("packages")
        .and_then(|ps| ps.as_array())
        .and_then(|ps| ps.iter().find(|p| p.get("name").and_then(|n| n.as_str()) == Some("pyrite")))
        .and_then(|p| p.get("version")?.as_str())
        .ok_or("cargo metadata: no version for `pyrite`")?
        .to_string();
    let job = Job {
        work: target_dir.join("package").join(&target.triple),
        // Absolute: the archivers run from the work folder.
        out: match out {
            Some(dir) => std::path::absolute(&dir).map_err(|e| format!("{}: {e}", dir.display()))?,
            None => target_dir.join("dist"),
        },
        epoch: git(&["log", "-1", "--format=%ct"])?,
        date: git(&["log", "-1", "--format=%cs"])?,
        target,
        version,
        sound,
    };
    // A fresh work folder: nothing of an earlier run slips into a package.
    if job.work.exists() {
        std::fs::remove_dir_all(&job.work).map_err(|e| format!("{}: {e}", job.work.display()))?;
    }
    mkdir(&job.work)?;
    mkdir(&job.out)?;

    let needs_programs = formats.iter().any(|f| *f != Format::Source);
    let bin = if needs_programs { Some(programs(&job, build, &target_dir)?) } else { None };
    let mut made = Vec::new();
    for format in &formats {
        let file = match (format, &bin) {
            (Format::Source, _) => {
                made.extend(source(&job)?);
                continue;
            }
            (_, None) => continue,
            (Format::Tar, Some(bin)) => tar(&job, bin)?,
            (Format::Deb, Some(bin)) => deb(&job, bin)?,
            (Format::Rpm, Some(bin)) => rpm(&job, bin)?,
            (Format::AppImage, Some(bin)) => appimage(&job, bin)?,
            (Format::Zip, Some(bin)) => zip(&job, bin)?,
            (Format::Setup, Some(bin)) => setup(&job, bin)?,
            (Format::Dmg, Some(bin)) => dmg(&job, bin)?,
        };
        made.push(file);
    }
    println!("\npackages in {}:", job.out.display());
    for f in &made {
        println!("  {}", f.file_name().map(|n| n.to_string_lossy()).unwrap_or_default());
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The programs

/// Build `pyrite` and `pyrite-cli` in release for the target; the folder that holds them.
fn programs(job: &Job, build: bool, target_dir: &Path) -> Result<PathBuf, String> {
    let t = &job.target;
    if t.triple == "universal-apple-darwin" {
        let halves = ["aarch64-apple-darwin", "x86_64-apple-darwin"];
        for half in halves {
            if build {
                cargo_build(half, job.sound)?;
            }
        }
        let dir = job.work.join("universal");
        mkdir(&dir)?;
        for name in ["pyrite", "pyrite-cli"] {
            let mut c = Command::new("lipo");
            c.arg("-create").arg("-output").arg(dir.join(name));
            for half in halves {
                c.arg(target_dir.join(half).join("release").join(name));
            }
            run(c, &format!("lipo -create {name}"))?;
        }
        return Ok(dir);
    }
    if build {
        cargo_build(&t.triple, job.sound)?;
    }
    let dir = target_dir.join(&t.triple).join("release");
    if matches!(t.os, Os::Linux) {
        let exe = read(&dir.join("pyrite"))?;
        if let Some(problem) = foreign_loader(&exe) {
            return Err(problem);
        }
    }
    Ok(dir)
}

/// Builds both programs, one after the other: optimizing one whole, as the Release workflow asks, takes some
/// GB, and both at once are too much for GitHub's Mac and for its FreeBSD machine. (Both packages are named each time: with
/// one alone, Cargo would choose the libraries' features anew, and build them again.)
fn cargo_build(triple: &str, sound: bool) -> Result<(), String> {
    for program in ["pyrite", "pyrite-cli"] {
        let mut c = cargo();
        c.args(["build", "--release", "--locked", "-p", "pyrite", "-p", "pyrite-cli", "--bin", program]);
        c.args(["--target", triple]);
        if !sound {
            c.arg("--no-default-features");
        }
        // The symbols out of the programs: a third smaller, as distributions ship them.
        c.env("CARGO_PROFILE_RELEASE_STRIP", "symbols");
        run(c, &format!("cargo build --release --locked --bin {program} --target {triple}"))?;
    }
    Ok(())
}

/// A Linux program linked against Nix's C library runs on NixOS only: it names a loader under
/// `/nix/store`. Packages for other distributions are built on one of them (or in a container).
fn foreign_loader(exe: &[u8]) -> Option<String> {
    let head = exe.get(..exe.len().min(64 * 1024)).unwrap_or(exe);
    head.windows(b"/nix/store/".len()).any(|w| w == b"/nix/store/").then(|| {
        "the program was linked against Nix's C library: it would run on NixOS only. Build the \
         packages on another distribution, or in a container (docs/packaging.md); NixOS has \
         `nix build`"
            .to_string()
    })
}

/// The newest glibc version a Linux program asks for (`GLIBC_2.34`…): the C library the package
/// needs at least.
fn glibc_needed(exe: &[u8]) -> Option<(u32, u32)> {
    let mark = b"GLIBC_2.";
    let mut best = None;
    let mut i = 0;
    while let Some(rest) = exe.get(i..) {
        let Some(at) = rest.windows(mark.len()).position(|w| w == mark) else { break };
        let digits: String = rest
            .get(at + mark.len()..)
            .unwrap_or_default()
            .iter()
            .take(4)
            .take_while(|b| b.is_ascii_digit())
            .map(|b| char::from(*b))
            .collect();
        if let Ok(minor) = digits.parse::<u32>() {
            best = best.max(Some((2, minor)));
        }
        i += at + mark.len();
    }
    best
}

/// The Bash completion scripts, printed by programs that run here: the target's own when this
/// machine runs them, else a build for this machine.
fn completions(job: &Job, bin: &Path) -> Result<Vec<(String, String)>, String> {
    let here = host_triple()?;
    let dir = if job.target.triple == here || (job.target.os == Os::Mac && here.ends_with("-apple-darwin")) {
        bin.to_path_buf()
    } else {
        let mut c = cargo();
        c.args(["build", "--locked", "-p", "pyrite", "-p", "pyrite-cli"]);
        if !job.sound {
            c.arg("--no-default-features");
        }
        run(c, "cargo build --locked -p pyrite -p pyrite-cli (for the completion scripts)")?;
        target_dir(&crate::metadata()?).join("debug")
    };
    let mut out = Vec::new();
    for name in ["pyrite", "pyrite-cli"] {
        let exe = dir.join(if cfg!(windows) { format!("{name}.exe") } else { name.to_string() });
        let printed = Command::new(&exe)
            .args(["--completions", "bash"])
            .output()
            .map_err(|e| format!("{}: {e}", exe.display()))?;
        if !printed.status.success() {
            return Err(format!("{name} --completions bash: {}", printed.status));
        }
        out.push((name.to_string(), String::from_utf8_lossy(&printed.stdout).into_owned()));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Linux and FreeBSD: one tree under a prefix (`/usr`, or the archive's top folder)

/// `bin/`, `share/` under `prefix`: the programs, the menu entry, the icons, the software
/// centres' description, the completion, the licences.
fn unix_tree(job: &Job, bin: &Path, prefix: &Path) -> Result<(), String> {
    let t = &job.target;
    for name in ["pyrite", "pyrite-cli"] {
        copy(&bin.join(t.exe(name)), &prefix.join("bin").join(name))?;
        executable(&prefix.join("bin").join(name))?;
    }
    let share = prefix.join("share");
    copy(&root().join("packaging/linux/pyrite.desktop"), &share.join("applications/pyrite.desktop"))?;
    let icons = share.join("icons/hicolor");
    copy(&root().join("assets/pyrite.svg"), &icons.join("scalable/apps/pyrite.svg"))?;
    for size in PNG_SIZES {
        write(&icons.join(format!("{size}x{size}/apps/pyrite.png")), &pyrite_icon::png(size)?)?;
    }
    let metainfo = fill(&read_text(&root().join("packaging/linux/pyrite.metainfo.xml"))?, job);
    write(&share.join("metainfo/pyrite.metainfo.xml"), metainfo.as_bytes())?;
    for (name, script) in completions(job, bin)? {
        write(&share.join("bash-completion/completions").join(&name), script.as_bytes())?;
    }
    docs(&share.join("doc/pyrite"))
}

/// The read-me, the licence, the assets' attributions and the fonts' licences (the programs
/// carry the fonts).
fn docs(dir: &Path) -> Result<(), String> {
    for name in ["README.md", "LICENSE", "ATTRIBUTION.md", "CHANGELOG.md"] {
        copy(&root().join(name), &dir.join(name))?;
    }
    for entry in list(&root().join("assets/fonts"))? {
        let name = entry.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if name.starts_with("LICENSE") {
            copy(&entry, &dir.join("fonts").join(name))?;
        }
    }
    Ok(())
}

/// `pyrite-0.5.0-linux-x86_64.tar.gz`: the tree in a folder of that name, to unpack anywhere
/// (`~/.local` keeps the layout).
fn tar(job: &Job, bin: &Path) -> Result<PathBuf, String> {
    let name = format!("pyrite-{}-{}-{}", job.version, job.target.os_name(), job.target.arch);
    let top = job.work.join("tar").join(&name);
    unix_tree(job, bin, &top)?;
    let file = job.out.join(format!("{name}.tar.gz"));
    let mut c = Command::new("tar");
    if gnu_tar() {
        c.args(["--sort=name", "--owner=0", "--group=0", "--numeric-owner"]);
        c.arg(format!("--mtime=@{}", job.epoch));
    } else {
        c.args(["--uid", "0", "--gid", "0"]);
    }
    c.arg("-czf").arg(&file).arg("-C").arg(job.work.join("tar")).arg(&name);
    c.env("GZIP", "-n");
    run(c, &format!("tar -czf {name}.tar.gz"))?;
    Ok(file)
}

fn gnu_tar() -> bool {
    Command::new("tar")
        .arg("--version")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("GNU tar"))
        .unwrap_or(false)
}

/// Debian's and RPM's version: a Cargo pre-release (`0.5.0-alpha.1`) sorts before the release
/// with `~`.
fn package_version(version: &str) -> String {
    version.replacen('-', "~", 1)
}

/// The control file of the Debian package. The window's libraries are opened while it runs, so
/// no tool can find them in the program: they are named here.
fn deb_control(job: &Job, glibc: Option<(u32, u32)>, installed_kib: u64) -> String {
    let libc = glibc.map(|(a, b)| format!("libc6 (>= {a}.{b})")).unwrap_or_else(|| "libc6".into());
    // The sound output's library, linked into the program (Debian 13 renamed it).
    let sound = if job.sound { ", libasound2t64 | libasound2" } else { "" };
    // Videos play through the system's FFmpeg programs (with the sound output).
    let video = if job.sound { ", ffmpeg" } else { "" };
    let description: String = wrap(DESCRIPTION, 78).iter().map(|l| format!(" {l}\n")).collect();
    format!(
        "Package: pyrite\n\
         Version: {version}\n\
         Architecture: {arch}\n\
         Maintainer: {MAINTAINER}\n\
         Installed-Size: {installed_kib}\n\
         Depends: {libc}, libgcc-s1, libxkbcommon0, libegl1 | libgl1{sound}\n\
         Recommends: libwayland-client0, libwayland-cursor0, libwayland-egl1, libx11-6, libx11-xcb1, \
         libxcursor1, libxi6, libxrandr2, libxkbcommon-x11-0, xdg-desktop-portal, xdg-utils{video}\n\
         Section: editors\n\
         Priority: optional\n\
         Description: {SUMMARY}\n{description}",
        version = package_version(&job.version),
        arch = job.target.deb_arch(),
    )
}

/// `pyrite_0.5.0_amd64.deb`.
fn deb(job: &Job, bin: &Path) -> Result<PathBuf, String> {
    let stage = job.work.join("deb");
    unix_tree(job, bin, &stage.join("usr"))?;
    let doc = stage.join("usr/share/doc/pyrite");
    let copyright = format!(
        "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\n\
         Upstream-Name: Pyrite\n\n\
         Files: *\nCopyright: 2026 Pyrite Team and the Pyrite contributors\nLicense: MIT\n\n\
         Files: fonts/*\nCopyright: see ATTRIBUTION.md\nLicense: OFL-1.1\n\n\
         License: MIT\n{}\n",
        read_text(&root().join("LICENSE"))?
            .lines()
            .map(|l| if l.trim().is_empty() { " .".to_string() } else { format!(" {l}") })
            .collect::<Vec<_>>()
            .join("\n")
    );
    write(&doc.join("copyright"), copyright.as_bytes())?;
    // Debian's place for the changes: `changelog.gz`.
    let mut c = Command::new("gzip");
    c.args(["-9", "-n", "-c"]).arg(doc.join("CHANGELOG.md"));
    let zipped = c.output().map_err(|e| format!("gzip: {e}"))?;
    if !zipped.status.success() {
        return Err(format!("gzip CHANGELOG.md: {}", zipped.status));
    }
    write(&doc.join("changelog.gz"), &zipped.stdout)?;
    let glibc = glibc_needed(&read(&bin.join("pyrite"))?);
    let control = deb_control(job, glibc, size_of(&stage)?.div_ceil(1024));
    write(&stage.join("DEBIAN/control"), control.as_bytes())?;
    let file = job.out.join(format!("pyrite_{}_{}.deb", package_version(&job.version), job.target.deb_arch()));
    let mut c = Command::new("dpkg-deb");
    c.args(["--root-owner-group", "-Zxz", "--build"]).arg(&stage).arg(&file);
    c.env("SOURCE_DATE_EPOCH", &job.epoch);
    run(c, "dpkg-deb --build")?;
    Ok(file)
}

/// The RPM recipe: the tree is already built, `%install` copies it. Libraries are asked by
/// their file names, which every RPM distribution provides under its own package names.
fn rpm_spec(job: &Job, tree: &Path) -> String {
    let lib = if job.target.is_64_bit() { "()(64bit)" } else { "" };
    let sound = if job.sound { format!("Requires: libasound.so.2{lib}\n") } else { String::new() };
    // Videos play through the system's FFmpeg programs: asked by their path, which each
    // distribution's FFmpeg package provides.
    let video = if job.sound { "Recommends: /usr/bin/ffmpeg\nRecommends: /usr/bin/ffprobe\n" } else { "" };
    format!(
        "%global debug_package %{{nil}}\n\
         %global __os_install_post %{{nil}}\n\
         %global _build_id_links none\n\
         Name: pyrite\n\
         Version: {version}\n\
         Release: 1\n\
         Summary: {SUMMARY}\n\
         License: MIT\n\
         Vendor: {MAINTAINER}\n\
         Packager: {MAINTAINER}\n\
         Requires: libxkbcommon.so.0{lib}\n\
         Requires: libEGL.so.1{lib}\n\
         {sound}Recommends: libwayland-client.so.0{lib}\n\
         Recommends: libX11.so.6{lib}\n\
         Recommends: libXcursor.so.1{lib}\n\
         Recommends: libXi.so.6{lib}\n\
         Recommends: libXrandr.so.2{lib}\n\
         {video}\n\
         %description\n{description}\n\n\
         %install\n\
         mkdir -p %{{buildroot}}\n\
         cp -a '{tree}/usr' %{{buildroot}}/\n\n\
         %files\n\
         /usr/bin/pyrite\n\
         /usr/bin/pyrite-cli\n\
         /usr/share/applications/pyrite.desktop\n\
         /usr/share/icons/hicolor/*/apps/pyrite.*\n\
         /usr/share/metainfo/pyrite.metainfo.xml\n\
         /usr/share/bash-completion/completions/pyrite\n\
         /usr/share/bash-completion/completions/pyrite-cli\n\
         /usr/share/doc/pyrite\n",
        version = package_version(&job.version),
        description = wrap(DESCRIPTION, 78).join("\n"),
        tree = tree.display(),
    )
}

/// `pyrite-0.5.0-1.x86_64.rpm`.
fn rpm(job: &Job, bin: &Path) -> Result<PathBuf, String> {
    let tree = job.work.join("rpm-tree");
    unix_tree(job, bin, &tree.join("usr"))?;
    let top = job.work.join("rpm");
    let spec = top.join("SPECS/pyrite.spec");
    write(&spec, rpm_spec(job, &tree).as_bytes())?;
    let arch = job.target.rpm_arch();
    let mut c = Command::new("rpmbuild");
    c.args(["-bb", "--target", arch, "--define"]).arg(format!("_topdir {}", top.display()));
    c.args(["--define", "use_source_date_epoch_as_buildtime 1"]).arg(&spec);
    c.env("SOURCE_DATE_EPOCH", &job.epoch);
    run(c, "rpmbuild -bb")?;
    let name = format!("pyrite-{}-1.{arch}.rpm", package_version(&job.version));
    let file = job.out.join(&name);
    copy(&top.join("RPMS").join(arch).join(&name), &file)?;
    Ok(file)
}

/// `Pyrite-0.5.0-x86_64.AppImage`: one file that runs on most distributions. `appimagetool`
/// comes from `$APPIMAGETOOL` or the `PATH`; `$APPIMAGE_RUNTIME`, when set, is the runtime it
/// puts in front (else it downloads its own).
fn appimage(job: &Job, bin: &Path) -> Result<PathBuf, String> {
    let dir = job.work.join("Pyrite.AppDir");
    unix_tree(job, bin, &dir.join("usr"))?;
    copy(&root().join("packaging/linux/pyrite.desktop"), &dir.join("pyrite.desktop"))?;
    copy(&root().join("assets/pyrite.svg"), &dir.join("pyrite.svg"))?;
    write(&dir.join(".DirIcon"), &pyrite_icon::png(256)?)?;
    symlink("usr/bin/pyrite", &dir.join("AppRun"))?;
    let arch = job.target.appimage_arch();
    let file = job.out.join(format!("Pyrite-{}-{arch}.AppImage", job.version));
    let tool = std::env::var("APPIMAGETOOL").unwrap_or_else(|_| "appimagetool".into());
    let mut c = Command::new(&tool);
    c.arg("--no-appstream");
    if let Ok(runtime) = std::env::var("APPIMAGE_RUNTIME") {
        c.arg("--runtime-file").arg(runtime);
    }
    c.arg(&dir).arg(&file);
    c.env("ARCH", arch).env("VERSION", &job.version).env("SOURCE_DATE_EPOCH", &job.epoch);
    run(c, &format!("{tool} Pyrite.AppDir"))?;
    Ok(file)
}

// ---------------------------------------------------------------------------------------------
// Windows

/// The folder the Windows packages hold: the programs, the icon, the licences.
fn windows_tree(job: &Job, bin: &Path) -> Result<(String, PathBuf), String> {
    let name = format!("pyrite-{}-windows-{}", job.version, job.target.arch);
    let dir = job.work.join(&name);
    for exe in ["pyrite.exe", "pyrite-cli.exe"] {
        copy(&bin.join(exe), &dir.join(exe))?;
    }
    write(&dir.join("pyrite.ico"), &pyrite_icon::ico()?)?;
    docs(&dir)?;
    // Windows opens `.txt` with a double click; the installer shows it.
    copy(&root().join("LICENSE"), &dir.join("LICENSE.txt"))?;
    Ok((name, dir))
}

/// `pyrite-0.5.0-windows-x86_64.zip`: unpack and run, nothing installed.
fn zip(job: &Job, bin: &Path) -> Result<PathBuf, String> {
    let (name, _) = windows_tree(job, bin)?;
    let file = job.out.join(format!("{name}.zip"));
    let c = if cfg!(windows) {
        // Windows' own `tar` (bsdtar) writes zips.
        let mut c = Command::new("tar");
        c.arg("-a").arg("-c").arg("-f").arg(&file).arg(&name);
        c
    } else {
        let mut c = Command::new("zip");
        c.args(["-r", "-X", "-q"]).arg(&file).arg(&name);
        c
    };
    let mut c = c;
    c.current_dir(&job.work);
    run(c, &format!("zip {name}"))?;
    Ok(file)
}

/// Windows' file version: four numbers (`0.5.0.0`), whatever follows a `-`.
fn windows_version(version: &str) -> String {
    let numbers: Vec<&str> = version.split('-').next().unwrap_or_default().split('.').collect();
    let mut four: Vec<String> = numbers.iter().take(4).map(|n| n.parse::<u32>().unwrap_or(0).to_string()).collect();
    four.resize(4, "0".into());
    four.join(".")
}

/// `pyrite-0.5.0-windows-x86_64-setup.exe`: NSIS's installer (`packaging/windows/pyrite.nsi`),
/// for this user, without administrator rights. `makensis` comes from `$MAKENSIS` or the `PATH`.
fn setup(job: &Job, bin: &Path) -> Result<PathBuf, String> {
    let (name, dir) = windows_tree(job, bin)?;
    let file = job.out.join(format!("{name}-setup.exe"));
    let tool = std::env::var("MAKENSIS").unwrap_or_else(|_| "makensis".into());
    let mut c = Command::new(&tool);
    c.arg("-V2")
        .arg(format!("-DVERSION={}", job.version))
        .arg(format!("-DFILE_VERSION={}", windows_version(&job.version)))
        .arg(format!("-DARCH={}", job.target.arch))
        .arg(format!("-DSRC={}", dir.display()))
        .arg(format!("-DOUT={}", file.display()))
        .arg(root().join("packaging/windows/pyrite.nsi"));
    run(c, &format!("{tool} pyrite.nsi"))?;
    Ok(file)
}

// ---------------------------------------------------------------------------------------------
// macOS

/// `Pyrite-0.5.0-macos-universal.dmg`: `Pyrite.app` and a link to `/Applications` to drag it
/// onto. The app is signed ad hoc (Apple Silicon runs nothing unsigned), not by a developer:
/// Gatekeeper asks before the first launch.
fn dmg(job: &Job, bin: &Path) -> Result<PathBuf, String> {
    let disk = job.work.join("dmg");
    let app = disk.join("Pyrite.app/Contents");
    for name in ["pyrite", "pyrite-cli"] {
        copy(&bin.join(name), &app.join("MacOS").join(name))?;
        executable(&app.join("MacOS").join(name))?;
    }
    let plist = fill(&read_text(&root().join("packaging/macos/Info.plist"))?, job);
    write(&app.join("Info.plist"), plist.as_bytes())?;
    write(&app.join("Resources/pyrite.icns"), &pyrite_icon::icns()?)?;
    docs(&app.join("Resources/doc"))?;
    symlink("/Applications", &disk.join("Applications"))?;
    let mut c = Command::new("codesign");
    c.args(["--force", "--deep", "--sign", "-"]).arg(disk.join("Pyrite.app"));
    run(c, "codesign --sign - Pyrite.app")?;
    let file = job.out.join(format!("Pyrite-{}-macos-universal.dmg", job.version));
    let mut c = Command::new("hdiutil");
    c.args(["create", "-volname", "Pyrite", "-fs", "HFS+", "-format", "UDZO", "-ov", "-srcfolder"])
        .arg(&disk)
        .arg(&file);
    run(c, "hdiutil create")?;
    Ok(file)
}

// ---------------------------------------------------------------------------------------------
// The sources

/// `pyrite-0.5.0-src.tar.gz` and `.zip`: what `git` holds at `HEAD`, in a `pyrite-0.5.0/` folder.
fn source(job: &Job) -> Result<Vec<PathBuf>, String> {
    let prefix = format!("pyrite-{}", job.version);
    let mut made = Vec::new();
    for ext in ["tar.gz", "zip"] {
        let file = job.out.join(format!("{prefix}-src.{ext}"));
        let mut c = Command::new("git");
        c.current_dir(root()).arg("archive").arg(format!("--format={ext}")).arg(format!("--prefix={prefix}/"));
        c.arg("-o").arg(&file).arg("HEAD");
        run(c, &format!("git archive {prefix}-src.{ext}"))?;
        made.push(file);
    }
    Ok(made)
}

// ---------------------------------------------------------------------------------------------
// Helpers

/// `{{VERSION}}`, `{{DATE}}`, `{{BUNDLE_ID}}` in a template.
fn fill(template: &str, job: &Job) -> String {
    template.replace("{{VERSION}}", &job.version).replace("{{DATE}}", &job.date).replace("{{BUNDLE_ID}}", BUNDLE_ID)
}

/// Words in lines of at most `width` characters.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.len() + 1 + word.len() <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

/// Cargo's build folder (`target/`, unless `CARGO_TARGET_DIR` moves it).
fn target_dir(meta: &serde_json::Value) -> PathBuf {
    meta.get("target_directory").and_then(|d| d.as_str()).map(PathBuf::from).unwrap_or_else(|| root().join("target"))
}

fn host_triple() -> Result<String, String> {
    let out = Command::new(std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into()))
        .arg("-vV")
        .output()
        .map_err(|e| format!("rustc -vV: {e}"))?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("host: "))
        .map(str::to_string)
        .ok_or_else(|| "rustc -vV: no host".to_string())
}

fn git(args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").current_dir(root()).args(args).output().map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn mkdir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))
}

fn read(file: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))
}

fn read_text(file: &Path) -> Result<String, String> {
    std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))
}

fn write(file: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = file.parent() {
        mkdir(dir)?;
    }
    std::fs::write(file, bytes).map_err(|e| format!("{}: {e}", file.display()))
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(dir) = to.parent() {
        mkdir(dir)?;
    }
    std::fs::copy(from, to).map(|_| ()).map_err(|e| format!("{} → {}: {e}", from.display(), to.display()))
}

fn list(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    out.sort();
    Ok(out)
}

/// The bytes of the files under `dir`.
fn size_of(dir: &Path) -> Result<u64, String> {
    let mut total = 0;
    for entry in list(dir)? {
        let meta = std::fs::symlink_metadata(&entry).map_err(|e| format!("{}: {e}", entry.display()))?;
        total += if meta.is_dir() { size_of(&entry)? } else { meta.len() };
    }
    Ok(total)
}

#[cfg(unix)]
fn executable(file: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("{}: {e}", file.display()))
}

#[cfg(not(unix))]
fn executable(_file: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(unix)]
fn symlink(to: &str, link: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(to, link).map_err(|e| format!("{}: {e}", link.display()))
}

#[cfg(not(unix))]
fn symlink(_to: &str, link: &Path) -> Result<(), String> {
    Err(format!("{}: links are made on Linux and macOS", link.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(triple: &str, version: &str) -> Job {
        Job {
            target: Target::parse(triple).unwrap(),
            version: version.into(),
            epoch: "1700000000".into(),
            date: "2026-11-10".into(),
            work: PathBuf::from("/w"),
            out: PathBuf::from("/o"),
            sound: true,
        }
    }

    #[test]
    fn targets_name_their_system_and_processor() {
        let t = Target::parse("riscv64gc-unknown-linux-gnu").unwrap();
        assert_eq!((t.os, t.arch.as_str(), t.deb_arch(), t.rpm_arch()), (Os::Linux, "riscv64", "riscv64", "riscv64"));
        assert!(!t.default_formats().contains(&Format::AppImage), "no AppImage runtime for RISC-V");
        let t = Target::parse("armv7-unknown-linux-gnueabihf").unwrap();
        assert_eq!(
            (t.deb_arch(), t.rpm_arch(), t.appimage_arch(), t.is_64_bit()),
            ("armhf", "armv7hl", "armhf", false)
        );
        let t = Target::parse("i686-unknown-linux-gnu").unwrap();
        assert_eq!((t.deb_arch(), t.rpm_arch()), ("i386", "i686"));
        let t = Target::parse("aarch64-pc-windows-msvc").unwrap();
        assert_eq!((t.os, t.exe("pyrite")), (Os::Windows, "pyrite.exe".to_string()));
        assert_eq!(t.default_formats(), [Format::Zip, Format::Setup]);
        assert_eq!(Target::parse("universal-apple-darwin").unwrap().os, Os::Mac);
        assert_eq!(Target::parse("x86_64-unknown-freebsd").unwrap().default_formats(), [Format::Tar]);
        assert!(Target::parse("mips-unknown-linux-gnu").is_err());
        assert!(Target::parse("x86_64-unknown-haiku").is_err());
        assert!(!Format::Deb.fits(Os::Windows) && Format::Source.fits(Os::Mac));
    }

    #[test]
    fn versions_for_each_package_manager() {
        assert_eq!(package_version("0.5.0"), "0.5.0");
        assert_eq!(package_version("0.5.0-alpha.1"), "0.5.0~alpha.1");
        assert_eq!(windows_version("0.5.0"), "0.5.0.0");
        assert_eq!(windows_version("1.2.3-beta"), "1.2.3.0");
        assert_eq!(windows_version("x"), "0.0.0.0");
    }

    #[test]
    fn the_c_library_asked_and_nix_s_loader_found() {
        let exe = b"\x7fELF....GLIBC_2.2.5\0GLIBC_2.34\0GLIBC_2.17\0GLIBC_PRIVATE\0";
        assert_eq!(glibc_needed(exe), Some((2, 34)));
        assert_eq!(glibc_needed(b"no version"), None);
        assert!(foreign_loader(b"\x7fELF/nix/store/abc-glibc/lib/ld-linux-x86-64.so.2").is_some());
        assert!(foreign_loader(b"\x7fELF/lib64/ld-linux-x86-64.so.2").is_none());
    }

    #[test]
    fn the_debian_control_names_what_the_window_opens() {
        let control = deb_control(&job("aarch64-unknown-linux-gnu", "0.5.0-rc.1"), Some((2, 35)), 42);
        assert!(control.starts_with("Package: pyrite\nVersion: 0.5.0~rc.1\nArchitecture: arm64\n"), "{control}");
        assert!(control.contains("\nInstalled-Size: 42\n"));
        assert!(control.contains(
            "\nDepends: libc6 (>= 2.35), libgcc-s1, libxkbcommon0, libegl1 | libgl1, libasound2t64 | libasound2\n"
        ));
        let quiet = deb_control(&Job { sound: false, ..job("aarch64-unknown-linux-gnu", "0.5.0") }, None, 1);
        assert!(quiet.contains("\nDepends: libc6, libgcc-s1, libxkbcommon0, libegl1 | libgl1\n"), "{quiet}");
        assert!(control.contains(", xdg-utils, ffmpeg\n") && !quiet.contains("ffmpeg"), "videos through FFmpeg");
        assert!(control.contains("\nDescription: Linked notes in Markdown\n Pyrite keeps"));
        // Continuation lines start with a space and stay short; the file ends with a newline.
        let long = control.split_once("\nDescription:").unwrap().1;
        assert!(long.lines().skip(1).all(|l| l.starts_with(' ') && l.len() <= 79), "{long}");
        assert!(control.ends_with('\n'));
    }

    #[test]
    fn the_rpm_recipe_asks_libraries_by_file() {
        let spec = rpm_spec(&job("x86_64-unknown-linux-gnu", "0.5.0"), Path::new("/w/rpm-tree"));
        assert!(spec.contains("\nVersion: 0.5.0\n") && spec.contains("\nRequires: libxkbcommon.so.0()(64bit)\n"));
        assert!(spec.contains("\nRequires: libasound.so.2()(64bit)\nRecommends:"), "{spec}");
        assert!(spec.contains("cp -a '/w/rpm-tree/usr' %{buildroot}/"));
        let spec = rpm_spec(&job("armv7-unknown-linux-gnueabihf", "0.5.0"), Path::new("/t"));
        assert!(spec.contains("\nRequires: libEGL.so.1\n"), "32-bit libraries carry no mark");
    }

    #[test]
    fn templates_and_the_packaged_files_agree() {
        let j = job("x86_64-unknown-linux-gnu", "0.5.0");
        let meta = fill(&read_text(&root().join("packaging/linux/pyrite.metainfo.xml")).unwrap(), &j);
        assert!(meta.contains("<release version=\"0.5.0\" date=\"2026-11-10\"/>"));
        assert!(meta.contains("<launchable type=\"desktop-id\">pyrite.desktop</launchable>"));
        let plist = fill(&read_text(&root().join("packaging/macos/Info.plist")).unwrap(), &j);
        assert!(!plist.contains("{{") && plist.contains(BUNDLE_ID));
        let nsi = read_text(&root().join("packaging/windows/pyrite.nsi")).unwrap();
        for define in ["${VERSION}", "${FILE_VERSION}", "${ARCH}", "${SRC}", "${OUT}"] {
            assert!(nsi.contains(define), "{define}");
        }
        let lines = wrap("a bb ccc dddd", 6);
        assert_eq!(lines, ["a bb", "ccc", "dddd"]);
    }
}
