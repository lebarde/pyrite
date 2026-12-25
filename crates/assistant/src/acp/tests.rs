//! An editor of the tests' own making. Each message it is sent is checked by `reads::check`: here,
//! that it is a message of the protocol; in `conformance/`, which runs these same tests, that the
//! types the protocol publishes read it and lose nothing of it.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use pyrite_engine::chat::Model;
use pyrite_engine::model::Document;
use pyrite_engine::{FileAccess, Session};
use pyrite_harness::Agent;
use pyrite_harness::testing::{Reply, Script, calls, says};
use serde_json::{Value, json};

use super::reads::check;
use super::{Host, Server, Wake};

/// A folder with a vault, and the answers of the models, one list for each connection.
struct Desk {
    dir: PathBuf,
    replies: RefCell<Vec<Vec<Reply>>>,
    reached: RefCell<Vec<String>>,
}

impl Host for Desk {
    fn vault(&self, cwd: &Path) -> Result<PathBuf, String> {
        if cwd.starts_with(&self.dir) { Ok(self.dir.join("vault")) } else { Err("no vault".into()) }
    }

    fn open(&self, vault: &Path) -> Result<Session, String> {
        let mut s = Session::new(Document::new());
        s.access = FileAccess::Unrestricted;
        s.chat.available = true;
        for (id, params) in [
            ("vault.open", json!({"path": vault})),
            ("chat.setConnector", json!({"name": "Home", "address": "http://127.0.0.1:1/v1"})),
            ("chat.addModel", json!({"model": "Home/a"})),
            ("chat.addModel", json!({"model": "Home/b"})),
            ("chat.setDefaultModel", json!({"model": "Home/a"})),
        ] {
            s.run(id, &params).map_err(|e| e.to_string())?;
        }
        Ok(s)
    }

    fn connect(&self, model: &Model, _: Wake) -> Box<dyn Agent> {
        self.reached.borrow_mut().push(model.name.clone());
        let mut replies = self.replies.borrow_mut();
        Box::new(Script::new(if replies.is_empty() { Vec::new() } else { replies.remove(0) }))
    }
}

fn desk(name: &str, replies: Vec<Vec<Reply>>) -> Desk {
    let dir = std::env::temp_dir().join(format!("pyrite-acp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("vault/Choir")).unwrap();
    std::fs::write(dir.join("vault/Choir/Spring.md"), "The concert is in May.").unwrap();
    std::fs::write(dir.join("vault/AGENTS.md"), "Be brief.\n\n/sum-up Sum up $ARGUMENTS.\n").unwrap();
    // Links followed, as the engine has them.
    Desk { dir: dir.canonicalize().unwrap(), replies: RefCell::new(replies), reached: RefCell::default() }
}

fn wake() -> Wake {
    Box::new(|| ())
}

/// The editor's side.
struct Editor<'a> {
    server: Server<'a>,
    requests: u64,
}

impl<'a> Editor<'a> {
    fn new(desk: &'a Desk) -> Editor<'a> {
        let mut editor = Editor { server: Server::new(desk, &wake), requests: 0 };
        let said = editor.ask(
            "initialize",
            json!({"protocolVersion": 1,
            "clientCapabilities": {"session": {"compaction": {}}}}),
        );
        assert_eq!(result(&said)["protocolVersion"], 1);
        editor
    }

    /// Send a request; all that comes back.
    fn ask(&mut self, method: &str, params: Value) -> Vec<Value> {
        self.requests += 1;
        // The protocol lets an id be a text: ours must come back as it was.
        let id = format!("r{}", self.requests);
        self.server.hear(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        self.heard(method)
    }

    fn tell(&mut self, message: Value) -> Vec<Value> {
        self.server.hear(&message);
        self.heard("session/prompt")
    }

    fn heard(&mut self, method: &str) -> Vec<Value> {
        let said = self.server.say();
        said.iter().for_each(|m| check(m, method));
        said
    }

    fn begin(&mut self, desk: &Desk) -> String {
        let said = self.ask("session/new", json!({"cwd": desk.dir, "mcpServers": []}));
        result(&said)["sessionId"].as_str().unwrap().to_string()
    }

    fn say(&mut self, id: &str, text: &str) -> Vec<Value> {
        self.ask("session/prompt", json!({"sessionId": id, "prompt": [{"type": "text", "text": text}]}))
    }
}

fn result(said: &[Value]) -> &Value {
    said.iter().find_map(|m| m.get("result")).unwrap_or_else(|| panic!("no answer: {said:?}"))
}

fn error(said: &[Value]) -> i64 {
    said.iter().find_map(|m| m.pointer("/error/code")?.as_i64()).unwrap_or_else(|| panic!("no error: {said:?}"))
}

/// The updates of one kind.
fn updates<'v>(said: &'v [Value], kind: &str) -> Vec<&'v Value> {
    let updates = said.iter().filter_map(|m| m.pointer("/params/update"));
    updates.filter(|u| u["sessionUpdate"] == kind).collect()
}

fn asked(said: &[Value]) -> Option<&Value> {
    said.iter().find(|m| m["method"] == "session/request_permission")
}

fn choose(question: &Value, option: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": question["id"], "result": {"outcome": {"outcome": "selected", "optionId": option}}})
}

fn edit() -> Reply {
    calls("edit_note", json!({"path": "Choir/Spring.md", "old": "May", "new": "June"}))
}

fn note(desk: &Desk) -> String {
    std::fs::read_to_string(desk.dir.join("vault/Choir/Spring.md")).unwrap()
}

/// A turn as an editor sees it: thoughts, a tool, the question with its differences, the answer; and
/// every message checked.
#[test]
fn all_that_is_sent_is_the_protocols() {
    let desk = desk("turn", vec![vec![edit().after_thinking("Hm."), says("Done: [[Choir/Spring]].")]]);
    let mut editor = Editor::new(&desk);
    let said = editor.ask("session/new", json!({"cwd": desk.dir, "mcpServers": []}));
    let id = result(&said)["sessionId"].as_str().unwrap().to_string();
    let options = result(&said)["configOptions"].as_array().unwrap();
    assert_eq!((&options[0]["currentValue"], &options[1]["currentValue"]), (&json!("ask"), &json!("Home/a")));
    let commands = updates(&said, "available_commands_update")[0]["availableCommands"].to_string();
    assert!(commands.contains("sum-up") && commands.contains("compact") && !commands.contains("history"), "{commands}");

    let said = editor.say(&id, "June, please");
    assert!(updates(&said, "user_message_chunk").is_empty(), "the editor has it already");
    assert_eq!(updates(&said, "agent_thought_chunk")[0]["content"]["text"], "Hm.");
    let call = updates(&said, "tool_call")[0];
    assert_eq!((&call["kind"], &call["title"]), (&json!("edit"), &json!("Edits Spring")));
    let question = asked(&said).expect("asked");
    let diff = &question["params"]["toolCall"]["content"][0];
    assert_eq!((&diff["oldText"], &diff["newText"]), (&json!("May"), &json!("June")));
    let place = std::path::Path::new(diff["path"].as_str().unwrap());
    assert!(place.is_absolute() && place.ends_with("vault/Choir/Spring.md"), "{place:?}");
    assert!(said.iter().all(|m| m.get("result").is_none()), "the turn waits");
    assert_eq!(note(&desk), "The concert is in May.");

    let said = editor.tell(choose(question, "allow"));
    assert_eq!(note(&desk), "The concert is in June.");
    assert_eq!(updates(&said, "tool_call_update")[0]["status"], "completed");
    assert_eq!(updates(&said, "agent_message_chunk")[0]["content"]["text"], "Done: [[Choir/Spring]].");
    assert_eq!(result(&said)["stopReason"], "end_turn");
    std::fs::remove_dir_all(&desk.dir).unwrap();
}

/// A no, a cancelled question, an error, an option nobody offered: nothing is changed. « Always »
/// isn't offered for what can't be undone.
#[test]
fn an_answer_that_isnt_one_is_a_no() {
    let answers = [
        json!({"result": {"outcome": {"outcome": "selected", "optionId": "refuse"}}}),
        json!({"result": {"outcome": {"outcome": "cancelled"}}}),
        json!({"result": {"outcome": {"outcome": "selected", "optionId": "yes"}}}),
        json!({"result": {"outcome": {"outcome": "allow", "optionId": "allow"}}}),
        json!({"error": {"code": -32603, "message": "closed"}}),
        json!({"result": "allow"}),
    ];
    for (n, answer) in answers.into_iter().enumerate() {
        let delete = calls("delete_note", json!({"path": "Choir/Spring.md"}));
        let desk = desk(&format!("no{n}"), vec![vec![delete, says("Fine.")]]);
        let mut editor = Editor::new(&desk);
        let id = editor.begin(&desk);
        let said = editor.say(&id, "delete it");
        let question = asked(&said).unwrap();
        let options = question["params"]["options"].to_string();
        assert!(!options.contains("allow_always"), "{options}");
        let mut answer = answer;
        answer["id"] = question["id"].clone();
        let said = editor.tell(answer.clone());
        assert_eq!(result(&said)["stopReason"], "end_turn", "{answer}");
        assert_eq!(updates(&said, "tool_call_update")[0]["status"], "failed");
        assert_eq!(note(&desk), "The concert is in May.");
        std::fs::remove_dir_all(&desk.dir).unwrap();
    }
}

/// The person stops the turn: its request is answered so, the question is dropped, and an answer
/// that comes late changes nothing.
#[test]
fn a_turn_is_cancelled() {
    let desk = desk("cancel", vec![vec![edit(), says("Done.")]]);
    let mut editor = Editor::new(&desk);
    let id = editor.begin(&desk);
    let said = editor.say(&id, "June");
    let question = asked(&said).unwrap().clone();
    let said = editor.tell(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": id}}));
    assert_eq!(result(&said)["stopReason"], "cancelled");
    assert!(editor.tell(choose(&question, "allow")).is_empty());
    assert_eq!(note(&desk), "The concert is in May.");
    // The conversation goes on, and the next turn isn't cancelled.
    let said = editor.say(&id, "never mind");
    assert_eq!(result(&said)["stopReason"], "end_turn");
    std::fs::remove_dir_all(&desk.dir).unwrap();
}

/// A conversation is kept in the vault, listed, told again whole or gone on with; one open in the
/// window is one of them, a dream isn't. A question left open is asked again.
#[test]
fn conversations_are_listed_and_told_again() {
    let desk = desk("list", vec![vec![says("In May.")], vec![edit()], vec![], vec![says("Done.")]]);
    let mut editor = Editor::new(&desk);
    let first = editor.begin(&desk);
    editor.say(&first, "When?");
    let second = editor.begin(&desk);
    assert_ne!(first, second);
    editor.say(&second, "June");
    let dir = desk.dir.join("vault/.pyrite/assistant");
    std::fs::copy(dir.join(format!("{first}.jsonl")), dir.join("2026-01-01_00-00-00_dream.jsonl")).unwrap();
    drop(editor);

    let mut editor = Editor::new(&desk);
    let said = editor.ask("session/list", json!({"cwd": desk.dir}));
    let listed = result(&said)["sessions"].as_array().unwrap();
    assert_eq!(listed.iter().map(|s| s["title"].as_str().unwrap()).collect::<Vec<_>>(), ["June", "When?"]);
    assert!(listed[0]["updatedAt"].as_str().is_some_and(|t| t.ends_with('Z') && t.len() == 20), "{listed:?}");
    let said = editor.ask("session/load", json!({"sessionId": first, "cwd": desk.dir, "mcpServers": []}));
    assert_eq!(updates(&said, "user_message_chunk")[0]["content"]["text"], "When?");
    assert_eq!(updates(&said, "agent_message_chunk")[0]["content"]["text"], "In May.");
    let answer = said.iter().position(|m| m.get("result").is_some()).unwrap();
    let told = said.iter().position(|m| m.pointer("/params/update/content").is_some()).unwrap();
    assert!(told < answer, "told before the answer");

    let said = editor.ask("session/resume", json!({"sessionId": second, "cwd": desk.dir, "mcpServers": []}));
    assert!(updates(&said, "user_message_chunk").is_empty(), "not told again");
    let question = asked(&said).expect("asked again");
    editor.tell(choose(question, "allow"));
    assert_eq!(note(&desk), "The concert is in June.");
    for id in ["2020-01-01_00-00-00", "../x", ""] {
        let said = editor.ask("session/load", json!({"sessionId": id, "cwd": desk.dir, "mcpServers": []}));
        assert_eq!(error(&said), -32002, "{id}");
    }
    let said = editor.ask("session/list", json!({"cwd": desk.dir, "cursor": "x"}));
    assert_eq!(error(&said), -32602);
    std::fs::remove_dir_all(&desk.dir).unwrap();
}

/// The mode and the model are the conversation's, chosen in the editor.
#[test]
fn the_mode_and_the_model_are_chosen_in_the_editor() {
    let desk = desk("options", vec![vec![edit(), says("No.")], vec![edit(), says("Done.")]]);
    let mut editor = Editor::new(&desk);
    let id = editor.begin(&desk);
    let set = |config: &str, value: &str| json!({"sessionId": id, "configId": config, "value": value});
    editor.ask("session/set_mode", json!({"sessionId": id, "modeId": "plan"}));
    let said = editor.say(&id, "June");
    assert!(asked(&said).is_none());
    assert_eq!(note(&desk), "The concert is in May.", "it reads only");
    let said = editor.ask("session/set_config_option", set("mode", "auto"));
    assert_eq!(result(&said)["configOptions"][0]["currentValue"], "auto");
    assert_eq!(updates(&said, "current_mode_update")[0]["currentModeId"], "auto");
    editor.ask("session/set_config_option", set("model", "Home/b"));
    let said = editor.say(&id, "June, really");
    assert!(asked(&said).is_none());
    assert_eq!(note(&desk), "The concert is in June.");
    assert_eq!(*desk.reached.borrow(), ["a", "b"]);
    for (config, value) in [("mode", "yolo"), ("model", "Home/c"), ("speed", "fast")] {
        assert_eq!(error(&editor.ask("session/set_config_option", set(config, value))), -32602);
    }
    std::fs::remove_dir_all(&desk.dir).unwrap();
}

/// What the editor attaches: a note of the vault is named, another file is what the editor gave of
/// it, never read from the disk. The vault's commands work; Pyrite's that are the window's say so.
#[test]
fn what_is_attached_and_the_commands() {
    let desk = desk("attached", vec![vec![says("One."), says("Two."), says("They spoke."), says("Three.")]]);
    std::fs::write(desk.dir.join("secret.txt"), "the secret").unwrap();
    let mut editor = Editor::new(&desk);
    let id = editor.begin(&desk);
    let uri = |path: &str| format!("file://{}", desk.dir.join(path).display()).replace(' ', "%20");
    let prompt = json!([
        {"type": "text", "text": "Look at "},
        {"type": "resource_link", "uri": uri("vault/Choir/Spring.md"), "name": "Spring.md"},
        {"type": "resource_link", "uri": uri("secret.txt"), "name": "secret.txt"},
        {"type": "resource", "resource": {"uri": uri("main.rs"), "text": "fn main() {}"}},
        {"type": "resource_link", "uri": uri("vault/../secret.md"), "name": "x"},
    ]);
    editor.ask("session/prompt", json!({"sessionId": id, "prompt": prompt}));
    let kept = std::fs::read_to_string(desk.dir.join(format!("vault/.pyrite/assistant/{id}.jsonl"))).unwrap();
    for told in ["Look at", "the note `Choir/Spring.md`", "secret.txt", "fn main() {}"] {
        assert!(kept.contains(told), "{told}: {kept}");
    }
    assert!(!kept.contains("the secret") && !kept.contains("the note `../"), "{kept}");

    editor.say(&id, "/sum-up the choir");
    let kept = std::fs::read_to_string(desk.dir.join(format!("vault/.pyrite/assistant/{id}.jsonl"))).unwrap();
    assert!(kept.contains(r#""typed":"/sum-up the choir""#) && kept.contains("Sum up the choir."), "{kept}");
    let said = editor.say(&id, "/compact");
    // This model has it written at once: no time to say it began.
    let summaries = updates(&said, "compaction_update");
    assert_eq!((summaries.len(), &summaries[0]["status"]), (1, &json!("completed")));
    assert_eq!(summaries[0]["summary"][0]["text"], "They spoke.");
    assert_eq!(result(&said)["stopReason"], "end_turn");
    let said = editor.say(&id, "/export The choir");
    assert!(updates(&said, "agent_message_chunk")[0].to_string().contains("The choir.md"));
    assert!(desk.dir.join("vault/The choir.md").exists());
    let said = editor.say(&id, "/history");
    assert_eq!(result(&said)["stopReason"], "end_turn");
    assert_eq!(updates(&said, "agent_message_chunk").len(), 1);
    std::fs::remove_dir_all(&desk.dir).unwrap();
}

/// Whatever an editor sends, an answer comes and nothing breaks.
#[test]
fn junk_gets_an_answer() {
    let desk = desk("junk", vec![vec![says("Yes.")]]);
    let mut server = Server::new(&desk, &wake);
    server.hear(&json!({"jsonrpc": "2.0", "id": 1, "method": "session/new", "params": {"cwd": desk.dir}}));
    assert_eq!(error(&server.say()), -32600, "initialize comes first");
    let mut editor = Editor::new(&desk);
    let id = editor.begin(&desk);
    let methods = [
        "session/new",
        "session/load",
        "session/resume",
        "session/list",
        "session/prompt",
        "session/close",
        "session/set_mode",
        "session/set_config_option",
        "fs/read_text_file",
        "session/delete",
        "",
    ];
    let junk = [
        json!(null),
        json!([]),
        json!("x"),
        json!({}),
        json!({"cwd": 3}),
        json!({"cwd": "vault"}),
        json!({"cwd": "/"}),
        json!({"sessionId": "none", "prompt": []}),
        json!({"sessionId": id, "prompt": "x", "modeId": 4}),
        json!({"sessionId": id, "prompt": [], "configId": "mode"}),
        json!({"sessionId": id, "prompt": [{"type": "image"}]}),
        json!({"sessionId": id, "prompt": [{"type": "text", "text": "x".repeat(300_000)}]}),
    ];
    for method in methods {
        for params in &junk {
            let said = editor.ask(method, params.clone());
            let answers = said.iter().filter(|m| m.get("id").is_some() && m.get("method").is_none()).count();
            assert_eq!(answers, 1, "{method} {params}: {said:?}");
        }
    }
    for message in [
        json!(null),
        json!([]),
        json!(3),
        json!({"id": 7}),
        json!({"method": 3}),
        json!({"id": 9, "result": {}}),
        json!({"method": "session/cancel"}),
        json!({"method": "$/cancel_request", "params": {"requestId": null}}),
    ] {
        editor.server.hear(&message);
        editor.server.say();
    }
    std::fs::remove_dir_all(&desk.dir).unwrap();
}
