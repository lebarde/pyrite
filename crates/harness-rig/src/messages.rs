//! The conversation's records as Rig's messages.

use pyrite_harness::{Call, Record, Returned};
use rig_core::message::{
    AssistantContent, AssistantMessage, CallId, Message, ToolName, ToolResult, ToolResultContent, UserContent,
};

/// One message for all the model said and called in an answer, one for all the results.
pub fn from_records(records: &[Record]) -> Vec<Message> {
    let mut messages = Vec::new();
    let mut said: Vec<AssistantContent> = Vec::new();
    let mut results: Vec<UserContent> = Vec::new();
    let mut open: Vec<&Call> = Vec::new();
    // What the person put back since the model's last turn, said with their next message.
    let mut put_back: Vec<String> = Vec::new();
    for record in records {
        match record {
            Record::Assistant(_) | Record::Called(_) => flush_results(&mut results, &mut messages),
            Record::Returned(_) => flush_said(&mut said, &mut messages),
            Record::User(_) | Record::Command { .. } => {
                flush_said(&mut said, &mut messages);
                flush_results(&mut results, &mut messages);
            }
            Record::Thought(_) | Record::Failed(_) | Record::Spent(_) | Record::PutBack(_) => {}
        }
        match record {
            Record::User(text) | Record::Command { prompt: text, .. } if put_back.is_empty() => {
                messages.push(Message::user(text));
            }
            Record::User(text) | Record::Command { prompt: text, .. } => {
                let said = std::mem::take(&mut put_back).join("\n");
                messages.push(Message::user(format!("{said}\n\n{text}")));
            }
            Record::PutBack(id) => {
                let tool = records.iter().find_map(|r| match r {
                    Record::Called(call) if call.id == *id => Some(call.tool.as_str()),
                    _ => None,
                });
                put_back.push(format!(
                    "[I put back what your call `{}` ({id}) changed: it is as it was before.]",
                    tool.unwrap_or("?")
                ));
            }
            Record::Assistant(text) => said.push(AssistantContent::text(text)),
            Record::Called(call) => {
                let Ok(name) = ToolName::new(&call.tool) else { continue };
                said.push(AssistantContent::tool_call(&call.id, name, call.parameters.clone()));
                open.push(call);
            }
            Record::Returned(returned) => {
                if let Some(i) = open.iter().position(|call| call.id == returned.id) {
                    results.extend(result(open.remove(i), returned));
                }
            }
            // What it thought stays with the person: servers differ on taking it back.
            Record::Thought(_) | Record::Failed(_) | Record::Spent(_) => {}
        }
    }
    flush_said(&mut said, &mut messages);
    flush_results(&mut results, &mut messages);
    messages
}

fn flush_said(said: &mut Vec<AssistantContent>, messages: &mut Vec<Message>) {
    if !said.is_empty() {
        messages.push(Message::Assistant(AssistantMessage::new(std::mem::take(said))));
    }
}

fn flush_results(results: &mut Vec<UserContent>, messages: &mut Vec<Message>) {
    if !results.is_empty() {
        messages.push(Message::User { content: std::mem::take(results) });
    }
}

fn result(call: &Call, returned: &Returned) -> Option<UserContent> {
    Some(UserContent::ToolResult(ToolResult {
        call: CallId::from_wire(&call.id),
        name: ToolName::new(&call.tool).ok()?,
        content: vec![ToolResultContent::text(returned.outcome.for_model())],
        is_error: !returned.outcome.is_done(),
    }))
}
