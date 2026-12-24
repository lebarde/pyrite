# Rig

> **Last reviewed:** 2026-12-11 · **Last updated:** 2026-12-24 · **Change:** minor (a model asked not to think)

[Rig](https://github.com/0xPlaygrounds/rig) 0.47.2 (MIT) runs the assistant's loop: ask the model, hear the tools it wants, give their results back. **Adopted by the owner on 2026-12-11**, on one condition: a single crate knows it, `pyrite-harness-rig` ([how](README.md#what-is-built)).

## What is taken of it

| Level | Crates | What it is | In Pyrite |
|---|---|---|---|
| Models | `rig-core` | twenty providers behind one interface | yes, for OpenAI's format |
| The loop | `rig-agent`, without its default features | `AgentRun`, a state machine that neither waits nor connects | yes |
| The agent | `rig-ecs`, `rig-harness`, `plugins/` | a coding agent for the terminal, made of Bevy plugins | no: Bevy brings its own main loop |

Pyrite keeps for itself the conversation as it is saved (`Record`), the permissions and modes, and the tools over `&mut Session`. The network goes through Pyrite's `ureq`: no Tokio, no second HTTP client, no new C code.

## Why behind an interface

Rig had nine releases with changes between July and December 2026. The trial, compiled against other versions: 13 errors with 0.46, 26 with 0.44, and no public loop at all in 0.42. The saved form of its runs changed seven times in ten weeks.

So nothing of Rig's is saved, nor seen outside its crate. A question left waiting survives a change of version, or of engine: on resuming, Rig is started again from our records.

## Upgrading it

The version is exact (`=0.47.2`). Upgrade when there is something to gain: change `crates/harness-rig`, and run its tests (the port's rules, down to the bytes sent to a server on this machine).

## Limits

- **A model's hidden reasoning isn't kept** in the records. A hosted model that wants it back would lose it when a conversation is resumed; no conversation is yet.
- **A panic in Rig** becomes a failure of the model, in the chat; the rest of Pyrite goes on.
- **Rust 1.97.1** or later for the apps (the rest of Pyrite says 1.88).
- **Not thinking** is asked with `reasoning_effort: "none"` (a dream, a summary, a model that only thinks); a request refused with it is sent again without.
- **The web** has no engine: Rig compiles there, but the network remains to be written.
