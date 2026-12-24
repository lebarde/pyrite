//! The protocol's transport: a message a line, on the standard input and output of the program the
//! editor started.

use std::io::{BufRead, Read, Write};
use std::sync::mpsc::{Sender, channel};

use serde_json::Value;

use super::{Host, Server, Wake};

/// Bytes of one message: a long note attached, and more.
const MAX_LINE: u64 = 32 * 1024 * 1024;

/// What wakes the server up.
enum Heard {
    Line(String),
    /// A line too long, or not text.
    Junk,
    /// A model said something.
    Model,
    /// The editor is gone.
    End,
}

/// Serve an editor until it closes the input. Nothing else may write on the output.
pub fn serve_stdio(host: &dyn Host) -> Result<(), String> {
    let (say, heard) = channel();
    let models = say.clone();
    let lines = std::thread::Builder::new().name("acp".into());
    lines.spawn(move || read(std::io::stdin().lock(), &say)).map_err(|e| e.to_string())?;
    let wake = move || -> Wake {
        let say = models.clone();
        Box::new(move || {
            // Nobody listens any more: the program ends.
            let _ = say.send(Heard::Model);
        })
    };
    let mut server = Server::new(host, &wake);
    let mut out = std::io::stdout().lock();
    while let Ok(first) = heard.recv() {
        let mut over = false;
        // All that came at once is heard before anything is said: a model speaks word by word.
        for one in std::iter::once(first).chain(heard.try_iter()) {
            match one {
                Heard::Line(line) => match serde_json::from_str::<Value>(&line) {
                    Ok(message) => server.hear(&message),
                    Err(_) => server.hear_junk(),
                },
                Heard::Junk => server.hear_junk(),
                Heard::Model => {}
                Heard::End => {
                    server.close();
                    over = true;
                }
            }
        }
        let said = server.say().iter().try_for_each(|message| writeln!(out, "{message}")).and_then(|()| out.flush());
        if over {
            // The answers to what came just before are said, if anybody still listens.
            return Ok(());
        }
        said.map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The lines of the input, until its end, or a line too long to be a message: what follows it can't
/// be told from its rest.
fn read(mut input: impl BufRead, say: &Sender<Heard>) {
    loop {
        let mut line = Vec::new();
        let read = input.by_ref().take(MAX_LINE).read_until(b'\n', &mut line);
        let whole = line.ends_with(b"\n") || (line.len() as u64) < MAX_LINE;
        let heard = match (read, String::from_utf8(line)) {
            (Ok(0) | Err(_), _) => Heard::End,
            (Ok(_), Ok(text)) if whole && text.trim().is_empty() => continue,
            (Ok(_), Ok(text)) if whole => Heard::Line(text),
            _ => Heard::Junk,
        };
        let over = matches!(heard, Heard::End) || !whole;
        if say.send(heard).is_err() || (over && say.send(Heard::End).is_ok()) || over {
            return;
        }
    }
}
