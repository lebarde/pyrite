//! The conversation, for an application that draws frames: [`Assistant::tick`] runs what may
//! run, over the application's own state and on its own thread, and never waits.
//!
//! What holds, whatever the engine and whatever the model says (`the_scripted_agent_keeps_the_rules`
//! goes through all of it):
//!
//! - **Nothing changes without the right to**: the [`Mode`] and the tool's [`Effect`] decide. A yes
//!   is for one call (`a_yes_is_for_one_call`), and « always » ends with the conversation
//!   (`always_holds_until_the_conversation_is_reopened`).
//! - **Every call gets a result**, a refusal and a stopped turn included: models refuse a
//!   conversation with a hole in it.
//! - **A question waits as long as it takes**, a restart included: it is a call without its result in
//!   the records, asked again when they come back ([`Assistant::restore`]).
//! - **A turn ends**: past so many calls or so much text it is stopped
//!   (`an_engine_that_never_ends_is_stopped`), for a model can turn in circles.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::{Agent, Call, Event, Failure, Outcome, Record, Returned, Spent, ToolSpec, Turn};

/// Tools run in one turn, at most, whatever the engine allows.
const MAX_CALLS: usize = 200;

/// Bytes the model may say, and think, in one turn.
const MAX_SAID: usize = 4 * 1024 * 1024;

/// What calling a tool risks. When in doubt, the more severe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Changes nothing.
    Read,
    /// Changes something the person can undo.
    Undoable,
    /// Changes something that can't be undone.
    Permanent,
    /// Reaches out of the application.
    Outside,
}

/// What the assistant may do without asking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Read only: anything else is refused.
    Plan,
    /// Asks before any change.
    #[default]
    Ask,
    /// Asks before what can't be undone or leaves the application.
    Auto,
}

/// What the person answers to a call that waits for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Run it, this once.
    Allow,
    /// This tool, until the conversation is closed.
    AllowAlways,
    /// Don't run it; the model is told so, and told not to look for another way.
    Refuse,
}

enum Verdict {
    Run,
    Ask,
    Refuse,
}

impl Mode {
    fn verdict(self, effect: Effect) -> Verdict {
        match (self, effect) {
            (_, Effect::Read) | (Mode::Auto, Effect::Undoable) => Verdict::Run,
            (Mode::Plan, _) => Verdict::Refuse,
            (Mode::Ask | Mode::Auto, _) => Verdict::Ask,
        }
    }
}

type Run<S> = Box<dyn Fn(&mut S, &Value) -> Result<String, String>>;

/// Something the assistant can do: a function over the application's state `S`.
pub struct Tool<S> {
    spec: ToolSpec,
    effect: Effect,
    run: Run<S>,
}

impl<S> Tool<S> {
    /// `parameters` is a JSON schema; `run`'s error is a sentence for the model.
    pub fn new(
        name: &str,
        description: &str,
        effect: Effect,
        parameters: Value,
        run: impl Fn(&mut S, &Value) -> Result<String, String> + 'static,
    ) -> Self {
        let spec = ToolSpec { name: name.to_string(), description: description.to_string(), parameters };
        Tool { spec, effect, run: Box::new(run) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    /// The engine has a turn to begin.
    Starting,
    /// It is in it.
    Running,
}

/// A call without its result yet.
struct Open {
    call: Call,
    allowed: Option<bool>,
}

/// A conversation with a model that can use tools: what was said, what may run, what waits for the
/// person. It is a state machine the application turns ([`Assistant::tick`]), so that a window that
/// draws frames never waits for a model, and a tool never meets the application's state half changed.
pub struct Assistant<S> {
    agent: Box<dyn Agent>,
    instructions: String,
    specs: Vec<ToolSpec>,
    tools: Vec<(Effect, Run<S>)>,
    /// What it may do without asking. It may change in the middle of a conversation.
    pub mode: Mode,
    records: Vec<Record>,
    phase: Phase,
    /// Between two ticks, the calls that wait for the person.
    open: Vec<Open>,
    always: BTreeSet<String>,
    /// This turn's, against [`MAX_CALLS`] and [`MAX_SAID`].
    calls: usize,
    said: usize,
    /// What this turn's calls to the model cost so far.
    spent: Option<Spent>,
}

impl<S> Assistant<S> {
    /// A conversation about to begin: nothing said, asking before any change.
    pub fn new(instructions: &str, tools: Vec<Tool<S>>, agent: Box<dyn Agent>) -> Self {
        let (specs, tools) = tools.into_iter().map(|t| (t.spec, (t.effect, t.run))).unzip();
        Assistant {
            agent,
            instructions: instructions.to_string(),
            specs,
            tools,
            mode: Mode::default(),
            records: Vec::new(),
            phase: Phase::Idle,
            open: Vec::new(),
            always: BTreeSet::new(),
            calls: 0,
            said: 0,
            spent: None,
        }
    }

    /// The conversation, to show it or to save it.
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    /// The calls waiting for the person's answer; they wait as long as need be.
    pub fn questions(&self) -> impl Iterator<Item = &Call> {
        self.open.iter().filter(|o| o.allowed.is_none()).map(|o| &o.call)
    }

    /// Whether a turn is under way (waiting for the person's answer is still one).
    pub fn busy(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// The person speaks. Ignored while a turn is under way.
    pub fn send(&mut self, text: &str) {
        self.begin(Record::User(text.to_string()));
    }

    /// The person calls a command of theirs: `typed` is shown, `prompt` said. Ignored as
    /// [`Assistant::send`]'s.
    pub fn send_command(&mut self, typed: &str, prompt: &str) {
        self.begin(Record::Command { typed: typed.to_string(), prompt: prompt.to_string() });
    }

    fn begin(&mut self, said: Record) {
        if !self.busy() {
            self.records.push(said);
            self.phase = Phase::Starting;
        }
    }

    /// What the assistant is told, from the next call to the model on.
    pub fn instruct(&mut self, instructions: String) {
        self.instructions = instructions;
    }

    /// The person answers the call `id`. An answer to a call that isn't waiting is ignored: a click
    /// may come after the turn was stopped.
    pub fn answer(&mut self, id: &str, answer: Answer) {
        let Some(open) = self.open.iter_mut().find(|o| o.call.id == id && o.allowed.is_none()) else { return };
        open.allowed = Some(answer != Answer::Refuse);
        if answer == Answer::AllowAlways {
            self.always.insert(open.call.tool.clone());
        }
    }

    /// The call `id`, if it ran and its change wasn't put back yet: what the person may put
    /// back, between two turns.
    pub fn may_put_back(&self, id: &str) -> Option<&Call> {
        let done = self.records.iter().any(|r| matches!(r, Record::Returned(r) if r.id == id && r.outcome.is_done()));
        let back = self.records.iter().any(|r| matches!(r, Record::PutBack(back) if back == id));
        let call = self.records.iter().find_map(|r| match r {
            Record::Called(call) if call.id == id => Some(call),
            _ => None,
        });
        call.filter(|_| done && !back && !self.busy())
    }

    /// The person put back what the call `id` changed (the application did it): it is noted,
    /// for them and for the model.
    pub fn put_back(&mut self, id: &str) {
        if self.may_put_back(id).is_some() {
            self.records.push(Record::PutBack(id.to_string()));
        }
    }

    /// Stop the turn: nothing more is said or run.
    pub fn stop(&mut self) {
        if self.busy() {
            self.agent.stop();
            self.end(None);
        }
    }

    /// Go on with a saved conversation, in place of this one; a question left open is asked
    /// again, and its answer begins a turn with whatever engine there is now.
    pub fn restore(&mut self, records: Vec<Record>) {
        self.stop();
        self.always.clear();
        for record in &records {
            match record {
                Record::Called(call) => self.open.push(Open { call: call.clone(), allowed: None }),
                Record::Returned(returned) => {
                    if let Some(i) = self.open.iter().position(|o| o.call.id == returned.id) {
                        self.open.remove(i);
                    }
                }
                Record::User(_)
                | Record::Command { .. }
                | Record::Assistant(_)
                | Record::Thought(_)
                | Record::Failed(_)
                | Record::Spent(_)
                | Record::PutBack(_) => {}
            }
        }
        self.records = records;
        if !self.open.is_empty() {
            self.phase = Phase::Starting;
        }
    }

    /// Do what can be done now. Call it at each frame.
    pub fn tick(&mut self, state: &mut S) {
        while self.busy() {
            self.run_calls(state);
            if !self.open.is_empty() {
                return;
            }
            if self.phase == Phase::Starting {
                let turn = Turn { instructions: &self.instructions, tools: &self.specs, records: &self.records };
                self.agent.start(turn);
                self.phase = Phase::Running;
            }
            self.listen();
            if self.open.is_empty() {
                return;
            }
        }
    }

    /// Hear the engine, until it has nothing more to say for now.
    fn listen(&mut self) {
        while let Some(event) = self.agent.poll() {
            match event {
                Event::Said(text) | Event::Thought(text) if self.too_long(&text) => {
                    return self.give_up(Failure::TooLong);
                }
                Event::Said(text) => match self.records.last_mut() {
                    Some(Record::Assistant(said)) => said.push_str(&text),
                    _ => self.records.push(Record::Assistant(text)),
                },
                Event::Thought(text) => match self.records.last_mut() {
                    Some(Record::Thought(thought)) => thought.push_str(&text),
                    _ => self.records.push(Record::Thought(text)),
                },
                Event::Call(call) => {
                    self.calls = self.calls.saturating_add(1);
                    if self.calls > MAX_CALLS {
                        return self.give_up(Failure::TooManyCalls);
                    }
                    self.records.push(Record::Called(call.clone()));
                    self.open.push(Open { call, allowed: None });
                }
                Event::Spent(more) => {
                    self.spent = Some(match &self.spent {
                        Some(spent) => spent.and(&more),
                        None => more,
                    });
                }
                Event::Done => return self.end(None),
                Event::Failed(failure) => return self.fail(failure),
            }
        }
    }

    /// Count what the model says or thinks: past [`MAX_SAID`] in a turn, it is too much.
    fn too_long(&mut self, text: &str) -> bool {
        self.said = self.said.saturating_add(text.len().max(1));
        self.said > MAX_SAID
    }

    fn run_calls(&mut self, state: &mut S) {
        for open in std::mem::take(&mut self.open) {
            match self.run(&open, state) {
                Some(outcome) => {
                    let returned = Returned { id: open.call.id, outcome };
                    if self.phase == Phase::Running {
                        self.agent.result(&returned);
                    }
                    self.records.push(Record::Returned(returned));
                }
                None => self.open.push(open),
            }
        }
    }

    /// Run a call, or refuse it; `None`: the person must be asked.
    fn run(&self, open: &Open, state: &mut S) -> Option<Outcome> {
        let Call { tool: name, parameters, .. } = &open.call;
        let found = self.specs.iter().zip(&self.tools).find(|(spec, _)| spec.name == *name);
        let Some((_, (effect, run))) = found else {
            return Some(Outcome::Failed(format!("There is no tool `{name}`: use one of those you were given.")));
        };
        let allowed = match self.mode.verdict(*effect) {
            Verdict::Run => true,
            Verdict::Refuse => false,
            Verdict::Ask => open.allowed.or(self.always.contains(name).then_some(true))?,
        };
        Some(if !allowed {
            Outcome::Refused
        } else {
            run(state, parameters).map_or_else(Outcome::Failed, Outcome::Done)
        })
    }

    fn give_up(&mut self, failure: Failure) {
        self.agent.stop();
        self.fail(failure);
    }

    fn fail(&mut self, failure: Failure) {
        self.end(Some(failure));
    }

    /// The turn is over: a call left open gets a result, then come why it failed, if it did,
    /// and what it cost.
    fn end(&mut self, failure: Option<Failure>) {
        for open in self.open.drain(..) {
            self.records.push(Record::Returned(Returned { id: open.call.id, outcome: Outcome::Cancelled }));
        }
        self.records.extend(failure.map(Record::Failed));
        self.records.extend(self.spent.take().map(Record::Spent));
        self.phase = Phase::Idle;
        (self.calls, self.said) = (0, 0);
    }
}
