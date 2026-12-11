# Longe: who would use it, and how

> **Last reviewed:** 2026-12-11 · **Last updated:** 2026-12-11 · **Change:** major (first version)

Imagined uses, written **before** the interface and against it: each host was chosen because it asks for something the others don't. None of these projects has agreed to anything. Each says how it would look to the person, how it is plugged in, what it forced in the design, and how likely it is.

## What each one forced

| Host | Door | What it forced in the interface |
|---|---|---|
| [Pyrite](pyrite.md) | crate | nothing blocks a frame; the host's languages; diffs; undo |
| [Rustick](#rustick) | crate, Android | an assistant **without a chat**; nothing consumed at rest |
| [Zed](#zed) | ACP | modes and models as options; the editor's unsaved files |
| [Home Assistant](#home-assistant) | ACP, MCP | **a question that outlives the turn**; effects that match MCP's |
| [Simone](#simone) | crate | a toolbox with nothing but `Read`; a small local model |
| [Rune](#rune) | crate | the same toolbox in a command, a terminal and a server |
| [A web page](#a-web-page-written-in-an-afternoon) | WASM | `effect` required by the type; where the key is |
| [A village in a game](#a-village-in-a-game) | crate, Bevy | `Send + Sync`; many conversations; a time budget |
| [A choir's bot](#a-choirs-shared-bot) | crate, server | who is speaking; records outside of memory |
| [SoloLM](#not-a-host-sololm) | — | one model by default |

## Rustick

*A timer, for work, meditation, rehearsals and children.*

**For the person.** No chat. In a session's editor, beside the List and Text tabs, one field: *Describe the rehearsal*. "Two hours tomorrow evening: fifteen minutes of warm-up, then the Gloria and the Sanctus, finish on the Kyrie, out by ten." The plan appears in the list, ready to correct by hand. Nothing starts and nothing is saved until it is confirmed.

Rustick already does this, by hand: `docs/demande-llm-seance.md` is a prompt to copy into a language model, whose answer is pasted back in the Text tab.

**Plugged in.** One conversation of one message, and two tools over commands that exist already:

```rust
Toolbox::<Session>::new()
    .tool("list_pieces", "The pieces and their parts.", Effect::Read,
        |s, _: NoParams| run(s, "piece.list", json!({})))
    .tool("propose_plan", "Proposes the session's plan, in Rustick's text format.", Effect::Read,
        |s, p: Plan| {
            run(s, "session.parse", json!({"text": p.text}))?;  // an error goes back to the model
            s.draft = Some(p.text);
            Ok(json!("shown to the user"))
        })
```

`propose_plan` is the whole idea: the answer is **a tool call, not a text to read**, and Rustick's own parser checks it. When the plan is wrong the parser's error goes back to the model, which corrects it. It is a `Read` tool because a draft on screen changes nothing that is kept.

**Forced.** An assistant isn't a chat: `Assistant` doesn't oblige to show `view()`. Structured output needs no feature of its own. And `on_wake` instead of a timer: Rustick uses 0 % of the processor at rest and must keep to it.

**Kept out.** The children's universe has no assistant. During a rehearsal in progress, none either. Rustick's rule that an agent never approves a connection (spec 05 § 3) holds by not putting the command in the toolbox.

**Likely:** yes. The best first host, because the smallest: no chat to draw, no files to protect, a real use.

## Zed

*The code editor whose team started ACP.*

**For the person.** In Zed's agent panel, *Pyrite* and *Rustick* stand in the list beside Claude and Codex. While coding: "put what we just decided in the project's note". Pyrite's assistant writes it, in Pyrite's manner, links included; Zed shows the diff and asks.

**Plugged in.** In Zed's settings, until the registry lists it:

```json
{ "agent_servers": { "Pyrite": { "type": "custom", "command": "pyrite-cli", "args": ["acp"] } } }
```

Modes and models appear in Zed's own menus, since Longe declares them as configuration options. Zed's profiles and skills [don't apply to agents from outside](https://zed.dev/docs/ai/external-agents): the assistant keeps its own.

**Forced.** Modes and models as options, not commands of ours; tools that can read a file the editor hasn't saved.

**Likely:** as a place where our assistants appear, yes. **As Zed's own main harness, no**: Zed has its agent, tied to its editor, and no reason to change. Nothing in this design counts on it.

## Home Assistant

*The house: lights, heating, sensors. Written in Python.*

**For the person.** Speaking to the house already works without us: Home Assistant has [conversation agents](https://contributors.home-assistant.io/core/entities/conversation/) and runs their tools itself. What it doesn't have is the slow work. "Why was the heating on last night?" "Look through my automations and find the ones that never run." "When the choir comes on Wednesdays, prepare the room": a proposed automation, to be read on the telephone and accepted the next morning.

**Plugged in.** Three parts:

```mermaid
flowchart LR
    A["Home Assistant<br/>Assist, the phone"] -->|"a small integration in Python"| L["the app 'Longe'<br/>a container"]
    L -->|"MCP, /api/mcp/assist"| A
    L --> M["model: SoloLM on Utopia"]
```

- an [app](https://contributors.home-assistant.io/apps/) (formerly "add-on"): a container for `aarch64` and `amd64` holding `longe`;
- Home Assistant's [own MCP server](https://www.home-assistant.io/integrations/mcp_server/) for the tools. Its `/api/mcp/assist` set gives **only the devices the person has exposed**. An app's built-in token acts as an administrator through the internal proxy: **Longe must not use it** to act on the house;
- a small integration in Python, a `ConversationEntity` that passes the sentence on and brings the answer back.

**Effects.** Home Assistant's tools carry the marks `read_only`, `destructive`, `idempotent`, `open_world`: that is why [`Effect`](interface.md#the-effect) is worded to meet MCP's. Turning on a lamp isn't undone by a button, so everything that acts is `Permanent` and asks, until the person lowers it: "lamps: yes; locks, alarm, gate: never".

**Forced.** The largest change to the design. By voice there is no Yes button: the question is asked, the turn ends, and the answer comes with the next sentence, or the next morning. Home Assistant's pages describe no way to confirm. Hence a question that is **a record that waits**, and not a function that blocks; the same thing then gave Pyrite its review list for free.

**To check first:** how an app signs in to the MCP server without a browser (it uses OAuth), and whether conversation entities can wait long enough for a slow model.

**Likely:** as an app for the curious, possible, after L5. As Home Assistant's main harness, no: it has its own, in its own language.

## Simone

*Finds everything on the computer. Nothing leaves the machine.*

**For the person.** In the search bar, a question instead of words: "the PDF about heat pumps I got last spring". The results are Simone's own, with the query it turned into shown above, so that it can be corrected.

**Plugged in.** Its roadmap foresees exactly this: "a small local model that turns a question into calls to commands". A toolbox of `Read` tools, in Plan mode: whatever the model does, nothing can change.

**Forced.** Plan mode is enforced by the core and not by the prompt: a four-gigabyte model doesn't follow instructions reliably. Short tool descriptions too: a small model has a small context.

**Likely:** yes, when Simone gets there.

## Rune

*Tasks in a text file, from the command line, a terminal or a browser.*

**For the person.** `rune ask "what can I do this afternoon with no computer?"` answers and exits. In the terminal interface, the same thing in a pane. In the browser, the same again.

**Plugged in.** One `fn tools() -> Toolbox<Tasks>` and three ways to turn the wheel:

| Interface | Turns `tick` | Asks |
|---|---|---|
| command | a loop until the end | `[y/N]` in the terminal; without a terminal, refuses |
| terminal (Ratatui) | at each event | a line at the bottom |
| server (Axum) | a thread per conversation | a button in the page |

**Forced.** Longe owns no loop. `longe_http::block(&mut assistant, &mut state, ask)` is given for the command, eight lines over `tick`; it isn't the foundation.

**Likely:** yes.

## A web page written in an afternoon

*A recipe book, a budget, a guest list: someone asked a coding agent for it, and has never read its code.* The public Longe is for.

**For the person.** "Add an assistant that can plan my week of meals." Ten minutes later there is one, and it asks before emptying the shopping list.

**Plugged in.** By the coding agent, with [`longe-js`](doors.md#wasm-from-javascript) and `INTEGRATE.md`. Nobody reviews the result: **the design must hold when the integration is careless.** So `effect` is required, Ask is the default, a key in a public page is the first thing the guide talks about, and the guide ends on a test.

**Forced.** Most of the section [Written for a coding agent](interface.md#written-for-a-coding-agent).

**Likely:** it is the bet of the project. L3 measures it.

## A village in a game

*An original game, in Bevy: a village whose inhabitants hold conversations.*

**For the person.** The baker remembers that you paid her in buttons. She can give you bread, close the shop, or tell the miller, and nothing else: a character's powers are her toolbox.

**Plugged in.** An `Assistant<Village>` per inhabitant, as a resource; a system that calls `tick` for those nearby. The conversation is saved with the game.

**Forced.** `Send + Sync` for any state; no thread per conversation; several small conversations sharing one model, which the host queues.

**Likely:** for fun. It is the cheapest test of "many at once".

## A choir's shared bot

*A server in a chat room: forty singers, one choirmaster.*

**For the person.** "Which page is the Sanctus on?", from anyone. "Move Wednesday's rehearsal": the bot asks the choirmaster, who answers two hours later.

**Plugged in.** One conversation a room, its records in the server's database, loaded at each message. `state` carries who is speaking, and the tools check it.

**Forced.** A conversation lives outside of memory between two messages. And a limit on what Longe knows: **it has no notion of a user**; who may answer a question is the host's to decide.

**Likely:** possible.

## Not a host: SoloLM

SoloLM is the model's side: one address, `http://127.0.0.1:4000/v1`, OpenAI's format, every model of the machine. It is Longe's first test bench, and the reason behind "one model by default". To check at L1: that it passes tool calls and streaming through unchanged.

## The method they share

Pyrite and Rustick were built with the same method (Forge): every action is a command with an id, run by `Session::run(id, params)`. One adapter would give all such applications a toolbox at once:

```rust
commands(session.registry(), |spec| effect_of(spec))   // a Toolbox over the registry
```

It is tempting, and it is a trap if done without thought: a command is made for a person in front of a screen. It acts on the open tab, moves the caret, opens a dialog. [pyrite.md](pyrite.md#tools-not-all-the-commands) says why Pyrite starts with eight tools and not 333 commands. The adapter comes later, for commands marked fit for it; adding the mark to Forge's template would make every application started from it ready for an assistant.
