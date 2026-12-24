//! The conversation, for an application that draws frames: [`Assistant::tick`] runs what may
//! run, over the application's own state and on its own thread, and never waits.
//!
//! What holds, whatever the engine and whatever the model says (`the_scripted_agent_keeps_the_rules`
//! goes through all of it):
//!
//! - **Nothing changes without the right to**: the [`Mode`] and the tool's [`Effect`] decide. A yes
//!   is for one call (`a_yes_is_for_one_call`), and « always » ends with the conversation
//!   (`always_holds_until_the_conversation_is_reopened`) and never covers what can't be undone
//!   (`what_cant_be_undone_is_asked_each_time`).
//! - **A yes is for what was shown**: a call that would now do something else is asked again
//!   (`a_yes_is_for_what_was_shown`), and one that can't be done is never asked: the model is told
//!   why (`what_cant_be_done_isnt_asked`).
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
    /// This tool, until the conversation is closed; this once for one that changes what can't
    /// be undone.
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

/// What a tool did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    /// What the model is told.
    pub text: String,
    /// What the application needs to put the change back ([`Returned::back`]).
    pub back: Option<Value>,
}

impl From<String> for Done {
    fn from(text: String) -> Done {
        Done { text, back: None }
    }
}

type Run<S> = Box<dyn Fn(&mut S, &Value) -> Result<Done, String>>;
type Preview<S> = Box<dyn Fn(&S, &Value) -> Result<Value, String>>;

/// Something the assistant can do: a function over the application's state `S`.
pub struct Tool<S> {
    spec: ToolSpec,
    does: Does<S>,
}

/// What a tool does, beside what the model is told of it.
struct Does<S> {
    effect: Effect,
    run: Run<S>,
    preview: Option<Preview<S>>,
}

impl<S> Tool<S> {
    /// `parameters` is a JSON schema; `run`'s error is a sentence for the model.
    pub fn new<R: Into<Done>>(
        name: &str,
        description: &str,
        effect: Effect,
        parameters: Value,
        run: impl Fn(&mut S, &Value) -> Result<R, String> + 'static,
    ) -> Self {
        let spec = ToolSpec { name: name.to_string(), description: description.to_string(), parameters };
        let run: Run<S> = Box::new(move |state, parameters| run(state, parameters).map(Into::into));
        Tool { spec, does: Does { effect, run, preview: None } }
    }

    /// What the person is shown before they say yes: what the call would do now, in a form of
    /// the application's, or why it can't (a sentence for the model, as `run`'s). It changes
    /// nothing.
    pub fn previewing(mut self, preview: impl Fn(&S, &Value) -> Result<Value, String> + 'static) -> Self {
        self.does.preview = Some(Box::new(preview));
        self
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
    /// What the person was shown of it, once asked.
    shown: Option<Value>,
}

impl Open {
    fn new(call: Call) -> Open {
        Open { call, allowed: None, shown: None }
    }
}

/// A call waiting for the person.
#[derive(Clone, Copy, Debug)]
pub struct Question<'a> {
    /// What the model wants to run.
    pub call: &'a Call,
    /// What it would do, as the tool's preview says it.
    pub shown: Option<&'a Value>,
    /// Whether [`Answer::AllowAlways`] is more than a yes to this call.
    pub always: bool,
}

/// A conversation with a model that can use tools: what was said, what may run, what waits for the
/// person. It is a state machine the application turns ([`Assistant::tick`]), so that a window that
/// draws frames never waits for a model, and a tool never meets the application's state half changed.
pub struct Assistant<S> {
    agent: Box<dyn Agent>,
    instructions: String,
    specs: Vec<ToolSpec>,
    tools: Vec<Does<S>>,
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
        let (specs, tools) = tools.into_iter().map(|t| (t.spec, t.does)).unzip();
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
    pub fn questions(&self) -> impl Iterator<Item = Question<'_>> {
        self.open.iter().filter(|o| o.allowed.is_none()).map(|o| Question {
            call: &o.call,
            shown: o.shown.as_ref(),
            always: self.may_always(&o.call.tool),
        })
    }

    fn does(&self, tool: &str) -> Option<&Does<S>> {
        self.specs.iter().zip(&self.tools).find(|(spec, _)| spec.name == *tool).map(|(_, does)| does)
    }

    /// Whether a tool may be allowed once and for all: only what can be undone.
    fn may_always(&self, tool: &str) -> bool {
        self.does(tool).is_some_and(|d| d.effect == Effect::Undoable)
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
        let tool = open.call.tool.clone();
        if answer == Answer::AllowAlways && self.may_always(&tool) {
            self.always.insert(tool);
        }
    }

    /// The call `id` and what came of it, if it ran and its change wasn't put back yet: what the
    /// person may put back, between two turns.
    pub fn may_put_back(&self, id: &str) -> Option<(&Call, &Returned)> {
        let returned = self.records.iter().find_map(|r| match r {
            Record::Returned(r) if r.id == id && r.outcome.is_done() => Some(r),
            _ => None,
        })?;
        let back = self.records.iter().any(|r| matches!(r, Record::PutBack(back) if back == id));
        let call = self.records.iter().find_map(|r| match r {
            Record::Called(call) if call.id == id => Some(call),
            _ => None,
        });
        call.filter(|_| !back && !self.busy()).map(|call| (call, returned))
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
                Record::Called(call) => self.open.push(Open::new(call.clone())),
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
                    self.open.push(Open::new(call));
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
        for mut open in std::mem::take(&mut self.open) {
            match self.run(&mut open, state) {
                Some((outcome, back)) => {
                    let returned = Returned { id: open.call.id, outcome, back };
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
    fn run(&self, open: &mut Open, state: &mut S) -> Option<(Outcome, Option<Value>)> {
        let Call { tool: name, parameters, .. } = &open.call;
        let Some(does) = self.does(name) else {
            let advice = format!("There is no tool `{name}`: use one of those you were given.");
            return Some((Outcome::Failed(advice), None));
        };
        match self.mode.verdict(does.effect) {
            Verdict::Run => {}
            Verdict::Refuse => return Some((Outcome::Refused, None)),
            Verdict::Ask if open.allowed == Some(false) => return Some((Outcome::Refused, None)),
            Verdict::Ask if self.always.contains(name) => {}
            // Asked, and not answered yet.
            Verdict::Ask if open.allowed.is_none() && open.shown.is_some() => return None,
            Verdict::Ask => {
                let now = match does.preview.as_ref().map_or(Ok(Value::Null), |preview| preview(state, parameters)) {
                    Ok(now) => now,
                    Err(why) => return Some((Outcome::Failed(why), None)),
                };
                if open.allowed.is_none() || open.shown.as_ref() != Some(&now) {
                    (open.allowed, open.shown) = (None, Some(now));
                    return None;
                }
            }
        }
        Some(match (does.run)(state, parameters) {
            Ok(done) => (Outcome::Done(done.text), done.back),
            Err(why) => (Outcome::Failed(why), None),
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
            self.records.push(Record::Returned(Returned::new(open.call.id, Outcome::Cancelled)));
        }
        self.records.extend(failure.map(Record::Failed));
        self.records.extend(self.spent.take().map(Record::Spent));
        self.phase = Phase::Idle;
        (self.calls, self.said) = (0, 0);
    }
}
