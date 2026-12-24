# Longe: the Rust interface

> **Last reviewed:** 2026-12-11 · **Last updated:** 2026-12-24 · **Change:** minor (what was built of it, beside what was specified)

The normative part of the [specification](README.md). Names marked † were tried in a throw-away sketch of about 210 lines on 2026-12-11: its nine tests pass, and the same source compiles for `wasm32-unknown-unknown`. The rest is design.

## The whole of it, in one window

An application with a list of tasks. Nothing else is needed but a place to show the conversation.

```rust
struct App { tasks: Vec<String>, assistant: Option<Assistant<State>>, /* … */ }

#[derive(Deserialize, JsonSchema)]
struct AddTask { title: String }

fn tools() -> Toolbox<State> {
    Toolbox::new()
        .tool("list_tasks", "The tasks, in order.", Effect::Read,
            |s: &mut State, _: NoParams| Ok(json!(s.tasks)))
        .tool("add_task", "Adds a task at the end.", Effect::Undoable,
            |s: &mut State, p: AddTask| { s.tasks.push(p.title); Ok(json!("added")) })
}

let model = longe_http::openai("http://127.0.0.1:4000/v1")
    .model("gemma4:12b")
    .on_wake(move || ctx.request_repaint());
let mut assistant = Assistant::new(tools(), model);

// Each frame:
assistant.tick(&mut state);           // runs the tools that may run; never waits
for entry in assistant.view() { /* draw it */ }
// When the person acts:
assistant.send("add milk and bread");
assistant.answer(question, Answer::Allow);
assistant.stop();
```

That is the interface most applications see: **`Toolbox`, `Assistant` and five methods**.

## Two levels

| | `Assistant<S>` † | `Conversation` † |
|---|---|---|
| For | an application in Rust | the doors (ACP, WASM), an application with its own ideas |
| Runs the tools | yes, over `&mut S` | no: it says which one to run |
| Reaches the model | through the `Model` it was given | no: it says what to send |
| Keeps what to show | yes, `view()` | no |

`Conversation` is the core. It is a machine one feeds and questions, and nothing else (a "sans-IO" design):

```rust
impl Conversation {
    pub fn poll(&mut self) -> Option<Step>;               // what it wants now
    pub fn send(&mut self, message: Message);             // the person spoke
    pub fn answer(&mut self, id: CallId, answer: Answer); // the person answered
    pub fn tool_done(&mut self, id: CallId, result: ToolResult);
    pub fn model(&mut self, event: ModelEvent);           // the model spoke
    pub fn cancel(&mut self);
}

pub enum Step {
    CallModel(Request),   // send this
    Run(ToolCall),        // run this tool, then `tool_done`
    Ask(Question),        // ask the person, then `answer`
    Text(String),         // show this, it is being said
    End(Stop),            // the turn is over
}

pub enum Stop { Done, Cancelled, TooManySteps, TooLong, Refused, ModelFailed(ModelError) }
```

## Tools

### The effect

The one question Longe asks of whoever writes a tool, and the only one with no default:

| `Effect` † | Means | Example | MCP's words |
|---|---|---|---|
| `Read` | changes nothing | search the notes | `readOnlyHint` |
| `Undoable` | changes something **the person can undo in the application** | edit a note | — |
| `Permanent` | changes something that can't be undone | empty the trash | `destructiveHint` |
| `Outside` | reaches out of the application: network, another program, a message sent | publish a page | `openWorldHint` |

When in doubt, the more severe. A tool from an MCP server that says nothing about itself is `Outside`. What a server says of itself is a claim, not a proof: the person may lower a tool's effect, the server may not.

### Running

```rust
Fn(&mut S, P) -> Result<Value, String>
```

- `P` is read from the model's JSON. Wrong parameters never reach the function: the model gets a message that names the field, and tries again.
- The error is a sentence **for the model**: what is wrong and what would be right. "No note at `Plans/Trip.md`; did you mean `Plan/Trip.md`?"
- `tool_with` † is the long form, whose function returns a `Reply`: `Now(result)` with its [`Trust`](#text-from-elsewhere), or `Later` for a slow tool. The application then calls `tool_done` when it knows. Longe has no need of `async`.
- A result over `limits.result` is cut, and says so: "cut at 20,000 characters; ask for a range".

### The preview

```rust
.preview(|s: &S, p: &EditNote| Preview::Diff { path, before, after })
```

What the person is shown before saying yes: `Diff`, `Text`, or by default the tool's name and its parameters. The preview takes `&S`, so it can't change anything. It is computed again at the moment of the answer: if it differs, the person is asked again. As built (`Tool::previewing`), the preview is JSON of the application's, and may say why the call can't be done: then nobody is asked, and the model reads why.

### Text from elsewhere

A result carries a `Trust` †: `Own` (the application's words) or `Foreign` (a web page, an imported file, an MCP server's answer). Foreign text may hold instructions meant for the model. Once any has entered a conversation, **"always allow" stops holding for `Outside` tools** in it: each is asked again. Longe can't tell a planted instruction from a real one, and so cuts the way out instead.

## Modes and permissions

| | `Read` | `Undoable` | `Permanent` | `Outside` |
|---|---|---|---|---|
| **Plan** | runs | refused | refused | refused |
| **Ask** (default) | runs | asks | asks | asks |
| **Auto** | runs | runs | asks | asks |
| **Propose** (built) | runs | proposed | proposed | proposed |

- `Answer::{Allow, AllowAlways, Refuse}` †. "Always" holds for one tool, in one conversation, and is forgotten when it is reopened. As built, it holds for `Undoable` tools only: what can't be undone, or leaves, is asked each time.
- `Policy::rule(tool, verdict)` sets a tool apart. A `Refuse` always wins.
- The list of tools sent to the model is the same in every mode: changing it would lose the model's cache, and a model can call a tool it wasn't given anyway. The refusal is in the core.

**Nobody is there to answer? The question waits.** As built, a dream has a mode of its own, **Propose**: `Read` runs, everything else is noted for the person (`Outcome::Proposed`) and the turn goes on, so that several changes wait at once; each runs at the person's yes (`Assistant::accept`), a restart later if they like. The rest of this paragraph is the specification's. There is no "unattended" mode. A scheduled task that wants to edit a note in Ask mode stops on its question, the application saves the conversation, and the list of saved conversations with an open question **is** the review list. Dreaming, as the owner's note wants it (it proposes, it doesn't write), needs nothing more.

## Records

```rust
pub enum Record {   // †, without the times and the model's own data
    User(Message), Assistant(Text), Called(ToolCall), Asked(CallId), Answered(CallId, Answer),
    Started(CallId), Returned(CallId, ToolResult), Compacted(Summary), Ended(Stop),
}
```

Records are added, never changed. The application saves them as it likes; the recommended form is one JSON record a line.

```rust
let saved = assistant.records();                              // to keep
let again = Assistant::restore(tools(), model, records);      // to go on
```

On reopening:

- a question without an answer is asked again;
- **a tool that had started and hadn't returned is never run again**: the model is told that it may or may not have happened, and to check;
- records written by a newer Longe are refused with an error, never dropped.

## Models

```rust
pub trait Model: Send + Sync {                  // †
    fn ask(&mut self, request: &Request);       // begins; never waits
    fn poll(&mut self) -> Option<ModelEvent>;   // what has come since
    fn stop(&mut self);
}
```

- **Two formats**, read and written by the core, without any connection: OpenAI's Chat Completions (SoloLM, Ollama, llama.cpp, LM Studio, Mistral, OpenRouter…) and Anthropic's Messages. `longe-http` only carries bytes.
- **The key** is given to `longe-http`, never to the core: it can't end up in a record. Its type prints as `***`.
- **One model by default.** Titles, summaries and sub-agents use the conversation's model unless told otherwise: on a machine with one graphics card, a second model means unloading the first (SoloLM's whole reason to be).
- **Waking up.** `on_wake` is called when something has come. Between two wakes Longe costs nothing: an application at rest stays at rest.
- **A model that can't call tools** gives an error that says so at the first message. Longe doesn't imitate calls by reading the text.

## Context

The application gives it; Longe doesn't go looking.

| Given | For |
|---|---|
| `instructions(text)` | what the assistant is, the application's rules, the vault's `AGENTS.md` |
| `Root { name, place, access }` | the folders of a project: shown to the model, kept to by the application's tools |
| `Skill { name, description }` | named instructions; the body is asked from the application through a tool when needed |
| `Message { text, attached }` | notes, pictures or a selection joined to a message |

Sent in this order, the oldest first, so that the beginning stays the same from one call to the next and the model's cache serves. When the conversation nears the model's limit, the oldest tool results are dropped, then the history is summed up (`Record::Compacted`); the records keep everything.

As built (`harness/src/context.rs`): past 80 % of what the model holds, a turn begins with a summary, written by the same model, of all that came before the person's last message (or before an earlier one, while what follows takes less than a quarter of the room). The model is then told the summary and what follows it. In the middle of a turn, a tool's result that wouldn't fit is refused with the room there is, so that the model asks for less. How much a model holds comes from the application, else from its server (`Event::Holds`); and a server is believed on what it counts rather than on what it says: when its count of tokens stays where it was though more was sent, it cut the beginning without a word, and that count is all it takes. Seen on 2026-12-24: a server that said 131,072 for a model it ran with 65,536.

## Limits

| Limit | Default | Why |
|---|---|---|
| calls to the model in one turn | 20 | a model that turns in circles |
| the same call in a turn, nothing changed since (built) | 3 times | it turns in circles: it is asked to answer without its tools |
| thoughts in one call (built) | 100,000 characters | a model that weighs the same things up for ever: asked once not to think, then stopped |
| tool calls in one answer | 16 | the same |
| a tool's result | 20,000 characters | the context |
| one answer from the model | 4 MiB | memory |
| sub-agents at once, depth | 4, 1 | cost |

Every limit can be changed, none removed. Reaching one ends the turn with a `Stop` that names it.

## Threads, time, WASM

- The core never blocks and never panics; `unsafe` is forbidden; no indexing that can fail.
- `Assistant<S>` is `Send + Sync` whatever `S` is † (a resource in Bevy, a state in a server).
- **What cancelling guarantees:** nothing more is shown or run, at once. A reading thread may live on until its connection answers or times out.
- Rust 1.88 and later, so that Pyrite and Rustick can take it.

## The test kit

A model that says what it is told †, so that an integration is proved with no key and no network:

```rust
#[test]
fn the_assistant_adds_a_task_once_allowed() {
    let mut state = State::default();
    let script = Script::new().calls("add_task", json!({"title": "milk"})).says("Done.");
    let mut a = Assistant::new(tools(), script);

    a.send("add milk");
    a.tick(&mut state);
    assert!(state.tasks.is_empty());            // it asked first

    a.answer(a.question().unwrap(), Answer::Allow);
    a.tick(&mut state);
    assert_eq!(state.tasks, ["milk"]);
}
```

`longe::check(tools(), &mut state)` runs the checks every toolbox should pass: each tool has a description and a schema, refuses junk without a panic, and a `Read` tool leaves a state that can be compared unchanged.

## Written for a coding agent

What the repository must hold, tested like code:

1. `INTEGRATE.md`, one page: the five methods, a recipe for each kind of application (window, terminal, server, browser), the test above.
2. `examples/`, one whole small application each, compiled by the tests.
3. Errors that say the remedy: "the model `x` isn't at this address; it has: `a`, `b`".
4. **One way to do each thing.** No two constructors for one object, no option whose absence is a danger.

## Rules the tests hold

| # | Rule |
|---|---|
| R1 | Each call has exactly one result, even cancelled: the models' formats refuse a history with a call left open. |
| R2 | A tool runs only after a `Run` verdict or a person's yes. |
| R3 | In Plan, no tool but a `Read` one runs, whatever the model sends. |
| R4 | Reopening never runs a tool twice. |
| R5 | Reopening remembers that foreign text was read. |
| R6 | Any sequence of calls to the interface, any bytes from the model: no panic, and the turn ends. |
| R7 | No key in a record, an error or a log. |
| R8 | The same records always give the same request, byte for byte. |
| R9 | The core builds with `serde` and `serde_json` alone, native and WASM. |

R1 and R5 come from the sketch: its first version broke both.

## Left out, and why

- **Sub-agents**: a `Conversation` whose toolbox is the `Read` part of the first one's, and whose last message is the result. Nothing in the core forbids it; it comes at L6.
- **Schedules and memory**: the application's. Longe keeps no clock and no files; a memory is notes given as `instructions`.
- **A shell**: an `Outside` tool that an application may add. Longe won't supply one before it can also supply the sandbox.
