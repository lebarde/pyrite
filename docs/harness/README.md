# Pyrite's AI harness

> **Last reviewed:** 2026-12-24 · **Last updated:** 2026-12-24 · **Change:** minor (every step of the arc built: long conversations, editors, the dream)

The assistant in Pyrite's chat, and the harness under it. The origin is the owner's note of 2026-12-10.

**Built:** the chat in the right panel, which reads the vault's notes, changes them as its mode lets it, follows the vault's `AGENTS.md` and takes `/` commands ([pyrite.md](pyrite.md#the-vaults-instructions-and-its-commands)), over [Rig](rig.md), which one crate alone knows ([below](#what-is-built)); long conversations summed up; [the same assistant in an editor](pyrite.md#in-an-editor-pyrite-cli-acp), over the Agent Client Protocol; [the dream](pyrite.md#the-dream-and-the-review-list), whose proposals the person reviews. **Left:** what is the owner's to choose ([pyrite.md](pyrite.md#left-to-the-owner)).

The rest of this page and [interface.md](interface.md) are the **specification written before**, for a harness of our own named *Longe*. Its ideas are the ones built; its crates, its formats and its milestones L0 and L1 gave way to Rig. What isn't built yet (WASM, other hosts, ACP for other applications) still stands as a plan.

## What is built

```mermaid
flowchart TB
    P["apps/pyrite, pyrite-android<br/>choose the engine"] --> UI["ui (L6)<br/>the chat's panel"]
    E["Zed, or another editor"] -->|"Agent Client Protocol"| C["apps/pyrite-cli acp<br/>chooses the engine"]
    C --> A
    C --> HR
    P --> HR
    UI --> A["pyrite-assistant (L5)<br/>Pyrite's tools, the dream, the door to editors"]
    A --> H["pyrite-harness (L4)<br/>conversation, permissions,<br/>and the <b>port</b>: trait Agent"]
    HR["pyrite-harness-rig (L5)<br/>the only one that knows Rig"] -->|"fits"| H
    HR --> M["Model: Ollama, SoloLM…"]
```

The dependency is turned round: the harness says what it needs of an engine (`Agent`: `start`, `poll`, `result`, `stop`), and Rig is fitted to it. To change engines, write another crate that fits the port, make it pass `pyrite_harness::testing::check`, and name it in the two apps.

| What | Where | Who checks |
|---|---|---|
| `rig*` is named by `pyrite-harness-rig` alone | `xtask/src/layers.rs`, `CONFINED` | `cargo xtask layers` |
| `pyrite-harness-rig` is named by the apps alone | `xtask/src/layers.rs`, `PLUGS` | `cargo xtask layers` |
| the harness doesn't know Pyrite, nor the engine (`pyrite-engine`) the harness | both at L4 | `cargo xtask layers` |
| any engine keeps the same rules | `crates/harness/src/testing.rs` | `cargo test` (a scripted engine, and Rig against a local server) |

## What it is

Longe gives an application an assistant: it talks with a model, lets it use what the application can do, asks the person before anything risky, and remembers the conversation. The application keeps its own state, its own interface and its own files.

It is made for **applications written with a coding agent**. Today such an application gets its AI features as a few hundred lines of improvised code: a loop over an HTTP call, tools run without asking, a key in the source, no test. Longe replaces that code. So its documentation has two readers, the person, and the coding agent that does the integration.

**The promise, which we can measure:** given an application and one prompt ("add an assistant with Longe"), a coding agent ends with a working assistant and a passing test, without needing a model's key. Milestone L3 measures it.

## What it is not

- **Not a coding agent.** Claude Code, OpenCode and Codex are, and improve every month. Longe has no shell and no code search in its core.
- **Not a framework.** It doesn't own the application's main loop, its threads or its data.
- **Not a plugin system**, not a server, not an account.

## Five rules

1. **Longe decides, the application does.** The core opens no connection and no file, starts no thread and reads no clock. It says what it wants next ("run this tool", "ask this"); the application does it and answers. That is why one core runs in a window's frame loop, a server, a telephone and a browser.
2. **Your state stays yours.** A tool is a function over `&mut YourState`, run on your thread, when you say. No `Arc<Mutex<…>>` around the application to please the assistant.
3. **Each tool says what it risks.** The `Effect` is a required argument: changes nothing, can be undone, cannot be undone, reaches outside. Permissions follow from it, so that a hasty integration is still a safe one.
4. **A conversation is a list of records.** Saving is writing them, resuming is reading them, a test compares them. A question nobody has answered is one of them: it can wait a second or three days.
5. **The host speaks to the person.** Longe gives values (`Stop::TooManySteps`), never sentences. Pyrite speaks 52 languages; Longe knows none.

## One core, three doors

```mermaid
flowchart LR
    R["Rust application<br/>(Pyrite, Rustick)"] -->|"crate"| C
    J["Web application<br/>(JavaScript)"] -->|"WASM"| C
    E["Editor (Zed, JetBrains)<br/>or any language"] -->|"ACP, a process"| C
    C["Longe's core<br/>decides, does nothing"] -->|"HTTP request to send"| M["Model: SoloLM, Ollama,<br/>Claude, OpenAI…"]
    C -->|"tool to run, question to ask"| H["back to the application"]
```

| Crate | Job | Depends on | WASM |
|---|---|---|---|
| `longe` | the core, the tools, the model's formats, the test kit | `serde`, `serde_json` | yes |
| `longe-http` | sends the core's HTTP requests: threads and `ureq` on a computer or a telephone, `fetch` in a browser | `ureq` or `web-sys` | yes |
| `longe-acp` | a Longe assistant as an ACP agent; later, an ACP agent as the assistant | `agent-client-protocol` | no, at first |
| `longe-cli` | the `longe` program: `acp`, `login`, `doctor` | the three above | no |
| `longe-js` | the npm package | `wasm-bindgen` | only |

`longe-egui`, a ready chat panel, waits until two applications have written theirs: what they share is the panel.

## The files

| File | Holds |
|---|---|
| [interface.md](interface.md) | the Rust interface, the rules it keeps, the test kit: **the normative part** |
| [doors.md](doors.md) | the same thing through ACP and through WASM |
| [hosts.md](hosts.md) | Zed, Rustick, Home Assistant and others: how each would use it, what each one changed in the design |
| [rig.md](rig.md) | Rig: why it was taken, and its limits |
| [pyrite.md](pyrite.md) | the chat in Pyrite: what is built, what comes next |

## What exists already

Checked on 2026-12-11. The need is seen by others: it is worth doing, and not alone in being done.

| Project | What it is | Why not simply that one |
|---|---|---|
| [io-harness](https://github.com/initorigin/io-harness) | the nearest idea: an embeddable agent in Rust, with permissions, sessions, MCP | asynchronous on Tokio in its examples, a store in SQLite (C code), a workspace that is a folder on disk; its documentation mentions neither the browser nor ACP |
| [Rig](https://github.com/0xPlaygrounds/rig) | a library of models and agents, MIT, whose agent loop is the state machine this specification describes | **adopted on 2026-12-11: see [rig.md](rig.md)** |
| [Goose](https://github.com/aaif-goose/goose/discussions/9848) | a full agent, being cut into crates | about 700 crates in its graph ([a project that tried](https://github.com/block/buzz/pull/3262)) |
| OpenCode, Claude Code, Codex | full agents, run beside the application | nothing on a telephone or in a browser; a second program to install |

## Milestones

Each ends on something that can be shown. Two hosts from the start, because a library drawn from one application bends to it: Pyrite has a chat and a vault, Rustick has neither.

| # | What | Done when |
|---|---|---|
| L0 | the core and the test kit, no network | the core's rules ([interface.md](interface.md#rules-the-tests-hold)) each have a test, native and WASM |
| L1 | `longe-http`, the OpenAI format; **Rustick** writes a session's plan from a sentence | on the owner's machine, through SoloLM, and on the Pixel |
| L2 | **Pyrite**: the chat, reading notes, then editing them after a yes | a note edited and the edit undone; a conversation resumed after a restart |
| L3 | the integration guide and its trial | a coding agent that has never seen Longe adds it to three small applications; we count how many work at the first try |
| L4 | `longe-acp` and `longe-cli` | Pyrite's assistant answers inside Zed |
| L5 | the Anthropic format, compaction, MCP tools, `longe-js` | one page each, with a working example |
| L6 | sub-agents, schedules, dreaming | Pyrite's dream fills a review list, and writes nothing |

L1 and L2 are the proof. If at the end of L2 Pyrite's own code for the assistant isn't clearly smaller than a loop written in place would have been, Longe stays a folder of Pyrite.

## Risks

- **Two projects instead of one.** Longe is paid for by Pyrite's time. The folder stays in Pyrite's workspace until L2: no second repository, version or release before there is something to release.
- **The models' formats move.** Two formats only, each behind a file of recorded answers that the tests replay.
- **Nobody else comes.** Then Longe is the assistant of Pyrite, Rustick, Simone and Rune, which was worth it. Publishing is a decision of its own.

## Decisions for the owner

Settled on 2026-12-11: the harness goes on the network; Rig is adopted, behind an interface of ours. Open: the first host after Pyrite (proposed: Rustick), and so whether the harness leaves Pyrite's workspace, under what name.
