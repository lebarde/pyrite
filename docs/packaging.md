# Packaging and releases

> **Last reviewed:** 2026-11-10 · **Last updated:** 2026-12-27 · **Change:** what is published is optimized as one piece, `nix build` and a build of one's own are not · **Target:** Obsidian 1.8.10

How Pyrite becomes files people install (#10, the owner's list of
2026-11-04). One command makes every
package, the same on a developer's machine and on GitHub's: `cargo xtask package`. Two workflows
run it there: [ci.yml](../.github/workflows/ci.yml) tests every system, and
[release.yml](../.github/workflows/release.yml) makes a release's packages.

## What is made

Each package says how far it was checked: **by hand** (someone used it), **in containers**
(installed and run on clean distributions, the window opened on a virtual screen), **tests in
CI** (the workspace's tests pass on that system, on a real machine or under QEMU), **built**
(nothing has run it yet).

| System | Processor | Files | Built on | Checked |
|---|---|---|---|---|
| Linux | x86_64 | `.tar.gz`, `.deb`, `.rpm`, `.AppImage` | GitHub, Ubuntu 22.04 | in containers (Debian 12, Ubuntu 24.04, Fedora; 2026-11-10) |
| Linux | aarch64 (ARM 64-bit) | `.tar.gz`, `.deb`, `.rpm`, `.AppImage` | GitHub, Ubuntu 22.04 on ARM | tests in CI |
| Linux | i686 (x86 32-bit) | `.tar.gz`, `.deb`, `.rpm`, `.AppImage` | GitHub, Ubuntu 22.04 (multilib) | tests in CI |
| Linux | armv7 (ARM 32-bit) | `.tar.gz`, `.deb`, `.rpm`, `.AppImage` | GitHub, cross-compiled | tests in CI, under QEMU |
| Linux | riscv64 | `.tar.gz`, `.deb`, `.rpm` (no AppImage runtime exists) | GitHub, cross-compiled | tests in CI, under QEMU |
| FreeBSD | x86_64 | `.tar.gz` | GitHub, a FreeBSD 14.3 virtual machine | tests in CI |
| Windows | x86_64, aarch64, i686 | `.zip` (portable), `-setup.exe` (installer) | GitHub, Windows (ARM for aarch64) | tests in CI; the installer tried under Wine; the window not yet by hand |
| macOS | Apple Silicon and Intel, one app | `.dmg` | GitHub, macOS | tests in CI; **not supported in this version**: nobody has run it |
| iOS and iPadOS | arm64 (iPhone, iPad) | `-ios.ipa` (unsigned, for sideloading) | GitHub, macOS | builds in CI; **not signed**: the user signs it with a free Apple ID ([ios.md](ios.md)); not yet installed on a device |
| Web | wasm32 | `-web.zip` (files to host) | GitHub | run in Chromium (2026-11-06) |
| Sources | — | `-src.tar.gz`, `-src.zip` | GitHub, `git archive` | — |

Every release also holds `SHA256SUMS` and GitHub's attestations, which prove that a file was
built by this repository's workflow (`gh attestation verify FILE --repo OWNER/REPO`).

### What each package holds

- **Linux and FreeBSD**: `pyrite` and `pyrite-cli` in `bin/`; the menu entry
  ([packaging/linux/pyrite.desktop](../packaging/linux/pyrite.desktop), the one
  `pyrite --install-desktop` writes, a test keeps them equal); the icon as SVG and PNG (16 to 512);
  the description software centres show ([AppStream](../packaging/linux/pyrite.metainfo.xml));
  both programs' Bash completion; the read-me, the licence, the attributions and the fonts'
  licences. The `.tar.gz` holds the tree under one folder: unpacked into `~/.local`, it is
  installed.
- **`.deb`**: depends on the C library the program asks for (read from the program), `libgcc-s1`,
  `libxkbcommon0`, `libegl1 | libgl1` and the sound output's ALSA library (`libasound2t64 |
  libasound2`, linked into the program to play sounds); recommends the Wayland and X11 libraries and the desktop
  portal (the window opens them while it runs, so no tool finds them in the program).
- **`.rpm`**: asks for the same libraries by file (`libxkbcommon.so.0()(64bit)`, `libasound.so.2`…),
  which every RPM distribution provides under its own package names; the C library is found by
  `rpmbuild`.
- **Sound**: the program plays sounds through ALSA's C library on Linux and the BSDs (`cpal`,
  the owner's decision of 2026-11-22), so building it needs that library's headers for the
  target (`libasound2-dev`, `alsa-lib` on FreeBSD). The i686, armv7 and riscv64 packages are
  built on another processor's machine, which lacks them: `cargo xtask package --no-sound`
  builds them without sound (`--no-default-features`), and they don't ask for the library.
- **Video**: videos play through the system's FFmpeg programs (`ffmpeg`, `ffprobe`), run while a
  video plays: nothing is linked, so the build needs nothing more. The `.deb` recommends `ffmpeg`,
  the `.rpm` `/usr/bin/ffmpeg` and `/usr/bin/ffprobe`; without them a video says FFmpeg is
  needed and still opens in the system's program. Packages built without sound play no video.
- **AppImage**: one file, made executable and run; it carries the AppImage runtime (see the tools
  below). It doesn't add itself to the menu.
- **Windows installer** ([packaging/windows/pyrite.nsi](../packaging/windows/pyrite.nsi)): for the
  user who runs it, no administrator rights, in `%LOCALAPPDATA%\Programs\Pyrite`; a Start menu
  entry, `pyrite://` links, Settings › Apps to uninstall (notes are never touched). Silent with
  `/S`. In the system's language among thirty.
- **macOS**: `Pyrite.app` (both processors in one program, `lipo`), signed ad hoc, not by a
  developer: Gatekeeper refuses it until it is allowed in System Settings › Privacy & Security.

## Making packages

On a machine of the target's system (or GitHub's), with the format's tool installed:

```sh
cargo xtask package                                  # this machine's formats
cargo xtask package --target aarch64-unknown-linux-gnu --formats deb,tar
cargo xtask package --formats source                 # the sources at HEAD
cargo xtask package --help
```

The packages land in `target/dist/`. The work folder `target/package/<target>/` keeps each
package's tree to look at.

On NixOS the programs are linked against Nix's C library and run on NixOS only, so
`cargo xtask package` refuses to package them for Linux. Build in a container of the oldest
distribution to support instead, as CI does:

```sh
docker run --rm -v "$PWD":/src:ro -v /tmp/pyrite-dist:/out ubuntu:22.04 bash -c '
  apt-get update && apt-get install -y curl build-essential git dpkg-dev rpm zip &&
  curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal && . ~/.cargo/env &&
  git config --global --add safe.directory /src && cd /src &&
  CARGO_TARGET_DIR=/tmp/build cargo xtask package --formats tar,deb,rpm --out /out'
```

### How far it is optimized

| Build | Settings | `pyrite`, without symbols |
|---|---|---|
| the Release workflow | `lto = "fat"`, one unit of code (set at the top of [release.yml](../.github/workflows/release.yml)) | 63 MB |
| `cargo build --release`, `cargo xtask package`, `nix build` | `Cargo.toml`'s `[profile.release]`: `lto = "thin"`, 16 units | 73 MB |

Both are as fast in `cargo xtask bench`. The first takes much longer to build (on a Ryzen 9 9900X, 8 minutes for
Pyrite's own crates and the two programs, where `nix build` takes a little over one), so it is kept for what is
published. Its last step takes 3.8 GB of memory: `cargo xtask package` builds the two programs one after the other,
as both at once take 6, too near what GitHub's Mac (7) and its FreeBSD machine (6) have. To have it on one's own machine:
`CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1` before `cargo build --release` or `cargo xtask
package`. `nix build` doesn't see the variables of the shell.

### NixOS

NixOS itself has `nix build` ([flake.nix](../flake.nix)). Its compiler comes from the nixpkgs
locked in `flake.lock`, which `nix flake update nixpkgs` renews. A Rust that a distribution built on
an older LLVM can stop at `candle-core` with « intrinsic signature mismatch »: Rust 1.99 on LLVM 21
does, on LLVM 23 it builds (`rustc -vV` tells which).

### The tools

The tools build the packages; none is a dependency of Pyrite.

| Tool | Licence | Used for | Goes into the package |
|---|---|---|---|
| `tar`, `gzip`, `zip`, `git` | GPL / Info-ZIP | archives | no |
| `dpkg-deb` | GPL-2.0+ | `.deb` | no |
| `rpmbuild` | GPL-2.0+ | `.rpm` | no |
| `appimagetool` 1.9.1 | MIT | AppImage | no |
| AppImage runtime 20251108 | MIT, with libfuse (LGPL-2.1+) and squashfuse (BSD) inside | AppImage | **yes**: every AppImage starts with it |
| NSIS 3 (`makensis`) | zlib/libpng, LZMA public domain | Windows installer | **yes**: its installer stub |
| `lipo`, `codesign`, `hdiutil` | Apple's, on macOS | `.dmg` | no |

`appimagetool` and the runtime are downloaded at pinned versions and checked by their SHA-256
([packaging/linux/appimage-tools.sh](../packaging/linux/appimage-tools.sh)).

## Making a release

1. Change `version` in `Cargo.toml`'s `[workspace.package]` (the packages, the flake and the programs' `--version` all read it), and add the release's line to the [CHANGELOG](../CHANGELOG.md).
2. `cargo xtask ci`, commit, push.
3. Tag, and push that tag alone: `git tag -a v0.7.5 -m 0.7.5 && git push github v0.7.5` (`github` being the remote on GitHub). Older tags go all in one push: GitHub starts no workflow for a push of more than three tags, where one tag at a time would make a release of each.
4. The Release workflow builds everything (about an hour), checks that the tag is the version, and publishes the release « Pyrite v0.7.5 ». Its text comes from `cargo xtask release-notes` ([xtask/src/release_notes.rs](../xtask/src/release_notes.rs)): [packaging/release-notes.md](../packaging/release-notes.md) (how to install, what was checked), then « What's Changed », one line per commit since the previous tag with its author's GitHub name, and « Full Changelog », the comparison of the two tags. GitHub shows the authors named there under « Contributors », with their pictures. The release is marked the latest.
5. To change it afterwards: `gh release edit v0.7.5 --notes-file notes.md`; to take it back, `gh release delete v0.7.5` (the tag stays).

Actions › Release › Run workflow builds all the packages without a release, to try them: they are
in the run's artifacts.

## Not done yet

- **Signing**: Windows (SmartScreen warns about an unknown publisher) and macOS (Developer ID and
  notarization, 99 $ a year): the owner's decision.
- **Stores and channels**: Flathub (it needs a reverse-DNS application id, `fr.garamond.Pyrite`, which renames the desktop entry: the owner's decision), the AUR, Gentoo (an ebuild
  with its crates listed), nixpkgs, winget, Homebrew; FreeBSD's ports.
- **Windows**: the programs carry no icon of their own (the Start menu entry and the window have
  it); `pyrite-cli` isn't put on the `PATH`; the Recycle Bin (#28).
- **macOS**: `pyrite://` links (macOS hands them over as events, which the window doesn't read);
  the bundle id is `fr.garamond.pyrite` (the owner's domain, 2026-11-12, as on Android).
- **Web**: hosting on GitHub Pages.
- **Android**: its APK has its own command, `cargo xtask android` ([android.md](android.md)).
- **iOS and iPadOS**: `cargo xtask ios --device --release` builds and packs the `.ipa` (the release workflow's `ios` job); no Apple account signs it ([ios.md](ios.md)).
