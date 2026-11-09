# Pyrite

**A fast, open-source, clean-room application in pure Rust, with the workflow of Obsidian 1.8.10.**

> Stage: **alpha** (the owner's call, 2026-11-04), on the way to beta · [Roadmap](ROADMAP.md) ·
> [Where we fall short](docs/gaps.md) · [Feature checklist](docs/parity-checklist.md)

## Why Pyrite

- **Familiar.** The menus, shortcuts and behaviour of Obsidian 1.8.10, observed and pinned by tests.
- **Your files.** Plain Markdown in a folder, saved byte for byte: Pyrite never rewrites what you
  didn't edit. Deleted notes go to the vault's `.trash/`.
- **Fast.** Native Rust, no browser engine; the editor paints a frame in well under a millisecond
  for typical notes (first measurements in the [roadmap](ROADMAP.md); benchmarks to come).
  Opening large vaults is still slow (a known bug: [gaps.md](docs/gaps.md) #15).
- **Everywhere (goal).** One Rust codebase for Linux, macOS, Windows and the web; today it is
  built and run on Linux, and the core compiles for WebAssembly.
- **Built for agents.** Every action is a command with an id: the same commands drive the UI,
  the shortcuts, the command palette, a CLI, a JSON control channel and an MCP server.
- **Never loses your work.** No panic paths, atomic saves, a guard that restores the document.
  Not yet: protection against a note changed by another program while open
  ([gaps.md](docs/gaps.md) #16).
- **Yours to style.** Themes and snippets in CSS ([docs/theming.md](docs/theming.md)).
- **Open.** MIT OR Apache-2.0; every asset original or openly licensed ([ATTRIBUTION.md](ATTRIBUTION.md)).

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
tests, asset attribution, layering, docs, parity and wasm checks. Contributor and agent
instructions: [AGENTS.md](AGENTS.md).

## Licence

Dual-licensed under MIT or Apache-2.0, at your option. Assets keep their own open licences,
listed in [ATTRIBUTION.md](ATTRIBUTION.md).

<sub>Obsidian 1.8.10 is a trademark of its owner. Pyrite is an independent project, not affiliated
with or endorsed by it; the name is used only to describe the workflow Pyrite is compatible with.</sub>
