# File-format parity

> **Last reviewed:** 2026-10-17 · **Last updated:** 2026-10-17 · **Change:** major (first version) · **Target:** Obsidian 1.8.10

Every format Obsidian 1.8.10 reads or writes, and where Pyrite stands. Formats are implemented
from public specifications only. ✅ done · 🟡 partial · ❌ missing.

| Format | Read | Write | Round trip | Spec | Notes |
|---|---|---|---|---|---|
| Native (`.pyrite`, JSON) | ✅ | ✅ | lossless | this repo | internal snapshot format |
| Plain text (`.txt`) | ✅ | ✅ | lossy | — | formatting lost (warned) |
| Markdown (`.md` CommonMark / GFM) | 🟡 | 🟡 | lossy | CommonMark 0.31.2 & GFM | currently plain blocks |
| Obsidian Canvas (`.canvas`) | ❌ | ❌ | — | JSON canvas spec 1.0 | planned M6 |
| YAML Frontmatter | ❌ | ❌ | — | YAML 1.2 spec | planned M4 |

## Save-path guarantees

Saves write a temporary sibling created exclusively, sync it, then rename it over the
destination: an error before the rename leaves the original untouched.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-17 | major | First version |
