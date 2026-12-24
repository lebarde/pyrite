use serde_json::{Value, json};

use crate::testing::{Script, calls, check, says};
use crate::{
    Agent, Answer, Assistant, Call, Effect, Event, Failure, Mode, Outcome, Record, Returned, Spent, Tool, Turn,
};

#[test]
fn the_scripted_agent_keeps_the_rules() {
    check(|replies| Box::new(Script::new(replies)));
}

/// An engine that says the same thing for ever.
struct Endless(Event);

impl Agent for Endless {
    fn start(&mut self, _: Turn<'_>) {}
    fn poll(&mut self) -> Option<Event> {
        Some(self.0.clone())
    }
    fn result(&mut self, _: &Returned) {}
    fn stop(&mut self) {}
}

#[test]
fn an_engine_that_never_ends_is_stopped() {
    let call = Call { id: "1".into(), tool: "nothing".into(), parameters: Value::Null };
    let endless = [
        (Event::Said("x".repeat(1024)), Failure::TooLong),
        (Event::Said(String::new()), Failure::TooLong),
        (Event::Call(call), Failure::TooManyCalls),
    ];
    for (event, failure) in endless {
        let mut a: Assistant<()> = Assistant::new("", Vec::new(), Box::new(Endless(event)));
        a.send("go");
        a.tick(&mut ());
        assert!(!a.busy());
        assert_eq!(a.records().last(), Some(&Record::Failed(failure)));
        let of = |wanted: fn(&Record) -> bool| a.records().iter().filter(|r| wanted(r)).count();
        let (called, returned) = (of(|r| matches!(r, Record::Called(_))), of(|r| matches!(r, Record::Returned(_))));
        assert_eq!(called, returned, "every call has its result");
    }
}

/// Two calls under one id: a yes to one isn't a yes to the other.
#[test]
fn a_yes_is_for_one_call() {
    struct Twins(Vec<Event>);
    impl Agent for Twins {
        fn start(&mut self, _: Turn<'_>) {}
        fn poll(&mut self) -> Option<Event> {
            self.0.pop()
        }
        fn result(&mut self, _: &Returned) {}
        fn stop(&mut self) {}
    }
    let call = |n: u64| Event::Call(Call { id: "same".into(), tool: "add".into(), parameters: json!(n) });
    let add = |s: &mut Vec<u64>, p: &Value| {
        s.extend(p.as_u64());
        Ok(String::new())
    };
    let tools = vec![Tool::new("add", "", Effect::Undoable, json!({}), add)];
    let (mut a, mut state) = (Assistant::new("", tools, Box::new(Twins(vec![call(2), call(1)]))), Vec::new());
    a.send("go");
    a.tick(&mut state);
    a.answer("same", Answer::Allow);
    a.tick(&mut state);
    assert_eq!((state.as_slice(), a.questions().count()), ([1].as_slice(), 1));
}

#[test]
fn always_holds_until_the_conversation_is_reopened() {
    let add = || calls("add", json!({}));
    let tool = || {
        Tool::new("add", "", Effect::Undoable, json!({}), |n: &mut u32, _| {
            *n += 1;
            Ok(String::new())
        })
    };
    let mut a = Assistant::new("", vec![tool()], Box::new(Script::new([add(), add(), says("Done."), add()])));
    let mut n = 0;
    a.send("go");
    a.tick(&mut n);
    let id = a.questions().next().unwrap().call.id.clone();
    a.answer(&id, Answer::AllowAlways);
    a.tick(&mut n);
    assert_eq!((n, a.busy()), (2, false));

    a.restore(a.records().to_vec());
    a.send("again");
    a.tick(&mut n);
    assert_eq!((n, a.questions().count()), (2, 1));
}

/// What is saved is ours: this file must stay readable, whatever the engine becomes.
#[test]
fn a_saved_conversation_keeps_its_form() {
    let records = [
        Record::User("add milk".into()),
        Record::Assistant("Yes.".into()),
        Record::Called(Call { id: "1".into(), tool: "add".into(), parameters: json!({"title": "milk"}) }),
        Record::Returned(Returned::new("1", Outcome::Done("added".into()))),
        Record::Returned(Returned::new("2", Outcome::Refused)),
        Record::Failed(Failure::Model("no answer".into())),
    ];
    let saved = json!([
        {"user": "add milk"},
        {"assistant": "Yes."},
        {"called": {"id": "1", "tool": "add", "parameters": {"title": "milk"}}},
        {"returned": {"id": "1", "outcome": {"done": "added"}}},
        {"returned": {"id": "2", "outcome": "refused"}},
        {"failed": {"model": "no answer"}},
    ]);
    assert_eq!(serde_json::to_value(&records).unwrap(), saved);
    assert_eq!(serde_json::from_value::<Vec<Record>>(saved).unwrap(), records);
}

#[test]
fn plan_is_the_mode_that_never_asks() {
    let tool = Tool::new("add", "", Effect::Undoable, json!({}), |_: &mut (), _| Ok(String::new()));
    let mut a = Assistant::new("", vec![tool], Box::new(Script::new([calls("add", json!({}))])));
    a.mode = Mode::Plan;
    a.send("go");
    a.tick(&mut ());
    assert!(a.questions().next().is_none() && !a.busy());
}

/// A turn ends with what it cost, summed over its calls to the model; after why it failed,
/// if it did.
#[test]
fn a_turn_ends_with_what_it_cost() {
    let list = |s: &mut Vec<u64>, _: &Value| Ok(format!("{s:?}"));
    let tools = || vec![Tool::new("list", "", Effect::Read, json!({}), list)];
    let mut a = Assistant::new("", tools(), Box::new(Script::new([calls("list", json!({})), says("None.")])));
    a.send("go");
    a.tick(&mut Vec::new());
    let spent = Spent { model: "script".into(), calls: 2, ..Spent::default() };
    assert_eq!(a.records().last(), Some(&Record::Spent(spent)), "{:?}", a.records());

    struct Fails(Vec<Event>);
    impl Agent for Fails {
        fn start(&mut self, _: Turn<'_>) {}
        fn poll(&mut self) -> Option<Event> {
            self.0.pop()
        }
        fn result(&mut self, _: &Returned) {}
        fn stop(&mut self) {}
    }
    let (spent, failure) = (Spent { model: "m".into(), calls: 1, ..Spent::default() }, Failure::Model("down".into()));
    let events = vec![Event::Failed(failure.clone()), Event::Spent(spent.clone())];
    let mut a: Assistant<()> = Assistant::new("", Vec::new(), Box::new(Fails(events)));
    a.send("go");
    a.tick(&mut ());
    assert_eq!(a.records(), [Record::User("go".into()), Record::Failed(failure), Record::Spent(spent)]);
}

/// A list that can't hold the same thing twice: what adding would do can fail, and changes with it.
fn adding() -> Tool<Vec<String>> {
    let title = |p: &Value| p["title"].as_str().map(String::from).ok_or("`title` is missing".to_string());
    let add = move |s: &mut Vec<String>, p: &Value| {
        s.push(title(p)?);
        Ok(String::from("added"))
    };
    let preview = move |s: &Vec<String>, p: &Value| {
        let title = title(p)?;
        if s.contains(&title) { Err(format!("{title} is there already")) } else { Ok(json!({"after": s.len()})) }
    };
    Tool::new("add", "", Effect::Permanent, json!({}), add).previewing(preview)
}

fn adds(replies: Vec<crate::testing::Reply>, mode: Mode) -> Assistant<Vec<String>> {
    let mut a = Assistant::new("", vec![adding()], Box::new(Script::new(replies)));
    a.mode = mode;
    a.send("go");
    a
}

#[test]
fn what_cant_be_undone_is_asked_each_time() {
    let both = calls("add", json!({"title": "a"})).and_calls("add", json!({"title": "b"}));
    let mut a = adds(vec![both, calls("add", json!({"title": "c"}))], Mode::Auto);
    let mut list = Vec::new();
    a.tick(&mut list);
    let question = a.questions().next().unwrap();
    assert!(!question.always, "the button for it isn't offered");
    let id = question.call.id.clone();
    a.answer(&id, Answer::AllowAlways);
    a.tick(&mut list);
    assert_eq!((list.as_slice(), a.questions().count()), (["a".to_string()].as_slice(), 1), "b is asked still");
}

/// The state changed between the question and the yes: the call would do something else.
#[test]
fn a_yes_is_for_what_was_shown() {
    let mut a = adds(vec![calls("add", json!({"title": "a"})), says("Done.")], Mode::Ask);
    let mut list = Vec::new();
    a.tick(&mut list);
    assert_eq!(a.questions().next().unwrap().shown, Some(&json!({"after": 0})));
    list.push("theirs".to_string());
    a.answer("call-1", Answer::Allow);
    a.tick(&mut list);
    assert_eq!(list, ["theirs"], "asked again");
    assert_eq!(a.questions().next().unwrap().shown, Some(&json!({"after": 1})));
    a.answer("call-1", Answer::Allow);
    a.tick(&mut list);
    assert_eq!((list, a.busy()), (vec!["theirs".to_string(), "a".to_string()], false));
}

/// Nor is one that can't be done any more when the yes comes.
#[test]
fn what_cant_be_done_isnt_asked() {
    let failed = |a: &Assistant<Vec<String>>, why: &str| {
        let returned = Returned::new("call-1", Outcome::Failed(why.into()));
        assert!(a.records().contains(&Record::Returned(returned)), "{:?}", a.records());
        assert!(!a.busy());
    };
    let mut a = adds(vec![calls("add", json!({"title": "a"})), says("Sorry.")], Mode::Ask);
    a.tick(&mut vec!["a".to_string()]);
    failed(&a, "a is there already");

    let mut a = adds(vec![calls("add", json!({"title": "a"})), says("Sorry.")], Mode::Ask);
    let mut list = Vec::new();
    a.tick(&mut list);
    list.push("a".to_string());
    a.answer("call-1", Answer::Allow);
    a.tick(&mut list);
    failed(&a, "a is there already");
    assert_eq!(list.len(), 1);
}
