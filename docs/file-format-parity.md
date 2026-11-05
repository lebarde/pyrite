# File-format parity

> **Last reviewed:** 2026-10-21 · **Last updated:** 2026-11-04 · **Change:** minor (PDF: tables, tasks' boxes, callouts' icons) · **Target:** Obsidian 1.8.10

Every format Obsidian 1.8.10 reads or writes, and where Pyrite stands. Formats are implemented
from public specifications only. ✅ done · 🟡 partial · ❌ missing.

| Format | Read | Write | Round trip | Spec | Notes |
|---|---|---|---|---|---|
| Native (`.pyrite`, JSON) | ✅ | ✅ | lossless | this repo | internal snapshot format |
| Plain text (`.txt`) | ✅ | ✅ | lossy | — | formatting lost (warned) |
| Markdown (`.md` CommonMark / GFM) | 🟡 | ✅ | byte-exact | CommonMark 0.31.2 & GFM | one block per source line, verbatim; kinds derived (headings, quotes, lists, to-dos, fences); inline syntax rendered by `crates/render` (emphasis, links, embeds, tags, math, comments, footnotes and their definitions), GFM tables, callouts, code highlighting |
| Canvas (`.canvas`) | ✅ | ✅ | lossless (unknown fields kept) | JSON Canvas 1.0 | `engine::canvas`: text, file, link and group cards, edges with sides, ends, colours, labels; fractional coordinates rounded |
| Obsidian vault settings (`.obsidian/`) | ❌ | ❌ | — | — | not read; a folder with it is recognised as a vault by the picker. Pyrite keeps its own state in `.pyrite/` (appearance, themes, snippets) |
| Vault trash (`.trash/`) | — | ✅ | — | — | deleted notes are moved there (`Name 1.md` if taken), recoverable by hand |
| Attachments (images, PDFs in the vault) | 🟡 | ✅ | — | — | pictures (png, jpeg, gif, webp, bmp) shown in notes and on canvases; files added by `file.addAttachment` or dropped; PDFs and audio not shown yet |
| Notes changed outside Pyrite | ✅ | ✅ | — | — | detected by file stamps: a save never overwrites them (keep mine, the other, or both), clean open notes reload and the index follows when the window gets the focus back (`vault.refresh`); no live file watching yet |
| Earlier versions (file recovery) | ✅ | ✅ | — | — | snapshots on save (interval and history length settings) in the user's cache folder, `recovery/`; Open Local History, restore as an undoable edit; deleted notes go to `.trash/` |
| PDF (export) | — | 🟡 | — | ISO 32000-1 (PDF 1.7) | `file.exportPdf`: Reading-view typography, Liberation fonts embedded (CID TrueType, ToUnicode), STIX Two Math for formulas, Mermaid diagrams as vector paths, pictures alone on a line (PNG, JPEG, GIF, WebP, BMP; transparency as a soft mask), page numbers on request; tasks' boxes, bullets and callouts' icons drawn; tables on a grid (columns fitted to the page, cells wrapped, alignments kept) |
| YAML Frontmatter | 🟡 | 🟡 | byte-exact when unedited | YAML 1.2 spec | top-level `key: value` (quoted scalars, comments), flow `[a, "b, c"]` and `- item` lists; values are text, list, or kept as written (nested maps, block scalars, multi-line values: shown read-only, edited as YAML); untouched entries and comments are written back verbatim, edited ones keep their list style, a new list takes `- item` lines, and a value that would read as something else is quoted. Not a full YAML parser: anchors, aliases and keys holding a colon aren't understood |

## Save-path guarantees

Saves write a temporary sibling created exclusively, sync it, then rename it over the
destination: an error before the rename leaves the original untouched.

Not yet guaranteed: that the file on disk is still the one that was read. A save overwrites a
change made by another program since then ([gaps.md](gaps.md) #16).

## Lossless guarantee

An unedited note is written back byte for byte: line endings (LF or CRLF, from the first line
break), byte order mark, final newline, list markers and indentation, frontmatter. Pinned by
`unedited_notes_are_written_back_unchanged` and the `markdown_round_trip_is_byte_exact` proptest
(`crates/formats`), and end to end by `editing_one_line_keeps_every_other_byte_of_the_file`.
Known normalisation: a CRLF file with stray LF-only lines is written with CRLF throughout.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-11-05 | minor | Frontmatter: values typed, quoted when needed, order kept |
| 2026-11-04 | minor | PDF: tables on a grid |
| 2026-11-04 | minor | PDF: tasks' boxes, bullets and callouts' icons drawn |
| 2026-10-22 | minor | PDF: pictures, page numbers |
| 2026-10-22 | minor | Rendering: callouts, footnote definitions, code highlighting |
| 2026-10-21 | minor | Outside changes detected; file recovery |
| 2026-10-21 | minor | Outside changes (not detected, can be overwritten) and file recovery listed as missing |
| 2026-10-21 | minor | Canvas read and written, attachments shown, PDF export |
| 2026-10-20 | minor | Vault folders (`.obsidian/`, `.pyrite/`, `.trash/`) and attachments listed |
| 2026-10-20 | minor | G4.5: GFM tables rendered; inline syntax rendered |
| 2026-10-20 | minor | G4.1: lossless Markdown source (verbatim lines, source style, frontmatter merge) |
| 2026-10-17 | major | First version |
