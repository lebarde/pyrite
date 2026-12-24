//! `pyrite-cli acp`, end to end: the real binary, an editor of the tests' own making over its
//! standard input and output, and a model that is a server on this machine. That each message is
//! the protocol's is checked in `pyrite_assistant::acp`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test, its helpers included"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use serde_json::{Value, json};

const PATIENCE: Duration = Duration::from_secs(30);

/// What the model does with a request.
#[derive(Clone)]
enum Does {
    Says(&'static str),
    Calls(&'static str, Value),
    /// It begins to speak, then says nothing more.
    Hangs,
    /// It begins to speak, then the server is gone.
    Dies,
}

/// A model that does these, one a request; its address.
fn model(all: Vec<Does>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut all = all.into_iter();
        while let Ok((stream, _)) = listener.accept() {
            let get = is_get(&stream);
            let does = if get { None } else { all.next() };
            std::thread::spawn(move || answer(stream, get, does));
        }
    });
    address
}

fn is_get(stream: &TcpStream) -> bool {
    let mut reader = BufReader::new(stream);
    let (mut first, mut length) = (String::new(), 0);
    reader.read_line(&mut first).unwrap();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        match line.trim().to_lowercase().split_once(':') {
            Some(("content-length", n)) => length = n.trim().parse().unwrap(),
            Some(_) => {}
            None => break,
        }
    }
    reader.read_exact(&mut vec![0; length]).unwrap();
    first.starts_with("GET")
}

fn answer(mut stream: TcpStream, get: bool, does: Option<Does>) {
    if get {
        let body = r#"{"data": [{"id": "test", "context_length": 9000}]}"#;
        let head = format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len());
        return stream.write_all(format!("{head}{body}").as_bytes()).unwrap();
    }
    let chunk = |delta: Value, finish: Value| {
        let choice = json!({"index": 0, "delta": delta, "finish_reason": finish});
        format!(
            "data: {}\n\n",
            json!({"id": "x", "object": "chat.completion.chunk", "created": 0, "model": "test", "choices": [choice]})
        )
    };
    let mut say = |text: String| {
        // The program may be gone.
        let _ = stream.write_all(text.as_bytes()).and_then(|()| stream.flush());
    };
    say("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n".into());
    let (delta, finish) = match does {
        Some(Does::Says(text)) => (json!({"content": text}), "stop"),
        Some(Does::Calls(tool, parameters)) => {
            let function = json!({"name": tool, "arguments": parameters.to_string()});
            (
                json!({"tool_calls": [{"index": 0, "id": "call", "type": "function", "function": function}]}),
                "tool_calls",
            )
        }
        Some(Does::Hangs) => {
            say(chunk(json!({"content": "Let me"}), Value::Null));
            return std::thread::sleep(PATIENCE);
        }
        Some(Does::Dies) | None => return say(chunk(json!({"content": "Let me"}), Value::Null)),
    };
    say(chunk(delta, Value::Null));
    say(format!("{}data: [DONE]\n\n", chunk(json!({}), json!(finish))));
}

/// An editor: the program it started, and what it says, a message at a time.
struct Editor {
    program: Child,
    input: Option<ChildStdin>,
    heard: Receiver<Value>,
    requests: u64,
    dir: PathBuf,
}

impl Editor {
    /// An editor that works in `cwd` (from the test's folder), whose assistant talks with `address`.
    fn new(name: &str, address: &str) -> Editor {
        let dir = std::env::temp_dir().join(format!("pyrite-cli-acp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for folder in ["profile", "cache", "code", "vault/.pyrite", "vault/Choir"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        std::fs::write(dir.join("vault/Choir/Spring.md"), "The concert is in May.").unwrap();
        let setup = json!({"connectors": [{"name": "Home", "address": address}], "models": ["Home/test"]});
        std::fs::write(dir.join("profile/assistant.json"), setup.to_string()).unwrap();
        let mut program = Command::new(env!("CARGO_BIN_EXE_pyrite-cli"))
            .args(["acp", "--vault"])
            .arg(dir.join("vault"))
            .env("PYRITE_PROFILE_DIR", dir.join("profile"))
            .env("PYRITE_CACHE_DIR", dir.join("cache"))
            .env("PYRITE_LANG", "en")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (say, heard) = channel();
        let output = BufReader::new(program.stdout.take().unwrap());
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                // Nothing else may be written there.
                let message = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"));
                if say.send(message).is_err() {
                    return;
                }
            }
        });
        let input = program.stdin.take();
        let mut editor = Editor { program, input, heard, requests: 0, dir };
        let asked = editor.ask("initialize", json!({"protocolVersion": 1, "clientCapabilities": {}}));
        assert_eq!(editor.until(asked).1["result"]["agentInfo"]["name"], "pyrite");
        editor
    }

    fn send(&mut self, message: &Value) {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{message}").and_then(|()| input.flush()).unwrap();
    }

    fn ask(&mut self, method: &str, params: Value) -> u64 {
        self.requests += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": self.requests, "method": method, "params": params}));
        self.requests
    }

    fn hear(&self) -> Value {
        self.heard.recv_timeout(PATIENCE).expect("nothing more was said")
    }

    /// What is said until the answer to the request `id`; and that answer.
    fn until(&self, id: u64) -> (Vec<Value>, Value) {
        let mut said = Vec::new();
        loop {
            let message = self.hear();
            if message["id"] == id && message.get("method").is_none() {
                return (said, message);
            }
            said.push(message);
        }
    }

    fn begin(&mut self) -> String {
        let asked = self.ask("session/new", json!({"cwd": self.dir.join("code"), "mcpServers": []}));
        self.until(asked).1["result"]["sessionId"].as_str().expect("a conversation").to_string()
    }

    fn say(&mut self, id: &str, text: &str) -> u64 {
        self.ask("session/prompt", json!({"sessionId": id, "prompt": [{"type": "text", "text": text}]}))
    }

    fn note(&self) -> String {
        std::fs::read_to_string(self.dir.join("vault/Choir/Spring.md")).unwrap()
    }

    /// The editor closes: the program ends by itself.
    fn close(mut self) {
        self.input = None;
        let begun = std::time::Instant::now();
        while self.program.try_wait().unwrap().is_none() {
            assert!(begun.elapsed() < PATIENCE, "still there");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(self.program.wait().unwrap().success());
        std::fs::remove_dir_all(&self.dir).unwrap();
    }
}

fn said(messages: &[Value], kind: &str) -> String {
    let updates = messages.iter().filter_map(|m| m.pointer("/params/update"));
    updates.filter(|u| u["sessionUpdate"] == kind).filter_map(|u| u["content"]["text"].as_str()).collect()
}

/// A change made from an editor: the model's call, the person's yes, the note on the disk, its
/// former text in File Recovery, the conversation kept with those of the window.
#[test]
fn an_editor_changes_a_note() {
    let edit = json!({"path": "Choir/Spring.md", "old": "May", "new": "June"});
    let address = model(vec![Does::Calls("edit_note", edit), Does::Says("It is in June now.")]);
    let mut editor = Editor::new("edit", &address);
    let id = editor.begin();
    let turn = editor.say(&id, "The concert moves to June");
    let question = loop {
        let message = editor.hear();
        if message["method"] == "session/request_permission" {
            break message;
        }
    };
    assert_eq!(editor.note(), "The concert is in May.");
    let answer = json!({"outcome": {"outcome": "selected", "optionId": "allow"}});
    editor.send(&json!({"jsonrpc": "2.0", "id": question["id"], "result": answer}));
    let (messages, end) = editor.until(turn);
    assert_eq!(end["result"]["stopReason"], "end_turn", "{end}");
    assert_eq!(said(&messages, "agent_message_chunk"), "It is in June now.");
    assert_eq!(editor.note(), "The concert is in June.");
    assert!(editor.dir.join(format!("vault/.pyrite/assistant/{id}.jsonl")).exists());
    assert!(editor.dir.join("cache/recovery").is_dir());
    editor.close();
}

/// Stopped while the model speaks, a turn ends as cancelled; the next one goes on. So does one
/// whose server dies in the middle: it is an error for the editor, and nothing else.
#[test]
fn a_turn_stopped_and_a_server_that_dies() {
    let mut editor = Editor::new("stop", &model(vec![Does::Hangs, Does::Dies, Does::Says("Here.")]));
    let id = editor.begin();
    let turn = editor.say(&id, "hello");
    while said(&[editor.hear()], "agent_message_chunk").is_empty() {}
    editor.send(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": id}}));
    assert_eq!(editor.until(turn).1["result"]["stopReason"], "cancelled");
    let turn = editor.say(&id, "again");
    let end = editor.until(turn).1;
    assert!(end["error"]["message"].as_str().is_some_and(|m| m.starts_with("The model gave no answer")), "{end}");
    let turn = editor.say(&id, "and now?");
    let (messages, end) = editor.until(turn);
    assert_eq!(
        (end["result"]["stopReason"].as_str(), said(&messages, "agent_message_chunk")),
        (Some("end_turn"), "Here.".into())
    );
    editor.close();
}

/// The editor closes while the model speaks: the program doesn't wait for it.
#[test]
fn an_editor_that_closes_ends_it() {
    let mut editor = Editor::new("close", &model(vec![Does::Hangs]));
    let id = editor.begin();
    editor.say(&id, "hello");
    while said(&[editor.hear()], "agent_message_chunk").is_empty() {}
    editor.close();
}

/// A folder that is a vault is the one worked in; elsewhere, the last one opened; and without any,
/// the editor is told what to do.
#[test]
fn the_vault_is_the_editors_folder_or_the_last_one() {
    let run = |cache: &Path, cwd: &Path| {
        let mut program = Command::new(env!("CARGO_BIN_EXE_pyrite-cli"));
        program.arg("acp").env("PYRITE_PROFILE_DIR", cache.join("profile")).env("PYRITE_CACHE_DIR", cache);
        let mut child = program.env("PYRITE_LANG", "en").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut input = child.stdin.take().unwrap();
        for (id, method, params) in
            [(1, "initialize", json!({"protocolVersion": 1})), (2, "session/list", json!({"cwd": cwd}))]
        {
            writeln!(input, "{}", json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).unwrap();
        }
        drop(input);
        let out = child.wait_with_output().unwrap();
        String::from_utf8(out.stdout).unwrap().lines().last().unwrap().to_string()
    };
    let dir = std::env::temp_dir().join(format!("pyrite-cli-acp-vaults-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (vault, title) in [("mine", "of mine"), ("last", "of the last")] {
        std::fs::create_dir_all(dir.join(vault).join(".pyrite/assistant")).unwrap();
        let kept = format!("{}\n", json!({"title": title, "began": "x"}));
        std::fs::write(dir.join(vault).join(".pyrite/assistant/2026-01-01_00-00-00.jsonl"), kept).unwrap();
    }
    std::fs::create_dir_all(dir.join("mine/Folder")).unwrap();
    std::fs::create_dir_all(dir.join("cache")).unwrap();
    assert!(run(&dir.join("cache"), &dir).contains("Open a vault in Pyrite first"));
    let vaults = json!({"vaults": [dir.join("last")]}).to_string();
    std::fs::write(dir.join("cache/vaults.json"), &vaults).unwrap();
    assert!(run(&dir.join("cache"), &dir).contains("of the last"));
    assert!(run(&dir.join("cache"), &dir.join("mine/Folder")).contains("of mine"));
    assert_eq!(std::fs::read_to_string(dir.join("cache/vaults.json")).unwrap(), vaults, "the list is the window's");
    std::fs::remove_dir_all(dir).unwrap();
}
