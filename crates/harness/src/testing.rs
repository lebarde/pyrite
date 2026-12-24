//! For tests: an agent that says what it is told ([`Script`]), and the checks every [`Agent`]
//! must pass ([`check`]). An engine proves it fits by passing them.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::{Agent, Answer, Assistant, Call, Effect, Event, Mode, Outcome, Record, Returned, Spent, Tool, Turn};

/// How long an engine may take to answer.
const PATIENCE: Duration = Duration::from_secs(10);

/// One answer of the model.
#[derive(Clone, Debug, Default)]
pub struct Reply {
    /// What it thinks first.
    pub thought: String,
    /// What it says.
    pub text: String,
    /// The tools it calls, with their parameters.
    pub calls: Vec<(String, Value)>,
}

/// A reply that only speaks.
pub fn says(text: &str) -> Reply {
    Reply { text: text.to_string(), ..Reply::default() }
}

/// A reply that calls one tool.
pub fn calls(tool: &str, parameters: Value) -> Reply {
    Reply::default().and_calls(tool, parameters)
}

impl Reply {
    /// It thinks this before.
    pub fn after_thinking(mut self, thought: &str) -> Reply {
        self.thought = thought.to_string();
        self
    }

    /// Another call in the same answer.
    pub fn and_calls(mut self, tool: &str, parameters: Value) -> Reply {
        self.calls.push((tool.to_string(), parameters));
        self
    }
}

/// An agent that gives these answers, one after another: no model, no network.
#[derive(Default)]
pub struct Script {
    replies: VecDeque<Reply>,
    events: VecDeque<Event>,
    /// Results it waits for before its next answer.
    waiting: usize,
    given: usize,
}

impl Script {
    /// An agent that will give these replies, then end its turns at once.
    pub fn new(replies: impl IntoIterator<Item = Reply>) -> Script {
        Script { replies: replies.into_iter().collect(), ..Script::default() }
    }

    fn next(&mut self) {
        let Some(reply) = self.replies.pop_front() else {
            return self.events.push_back(Event::Done);
        };
        if !reply.thought.is_empty() {
            self.events.push_back(Event::Thought(reply.thought));
        }
        if !reply.text.is_empty() {
            self.events.push_back(Event::Said(reply.text));
        }
        self.waiting = reply.calls.len();
        for (tool, parameters) in reply.calls {
            self.given = self.given.saturating_add(1);
            self.events.push_back(Event::Call(Call { id: format!("call-{}", self.given), tool, parameters }));
        }
        // No server counts its tokens, and it takes no time.
        self.events.push_back(Event::Spent(Spent { model: "script".into(), calls: 1, ..Spent::default() }));
        if self.waiting == 0 {
            self.events.push_back(Event::Done);
        }
    }
}

impl Agent for Script {
    fn start(&mut self, _: Turn<'_>) {
        self.stop();
        self.next();
    }

    fn poll(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    fn result(&mut self, _: &Returned) {
        self.waiting = self.waiting.saturating_sub(1);
        if self.waiting == 0 {
            self.next();
        }
    }

    fn stop(&mut self) {
        self.events.clear();
        self.waiting = 0;
    }
}

type Tasks = Vec<String>;

/// The rules an engine keeps. `agent` makes one whose model gives these answers, in order.
///
/// # Panics
/// When it breaks one.
pub fn check(agent: impl Fn(Vec<Reply>) -> Box<dyn Agent>) {
    let begin = |mode: Mode, replies: Vec<Reply>| {
        let mut assistant = Assistant::new("Be brief.", tools(), agent(replies));
        assistant.mode = mode;
        assistant.send("go");
        (assistant, Tasks::new())
    };
    let add_milk = || calls("add", json!({"title": "milk"}));

    // An answer, then another turn.
    let (mut a, mut tasks) = begin(Mode::Ask, vec![says("Hello."), says("Again.")]);
    settle(&mut a, &mut tasks);
    a.send("more");
    settle(&mut a, &mut tasks);
    assert_eq!(texts(&a), ["Hello.", "Again."]);

    // A tool that reads runs at once, and the model goes on; what it thought is kept apart,
    // before what it did.
    let list = calls("list", json!({})).after_thinking("Look first.");
    let (mut a, mut tasks) = begin(Mode::Plan, vec![list, says("None.").after_thinking("Empty.")]);
    settle(&mut a, &mut tasks);
    assert_eq!(outcomes(&a), [&Outcome::Done("[]".into())]);
    assert_eq!(texts(&a), ["None."]);
    let thoughts: Vec<&str> =
        a.records().iter().filter_map(|r| if let Record::Thought(t) = r { Some(t.as_str()) } else { None }).collect();
    assert_eq!(thoughts, ["Look first.", "Empty."]);
    assert!(matches!(a.records().get(1), Some(Record::Thought(_))), "{:?}", a.records());

    // A change waits for a yes; two calls of one answer get an answer each.
    let both = add_milk().and_calls("add", json!({"title": "bread"}));
    let (mut a, mut tasks) = begin(Mode::Ask, vec![both, says("Done.")]);
    settle(&mut a, &mut tasks);
    assert!(tasks.is_empty(), "it asks first");
    let ids: Vec<String> = a.questions().map(|q| q.call.id.clone()).collect();
    assert_eq!(ids.len(), 2);
    for (id, answer) in ids.iter().zip([Answer::Refuse, Answer::Allow]) {
        a.answer(id, answer);
    }
    settle(&mut a, &mut tasks);
    assert_eq!(tasks, ["bread"]);
    assert_eq!(texts(&a), ["Done."]);

    // A question survives a restart, and another engine: its yes runs it once.
    let (mut a, mut tasks) = begin(Mode::Ask, vec![add_milk()]);
    settle(&mut a, &mut tasks);
    let saved = a.records().to_vec();
    drop(a);
    let mut a = Assistant::new("Be brief.", tools(), agent(vec![says("Done.")]));
    a.restore(saved);
    settle(&mut a, &mut tasks);
    allow(&mut a);
    settle(&mut a, &mut tasks);
    assert_eq!((tasks.as_slice(), texts(&a)), (["milk".to_string()].as_slice(), vec!["Done."]));

    // Plan refuses whatever the model sends; Auto asks still before going outside.
    let (mut a, mut tasks) = begin(Mode::Plan, vec![add_milk(), says("Sorry.")]);
    settle(&mut a, &mut tasks);
    assert!(tasks.is_empty() && !a.busy());
    assert_eq!(outcomes(&a), [&Outcome::Refused]);
    let publish = calls("publish", json!({"title": "x"}));
    let (mut a, mut tasks) = begin(Mode::Auto, vec![add_milk(), publish]);
    settle(&mut a, &mut tasks);
    assert_eq!(tasks, ["milk"], "the change ran, the publication waits");
    assert_eq!(a.questions().map(|q| q.call.tool.as_str()).collect::<Vec<_>>(), ["publish"]);

    // Stopping closes the open call, and the conversation goes on.
    a.stop();
    assert!(!a.busy() && a.questions().next().is_none());
    assert_eq!(outcomes(&a).last(), Some(&&Outcome::Cancelled));
    let saved = a.records().to_vec();
    let mut a = Assistant::new("Be brief.", tools(), agent(vec![says("Hello.")]));
    a.restore(saved);
    a.send("hello");
    settle(&mut a, &mut tasks);
    assert_eq!(texts(&a).last(), Some(&"Hello."));

    // Junk is an error at worst: the turn ends, and nothing changed.
    for junk in [json!(null), json!([1]), json!("x"), json!({"title": 3}), json!({})] {
        for tool in ["add", "list", "nothing"] {
            let (mut a, mut tasks) = begin(Mode::Auto, vec![calls(tool, junk.clone()), says("Sorry.")]);
            settle(&mut a, &mut tasks);
            assert!(!a.busy() && tasks.is_empty(), "{tool} {junk}: {:?}", a.records());
        }
    }
}

fn tools() -> Vec<Tool<Tasks>> {
    let schema = json!({"type": "object", "properties": {"title": {"type": "string"}}});
    let add = |s: &mut Tasks, p: &Value| {
        s.push(p.get("title").and_then(Value::as_str).ok_or("`title` is missing")?.to_string());
        Ok("added".to_string())
    };
    vec![
        Tool::new("list", "The tasks.", Effect::Read, schema.clone(), |s: &mut Tasks, _| Ok(format!("{s:?}"))),
        Tool::new("add", "Adds a task.", Effect::Undoable, schema.clone(), add),
        Tool::new("publish", "Publishes a task.", Effect::Outside, schema, add),
    ]
}

/// Frames, until the turn is over or asks something.
fn settle(assistant: &mut Assistant<Tasks>, tasks: &mut Tasks) {
    let start = Instant::now();
    loop {
        assistant.tick(tasks);
        if !assistant.busy() || assistant.questions().next().is_some() {
            return;
        }
        assert!(start.elapsed() < PATIENCE, "no answer: {:?}", assistant.records());
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn allow(assistant: &mut Assistant<Tasks>) {
    let ids: Vec<String> = assistant.questions().map(|q| q.call.id.clone()).collect();
    for id in ids {
        assistant.answer(&id, Answer::Allow);
    }
}

fn texts(assistant: &Assistant<Tasks>) -> Vec<&str> {
    let said = assistant.records().iter();
    said.filter_map(|r| if let Record::Assistant(text) = r { Some(text.as_str()) } else { None }).collect()
}

fn outcomes(assistant: &Assistant<Tasks>) -> Vec<&Outcome> {
    let records = assistant.records().iter();
    records.filter_map(|r| if let Record::Returned(r) = r { Some(&r.outcome) } else { None }).collect()
}
