//! The trial, without a window: `chat ADDRESS MODEL VAULT MODE MESSAGE…` sends the messages one
//! after another and says yes to every question, which it shows.

use std::time::{Duration, Instant};

use pyrite_assistant::{Answer, Assistant, Entry, Mode, http::HttpModel, tools::vault_tools};
use pyrite_engine::{Session, model::Document};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut next = || args.next().ok_or("usage: chat ADDRESS MODEL VAULT plan|ask|auto MESSAGE…");
    let (address, model, vault, mode) = (next()?, next()?, next()?, next()?);
    let mut session = Session::new(Document::new());
    session.run("vault.open", &serde_json::json!({"path": vault, "temporary": true})).map_err(|e| e.to_string())?;

    let instructions = "You help a person with their vault of Markdown notes. Answer in their language, briefly.";
    let model = HttpModel::new(&address, "none", &model, || {});
    let mut assistant = Assistant::new(instructions, vault_tools(), Box::new(model));
    assistant.mode = match mode.as_str() {
        "plan" => Mode::Plan,
        "auto" => Mode::Auto,
        _ => Mode::Ask,
    };
    for message in args {
        let (start, mut shown, mut first) = (Instant::now(), assistant.view().len(), None);
        let mut slowest = Duration::ZERO;
        assistant.send(&message);
        while assistant.busy() {
            let frame = Instant::now();
            assistant.tick(&mut session);
            slowest = slowest.max(frame.elapsed());
            if first.is_none() && assistant.view().len() > shown + 1 {
                first = Some(start.elapsed());
            }
            for question in assistant.questions().to_vec() {
                println!("  ? {} {} -> yes", question.tool, question.parameters);
                assistant.answer(&question.id, Answer::Allow);
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        for entry in assistant.view().get(shown..).unwrap_or_default() {
            match entry {
                Entry::User(text) => println!("\n> {text}"),
                Entry::Assistant(text) => println!("{text}"),
                Entry::Failed(error) => println!("  ! {error}"),
                Entry::Called { tool, parameters, result } => {
                    let result = format!("{result:?}");
                    println!("  * {tool} {parameters} = {}", result.chars().take(160).collect::<String>());
                }
            }
        }
        shown = assistant.view().len();
        println!(
            "  [{shown} entries; first after {first:?}, done in {:?}; slowest frame {slowest:?}]",
            start.elapsed()
        );
    }
    Ok(())
}
