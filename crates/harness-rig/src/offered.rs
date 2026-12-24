//! Which models a server has, for the person to choose from, and how much one of them can hold:
//! `GET address/models`.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// How long the server has to say.
const PATIENCE: Duration = Duration::from_secs(20);
/// An answer's bytes, at most.
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// What servers call the number of tokens a model can hold, in their list of models: OpenAI's own
/// says nothing of it, others each have their word (OpenRouter and SoloLM; Groq; Mistral; vLLM).
const HOLDS: [&str; 4] = ["context_length", "context_window", "max_context_length", "max_model_len"];

/// The models of the server at `address`, by name, or what is wrong. `wake` is called when it
/// is known, from another thread.
pub fn offered(
    address: &str,
    key: Option<&str>,
    wake: impl FnOnce() + Send + 'static,
) -> Receiver<Result<Vec<String>, String>> {
    asked(address, key, wake, |models| {
        let mut names: Vec<String> = models?.into_iter().map(|m| m.name).collect();
        names.sort_unstable();
        Ok(names)
    })
}

/// How many tokens the model `name` of the server at `address` can hold; `None` if the server
/// doesn't say. What it says is what the model could hold: some servers give it less.
pub(crate) fn holds(
    address: &str,
    key: Option<&str>,
    name: &str,
    wake: impl FnOnce() + Send + 'static,
) -> Receiver<Option<u64>> {
    let name = name.to_string();
    asked(address, key, wake, move |models| models.ok()?.into_iter().find(|m| m.name == name)?.holds)
}

struct Model {
    name: String,
    holds: Option<u64>,
}

/// Ask on another thread; `then` makes what is wanted of the answer.
fn asked<T: Send + 'static>(
    address: &str,
    key: Option<&str>,
    wake: impl FnOnce() + Send + 'static,
    then: impl FnOnce(Result<Vec<Model>, String>) -> T + Send + 'static,
) -> Receiver<T> {
    let (say, heard) = channel();
    let url = format!("{}/models", address.trim_end_matches('/'));
    let key = key.map(|k| format!("Bearer {k}"));
    let thread = std::thread::Builder::new().name("models".into());
    // No thread: the channel closes, which says so.
    let _ = thread.spawn(move || {
        let _ = say.send(then(ask(&url, key.as_deref())));
        wake();
    });
    heard
}

fn ask(url: &str, key: Option<&str>) -> Result<Vec<Model>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(PATIENCE)).build().into();
    let mut request = agent.get(url);
    if let Some(key) = key {
        request = request.header("Authorization", key);
    }
    let mut answer = request.call().map_err(|e| e.to_string())?;
    let text = answer.body_mut().with_config().limit(MAX_BYTES).read_to_string().map_err(|e| e.to_string())?;
    let said: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let models = said.get("data").and_then(serde_json::Value::as_array).ok_or("no list")?;
    let model = |m: &serde_json::Value| {
        let holds = HOLDS.iter().find_map(|name| m.get(name)?.as_u64()).filter(|n| *n > 0);
        Some(Model { name: m.get("id")?.as_str()?.to_string(), holds })
    };
    Ok(models.iter().filter_map(model).collect())
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use super::*;

    /// A server that gives one answer; what it was asked.
    fn server(status: &str, body: &str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/v1", listener.local_addr().unwrap());
        let answer = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        let asked = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let asked: Vec<String> = lines.map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            stream.write_all(answer.as_bytes()).unwrap();
            asked.join("\n")
        });
        (address, asked)
    }

    fn models(address: &str, key: Option<&str>) -> Result<Vec<String>, String> {
        offered(address, key, || ()).recv_timeout(Duration::from_secs(10)).unwrap()
    }

    #[test]
    fn a_server_says_which_models_it_has() {
        let (address, asked) = server("200 OK", r#"{"data": [{"id": "b:1"}, {"id": "a/c"}, {"other": 1}]}"#);
        assert_eq!(models(&address, Some("sk-1")), Ok(vec!["a/c".into(), "b:1".into()]));
        let asked = asked.join().unwrap();
        assert!(asked.starts_with("GET /v1/models "), "{asked}");
        assert!(asked.to_lowercase().contains("authorization: bearer sk-1"), "{asked}");
    }

    #[test]
    fn a_server_may_say_how_much_a_model_holds() {
        let body = r#"{"data": [{"id": "a", "context_length": 8192}, {"id": "b"}, {"id": "c", "max_model_len": 0}]}"#;
        for (name, expected) in [("a", Some(8192)), ("b", None), ("c", None), ("d", None)] {
            let (address, asked) = server("200 OK", body);
            assert_eq!(
                holds(&address, None, name, || ()).recv_timeout(Duration::from_secs(10)),
                Ok(expected),
                "{name}"
            );
            asked.join().unwrap();
        }
    }

    #[test]
    fn what_is_wrong_is_said_without_the_key() {
        for (status, body) in [("401 Unauthorized", "{}"), ("200 OK", "<html>"), ("200 OK", "{}")] {
            let (address, asked) = server(status, body);
            let error = models(&address, Some("sk-1")).unwrap_err();
            assert!(!error.contains("sk-1"), "{error}");
            asked.join().unwrap();
        }
    }

    /// A key is for one server: where it sends us doesn't get it.
    #[test]
    fn a_key_doesnt_follow_a_redirection() {
        let (elsewhere, asked) = server("200 OK", r#"{"data": []}"#);
        let (address, _first) = server(&format!("302 Found\r\nLocation: {elsewhere}/models"), "");
        assert_eq!(models(&address, Some("sk-1")), Ok(vec![]));
        assert!(!asked.join().unwrap().contains("sk-1"));
    }
}
