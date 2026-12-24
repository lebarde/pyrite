//! Rig keeps the conversation's rules, from its loop down to the bytes on the wire: the model
//! is a server on this machine that gives scripted answers in OpenAI's format.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pyrite_harness::testing::{Reply, calls, check, says};
use pyrite_harness::{Agent, Assistant, Call, Effect, Failure, Outcome, Record, Returned, Spent, Tool};

use crate::RigAgent;
use serde_json::{Value, json};

/// The requests the server was sent.
type Asked = Arc<Mutex<Vec<Value>>>;

#[test]
fn rig_keeps_the_rules() {
    check(|replies| agent(replies).0);
}

/// A question is answered after a restart: what the model is sent has each call with its
/// result, though this Rig never saw them.
#[test]
fn the_model_is_sent_the_whole_of_a_saved_conversation() {
    let call = |id: &str| Call { id: id.into(), tool: "add".into(), parameters: json!({"title": id}) };
    let returned = |id: &str, outcome| Record::Returned(Returned::new(id, outcome));
    let (agent, asked) = agent(vec![says("Done.")]);
    let mut a: Assistant<()> = Assistant::new("Be brief.", vec![tool()], agent);
    a.restore(vec![
        Record::User("add a and b".into()),
        Record::Assistant("Yes.".into()),
        Record::Called(call("a")),
        Record::Called(call("b")),
        returned("a", Outcome::Done("added a".into())),
    ]);
    a.answer("b", pyrite_harness::Answer::Refuse);
    settle(&mut a);

    let sent = asked.lock().unwrap().first().cloned().unwrap();
    let messages: Vec<Value> = sent["messages"].as_array().unwrap().clone();
    let roles: Vec<&str> = messages.iter().filter_map(|m| m["role"].as_str()).collect();
    assert_eq!(roles, ["system", "user", "assistant", "tool", "tool"], "{messages:?}");
    assert_eq!(messages[2]["tool_calls"].as_array().map(Vec::len), Some(2));
    let results: Vec<&str> = messages.iter().filter_map(|m| m["tool_call_id"].as_str()).collect();
    assert_eq!(results, ["a", "b"]);
    assert_eq!(sent["tools"][0]["function"]["name"], "add");
}

#[test]
fn a_model_that_calls_without_end_is_stopped() {
    let (agent, asked) = agent((0..60).map(|n| calls("add", json!({"title": n.to_string()}))).collect());
    let mut a: Assistant<()> = Assistant::new("", vec![tool()], agent);
    a.send("go");
    settle(&mut a);
    assert!(a.records().contains(&Record::Failed(Failure::TooManyCalls)), "{:?}", a.records());
    assert_eq!(asked.lock().unwrap().len(), pyrite_harness::MAX_STEPS);
}

/// Asked to answer without its tools, it still calls one; as one that makes tools up.
#[test]
fn a_model_that_insists_on_what_isnt_there_is_stopped() {
    let insists = |name: &str, times: usize| {
        let (agent, asked) = agent(vec![calls(name, json!({})); 60]);
        let mut a: Assistant<()> = Assistant::new("", vec![tool()], agent);
        a.send("go");
        settle(&mut a);
        assert!(a.records().contains(&Record::Failed(Failure::TooManyCalls)), "{:?}", a.records());
        assert_eq!(asked.lock().unwrap().len(), times, "{name}");
    };
    insists("add", 3 + 1 + super::MAX_UNKNOWN_TOOLS);
    insists("wipe_the_disk", 1 + super::MAX_UNKNOWN_TOOLS);
}

/// The turn ends with what it cost: the server's count of tokens, over each answer.
#[test]
fn what_a_turn_cost_is_counted() {
    let (agent, _) = agent(vec![calls("add", json!({})), says("Done.")]);
    let mut a: Assistant<()> = Assistant::new("", vec![tool()], agent);
    a.send("go");
    settle(&mut a);
    let Some(Record::Spent(spent)) = a.records().last() else { panic!("{:?}", a.records()) };
    let Spent { model, calls, read, written, .. } = spent;
    assert_eq!((model.as_str(), *calls, *read, *written), ("test", 2, Some(201), Some(21)));
}

#[test]
fn a_model_that_cannot_be_reached_is_an_error() {
    // A port nobody listens on: it was free a moment ago.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    for address in [format!("http://127.0.0.1:{port}/v1"), "not an address".into(), String::new()] {
        let agent = RigAgent::open_ai(&address, None, "test", || {});
        let mut a: Assistant<()> = Assistant::new("", Vec::new(), Box::new(agent));
        a.send("go");
        settle(&mut a);
        assert!(matches!(a.records().last(), Some(Record::Failed(Failure::Model(_)))), "{:?}", a.records());
    }
}

/// The key is in the request, and nowhere else.
#[test]
fn the_key_is_never_in_an_error() {
    let agent = RigAgent::open_ai("http://127.0.0.1:1/v1", Some("sk-secret"), "test", || {});
    let mut a: Assistant<()> = Assistant::new("", Vec::new(), Box::new(agent));
    a.send("go");
    settle(&mut a);
    assert!(!format!("{:?}", a.records()).contains("sk-secret"));
}

fn tool() -> Tool<()> {
    Tool::new("add", "Adds.", Effect::Read, json!({"type": "object"}), |(): &mut (), _| Ok(String::from("added")))
}

fn settle(a: &mut Assistant<()>) {
    let start = Instant::now();
    while a.busy() {
        a.tick(&mut ());
        assert!(start.elapsed() < Duration::from_secs(20), "no answer: {:?}", a.records());
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// An agent on Rig whose model gives these answers, one a request.
fn agent(replies: Vec<Reply>) -> (Box<dyn Agent>, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    let asked = Asked::default();
    let log = Arc::clone(&asked);
    std::thread::spawn(move || {
        let mut replies = replies.iter().enumerate();
        while let Ok((mut stream, _)) = listener.accept() {
            // Which models it has, or a message to one of them.
            let Some(asked) = request(&stream) else {
                stream.write_all(MODELS.as_bytes()).unwrap();
                continue;
            };
            log.lock().unwrap().push(asked);
            let Some((n, reply)) = replies.next() else { return };
            stream.write_all(answer(n, reply).as_bytes()).unwrap();
        }
    });
    (Box::new(RigAgent::open_ai(&address, None, "test", || {})), asked)
}

/// Its list of models: the one the tests talk with holds 9,000 tokens.
const MODELS: &str = concat!(
    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 48\r\n\r\n",
    r#"{"data": [{"id":"test","context_length": 9000}]}"#
);

/// The body of a message to the model; `None` for a request that has none.
fn request(stream: &TcpStream) -> Option<Value> {
    let mut reader = BufReader::new(stream);
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        match line.trim().to_lowercase().split_once(':') {
            Some(("content-length", n)) => length = n.trim().parse().unwrap(),
            Some(_) => {}
            None if line.trim().is_empty() => break,
            None => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    (length > 0).then(|| serde_json::from_slice(&body).unwrap())
}

/// The server says how much its model holds; past four fifths of it, the model sums the
/// conversation up, then is told the summary with the person's next message.
#[test]
fn a_long_conversation_is_summed_up_on_the_wire() {
    let (agent, asked) = agent(vec![says("Hello."), says("They greeted."), says("Fine.")]);
    let mut a: Assistant<()> = Assistant::new("Be brief.", vec![tool()], agent);
    a.send("hello");
    settle(&mut a);
    assert_eq!(a.context(), Some(9_000));
    assert_eq!(a.held(), 110, "as the server counts: 100 read, 10 written");
    let mut long = a.records().to_vec();
    long.insert(1, Record::Assistant("word ".repeat(6_000)));
    long.retain(|r| !matches!(r, Record::Spent(_)));
    a.restore(long);
    a.send("and now?");
    settle(&mut a);
    let sent = asked.lock().unwrap().clone();
    assert_eq!(sent.len(), 3, "{:?}", a.records());
    let text = |request: &Value, i: usize| request["messages"][i]["content"].to_string();
    assert!(text(&sent[1], 0).contains("Sum it up") && text(&sent[1], 1).contains("PERSON: hello"));
    assert!(sent[1].get("tools").is_none_or(|t| t.as_array().is_none_or(Vec::is_empty)), "no tool to sum up");
    assert_eq!(sent[2]["messages"].as_array().map(Vec::len), Some(2), "the instructions and one message");
    let told = text(&sent[2], 1);
    assert!(told.contains("They greeted.") && told.contains("and now?") && !told.contains("word word"), "{told}");
}

/// A streamed answer, as OpenAI's Chat Completions gives it.
fn answer(n: usize, reply: &Reply) -> String {
    let mut deltas = Vec::new();
    // As Ollama gives it, behind SoloLM.
    if !reply.thought.is_empty() {
        deltas.push(json!({"content": "", "reasoning": reply.thought}));
    }
    // In two pieces, as a model speaks.
    let (head, tail) = reply.text.split_at(reply.text.len() / 2);
    deltas.extend([head, tail].iter().filter(|t| !t.is_empty()).map(|t| json!({"content": t})));
    for (i, (tool, parameters)) in reply.calls.iter().enumerate() {
        deltas.push(json!({"tool_calls": [{"index": i, "id": format!("call-{n}-{i}"), "type": "function",
            "function": {"name": tool, "arguments": parameters.to_string()}}]}));
    }
    let chunk = |delta: Value, finish: Value| {
        let choice = json!({"index": 0, "delta": delta, "finish_reason": finish});
        let chunk =
            json!({"id": "x", "object": "chat.completion.chunk", "created": 0, "model": "test", "choices": [choice]});
        format!("data: {chunk}\n\n")
    };
    let finish = if reply.calls.is_empty() { "stop" } else { "tool_calls" };
    let body: String = deltas.into_iter().map(|d| chunk(d, Value::Null)).collect();
    // What it cost, after the answer, as OpenAI's `stream_options.include_usage` asks.
    let (read, written) = (100 + n, 10 + n);
    let usage = json!({"id": "x", "object": "chat.completion.chunk", "created": 0, "model": "test", "choices": [],
        "usage": {"prompt_tokens": read, "completion_tokens": written, "total_tokens": read + written}});
    let body = format!("{body}{}data: {usage}\n\ndata: [DONE]\n\n", chunk(json!({}), json!(finish)));
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

/// A change the person put back is told to the model with their next message, once.
#[test]
fn the_model_is_told_what_was_put_back() {
    let call = Call { id: "a".into(), tool: "add".into(), parameters: json!({"title": "a"}) };
    let records = vec![
        Record::User("add a".into()),
        Record::Called(call),
        Record::Returned(Returned::new("a", Outcome::Done("added a".into()))),
        Record::Assistant("Added.".into()),
        Record::PutBack("a".into()),
        Record::User("why?".into()),
    ];
    let messages = crate::messages::from_records(&records);
    let said = serde_json::to_string(&messages).unwrap();
    assert_eq!(said.matches("put back what your call `add` (a) changed").count(), 1, "{said}");
    let decided = |decision| Record::Decided { id: "a".into(), decision };
    let mut records = records;
    records.push(decided(pyrite_harness::Decision::Accepted { text: "added".into(), back: None }));
    records.push(decided(pyrite_harness::Decision::Refused(Some("too soon".into()))));
    records.push(Record::User("go on".into()));
    let said = serde_json::to_string(&crate::messages::from_records(&records)).unwrap();
    assert!(said.contains("I accepted the change you proposed with `add` (a)") && said.contains("(a): too soon]"));
    assert!(said.contains("why?"));
}

/// Hurried, the model is asked not to think: only then.
#[test]
fn a_model_hurried_is_asked_not_to_think() {
    let endless = says("Here.").after_thinking(&"Wait, let me see. ".repeat(100));
    let (agent, asked) = agent(vec![endless, says("Here.")]);
    let mut a: Assistant<()> = Assistant::new("", Vec::new(), agent);
    a.patience = 1_000;
    a.send("go");
    settle(&mut a);
    let sent = asked.lock().unwrap().clone();
    let effort: Vec<Option<&Value>> = sent.iter().map(|r| r.get("reasoning_effort")).collect();
    assert_eq!(effort, [None, Some(&json!("none"))]);
    assert_eq!(a.records().last().map(|r| matches!(r, Record::Spent(_))), Some(true), "{:?}", a.records());
}

/// A server that refuses what it is asked beside the words is asked again without.
#[test]
fn a_strict_server_is_asked_again() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    let refused = Arc::new(Mutex::new(0));
    let count = Arc::clone(&refused);
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let said = match request(&stream) {
                None => MODELS.to_string(),
                Some(asked) if asked.get("reasoning_effort").is_some() => {
                    *count.lock().unwrap() += 1;
                    let body = r#"{"error": {"message": "unknown field reasoning_effort"}}"#;
                    let head = "HTTP/1.1 422 Unprocessable\r\nConnection: close";
                    format!("{head}\r\nContent-Length: {}\r\n\r\n{body}", body.len())
                }
                Some(_) => answer(0, &says("Here.")),
            };
            stream.write_all(said.as_bytes()).unwrap();
        }
    });
    let agent = RigAgent::open_ai(&address, None, "test", || {});
    let mut a: Assistant<()> = Assistant::new("", Vec::new(), Box::new(agent));
    a.thinks = false;
    a.send("go");
    settle(&mut a);
    assert_eq!((a.records().get(1), *refused.lock().unwrap()), (Some(&Record::Assistant("Here.".into())), 1));
}
