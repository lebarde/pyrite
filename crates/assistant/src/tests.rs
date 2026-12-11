//! The assistant with a model that says what it is told: no key, no network.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};

use rig_core::completion::{AssistantContent, CompletionRequest, CompletionResponse, ToolAnnotations, Usage};
use rig_core::message::{Origin, ToolCall, ToolFunction, ToolName};
use serde_json::{Value, json};

use crate::{Answer, Assistant, Entry, Heard, Mode, Model, Tool};

type Tasks = Vec<String>;

struct Script(Mutex<VecDeque<AssistantContent>>);

impl Model for Script {
    fn ask(&self, _: CompletionRequest) -> Receiver<Heard> {
        let (say, heard) = channel();
        if let Some(said) = self.0.lock().unwrap().pop_front() {
            if let AssistantContent::Text(t) = &said {
                say.send(Heard::Text(t.text.clone())).unwrap();
            }
            let reply =
                CompletionResponse::new(vec![said], Usage::default(), Origin::new("test", "test", "test"), json!({}));
            say.send(Heard::Done(Box::new(reply))).unwrap();
        }
        heard
    }
}

fn call(tool: &str, parameters: Value) -> AssistantContent {
    AssistantContent::ToolCall(ToolCall::from_wire(
        format!("call-{tool}"),
        ToolFunction::new(ToolName::new(tool).unwrap(), parameters),
    ))
}

fn assistant(script: Vec<AssistantContent>) -> Assistant<Tasks> {
    let schema = json!({"type": "object", "properties": {"title": {"type": "string"}}});
    let reads = ToolAnnotations::default().with_read_only(true).with_open_world(false);
    let undoable = ToolAnnotations::default().with_destructive(false).with_open_world(false);
    let add = |s: &mut Tasks, p: &Value| {
        s.push(p["title"].as_str().ok_or("`title` is missing")?.to_string());
        Ok(json!("added"))
    };
    let tools = vec![
        Tool::new("list", "The tasks.", reads, schema.clone(), |s: &mut Tasks, _: &Value| Ok(json!(s))).unwrap(),
        Tool::new("add", "Adds a task.", undoable, schema.clone(), add).unwrap(),
        Tool::new("publish", "Publishes the tasks.", ToolAnnotations::default(), schema, add).unwrap(),
    ];
    Assistant::new("Be brief.", tools, Box::new(Script(Mutex::new(script.into()))))
}

fn add_milk() -> Vec<AssistantContent> {
    vec![call("add", json!({"title": "milk"})), AssistantContent::text("Done.")]
}

#[test]
fn a_change_waits_for_a_yes() {
    let (mut a, mut tasks) = (assistant(add_milk()), Tasks::new());
    a.send("add milk");
    a.tick(&mut tasks);
    a.tick(&mut tasks);
    assert!(tasks.is_empty(), "it asks first");

    let id = a.questions()[0].id.clone();
    a.answer(&id, Answer::Allow);
    a.tick(&mut tasks);
    a.tick(&mut tasks);
    assert_eq!(tasks, ["milk"]);
    assert_eq!(a.view().last(), Some(&Entry::Assistant("Done.".into())));
    assert!(!a.busy());
}

#[test]
fn a_question_survives_a_restart_and_runs_once() {
    let (mut a, mut tasks) = (assistant(add_milk()), Tasks::new());
    a.send("add milk");
    a.tick(&mut tasks);
    a.tick(&mut tasks);
    let file = serde_json::to_string(&a.save()).unwrap();
    drop(a);

    let mut b = assistant(vec![AssistantContent::text("Done.")]);
    b.restore(serde_json::from_str(&file).unwrap()).unwrap();
    b.tick(&mut tasks);
    let id = b.questions()[0].id.clone();
    b.answer(&id, Answer::Allow);
    b.tick(&mut tasks);
    b.tick(&mut tasks);
    assert_eq!(tasks, ["milk"]);
}

#[test]
fn plan_refuses_whatever_the_model_sends() {
    let (mut a, mut tasks) = (assistant(add_milk()), Tasks::new());
    a.mode = Mode::Plan;
    a.send("add milk");
    for _ in 0..4 {
        a.tick(&mut tasks);
    }
    assert!(tasks.is_empty() && a.questions().is_empty() && !a.busy());
}

#[test]
fn auto_asks_still_before_going_outside() {
    let mut script = add_milk();
    script.insert(1, call("publish", json!({"title": "x"})));
    let (mut a, mut tasks) = (assistant(script), Tasks::new());
    a.mode = Mode::Auto;
    a.send("add milk, publish");
    for _ in 0..4 {
        a.tick(&mut tasks);
    }
    assert_eq!(tasks, ["milk"], "the change ran, the publication waits");
    assert_eq!(a.questions()[0].tool, "publish");
}

#[test]
fn stopping_closes_the_open_call_and_the_conversation_goes_on() {
    let mut script = add_milk();
    script.truncate(1);
    script.push(AssistantContent::text("Hello."));
    let (mut a, mut tasks) = (assistant(script), Tasks::new());
    a.send("add milk");
    a.tick(&mut tasks);
    a.tick(&mut tasks);
    a.stop();
    assert!(a.questions().is_empty());

    let messages = serde_json::to_value(a.save()).unwrap()["messages"].to_string();
    assert!(messages.matches("call-add").count() >= 2, "the call has a result: {messages}");
    a.send("hello");
    a.tick(&mut tasks);
    a.tick(&mut tasks);
    assert_eq!(a.view().last(), Some(&Entry::Assistant("Hello.".into())));
    assert!(tasks.is_empty());
}

#[test]
fn junk_from_the_model_is_an_error_at_worst() {
    for junk in [json!(null), json!([1]), json!("x"), json!({"title": 3}), json!({})] {
        for tool in ["add", "list", "nothing"] {
            let mut a = assistant(vec![call(tool, junk.clone()), AssistantContent::text("Sorry.")]);
            a.mode = Mode::Auto;
            let mut tasks = Tasks::new();
            a.send("go");
            for _ in 0..6 {
                a.tick(&mut tasks);
            }
            assert!(!a.busy() && tasks.is_empty(), "{tool} {junk}: {:?}", a.view());
        }
    }
}
