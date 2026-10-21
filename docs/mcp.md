# MCP server

> **Last reviewed:** 2026-10-20 · **Last updated:** 2026-10-21 · **Change:** minor (recent vaults) · **Target:** Obsidian 1.8.10

Pyrite speaks the Model Context Protocol over stdio, so agents can create and edit documents.

```sh
pyrite-cli mcp                                             # headless session, in the last vault opened
pyrite-cli mcp --vault ~/Notes                             # in this vault (--no-vault: none)
pyrite-cli mcp --read-root ~/work --write-root ~/work/out  # confined
claude mcp add pyrite -- pyrite-cli mcp
```

## Tools

| Tool | Does |
|---|---|
| `list_commands` | every command with its params and an example |
| `execute` | one command (`command`, `params`) |
| `batch` | several commands; stops at the first error and names the step |
| `get_text`, `inspect_document` | read the document to check the work |
| `open_document`, `save_document` | files, inside the roots when confined |

## What an agent can drive

Every command of the registry (`list_commands` lists them with their parameters and an
example), so everything the desktop app does. Some useful families:

| Family | Examples |
|---|---|
| Vault | `vault.open`, `vault.recent` / `vault.openLast` (the vaults opened lately), `vault.tree`, `vault.browse`, `file.new` (creates `Untitled.md`), `file.open`, `file.rename`, `file.delete` (to `.trash/`) |
| Editing | `text.insert`, `select.text`, `format.*`, `find.replace`, `edit.copy` / `edit.paste` (the session's clipboard) |
| Links | `link.insertWikilink`, `link.followLink`, `link.showBacklinks`, `nav.quickSwitcher` |
| Looks | `appearance.setTheme` (CSS in), `appearance.setAccentColor` / `setFontSize` / `setFont`, `appearance.inspect` (computed style and variables out), `appearance.checkTheme` (errors and warnings), `appearance.vocabulary` (what a theme can select), `document.render` (how lines render) |

## Confining file access

With `--read-root` / `--write-root`, every file a command reads must lie inside the read root
and every file it writes inside the write root (paths made absolute and links followed first).
A root left out grants none of its access. A confined session opens only the vault given with
`--vault` and neither reads nor changes the user's list of recent vaults. A refused path is an ordinary tool error the agent
can read and correct.

## Naming the agent

`--author "Agent (copyedit)"` records the agent's name on its changes so reviewers can tell
them from people's.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-21 | minor | The session starts in the last vault opened; `--vault` |
| 2026-10-20 | minor | T1–T4: theme settings, vocabulary, checkTheme warnings |
| 2026-10-20 | minor | What an agent can drive: vault, editing, links, looks |
| 2026-10-17 | major | First version |
