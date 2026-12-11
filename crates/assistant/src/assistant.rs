//! The conversation with a model, for an application that draws frames: [`Assistant::tick`] runs
//! what may run, over the application's own state and on its own thread, and never waits.
//!
//! Rig's [`AgentRun`] decides what comes next. What is ours: permissions, and one frame at a time.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use rig_agent::run::policy::TurnPolicy;
use rig_agent::run::{
    AgentRun, AgentRunStep, InvalidToolCallAction, ModelTurn, ModelTurnOutcome, PendingToolCall, RunSpec,
    prepare_request,
};
use rig_core::completion::{CompletionRequest, CompletionResponse, Message, ToolAnnotations, ToolDefinition};
use rig_core::message::ToolName;
use rig_core::tool::{ToolExecutionError, ToolOutput, ToolResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Calls to the model in one turn: a model that turns in circles stops there.
const MAX_CALLS: usize = 20;

/// Consecutive calls to a tool that doesn't exist before the turn fails.
const MAX_UNKNOWN_TOOLS: usize = 3;

/// Reaches a model.
pub trait Model {
    /// Begin, and never wait: what the model says comes through the receiver. Dropping it cancels.
    fn ask(&self, request: CompletionRequest) -> Receiver<Heard>;
}

/// What comes from a model.
pub enum Heard {
    Text(String),
    Done(Box<CompletionResponse>),
    Failed(String),
}

/// What the assistant may do without asking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Read only.
    Plan,
    /// Asks before any change.
    #[default]
    Ask,
    /// Asks before what can't be undone or leaves the application.
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Allow,
    AllowAlways,
    Refuse,
}

enum Verdict {
    Run,
    Ask,
    Refuse,
}

impl Mode {
    fn verdict(self, tool: &ToolAnnotations) -> Verdict {
        if tool.read_only() {
            return Verdict::Run;
        }
        match self {
            Mode::Plan => Verdict::Refuse,
            Mode::Auto if !tool.destructive() && !tool.open_world() => Verdict::Run,
            Mode::Ask | Mode::Auto => Verdict::Ask,
        }
    }
}

type Run<S> = Box<dyn Fn(&mut S, &Value) -> Result<Value, String> + Send + Sync>;

/// Something the assistant can do: a function over the application's state `S`.
pub struct Tool<S> {
    definition: Arc<ToolDefinition>,
    run: Run<S>,
}

impl<S> Tool<S> {
    /// `annotations` say what calling it risks (Rig takes MCP's words); `run`'s error is a
    /// sentence for the model. `None`: the name is empty.
    pub fn new(
        name: &str,
        description: &str,
        annotations: ToolAnnotations,
        parameters: Value,
        run: impl Fn(&mut S, &Value) -> Result<Value, String> + Send + Sync + 'static,
    ) -> Option<Self> {
        let definition = ToolDefinition::new(ToolName::new(name).ok()?, description, parameters);
        Some(Tool { definition: Arc::new(definition.with_annotations(annotations)), run: Box::new(run) })
    }
}

/// What to show, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    User(String),
    Assistant(String),
    Called { tool: String, parameters: Value, result: Option<Result<String, String>> },
    Failed(String),
}

/// A call waiting for the person's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub id: String,
    pub tool: String,
    pub parameters: Value,
}

/// A conversation as it is kept. `messages` outlives a version of Rig; `run`, the turn a question
/// stopped, may not (Rig refuses another version's).
#[derive(Serialize, Deserialize)]
pub struct Saved {
    messages: Vec<Arc<Message>>,
    run: Option<Value>,
}

enum Phase {
    Idle,
    Listening { heard: Receiver<Heard>, policy: TurnPolicy },
    Waiting(Vec<Question>),
}

pub struct Assistant<S> {
    spec: RunSpec,
    tools: Vec<Tool<S>>,
    model: Box<dyn Model>,
    pub mode: Mode,
    messages: Vec<Arc<Message>>,
    run: Option<AgentRun>,
    phase: Phase,
    view: Vec<Entry>,
    answers: BTreeMap<String, bool>,
    always: BTreeSet<String>,
}

impl<S> Assistant<S> {
    pub fn new(instructions: &str, tools: Vec<Tool<S>>, model: Box<dyn Model>) -> Self {
        let spec = RunSpec {
            preamble: Some(instructions.to_string()),
            max_turns: Some(MAX_CALLS),
            max_invalid_tool_call_retries: MAX_UNKNOWN_TOOLS,
            ..RunSpec::new()
        };
        Assistant {
            spec,
            tools,
            model,
            mode: Mode::default(),
            messages: Vec::new(),
            run: None,
            phase: Phase::Idle,
            view: Vec::new(),
            answers: BTreeMap::new(),
            always: BTreeSet::new(),
        }
    }

    pub fn view(&self) -> &[Entry] {
        &self.view
    }

    /// The calls waiting for an answer; the conversation waits as long as need be.
    pub fn questions(&self) -> &[Question] {
        match &self.phase {
            Phase::Waiting(questions) => questions,
            _ => &[],
        }
    }

    pub fn busy(&self) -> bool {
        self.run.is_some()
    }

    /// The person speaks. Ignored while a turn is under way.
    pub fn send(&mut self, text: &str) {
        if self.run.is_some() {
            return;
        }
        self.view.push(Entry::User(text.to_string()));
        self.run = Some(AgentRun::from_spec(&self.spec, text, Some(self.messages.clone())));
    }

    pub fn answer(&mut self, id: &str, answer: Answer) {
        let Phase::Waiting(questions) = &self.phase else { return };
        let Some(question) = questions.iter().find(|q| q.id == id) else { return };
        if answer == Answer::AllowAlways {
            self.always.insert(question.tool.clone());
        }
        self.answers.insert(id.to_string(), answer != Answer::Refuse);
        // The step is taken again, with this answer.
        self.phase = Phase::Idle;
    }

    /// Stop the turn: nothing more is shown or run. The calls left open are closed by Rig.
    pub fn stop(&mut self) {
        if let Some(run) = self.run.take() {
            self.keep(&run);
        }
    }

    /// Do what can be done now. Call it at each frame.
    pub fn tick(&mut self, state: &mut S) {
        self.listen();
        while matches!(self.phase, Phase::Idle) {
            let Some(mut run) = self.run.take() else { return };
            match self.step(&mut run, state) {
                Ok(true) => {
                    self.keep(&run);
                    return;
                }
                Ok(false) => self.run = Some(run),
                Err(error) => self.fail(&run, error),
            }
        }
    }

    pub fn save(&self) -> Saved {
        let run = self.run.as_ref().and_then(|run| serde_json::to_value(run).ok());
        Saved { messages: self.messages.clone(), run }
    }

    /// Go on with a saved conversation; a question left open is asked again.
    pub fn restore(&mut self, saved: Saved) -> Result<(), String> {
        self.run = saved.run.map(serde_json::from_value).transpose().map_err(|e| e.to_string())?;
        self.messages = saved.messages;
        Ok(())
    }

    /// The turn is over: what was said stays.
    fn keep(&mut self, run: &AgentRun) {
        self.messages = run.canonical_history().into_iter().map(Arc::new).collect();
        self.phase = Phase::Idle;
        self.answers.clear();
    }

    fn fail(&mut self, run: &AgentRun, error: String) {
        self.view.push(Entry::Failed(error));
        self.keep(run);
    }

    fn listen(&mut self) {
        while let Phase::Listening { heard, policy } = &self.phase {
            match heard.try_recv() {
                Ok(Heard::Text(text)) => match self.view.last_mut() {
                    Some(Entry::Assistant(said)) => said.push_str(&text),
                    _ => self.view.push(Entry::Assistant(text)),
                },
                Ok(Heard::Done(reply)) => {
                    let turn = ModelTurn::from_policy(&reply, policy.clone());
                    self.phase = Phase::Idle;
                    let Some(mut run) = self.run.take() else { return };
                    match Self::hear(&mut run, turn) {
                        Ok(()) => self.run = Some(run),
                        Err(error) => self.fail(&run, error),
                    }
                }
                Ok(Heard::Failed(error)) => {
                    if let Some(run) = self.run.take() {
                        self.fail(&run, error);
                    }
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    if let Some(run) = self.run.take() {
                        self.fail(&run, "the model stopped without an answer".into());
                    }
                }
            }
        }
    }

    fn hear(run: &mut AgentRun, turn: ModelTurn) -> Result<(), String> {
        let mut outcome = run.model_response(turn).map_err(|e| e.to_string())?;
        while let ModelTurnOutcome::NeedsResolution(call) = outcome {
            let advice = format!("There is no tool `{}`: use one of those you were given.", call.tool_name);
            outcome = run.resolve_invalid_tool_call(InvalidToolCallAction::retry(advice)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// One step of the turn; `true` when it is over.
    fn step(&mut self, run: &mut AgentRun, state: &mut S) -> Result<bool, String> {
        match run.next_step().map_err(|e| e.to_string())? {
            AgentRunStep::Done(_) => return Ok(true),
            AgentRunStep::CallModel { prompt, history, .. } => {
                let tools = self.tools.iter().map(|t| Arc::clone(&t.definition)).collect();
                let prepared = prepare_request(&self.spec, &Default::default(), prompt, &history, tools, None, None)
                    .map_err(|e| e.to_string())?;
                self.phase = Phase::Listening { heard: self.model.ask(prepared.request), policy: prepared.policy };
            }
            AgentRunStep::CallTools { calls } => {
                let mut questions = Vec::new();
                for call in calls {
                    let answered = match call {
                        // Parameters that aren't a JSON object: Rig tells the model so.
                        PendingToolCall::Malformed(call) => call.answer(None),
                        PendingToolCall::Execute(call) => {
                            let (id, tool) = (call.id().to_string(), call.name().to_string());
                            let parameters = call.arguments();
                            match self.call(&id, &tool, &parameters, state) {
                                Some(result) => call.answer(result),
                                None => {
                                    questions.push(Question { id, tool, parameters });
                                    continue;
                                }
                            }
                        }
                        _ => return Err("an unknown kind of call".into()),
                    };
                    run.answer(answered).map_err(|e| e.to_string())?;
                }
                if !questions.is_empty() {
                    self.phase = Phase::Waiting(questions);
                }
            }
        }
        Ok(false)
    }

    /// Run a call, or refuse it; `None`: the person must be asked.
    fn call(&mut self, id: &str, name: &str, parameters: &Value, state: &mut S) -> Option<ToolResult> {
        let tool = self.tools.iter().find(|t| t.definition.name.as_str() == name)?;
        let allowed = match self.mode.verdict(&tool.definition.annotations) {
            Verdict::Run => true,
            Verdict::Refuse => false,
            Verdict::Ask if self.always.contains(name) => true,
            Verdict::Ask => *self.answers.get(id)?,
        };
        let result = if allowed {
            (tool.run)(state, parameters).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
        } else {
            Err("The person, or the mode, doesn't allow this. Don't try another way round.".to_string())
        };
        self.view.push(Entry::Called {
            tool: name.to_string(),
            parameters: parameters.clone(),
            result: Some(result.clone()),
        });
        Some(match result {
            Ok(text) => ToolResult::success(ToolOutput::text(text)),
            Err(why) => ToolResult::failed(ToolExecutionError::other(why)),
        })
    }
}
