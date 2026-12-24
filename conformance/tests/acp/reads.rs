//! What is checked of each message sent: that it is the protocol's, whole.

use agent_client_protocol_schema::v1 as protocol;
use serde_json::{Value, json};

/// A message is the protocol's: its types read it, and lose nothing of it.
pub fn check(message: &Value, method: &str) {
    fn read<T: serde::de::DeserializeOwned + serde::Serialize>(value: &Value) {
        let typed: T = serde_json::from_value(value.clone()).unwrap_or_else(|e| panic!("{e}: {value}"));
        let back = serde_json::to_value(typed).unwrap();
        kept(value, &back, value);
    }
    fn kept(ours: &Value, theirs: &Value, whole: &Value) {
        match (ours, theirs) {
            (Value::Object(a), Value::Object(b)) => {
                a.iter().for_each(|(k, v)| match b.get(k) {
                    Some(other) => kept(v, other, whole),
                    // What a field is without being said.
                    None => assert!(v.as_array().is_some_and(Vec::is_empty) || *v == json!("pending"), "{k}: {whole}"),
                });
            }
            (Value::Array(a), Value::Array(b)) => {
                assert_eq!(a.len(), b.len(), "{whole}");
                a.iter().zip(b).for_each(|(a, b)| kept(a, b, whole));
            }
            _ => assert_eq!(ours, theirs, "{whole}"),
        }
    }
    assert_eq!(message["jsonrpc"], "2.0");
    assert!(!message.to_string().contains('\n'));
    match message["method"].as_str() {
        Some("session/update") => read::<protocol::SessionNotification>(&message["params"]),
        Some("session/request_permission") => read::<protocol::RequestPermissionRequest>(&message["params"]),
        Some(other) => panic!("{other}"),
        None if message.get("error").is_some() => read::<protocol::Error>(&message["error"]),
        None => {
            let result = &message["result"];
            match method {
                "initialize" => read::<protocol::InitializeResponse>(result),
                "session/new" => read::<protocol::NewSessionResponse>(result),
                "session/load" => read::<protocol::LoadSessionResponse>(result),
                "session/resume" => read::<protocol::ResumeSessionResponse>(result),
                "session/list" => read::<protocol::ListSessionsResponse>(result),
                "session/prompt" => read::<protocol::PromptResponse>(result),
                "session/set_config_option" => read::<protocol::SetSessionConfigOptionResponse>(result),
                "session/set_mode" => read::<protocol::SetSessionModeResponse>(result),
                "session/close" => read::<protocol::CloseSessionResponse>(result),
                other => panic!("an answer to {other}"),
            }
        }
    }
}
