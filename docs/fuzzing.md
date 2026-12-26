# Fuzzing

> **Last reviewed:** 2026-12-22 · **Last updated:** 2026-12-22 · **Change:** an hour of each target, `agents` added · **Target:** Obsidian 1.15.1

Pyrite reads text and bytes it did not write: a vault someone shared, a paste, a PDF, a program in the terminal. Each parser and layout that takes them is fuzzed with coverage guidance (libFuzzer through `cargo-fuzz`), in `fuzz/`. The crate is not part of the workspace and is never shipped: libFuzzer, its engine, is C++. `cargo xtask ci` doesn't run it; run it before a release and after touching a parser.

## Running

```sh
cd fuzz
nix shell nixpkgs#cargo-fuzz -c env RUSTC_BOOTSTRAP=1 cargo fuzz build --sanitizer none -O
nix shell nixpkgs#cargo-fuzz -c env RUSTC_BOOTSTRAP=1 cargo fuzz run --sanitizer none -O yaml -- \
  -max_total_time=3600 -timeout=10 -rss_limit_mb=3000 -fork=2
```

`--sanitizer none`: Pyrite has no `unsafe` in what is fuzzed, so AddressSanitizer would find little and slows the run; `RUSTC_BOOTSTRAP=1` lets the stable toolchain take cargo-fuzz's flags. A panic, a run over 10 s (a hang, a quadratic case) and a run over 3 GB are failures; libFuzzer writes the input to `fuzz/artifacts/<target>/`. Replay one with `target/…/release/<target> <file>`. `fuzz/corpus/`, `artifacts/` and `logs/` are not committed: seed a corpus from the docs and the demo vaults (notes, their formulas, diagrams and frontmatter).

## Targets

| Target | What it reads | What it checks beyond « no panic » |
|---|---|---|
| `markdown` | a note: parsed, every line rendered in each mode, links, tags, properties, formulas, diagrams | written back byte for byte (unless its line ends are mixed: Pyrite writes the first's); link spans on char boundaries |
| `yaml` | frontmatter | what Pyrite writes reads back the same value |
| `css` | a theme or snippet, a selector | |
| `math` | a formula, inline and displayed | |
| `mermaid` | a diagram: parsed, laid out, drawn | |
| `base` | a `.base` file, a formula evaluated over notes whose properties come from the input | |
| `base_rewrite` | a `.base` file Pyrite rewrites untouched | it reads back as the same YAML (keys' order, a view's default name and type, `and: x` as `and: [x]` aside) |
| `props_edit` | a note's frontmatter, a property added then one changed | the other properties keep their values |
| `canvas` | a `.canvas` file, its bounds and groups | |
| `query` | a search (operators, regular expressions, properties) | |
| `html_paste` | HTML on the clipboard, pasted as Markdown | |
| `pdf` | a PDF: pages, text, outline, the first page drawn | a panic hayro raises and Pyrite catches (`media::pdf`) is no failure |
| `agents` | a vault's `AGENTS.md` | what is left for the model defines no command |
| `keys` | Vim key notation (`.obsidian.vimrc`) | |
| `edit` | a note, then up to 40 editing commands chosen by the input | no command panics (libFuzzer aborts before `Session::run` could catch it); the note always reads back as written; undoing everything gives back the text |

## Found

- 2026-12-22, `props_edit` (an hour of each target): a property whose name ends in white space YAML keeps (a no-break space, `status : done` as French types it) was read as the one of the trimmed name, and with both in a note, a change to one was written over the other. Fixed: a name is cut as YAML cuts it, at spaces and tabs.
- 2026-12-15, `yaml`: properties came back changed when Pyrite rewrote the frontmatter (white space around values, `''` and `\"` within quotes, several-line texts a block can't keep). Fixed in `bef3f1d`.
- 2026-12-15, `base_rewrite`: a base rewritten after one change lost what Pyrite didn't read: a view's setting it couldn't make sense of, a formula that isn't a text, `formulas:` that isn't a map, views past the hundredth. Fixed: unchanged parts are written as read.
- 2026-12-15, `yaml` (the two-hour campaign): a value of line breaks only (`"\n"`) was written as an empty `|` block and read back empty; a `-` item or a `key:` with nothing after it, one level past the nesting limit, was read, though its written form (`- null`) was refused. Fixed.
- 2026-12-15, `markdown` (the two-hour campaign): a note that ends on its frontmatter's closing `---`, without a line break, got one when saved untouched. Fixed.
- 2026-12-15, `pdf`: `vello_common` 0.3 (hayro's rasterizer) panics in `snap_to_tile_coordinates` on some PDFs (an `unwrap` on an overflow). Pyrite catches it and shows the PDF as unreadable; to report upstream.

## The corpora, to prove a refactoring

The corpora fuzzing leaves in `fuzz/corpus/` go through nearly all the code of each reader. `crates/engine/src/answers.rs` (an ignored test) writes what the engine answers to each of them: run before and after a refactoring, the two folders must be the same ([refactoring.md](refactoring.md), R9).
