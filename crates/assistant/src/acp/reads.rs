//! What the tests check of each message sent, without the protocol's own types: those would switch
//! on a feature of `serde_json` for the whole workspace, whose tests would then run on another JSON
//! than the one that ships. `conformance/` has them.

use serde_json::Value;

/// A message is one of the protocol's: a request or a notification it knows, or an answer.
pub fn check(message: &Value, _method: &str) {
    assert_eq!(message["jsonrpc"], "2.0");
    assert!(!message.to_string().contains('\n'), "one line each");
    match message["method"].as_str() {
        Some("session/update") => {
            assert!(message.get("id").is_none() && message["params"]["update"]["sessionUpdate"].is_string());
        }
        Some("session/request_permission") => {
            assert!(message["id"].is_u64() && message["params"]["options"].is_array());
        }
        Some(other) => panic!("{other}"),
        None => assert!(message.get("result").is_some() != message.get("error").is_some(), "{message}"),
    }
}
