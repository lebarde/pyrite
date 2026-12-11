# Rig, tried

> **Last reviewed:** 2026-12-11 · **Last updated:** 2026-12-11 · **Change:** major (first version)

The trial the [specification](README.md) asked for before writing Longe's core, with [Rig](https://github.com/0xPlaygrounds/rig) 0.47.2 (MIT). The code is `crates/assistant`, on the branch `essai/rig`; no application uses it yet.

**Result: Rig's agent loop is the core this specification describes. Proposed: take it, and don't write ours.**

## Rig is three things

| Level | Crates | What it is | For Pyrite |
|---|---|---|---|
| Models | `rig-core` | twenty providers behind one interface | yes |
| **The loop** | `rig-agent`, without its default features | `AgentRun`, a state machine that neither waits nor connects; it says "call the model", "run these tools", "done" | **yes: the one to take** |
| The agent | `rig-ecs`, `rig-harness`, `plugins/` | a coding agent for the terminal, like Claude Code, made of Bevy plugins | no: Bevy brings its own main loop; Linux and macOS only |

An application already in Bevy could take `rig-ecs` directly. `plugins/rig-acp` serves ACP, but for Rig's own coding agent: an assistant of ours in Zed is still ours to write.

## What was measured

| | |
|---|---|
| Our code | 353 lines for the loop and its permissions, 127 for the network, 113 for four tools; 155 of tests |
| Tests | 6, with a scripted model: a change waits for a yes; a question survives a restart; Plan refuses; Auto asks before going outside; stopping closes the open call; junk parameters |
| Real models | through SoloLM, `gemma4:12b` and `qwen4:35b-a3b`: both read a made-up vault, answered, and edited a note after a yes, at the first try |
| Slowest frame | 12 ms, on that vault of three notes (reading it again after an edit) |
| Dependencies | 55 more entries in `Cargo.lock`; no Tokio, no second HTTP client, no new C code: the network goes through Pyrite's `ureq` |
| Size | a program with the engine alone: 33.9 MB, 37.9 MB with the assistant |
| Web | compiles for `wasm32-unknown-unknown`; the network there remains to be written |
| Rust | 1.97.1 or later (Pyrite says 1.88) |

Not tried: Android, the window, a hosted model, a long conversation.

## What it gives, what it lacks

| The specification wants | In Rig |
|---|---|
| a core that decides and does nothing | `AgentRun` |
| each tool says what it risks | `ToolAnnotations`, in MCP's words; optional, and severe when left out |
| a question that can wait for days | the run is saved and resumed whole |
| a call always has a result, even cancelled (R1) | `canonical_history` |
| OpenAI's and Anthropic's formats | yes, and eighteen others |
| **permissions, modes, "always allow"** | the hooks only: ours, about fifty lines |
| **foreign text is suspect** | no |
| **tools over `&mut State`, frame by frame** | ours, in `Assistant` |
| **an interface that stays** | no, see below |

## The price: it moves

Nine releases with changes between July and December 2026. The same trial, compiled against other versions:

| Rig | Date | Errors |
|---|---|---|
| 0.47.0 | 2026-11-20 | none |
| 0.46.0 | 2026-10-31 | 13, of which 10 in the network's 127 lines and 3 at one call of the loop |
| 0.44.0 | 2026-10-07 | 26 |
| 0.42.0 | 2026-08-17 | the public state machine isn't there |
| the development version | 2026-12-11 | 4, all in the network |

`AgentRun` has been public for ten weeks, and its saved form changed from 1 to 7 in that time: **a question left waiting is lost when Rig is upgraded.** The messages are kept apart for that reason; whether they survive an upgrade wasn't tried.

So: one crate knows Rig, at an exact version (`=0.47.2`), upgraded when there is something to gain, not at each release. If Rig stopped, what we would have to write is this specification's core.

## Proposed

1. Rig's loop replaces `longe`, `longe-http` and their formats (L0, most of L1). [interface.md](interface.md) stays as the interface of *our* layer.
2. That layer begins as `pyrite-assistant`. It becomes a crate of its own when Rustick wants it, not before: `Assistant<S>` already knows nothing of Pyrite.
3. [pyrite.md](pyrite.md) doesn't change, but for the crate it names.

## Limits of the trial

- `edit_note` refuses a note open in the window, where the edit must go through its undo, and reads the whole vault again after an edit.
- A note read isn't marked as foreign text.
- `cargo xtask layers` doesn't yet check that one crate alone knows Rig.
