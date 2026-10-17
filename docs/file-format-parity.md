# File-format parity

> **Last reviewed:** 2026-10-17 · **Last updated:** 2026-10-17 · **Change:** major (first version) · **Target:** Obsidian 1.8.10

Every format Obsidian 1.8.10 reads or writes, and where Pyrite stands. Formats are implemented
from public specifications only. ✅ done · 🟡 partial · ❌ missing.

| Format | Read | Write | Round trip | Spec | Notes |
|---|---|---|---|---|---|
| Native (`.pyrite`, JSON) | ✅ | ✅ | lossless | this repo | |
| Plain text (`.txt`) | ✅ | ✅ | lossy | — | formatting lost (warned) |
| Obsidian 1.8.10's format | ❌ | ❌ | | public spec: … | gap #4 |

## Save-path guarantees

Saves write a temporary sibling created exclusively, sync it, then rename it over the
destination: an error before the rename leaves the original untouched.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-17 | major | First version |
