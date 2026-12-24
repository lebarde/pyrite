//! L5: the assistant's engine on [Rig](https://github.com/0xPlaygrounds/rig): its agent loop
//! (`rig_agent::run::AgentRun`, a state machine that does nothing by itself) behind
//! [`pyrite_harness::Agent`]. Rig is named in no other crate; another engine is another crate
//! beside this one.
//!
//! This is also the assistant's door to the network: it goes to the address it was given, when
//! the person sends a message.

mod http;
mod messages;
mod offered;
#[cfg(test)]
mod tests;

pub use offered::offered;

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use futures::StreamExt;
use pyrite_harness::{Agent, Call, Event, Failure, MAX_STEPS, Outcome, Returned, Spent, Turn};
use rig_agent::completion::PromptError;
use rig_agent::run::policy::TurnPolicy;
use rig_agent::run::{
    AgentRun, AgentRunStep, ExecCall, InvalidToolCallAction, ModelTurn, ModelTurnOutcome, PendingToolCall, RunSpec,
    prepare_request,
};
use rig_core::DynModel;
use rig_core::completion::{CompletionRequest, CompletionResponse, ToolDefinition};
use rig_core::message::ToolName;
use rig_core::operation::Completion;
use rig_core::providers::openai::OpenAIConfig;
use rig_core::streaming::{Item, StreamEvent};
use rig_core::tool::{ToolExecutionError, ToolOutput, ToolResult};

/// Consecutive calls to a tool that doesn't exist before the turn fails.
const MAX_UNKNOWN_TOOLS: usize = 3;

/// Tokens of an answer asked for at once and briefly. Some models go on for ever inside a tool's
/// parameters, which a server only gives once whole: nothing of it is seen (`gemma4:12b`, more than
/// ten minutes, on 2026-12-24).
const BRIEF: u64 = 8_192;

type Wake = Arc<dyn Fn() + Send + Sync>;

/// An engine on Rig: a loop over a model reached through a server that speaks OpenAI's format. Rig's
/// own loop runs the tools itself; this one only asks for them, as [`Agent`] wants.
pub struct RigAgent {
    model: DynModel<Completion>,
    /// As the server knows it.
    name: String,
    wake: Wake,
    turn: Option<Running>,
    events: VecDeque<Event>,
    /// Its server's address and key, until it was asked how much the model holds: with the first
    /// turn, not before, for nothing goes there that the person didn't ask for.
    unasked: Option<(String, Option<String>)>,
    holds: Option<Receiver<Option<u64>>>,
}

impl RigAgent {
    /// A model at an address that speaks OpenAI's format (SoloLM, Ollama, llama.cpp…), such as
    /// `http://127.0.0.1:11434/v1`. `wake` is called each time something comes, from another
    /// thread: a window asks for a frame. Without a key, a word is sent: some servers want one,
    /// whatever it is.
    pub fn open_ai(address: &str, key: Option<&str>, model: &str, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let client = OpenAIConfig::new(key.unwrap_or("none")).with_base_url(address).connect(http::Ureq::new());
        let (name, wake) = (model.to_string(), Arc::new(wake));
        let unasked = Some((address.to_string(), key.map(String::from)));
        let model = client.chat(model).erase();
        RigAgent { model, name, wake, turn: None, events: VecDeque::new(), unasked, holds: None }
    }

    fn ask_what_it_holds(&mut self) {
        if let Some((address, key)) = self.unasked.take() {
            let wake = Arc::clone(&self.wake);
            self.holds = Some(offered::holds(&address, key.as_deref(), &self.name, move || wake()));
        }
    }

    /// What its server answered, once.
    fn heard_what_it_holds(&mut self) -> Option<Event> {
        let answer = match self.holds.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            answer => answer.ok().flatten(),
        };
        self.holds = None;
        answer.map(Event::Holds)
    }

    /// One step further; `false` when there is nothing to do but wait.
    fn advance(&mut self) -> Result<bool, Failure> {
        let Some(turn) = &mut self.turn else { return Ok(false) };
        if let Some(hearing) = &turn.hearing {
            match hearing.heard.try_recv() {
                Ok(Heard::Text(text)) => self.events.push_back(Event::Said(text)),
                Ok(Heard::Thought(text)) => self.events.push_back(Event::Thought(text)),
                Ok(Heard::Done(reply, took)) => {
                    self.events.push_back(Event::Spent(spent(&self.name, &reply, took)));
                    let reply = ModelTurn::from_policy(&reply, hearing.policy.clone());
                    turn.hearing = None;
                    turn.hear(reply)?;
                }
                Ok(Heard::Failed(error)) => return Err(Failure::Model(error)),
                Err(TryRecvError::Empty) => return Ok(false),
                Err(TryRecvError::Disconnected) => {
                    return Err(Failure::Model("the model stopped without an answer".into()));
                }
            }
        } else if !turn.calls.is_empty() {
            return Ok(false);
        } else {
            match turn.run.next_step().map_err(failure)? {
                AgentRunStep::Done(_) => {
                    self.turn = None;
                    self.events.push_back(Event::Done);
                }
                AgentRunStep::CallModel { prompt, history, .. } => {
                    let tools = turn.tools.clone();
                    let request = prepare_request(&turn.spec, &Default::default(), prompt, &history, tools, None, None)
                        .map_err(|e| Failure::Model(e.to_string()))?;
                    let heard = ask(self.model.clone(), request.request, Arc::clone(&self.wake));
                    turn.hearing = Some(Hearing { heard, policy: request.policy });
                }
                AgentRunStep::CallTools { calls } => {
                    for call in calls {
                        match call {
                            PendingToolCall::Execute(call) => {
                                let (id, tool) = (call.id().to_string(), call.name().to_string());
                                self.events.push_back(Event::Call(Call { id, tool, parameters: call.arguments() }));
                                turn.calls.push(call);
                            }
                            // Parameters that aren't a JSON object: Rig tells the model so.
                            PendingToolCall::Malformed(call) => turn.run.answer(call.answer(None)).map_err(failure)?,
                            _ => return Err(Failure::Model("an unknown kind of call".into())),
                        }
                    }
                }
            }
        }
        Ok(true)
    }

    fn begin(&mut self, turn: &Turn<'_>) -> Result<(), Failure> {
        let mut history = messages::from_records(turn.records);
        let prompt = history.pop().ok_or_else(|| Failure::Model("an empty conversation".into()))?;
        let tools = turn.tools.iter().map(|tool| {
            let name = ToolName::new(&tool.name).map_err(|e| Failure::Model(e.to_string()))?;
            Ok(Arc::new(ToolDefinition::new(name, &tool.description, tool.parameters.clone())))
        });
        let spec = RunSpec {
            preamble: Some(turn.instructions.to_string()),
            max_turns: Some(MAX_STEPS),
            // As OpenAI's format says it; a server that refuses it is asked again without
            // ([`read`]).
            additional_params: (!turn.thinks)
                .then(|| serde_json::json!({"reasoning_effort": "none", "max_tokens": BRIEF})),
            max_invalid_tool_call_retries: MAX_UNKNOWN_TOOLS,
            ..RunSpec::new()
        };
        self.turn = Some(Running {
            run: AgentRun::from_spec(&spec, prompt, Some(history.into_iter().map(Arc::new).collect())),
            tools: tools.collect::<Result<_, _>>()?,
            spec,
            hearing: None,
            calls: Vec::new(),
        });
        Ok(())
    }

    /// Run a step that may fail; a panic of Rig's is a failure too, never the window's end.
    fn attempt<T>(&mut self, step: impl FnOnce(&mut Self) -> Result<T, Failure>) -> Option<T> {
        // On any error the turn is dropped, whatever state it was in.
        match catch_unwind(AssertUnwindSafe(|| step(self))) {
            Ok(Ok(done)) => return Some(done),
            Ok(Err(failure)) => self.fail(failure),
            Err(_) => self.fail(Failure::Model("the assistant's engine failed".into())),
        }
        None
    }

    fn fail(&mut self, failure: Failure) {
        self.turn = None;
        self.events.push_back(Event::Failed(failure));
    }
}

impl Agent for RigAgent {
    fn start(&mut self, turn: Turn<'_>) {
        self.stop();
        self.ask_what_it_holds();
        self.attempt(|agent| agent.begin(&turn));
    }

    fn poll(&mut self) -> Option<Event> {
        if let Some(event) = self.heard_what_it_holds() {
            return Some(event);
        }
        while self.events.is_empty() && self.attempt(Self::advance) == Some(true) {}
        self.events.pop_front()
    }

    fn result(&mut self, returned: &Returned) {
        self.attempt(|agent| {
            let Some(turn) = &mut agent.turn else { return Ok(()) };
            let Some(i) = turn.calls.iter().position(|c| c.id().to_string() == returned.id) else { return Ok(()) };
            let call = turn.calls.remove(i);
            turn.run.answer(call.answer(tool_result(&returned.outcome))).map_err(failure)
        });
    }

    fn stop(&mut self) {
        self.turn = None;
        self.events.clear();
    }
}

/// A turn under way.
struct Running {
    spec: RunSpec,
    tools: Vec<Arc<ToolDefinition>>,
    run: AgentRun,
    /// The model is speaking.
    hearing: Option<Hearing>,
    /// The calls given to the conversation, until their results.
    calls: Vec<ExecCall>,
}

struct Hearing {
    /// Dropping it cancels.
    heard: Receiver<Heard>,
    policy: TurnPolicy,
}

impl Running {
    fn hear(&mut self, reply: ModelTurn) -> Result<(), Failure> {
        let mut outcome = self.run.model_response(reply).map_err(failure)?;
        while let ModelTurnOutcome::NeedsResolution(call) = outcome {
            let advice = format!("There is no tool `{}`: use one of those you were given.", call.tool_name);
            let action = InvalidToolCallAction::retry(advice);
            // Refused once the retries are spent: the model calls what isn't there again and again.
            outcome = self.run.resolve_invalid_tool_call(action).map_err(|_| Failure::TooManyCalls)?;
        }
        Ok(())
    }
}

fn failure(error: PromptError) -> Failure {
    match error {
        PromptError::MaxTurns { .. } => Failure::TooManyCalls,
        other => Failure::Model(other.to_string()),
    }
}

fn tool_result(outcome: &Outcome) -> ToolResult {
    let text = outcome.for_model();
    if outcome.is_done() {
        ToolResult::success(ToolOutput::text(text))
    } else {
        ToolResult::failed(ToolExecutionError::other(text))
    }
}

/// What comes from the thread that reads the model.
enum Heard {
    Text(String),
    Thought(String),
    Done(Box<CompletionResponse>, Took),
    Failed(String),
}

/// How long an answer took.
#[derive(Clone, Copy)]
struct Took {
    /// Before its first word.
    waited: Duration,
    /// From its first word to its last.
    wrote: Duration,
}

/// What an answer cost, as the server counted its tokens.
fn spent(model: &str, reply: &CompletionResponse, took: Took) -> Spent {
    Spent {
        model: model.to_string(),
        calls: 1,
        read: reply.usage.input_tokens,
        written: reply.usage.output_tokens,
        waited: took.waited,
        wrote: took.wrote,
        held: None,
    }
}

/// One thread for each answer, so no Tokio.
fn ask(model: DynModel<Completion>, request: CompletionRequest, wake: Wake) -> Receiver<Heard> {
    let (say, heard) = channel();
    std::thread::spawn(move || {
        let end = futures::executor::block_on(read(&model, request, &say, &wake)).unwrap_or_else(Heard::Failed);
        // Nobody listens any more: the turn was stopped.
        let _ = say.send(end);
        wake();
    });
    heard
}

async fn read(
    model: &DynModel<Completion>,
    request: CompletionRequest,
    say: &Sender<Heard>,
    wake: &Wake,
) -> Result<Heard, String> {
    let asked = Instant::now();
    let mut first = None;
    let mut plainer = request.additional_params.is_some().then(|| {
        let mut plainer = request.clone();
        plainer.additional_params = None;
        plainer
    });
    let mut reply = model.stream(request).map_err(|e| e.to_string())?;
    while let Some(item) = reply.next().await {
        let item = match (item, plainer.take()) {
            (Ok(item), _) => item,
            // Nothing was said yet: it may be what we asked beside the words that it refuses.
            (Err(_), Some(plainer)) => {
                reply = model.stream(plainer).map_err(|e| e.to_string())?;
                continue;
            }
            (Err(e), None) => return Err(e.to_string()),
        };
        // Its first word, thought or call; what Rig doesn't know (the count of tokens) isn't one.
        if matches!(item, Item::Event(_)) {
            first.get_or_insert_with(Instant::now);
        }
        let heard = match item {
            Item::Event(StreamEvent::Text { text, .. }) => Heard::Text(text),
            Item::Event(StreamEvent::Reasoning { text, .. }) => Heard::Thought(text),
            _ => continue,
        };
        say.send(heard).map_err(|_| "cancelled".to_string())?;
        wake();
    }
    let response = reply.finish().await.map_err(|e| e.to_string())?;
    let end = Instant::now();
    let first = first.unwrap_or(end);
    let took = Took { waited: first.duration_since(asked), wrote: end.duration_since(first) };
    Ok(Heard::Done(Box::new(response), took))
}
