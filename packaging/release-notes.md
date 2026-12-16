Pyrite is in **beta** (Linux and Android; Windows and macOS not yet tried by hand; iOS a preview): keep a copy of your notes. Its sources and everything below are MIT.

## Install

| System | File | How |
|---|---|---|
| Debian, Ubuntu, Mint… | `pyrite_*_amd64.deb` (`arm64`, `i386`, `armhf`, `riscv64`) | `sudo apt install ./pyrite_*.deb` |
| Fedora, openSUSE… | `pyrite-*.x86_64.rpm` (`aarch64`, `i686`, `armv7hl`, `riscv64`) | `sudo dnf install ./pyrite-*.rpm` |
| Any Linux | `Pyrite-*-x86_64.AppImage` (`aarch64`, `i686`, `armhf`) | make it executable, run it |
| Any Linux, FreeBSD | `pyrite-*-linux-*.tar.gz`, `pyrite-*-freebsd-x86_64.tar.gz` | unpack into `~/.local`, run `pyrite --install-desktop` for the menu |
| Windows 10 and 11 | `pyrite-*-windows-x86_64-setup.exe` (`aarch64`, `i686`) | run it; no administrator rights needed. Or the `.zip`: unpack, run `pyrite.exe` |
| macOS 11 and later | `Pyrite-*-macos-universal.dmg` | **not supported in this version** (not signed, never tried) |
| A browser | `pyrite-*-web.zip` | files to host; the vault stays in the browser |

Windows warns that the publisher is unknown: the files aren't signed yet (More info › Run anyway).

## How far each package was checked

Linux x86_64: installed and run on Debian 12, Ubuntu 24.04 and Fedora. Windows: the tests pass;
the window is being tried by hand. Everything else: the tests pass on that system, on a real
machine or emulated (armv7, riscv64). Details in `docs/packaging.md`.

## Check what you downloaded

```sh
sha256sum -c SHA256SUMS --ignore-missing
gh attestation verify <file> --repo <owner>/<repository>
```
