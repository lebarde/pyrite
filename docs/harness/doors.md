# Longe: the ACP door and the WASM door

> **Last reviewed:** 2026-12-11 · **Last updated:** 2026-12-24 · **Change:** minor (the ACP door built for Pyrite)

Both doors carry the same [`Conversation`](interface.md#two-levels): they translate, they decide nothing. A rule that had to be written in a door belongs in the core.

## ACP: what it gives

The [Agent Client Protocol](https://agentclientprotocol.com) lets an editor (the client) hold a conversation with an agent run as a process. Longe can stand on either side.

| | Longe is | Gives | When |
|---|---|---|---|
| **A. The application's assistant, elsewhere** | the agent | **any application with a toolbox gets an `--acp` option**: Pyrite's or Rustick's assistant, in Zed or a JetBrains editor | L4 |
| **B. Longe alone** | the agent | `longe acp`: a modest assistant for files, with the tools the editor lends | L4 |
| **C. Another assistant, here** | the client | the application shows OpenCode or Claude in the place of its own assistant | after L6 |

**A is the one worth having.** As a coding agent, Longe alone (B) has nothing over OpenCode. But no other agent knows how to prepare a rehearsal or follow a vault's links, and with A that knowledge is available in any editor, for one line:

```rust
longe_acp::serve(tools(), model, &mut state)
```

**Built on 2026-12-24**, for Pyrite: [`pyrite-cli acp`](pyrite.md#in-an-editor-pyrite-cli-acp). The translation below is the one written then, but for the points that page names; `longe-acp`, a crate for other applications, isn't.

## ACP: the translation

From the protocol's version 1, read on 2026-12-11.

| Longe | ACP |
|---|---|
| `Assistant::new` / `restore` | `session/new` / `session/load` (capability `loadSession`; the records are replayed as updates) |
| `send` | `session/prompt` |
| `stop` | `session/cancel` |
| `Step::Text` | `session/update`, `agent_message_chunk` |
| `Step::Run`, its result | `tool_call`, then `tool_call_update` |
| `Step::Ask`, `Answer` | `session/request_permission`: `allow_once`, `allow_always`, `reject_once` |
| `Preview::Diff` | a tool content of type `diff`: `path`, `oldText`, `newText` |
| `Mode`, the model | `configOptions` of category `mode` and `model` (the older mode methods are to be removed from the protocol) |
| `Root` | `cwd`, then `additionalDirectories` |
| slash commands | `available_commands_update` |
| tokens used | `usage_update` |

| `Stop` | `stopReason` |
|---|---|
| `Done` | `end_turn` |
| `TooManySteps` | `max_turn_requests` |
| `TooLong` | `max_tokens` |
| `Refused` | `refusal` |
| `Cancelled` | `cancelled` |
| `ModelFailed` | a JSON-RPC error on the prompt: the protocol has no reason for it |

Three points that aren't a plain translation:

1. **A question is a request that waits.** In ACP, the permission is a request the client must answer during the turn. If the editor closes, the question stays in the records, and `session/load` asks it again. Where Longe lets a question wait three days, ACP only lets it wait as long as the editor is open.
2. **Files belong to the editor.** When the client offers `fs/read_text_file` and `fs/write_text_file`, the tools of B go through them: they see what is typed but not saved. Otherwise the disk.
3. **MCP servers come from the client**, in `session/new`. B uses them; A ignores them unless the application says otherwise.

To be listed in the [registry](https://agentclientprotocol.com/get-started/registry) that Zed and JetBrains read, an agent must offer an authentication of type `agent` or `terminal`: hence `longe login`, which asks for the model's address and key in a terminal.

**The crate.** `longe-acp` uses the official [`agent-client-protocol`](https://docs.rs/agent-client-protocol): Apache-2.0, not bound to an async runtime. It is already at 5.8: major versions come often, which is why it stays in a crate of its own. To check at L4: its side for writing agents, whose documentation we haven't seen.

## ACP as a client (C)

`Assistant` gets its turns from a process instead of a model. The view, the questions and the diffs are the same; the application's chat doesn't change. What is harder is giving the other agent the application's tools. Today that means an MCP server (Pyrite has one). A [draft](https://agentclientprotocol.com/rfds/mcp-over-acp) of the protocol lets a client offer tools through the ACP connection itself; C waits for it.

What C can't give: Longe's permissions. The other agent has its own tools, and runs some without asking.

## WASM, from Rust

An application in Rust compiled for the browser (Pyrite's web version) takes `longe` and `longe-http` as on a computer. Nothing to write differently: `longe-http` uses `fetch`, and `on_wake` asks for the next frame.

What the browser does change:

- **The key is in the page.** Anyone who can open the developer tools can read it. Right for one's own key on one's own page. For an application open to the public, `longe-http` takes the address of the application's own server, which holds the key; the documentation says so first, not in a note.
- **The other address must agree** (CORS). A local Ollama refuses pages it doesn't know unless told otherwise; which hosted models accept is to be checked at L5.
- **No process**: neither ACP nor an MCP server run as a program.

## WASM, from JavaScript

Most applications written with a coding agent are web pages. `longe-js` is for them: a package with its types, the same names.

```ts
import { Assistant, Effect, openai } from "longe";

const assistant = new Assistant({
  model: openai({ url: "/api/model", model: "gemma4:12b" }),
  tools: [{
    name: "add_task",
    description: "Adds a task at the end.",
    effect: Effect.Undoable,
    params: { type: "object", properties: { title: { type: "string" } }, required: ["title"] },
    run: async ({ title }) => { tasks.push(title); return "added"; },
  }],
});

assistant.onChange(view => render(view));   // [{ kind: "question", id, preview }, …]
await assistant.send("add milk");
assistant.answer(id, "allow");
```

- `effect` is required by the type: forgetting it is an error in the editor.
- A tool may be `async` here: its promise is a `Reply::Later`.
- `assistant.records()` gives plain JSON, the same as in Rust: a conversation begun on a computer opens in a browser.

ACP doesn't go through this door: inside one page there are no two processes to connect, and `Conversation` is already the interface.

## Other languages

Python, Go and the rest run `longe` as a process and speak ACP to it. We don't write a library for each; the protocol is the library.
