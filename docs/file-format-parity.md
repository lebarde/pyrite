# File-format parity

> **Last reviewed:** 2026-10-20 · **Last updated:** 2026-10-20 · **Change:** minor (vault folders listed) · **Target:** Obsidian 1.8.10

Every format Obsidian 1.8.10 reads or writes, and where Pyrite stands. Formats are implemented
from public specifications only. ✅ done · 🟡 partial · ❌ missing.

| Format | Read | Write | Round trip | Spec | Notes |
|---|---|---|---|---|---|
| Native (`.pyrite`, JSON) | ✅ | ✅ | lossless | this repo | internal snapshot format |
| Plain text (`.txt`) | ✅ | ✅ | lossy | — | formatting lost (warned) |
| Markdown (`.md` CommonMark / GFM) | 🟡 | ✅ | byte-exact | CommonMark 0.31.2 & GFM | one block per source line, verbatim; kinds derived (headings, quotes, lists, to-dos, fences); inline syntax rendered by `crates/render` (emphasis, links, embeds, tags, math, comments, footnotes), GFM tables |
| Obsidian Canvas (`.canvas`) | ❌ | ❌ | — | JSON canvas spec 1.0 | planned M6 |
| Obsidian vault settings (`.obsidian/`) | ❌ | ❌ | — | — | not read; a folder with it is recognised as a vault by the picker. Pyrite keeps its own state in `.pyrite/` (appearance, themes, snippets) |
| Vault trash (`.trash/`) | — | ✅ | — | — | deleted notes are moved there (`Name 1.md` if taken), recoverable by hand |
| Attachments (images, PDFs in the vault) | ❌ | ❌ | — | — | files are listed by the vault scan only when they are notes; embeds render as links |
| YAML Frontmatter | 🟡 | 🟡 | byte-exact when unedited | YAML 1.2 spec | top-level `key: value`, inline `[a, b]` and `- item` lists; untouched entries and comments are written back verbatim, edited ones keep their list style; nested maps are kept but not editable |

## Save-path guarantees

Saves write a temporary sibling created exclusively, sync it, then rename it over the
destination: an error before the rename leaves the original untouched.

## Lossless guarantee

An unedited note is written back byte for byte: line endings (LF or CRLF, from the first line
break), byte order mark, final newline, list markers and indentation, frontmatter. Pinned by
`unedited_notes_are_written_back_unchanged` and the `markdown_round_trip_is_byte_exact` proptest
(`crates/formats`), and end to end by `editing_one_line_keeps_every_other_byte_of_the_file`.
Known normalisation: a CRLF file with stray LF-only lines is written with CRLF throughout.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-20 | minor | Vault folders (`.obsidian/`, `.pyrite/`, `.trash/`) and attachments listed |
| 2026-10-20 | minor | G4.5: GFM tables rendered; inline syntax rendered |
| 2026-10-20 | minor | G4.1: lossless Markdown source (verbatim lines, source style, frontmatter merge) |
| 2026-10-17 | major | First version |
