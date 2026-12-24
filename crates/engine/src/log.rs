//! Diagnostics for debugging, off by default: `--verbose` on `pyrite` and `pyrite-cli` (or
//! `PYRITE_VERBOSE=1`) writes one line per event on standard error: each command run (id,
//! parameters cut short, time, result), vaults opened, files saved, the window's state.
//! Nothing is written anywhere else, and nothing leaves the machine (zero telemetry).
//! Typed or pasted text is shown by its length only ([`params`]).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static VERBOSE: AtomicBool = AtomicBool::new(false);

/// Where the lines go instead of standard error, which some systems throw away (Android: its
/// log, `logcat`). Set once, at start.
static SINK: OnceLock<fn(&str)> = OnceLock::new();

/// How much of a command's parameters a line shows.
pub const MAX_PARAMS: usize = 160;

/// Turn the diagnostics on or off for the whole process.
pub fn set_verbose(on: bool) {
    VERBOSE.store(on, Ordering::Relaxed);
}

/// Whether anything is written.
pub fn verbose() -> bool {
    VERBOSE.load(Ordering::Relaxed)
}

/// Whether the environment asks for diagnostics (`PYRITE_VERBOSE` set to anything but `0` or
/// empty).
pub fn verbose_from_env() -> bool {
    std::env::var_os("PYRITE_VERBOSE").is_some_and(|v| !v.is_empty() && v != "0")
}

/// Whether the command line asks for diagnostics. The options that do so (`--verbose`, `-v`,
/// anywhere) leave it: nothing else reads them, and what is left is taken for commands, options
/// and notes to open.
pub fn take_verbose<S: PartialEq<str>>(args: &mut Vec<S>) -> bool {
    let before = args.len();
    args.retain(|a| *a != *"--verbose" && *a != *"-v");
    args.len() != before
}

/// Send the lines to `sink` instead of standard error. Only the first call counts: `false`
/// when one was already set.
pub fn set_sink(sink: fn(&str)) -> bool {
    SINK.set(sink).is_ok()
}

/// One line on standard error (or the sink set), when verbose.
pub fn debug(msg: &str) {
    if verbose() {
        match SINK.get() {
            Some(sink) => sink(&format!("[pyrite] {msg}")),
            None => eprintln!("[pyrite] {msg}"),
        }
    }
}

/// `text` cut to `max` characters, with `…` when cut.
pub fn cut(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().nth(max).is_some() {
        out.push('…');
    }
    out
}

/// The parameter that holds an API key (`chat.setConnector`): never shown.
const SECRET: &str = "apikey";

/// A command's parameters for a log line: cut at [`MAX_PARAMS`] characters, and the text it
/// would put in a note (`text`, `content`) replaced by its length.
pub fn params(v: &serde_json::Value) -> String {
    let shown = match v.as_object() {
        Some(o) if o.keys().any(|k| matches!(k.as_str(), "text" | "content" | "html" | SECRET)) => {
            let mut o = o.clone();
            if let Some(secret) = o.get_mut(SECRET) {
                *secret = serde_json::Value::String("<hidden>".into());
            }
            for k in ["text", "content", "html"] {
                if let Some(t) = o.get_mut(k)
                    && let Some(n) = t.as_str().map(|t| t.chars().count())
                {
                    *t = serde_json::Value::String(format!("<{n} chars>"));
                }
            }
            serde_json::Value::Object(o).to_string()
        }
        _ => v.to_string(),
    };
    cut(&shown, MAX_PARAMS)
}

/// When the program started, as its `main` marked it ([`mark_start`]).
#[cfg(not(target_arch = "wasm32"))]
static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// The program starts now: called first by `main` (the time to start is measured from here).
pub fn mark_start() {
    #[cfg(not(target_arch = "wasm32"))]
    let _ = STARTED.set(std::time::Instant::now());
}

/// Seconds since [`mark_start`] (`None` before it, and on the web, which has no clock here).
pub fn since_start() -> Option<f64> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        STARTED.get().map(|t| t.elapsed().as_secs_f64())
    }
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
}

/// Time spent since it was made, in milliseconds (wasm has no clock: always `None`).
pub struct Timer(#[cfg(not(target_arch = "wasm32"))] Option<std::time::Instant>);

impl Timer {
    /// A timer, started only when verbose (otherwise it costs nothing).
    pub fn start() -> Timer {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Timer(verbose().then(std::time::Instant::now))
        }
        #[cfg(target_arch = "wasm32")]
        {
            Timer()
        }
    }

    /// Milliseconds since; `None` where there is no clock (the web).
    pub fn ms(&self) -> Option<f64> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.0.map(|t| t.elapsed().as_secs_f64() * 1000.0)
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `-v` was seen, then left among the arguments: Pyrite tried to open a note called `-v`,
    /// and so didn't open the last vault; `pyrite-cli` took it for a command.
    #[test]
    fn both_spellings_of_verbose_leave_the_command_line() {
        for option in ["-v", "--verbose"] {
            let mut args = vec![option.to_string(), "note.md".to_string()];
            assert!(take_verbose(&mut args), "{option}");
            assert_eq!(args, ["note.md"], "{option}");
        }
        let mut args = vec!["note.md".to_string()];
        assert!(!take_verbose(&mut args));
        assert_eq!(args, ["note.md"]);
    }

    #[test]
    fn lines_are_cut_at_char_boundaries() {
        assert_eq!(cut("été", 2), "ét…");
        assert_eq!(cut("abc", 3), "abc");
        assert_eq!(cut("", 0), "");
    }

    #[test]
    fn typed_text_is_shown_by_its_length() {
        let v = serde_json::json!({"text": "secret plans", "at": 3});
        assert_eq!(params(&v), r#"{"at":3,"text":"<12 chars>"}"#);
        assert!(params(&serde_json::json!({"to": "x".repeat(500)})).chars().count() <= MAX_PARAMS + 1);
    }

    /// What is pasted is the user's: a log line says its length only, HTML included.
    #[test]
    fn pasted_html_is_shown_by_its_length() {
        let shown = params(&serde_json::json!({"name": "a", "apikey": "secret"}));
        assert_eq!(shown, r#"{"apikey":"<hidden>","name":"a"}"#);
        let shown = params(&serde_json::json!({"text": "secret", "html": "<b>secret</b>"}));
        assert!(!shown.contains("secret"), "{shown}");
        assert!(shown.contains("<13 chars>"), "{shown}");
    }
}
