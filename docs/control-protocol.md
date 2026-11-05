# Control protocol

> **Last reviewed:** 2026-10-22 · **Last updated:** 2026-10-22 · **Change:** minor (parameter schemas) · **Target:** Obsidian 1.8.10

Start a control channel: `pyrite-cli serve --control 7981` (headless) or the desktop app with
`--control 7981`. It listens on `127.0.0.1` only. Send one JSON object per line with the key;
each gets one reply line:

```json
{"id": 1, "key": "…", "method": "engine.execute", "params": {"command": "text.insert", "params": {"text": "Hello"}}}
{"id": 1, "ok": true, "result": {"caret": {"block": 0, "off": 5}}}
```

Errors come back as `{"id": …, "ok": false, "error": "message"}`. A failed command leaves the
document unchanged. A command's parameters follow its JSON Schema (`engine.commands`): an
unknown parameter or one of the wrong type is an error naming it
(`bad parameters: unknown parameter `txt`; accepted: `text``).

## Keys

The server writes a random 256-bit key (hex) to `<profile>/control-key.local-<port>` (mode
0600 on Unix) and removes it on exit. `<profile>` is `PYRITE_PROFILE_DIR` if set, else
`~/.config/pyrite` (Linux), `~/Library/Application Support/Pyrite` (macOS),
`%APPDATA%\Pyrite` (Windows). Send it as `"key"` with every request, or once with
`{"method": "auth", "key": "…"}`. A wrong key, invalid JSON or a line over 1 MiB closes the
connection; a connection must authenticate within 30 s.

## Methods

| Method | Params | Result |
|---|---|---|
| `engine.execute` | `command`, `params` | the command's result |
| `engine.batch` | `steps: [{command, params}]` | the results; stops at the first error |
| `engine.commands` | — | every command: id, label, location, default shortcut (`hotkeys.list`: the key it has now), `params` (summary), `schema` (JSON Schema of its parameters), example |
| `engine.parity` | — | catalog coverage |
| `document.inspect` | — | blocks, selection, undo list |

Any other method name is a command id: `{"method": "format.bold"}` works. With the desktop
app, requests are answered on the window's thread, so the window shows what the agent does.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-22 | minor | R3: `schema` in `engine.commands`; unknown or mistyped parameters are errors |
| 2026-10-20 | minor | Reviewed against the code: still accurate; desktop threading noted |
| 2026-10-17 | major | First version |
