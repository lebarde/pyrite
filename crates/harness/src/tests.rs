use serde_json::{Value, json};

use crate::testing::{Script, calls, check, says};
use crate::{
    Agent, Answer, Assistant, Call, Decision, Effect, Event, Failure, Mode, Outcome, Record, Returned, Spent, Tool,
    Turn,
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

/// A server that begins its ids again at each turn: each call keeps its own result, so that the
/// change put back is the one that was meant. The engine hears of its own ids.
#[test]
fn each_call_has_an_id_of_its_own() {
    struct Again(std::rc::Rc<std::cell::RefCell<Vec<String>>>, bool);
    impl Agent for Again {
        fn start(&mut self, _: Turn<'_>) {
            self.1 = true;
        }
        fn poll(&mut self) -> Option<Event> {
            let call = || Event::Call(Call { id: "0".into(), tool: "add".into(), parameters: json!({"title": "a"}) });
            std::mem::take(&mut self.1).then(call)
        }
        fn result(&mut self, returned: &Returned) {
            self.0.borrow_mut().push(returned.id.clone());
        }
        fn stop(&mut self) {}
    }
    let heard = std::rc::Rc::default();
    let add = |n: &mut u64, _: &Value| {
        *n += 1;
        Ok(format!("{n}"))
    };
    let tools = vec![Tool::new("add", "", Effect::Read, json!({}), add)];
    let mut a = Assistant::new("", tools, Box::new(Again(std::rc::Rc::clone(&heard), false)));
    for _ in 0..3 {
        a.send("go");
        a.tick(&mut 0);
        a.stop();
    }
    let ids: Vec<&str> = a
        .records()
        .iter()
        .filter_map(|r| if let Record::Returned(r) = r { Some(r.id.as_str()) } else { None })
        .collect();
    assert_eq!(ids, ["0", "0-2", "0-3"]);
    assert_eq!(*heard.borrow(), ["0", "0", "0"]);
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
        if s.contains(&title) {
            Err(format!("{title} is there already"))
        } else {
            Ok(json!({"add": title, "after": s.len()}))
        }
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
    assert_eq!(a.questions().next().unwrap().shown, Some(&json!({"add": "a", "after": 0})));
    list.push("theirs".to_string());
    a.answer("call-1", Answer::Allow);
    a.tick(&mut list);
    assert_eq!(list, ["theirs"], "asked again");
    assert_eq!(a.questions().next().unwrap().shown, Some(&json!({"add": "a", "after": 1})));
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

/// Nobody is there: whatever the model sends, nothing is done. What it proposed waits, a restart
/// included, and runs once, when the person accepts it.
#[test]
fn what_is_proposed_isnt_done() {
    let title = |t: &str| json!({"title": t});
    let replies = vec![
        calls("add", title("a"))
            .and_calls("add", title("a"))
            .and_calls("add", title("there"))
            .and_calls("add", json!({})),
        calls("add", title("b")),
        says("Two proposals."),
    ];
    let mut a = adds(replies, Mode::Propose);
    let mut list = vec!["there".to_string()];
    a.tick(&mut list);
    assert_eq!((list.len(), a.busy(), a.questions().count()), (1, false, 0), "nothing is done, nor asked");
    let ids = |a: &Assistant<Vec<String>>| a.proposals().map(|c| c.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&a), ["call-1", "call-5"], "not twice, nor what can't be done: {:?}", a.records());

    let saved = serde_json::to_string(a.records()).unwrap();
    let mut a = Assistant::new("", vec![adding()], Box::new(Script::default()));
    a.restore(serde_json::from_str(&saved).unwrap());
    a.tick(&mut list);
    assert_eq!((list.len(), a.busy()), (1, false), "reopening does nothing either");
    assert_eq!(a.preview("call-1", &list), Ok(json!({"add": "a", "after": 1})));
    a.accept("call-1", &mut list).unwrap();
    assert_eq!(list, ["there", "a"]);
    assert!(a.accept("call-1", &mut list).is_err() && a.refuse("call-1", None).is_err(), "once");
    a.refuse("call-5", Some("not now".into())).unwrap();
    assert!(a.accept("call-5", &mut list).is_err(), "refused");
    assert_eq!((list.len(), ids(&a).len()), (2, 0));
    let refused = Record::Decided { id: "call-5".into(), decision: Decision::Refused(Some("not now".into())) };
    assert_eq!(a.records().last(), Some(&refused));
    assert!(a.may_put_back("call-1").is_some() && a.may_put_back("call-5").is_none());
}

/// Two changes about the same thing exclude each other: the first one stays.
#[test]
fn one_proposal_for_each_thing() {
    let preview = |_: &(), p: &Value| Ok(json!({"target": p["note"], "text": p["text"]}));
    let write = Tool::new("write", "", Effect::Undoable, json!({}), |(): &mut (), _: &Value| Ok(String::new()));
    let call = |note: &str, text: &str| calls("write", json!({"note": note, "text": text}));
    let replies = vec![call("a", "one"), call("a", "two"), call("b", "one"), says("Two.")];
    let mut a = Assistant::new("", vec![write.previewing(preview)], Box::new(Script::new(replies)));
    a.mode = Mode::Propose;
    a.send("go");
    a.tick(&mut ());
    let texts: Vec<&Value> = a.proposals().map(|c| &c.parameters).collect();
    assert_eq!(texts, [&json!({"note": "a", "text": "one"}), &json!({"note": "b", "text": "one"})]);
}

/// A proposal that can't be made any more waits still, and says why.
#[test]
fn a_proposal_may_be_out_of_date() {
    let mut a = adds(vec![calls("add", json!({"title": "a"})), says("One.")], Mode::Propose);
    let mut list = Vec::new();
    a.tick(&mut list);
    list.push("a".to_string());
    assert_eq!(a.accept("call-1", &mut list), Err("a is there already".into()));
    assert_eq!((list.len(), a.proposals().count()), (1, 1));
}

#[test]
fn proposals_are_few() {
    let many =
        (0..30).fold(crate::testing::Reply::default(), |r, n| r.and_calls("add", json!({"title": n.to_string()})));
    let mut a = adds(vec![many, says("Many.")], Mode::Propose);
    a.tick(&mut Vec::new());
    assert_eq!(a.proposals().count(), crate::MAX_PROPOSALS);
}

/// An engine whose model holds `room` tokens: it counts what it is sent, four bytes a token, and
/// remembers it. `cuts`: past its room it takes the end only, and says nothing.
struct Counts {
    replies: std::collections::VecDeque<crate::testing::Reply>,
    events: std::collections::VecDeque<Event>,
    sent: u64,
    cuts: u64,
    waiting: usize,
    n: usize,
    seen: std::rc::Rc<std::cell::RefCell<Vec<(String, Vec<Record>)>>>,
}

impl Counts {
    fn next(&mut self) {
        let reply = self.replies.pop_front().unwrap_or_else(|| says("ok"));
        let written = reply.text.len() as u64 / 4;
        self.events.push_back(Event::Said(reply.text));
        self.waiting = reply.calls.len();
        for (tool, parameters) in reply.calls {
            self.n += 1;
            self.events.push_back(Event::Call(Call { id: format!("call-{}", self.n), tool, parameters }));
        }
        let read = Some(self.sent.min(self.cuts));
        self.sent += written;
        self.events.push_back(Event::Spent(Spent { calls: 1, read, written: Some(written), ..Spent::default() }));
        if self.waiting == 0 {
            self.events.push_back(Event::Done);
        }
    }
}

impl Agent for Counts {
    fn start(&mut self, turn: Turn<'_>) {
        self.events.clear();
        self.seen.borrow_mut().push((turn.instructions.to_string(), turn.records.to_vec()));
        self.sent = (serde_json::to_string(turn.records).unwrap().len() / 4) as u64;
        self.next();
    }
    fn poll(&mut self) -> Option<Event> {
        self.events.pop_front()
    }
    fn result(&mut self, returned: &Returned) {
        self.sent += returned.outcome.for_model().len() as u64 / 4;
        self.waiting -= 1;
        if self.waiting == 0 {
            self.next();
        }
    }
    fn stop(&mut self) {
        self.events.clear();
    }
}

type Seen = std::rc::Rc<std::cell::RefCell<Vec<(String, Vec<Record>)>>>;

/// A conversation with a model that counts, and a tool that reads as many letters as asked.
fn counted(replies: Vec<crate::testing::Reply>, cuts: u64) -> (Assistant<()>, Seen) {
    let seen = Seen::default();
    let agent = Counts {
        replies: replies.into(),
        events: Default::default(),
        sent: 0,
        cuts,
        waiting: 0,
        n: 0,
        seen: std::rc::Rc::clone(&seen),
    };
    let read = |(): &mut (), p: &Value| Ok("x".repeat(p["letters"].as_u64().unwrap_or(0) as usize));
    let tool = Tool::new("read", "", Effect::Read, json!({}), read);
    (Assistant::new("Be brief.", vec![tool], Box::new(agent)), seen)
}

/// Past four fifths of what the model holds, what came before the person's last message is summed
/// up first; the records keep it all, and a restart changes nothing.
#[test]
fn a_long_conversation_is_summed_up() {
    let long = |n: u64| says(&format!("{n}{}", "y".repeat(2_000)));
    let (mut a, seen) = counted(vec![long(1), long(2), says("They spoke of y."), says("Fine.")], u64::MAX);
    a.set_context(Some(1_200));
    for message in ["one", "two", "three"] {
        a.send(message);
        a.tick(&mut ());
        assert!(!a.busy());
    }
    let records = a.records().to_vec();
    let summary = Record::Compacted { summary: "They spoke of y.".into(), tail: 1 };
    let at = records.iter().position(|r| *r == summary).expect("summed up");
    assert_eq!(records[at - 1], Record::User("three".into()), "after what the person said");
    assert_eq!(records.iter().filter(|r| matches!(r, Record::Assistant(_))).count(), 3, "all is kept");
    let calls = seen.borrow().clone();
    assert_eq!(calls.len(), 4, "one more for the summary");
    let (instructions, told) = &calls[2];
    assert!(instructions.contains("Sum it up"), "{instructions}");
    assert!(matches!(&told[..], [Record::User(t)] if t.contains("PERSON: one") && !t.contains("three")), "{told:?}");
    assert_eq!(calls[3].1, [summary, Record::User("three".into())]);
    assert!(a.held() < 200, "room again: {}", a.held());
    let spent = records.last().and_then(|r| if let Record::Spent(s) = r { Some(s.calls) } else { None });
    assert_eq!(spent, Some(2), "the summary is in what the turn cost");

    let (mut again, seen) = counted(vec![says("Yes.")], u64::MAX);
    again.restore(records);
    again.send("four");
    again.tick(&mut ());
    let told = seen.borrow()[0].1.clone();
    assert!(matches!(told.first(), Some(Record::Compacted { .. })), "{told:?}");
    assert!(!told.iter().any(|r| matches!(r, Record::Assistant(t) if t.contains('y'))));
}

/// A server that cuts without a word is seen to: its count stays where it was. What it can really
/// hold is known from then on, whatever it said.
#[test]
fn a_server_that_cuts_without_a_word_is_seen() {
    let long = || says(&"y".repeat(2_000));
    let (mut a, seen) = counted((0..8).map(|_| long()).collect(), 1_200);
    a.set_context(Some(100_000));
    for _ in 0..5 {
        a.send("go on");
        a.tick(&mut ());
    }
    assert_eq!(a.context(), Some(1_200));
    a.send("go on");
    a.tick(&mut ());
    assert!(a.records().iter().any(|r| matches!(r, Record::Compacted { .. })), "{}", a.held());
    assert!(seen.borrow().iter().any(|(i, _)| i.contains("Sum it up")));

    // One that counts right is believed, whatever the turn did.
    let (mut a, _) = counted(vec![long(), calls("read", json!({"letters": 900})), long(), long()], u64::MAX);
    a.set_context(Some(100_000));
    for _ in 0..3 {
        a.send("go on");
        a.tick(&mut ());
    }
    assert_eq!(a.context(), Some(100_000));
}

/// In one turn too: what a tool gives is refused when the model has no room for it, and says how
/// much there is.
#[test]
fn a_result_too_long_for_the_room_left_is_refused() {
    let read = |n: u64| calls("read", json!({"letters": n}));
    let (mut a, _) = counted(vec![read(3_000), read(9_000), read(300), says("Done.")], u64::MAX);
    a.set_context(Some(3_000));
    a.send("go");
    a.tick(&mut ());
    let outcomes: Vec<bool> = a
        .records()
        .iter()
        .filter_map(|r| if let Record::Returned(r) = r { Some(r.outcome.is_done()) } else { None })
        .collect();
    assert_eq!(outcomes, [true, false, true], "{:?}", a.records());
}

/// The person asks for it: all is summed up, with what they want kept; nothing new, nothing done.
#[test]
fn the_person_has_it_summed_up() {
    let (mut a, seen) = counted(vec![says("Yes."), says(""), says("Again.")], u64::MAX);
    assert!(!a.sum_up(""), "nothing was said");
    a.send("one");
    a.tick(&mut ());
    assert!(a.sum_up("the dates"));
    assert!(a.busy() && a.summing_up());
    a.tick(&mut ());
    assert!(!a.busy());
    assert!(matches!(&seen.borrow()[1].1[..], [Record::User(t)] if t.ends_with("above all: the dates")));
    // The model said nothing: the text itself, cut short, does instead.
    let summary = a
        .records()
        .iter()
        .find_map(|r| if let Record::Compacted { summary, tail: 0 } = r { Some(summary) } else { None });
    assert_eq!(summary.map(String::as_str), Some("PERSON: one\n\nASSISTANT: Yes."));
    assert!(!a.sum_up(""), "nothing since");
    a.send("two");
    a.tick(&mut ());
    assert!(!a.busy());
}

/// The model can't be reached: the turn fails as any other, and the message is still there.
#[test]
fn a_summary_that_fails_ends_the_turn() {
    struct Down;
    impl Agent for Down {
        fn start(&mut self, _: Turn<'_>) {}
        fn poll(&mut self) -> Option<Event> {
            Some(Event::Failed(Failure::Model("down".into())))
        }
        fn result(&mut self, _: &Returned) {}
        fn stop(&mut self) {}
    }
    let mut a: Assistant<()> = Assistant::new("", Vec::new(), Box::new(Down));
    a.set_context(Some(100));
    a.restore(vec![Record::User("x".repeat(500)), Record::Assistant("y".into())]);
    a.send("go");
    a.tick(&mut ());
    assert!(!a.busy());
    let end = [Record::User("go".into()), Record::Failed(Failure::Model("down".into()))];
    assert_eq!(a.records().get(2..), Some(&end[..]));
}

/// A small model may weigh things up for ever: past what it may think in one call, it is told to get
/// on, once; if it goes on, the turn ends. What it had done in the turn stays done, once.
#[test]
fn a_model_that_only_thinks_is_hurried() {
    /// It calls a tool, then thinks without end, and `heeds` what it is told or not.
    struct Dreamer {
        heeds: bool,
        starts: Vec<(bool, usize)>,
        events: Vec<Event>,
        endless: bool,
    }
    impl Agent for Dreamer {
        fn start(&mut self, turn: Turn<'_>) {
            assert_eq!(turn.thinks, self.starts.is_empty(), "asked not to, the second time");
            self.starts.push((turn.thinks, turn.records.len()));
            let call = Call { id: "1".into(), tool: "add".into(), parameters: json!({"title": "a"}) };
            let hurried = self.starts.len() > 1;
            self.endless = hurried && !self.heeds;
            self.events =
                if hurried { vec![Event::Done, Event::Said("Here.".into())] } else { vec![Event::Call(call)] };
        }
        fn poll(&mut self) -> Option<Event> {
            if self.endless { Some(Event::Thought("Wait, let me see. ".into())) } else { self.events.pop() }
        }
        fn result(&mut self, _: &Returned) {
            self.endless = true;
        }
        fn stop(&mut self) {
            self.endless = false;
        }
    }
    for heeds in [true, false] {
        let dreamer = Dreamer { heeds, starts: Vec::new(), events: Vec::new(), endless: false };
        let mut a = Assistant::new("Be brief.", vec![adding()], Box::new(dreamer));
        (a.mode, a.patience) = (Mode::Propose, 1_000);
        a.send("go");
        a.tick(&mut Vec::new());
        assert!(!a.busy());
        assert_eq!(a.proposals().count(), 1, "what it had done stays, once");
        let thought: usize = a.records().iter().map(|r| if let Record::Thought(t) = r { t.len() } else { 0 }).sum();
        assert!(thought < 2_100, "{thought}");
        let end = if heeds { Record::Assistant("Here.".into()) } else { Record::Failed(Failure::TooLong) };
        assert_eq!(a.records().last(), Some(&end));
    }
}

/// The same call for the third time, nothing having changed: the model is asked to answer, and has
/// no tool to do otherwise. A call made again after a change is another one.
#[test]
fn a_model_that_turns_in_circles_is_asked_to_answer() {
    let add = |why: &str| calls("add", json!({"title": "a", "why": why}));
    let mut a = adds(vec![add("x"), add("y"), add("z"), add("never heard"), says("One proposal.")], Mode::Propose);
    a.tick(&mut Vec::new());
    assert_eq!((a.busy(), a.proposals().count()), (false, 1), "the same change, whatever its reason");
    let called = a.records().iter().filter(|r| matches!(r, Record::Called(_))).count();
    assert_eq!((called, a.records().iter().any(|r| *r == Record::Assistant("One proposal.".into()))), (3, true));

    let read = || calls("read", json!({}));
    let write = |n: u64| calls("write", json!({"n": n}));
    let replies = vec![read(), write(1), read(), write(2), read(), read(), write(3), says("Done.")];
    let tools = vec![
        Tool::new("read", "", Effect::Read, json!({}), |n: &mut u64, _: &Value| Ok(n.to_string())),
        Tool::new("write", "", Effect::Undoable, json!({}), |n: &mut u64, p: &Value| {
            *n = p["n"].as_u64().unwrap_or(0);
            Ok(String::new())
        }),
    ];
    let mut a = Assistant::new("", tools, Box::new(Script::new(replies)));
    a.mode = Mode::Auto;
    let mut n = 0;
    a.send("go");
    a.tick(&mut n);
    assert_eq!((n, a.records().iter().any(|r| *r == Record::Assistant("Done.".into()))), (3, true));
}
