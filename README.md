# Pyrite

**A fast, open-source, clean-room application in pure Rust, with the workflow of Obsidian 1.15.1.**

> Stage: **alpha**, a new version in preparation · [Roadmap](ROADMAP.md) · [Changelog](CHANGELOG.md) ·
> [Where we fall short](docs/gaps.md) · [Feature checklist](docs/parity-checklist.md)

## Why Pyrite

- **Familiar.** The menus and behaviour of Obsidian 1.15.1, observed and pinned by tests, with keyboard shortcuts of its own.
- **Your files.** Plain Markdown in a folder, saved byte for byte: Pyrite never rewrites what you
  didn't edit. Deleted notes go to the vault's `.trash/`.
- **Fast.** Native Rust, no browser engine; the editor paints a frame in well under a millisecond
  for typical notes, and stays within a frame on very large vaults ([measurements](docs/performance.md)).
- **Everywhere (goal).** One Rust codebase for Linux, FreeBSD, Windows, macOS and the web;
  packages for each ([docs/packaging.md](docs/packaging.md)); today it is run on Linux and in a
  browser, Windows is being tried, macOS isn't supported yet ([gaps.md](docs/gaps.md) #10).
- **Built for agents.** Every action is a command with an id: the same commands drive the UI,
  the shortcuts, the command palette, a CLI, a JSON control channel and an MCP server.
- **Never loses your work.** No panic paths, atomic saves, a guard that restores the document;
  a note changed by another program while open is never overwritten.
- **Yours to style.** Themes and snippets in CSS ([docs/theming.md](docs/theming.md)).
- **Open.** [MIT](LICENSE); every asset original or openly licensed ([ATTRIBUTION.md](ATTRIBUTION.md)).

## Install

A release's page on GitHub holds the packages: `.deb`, `.rpm`, AppImage and an archive for Linux
(x86_64, ARM, x86 32-bit, RISC-V), an archive for FreeBSD, an installer and a portable `.zip` for
Windows, a `.dmg` for macOS (not supported in this version), the web app and the sources. How
far each was checked, and how to make them: [docs/packaging.md](docs/packaging.md).

## Quick start

```sh
cargo run -p pyrite -- --vault ~/Notes        # the desktop app on a folder of notes
cargo run -p pyrite                           # then: the last vault opened (--vault-here: this folder)
cargo run -p pyrite -- .                      # the vault this folder is in, else this folder as a temporary vault
cargo run -p pyrite -- --sample               # or on the sample note
cargo run -p pyrite -- --install-desktop      # Linux: menu entry and icon (GNOME/Wayland shows it then)
cargo run -p pyrite-cli -- run --sample --cmd document.inspect
cargo run -p pyrite-cli -- convert notes.txt notes.pyrite
cd apps/pyrite-web && trunk serve              # the web app (a vault kept in the browser)
```

On NixOS, the windowing libraries are opened at run time and a cargo build finds them only in a
shell that provides them: `nix develop` gives that shell; `nix build` makes a Pyrite that finds
them alone, for the applications menu (`result/bin/pyrite --install-desktop`, again after each
build: the entry names that build).

Bash completes both programs. After a cargo build, add `source <(pyrite --completions bash)` to `~/.bashrc`, and the same for `pyrite-cli`, with the programs on your `PATH`. The package made by `nix build` holds `pyrite-cli` and the two scripts, which Bash finds once the package is installed (`nix profile install`, `environment.systemPackages`).

## For agents

```sh
claude mcp add pyrite -- pyrite-cli mcp --read-root ~/work --write-root ~/work/out
```

Tools: `list_commands`, `execute`, `batch`, `get_text`, `inspect_document`, `open_document`,
`save_document`. See [docs/mcp.md](docs/mcp.md) and [docs/control-protocol.md](docs/control-protocol.md).

## Architecture

New here? [A tour of the code](docs/tour.md) follows a key press from the window to the disk.

See [docs/architecture.md](docs/architecture.md). `cargo xtask ci` runs formatting, clippy,
tests, asset attribution, layering, docs, translations, parity and wasm checks. Contributor and agent
instructions: [AGENTS.md](AGENTS.md).

## Licence

[MIT](LICENSE). Assets keep their own open licences, listed in [ATTRIBUTION.md](ATTRIBUTION.md).

<sub>Obsidian is a trademark of its owner. Pyrite is an independent project, not affiliated
with or endorsed by it; the name is used only to describe the workflow Pyrite is compatible with.</sub>
