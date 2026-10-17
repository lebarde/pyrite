//! `pyrite-cli`: every engine command from the shell.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use pyrite_engine::model::Document;
use pyrite_engine::{FileAccess, Session, catalog, sample};
use serde_json::{Value, json};

const USAGE: &str = "\
usage: pyrite-cli <command> [options]

  commands                       list every command (JSON)
  run [--file F | --sample] [--cmd ID[=JSON]]... [--save OUT] [--print] [--author NAME]
                                 run commands in order; stops at the first error
  convert IN OUT                 convert by extension
  inspect FILE                   document structure (JSON)
  parity [--markdown]            catalog coverage against Obsidian 1.8.10
  mcp [--read-root D] [--write-root D] [--author NAME]
                                 MCP server on stdio (confined to the roots if given)
  serve --control PORT           headless control channel on 127.0.0.1:PORT
  --version
";

enum Failure {
    Usage(String),
    Run(String),
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(e)) => {
            eprintln!("error: {e}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Run(e)) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// A UTF-8 argument (options and command ids); paths stay `OsString`.
fn utf8(a: &OsString) -> Result<&str, Failure> {
    a.to_str().ok_or_else(|| Failure::Usage(format!("argument {a:?} is not valid Unicode")))
}

fn value_of<'a>(args: &'a [OsString], i: &mut usize, flag: &str) -> Result<&'a OsString, Failure> {
    *i += 1;
    args.get(*i).ok_or_else(|| Failure::Usage(format!("{flag} needs a value")))
}

fn print(v: &Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

fn open(path: &OsString) -> Result<Session, Failure> {
    let mut s = Session::new(Document::new());
    let p = path.to_string_lossy().to_string();
    s.run("file.open", &json!({"path": p})).map_err(|e| Failure::Run(e.to_string()))?;
    Ok(s)
}

fn run(args: &[OsString]) -> Result<(), Failure> {
    let Some(first) = args.first() else { return Err(Failure::Usage("no command".into())) };
    match utf8(first)? {
        "--version" | "-V" => {
            println!("pyrite-cli {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            Ok(())
        }
        "commands" => {
            print(&Session::new(Document::new()).registry().describe());
            Ok(())
        }
        "parity" => {
            let s = Session::new(Document::new());
            if args.iter().skip(1).any(|a| a == "--markdown") {
                print!("{}", catalog::markdown(s.registry()));
            } else {
                print(&catalog::parity(s.registry()));
            }
            Ok(())
        }
        "inspect" => {
            let f = args.get(1).ok_or_else(|| Failure::Usage("inspect FILE".into()))?;
            let mut s = open(f)?;
            print(&s.run("document.inspect", &json!({})).map_err(|e| Failure::Run(e.to_string()))?);
            Ok(())
        }
        "convert" => {
            let (Some(input), Some(output)) = (args.get(1), args.get(2)) else {
                return Err(Failure::Usage("convert IN OUT".into()));
            };
            let mut s = open(input)?;
            let r = s
                .run("file.saveAs", &json!({"path": output.to_string_lossy()}))
                .map_err(|e| Failure::Run(e.to_string()))?;
            if r.get("lossy") == Some(&Value::Bool(true)) {
                eprintln!("note: the output format loses some formatting");
            }
            Ok(())
        }
        "run" => cmd_run(args),
        "mcp" => cmd_mcp(args),
        "serve" => {
            let mut port = None;
            let mut i = 1;
            while i < args.len() {
                match args.get(i).map(utf8).transpose()? {
                    Some("--control") => {
                        let v = utf8(value_of(args, &mut i, "--control")?)?;
                        port = Some(
                            v.parse::<u16>()
                                .ok()
                                .filter(|p| *p > 0)
                                .ok_or_else(|| Failure::Usage(format!("--control: `{v}` is not a port (1-65535)")))?,
                        );
                    }
                    Some(other) => return Err(Failure::Usage(format!("unknown option `{other}`"))),
                    None => {}
                }
                i += 1;
            }
            let port = port.ok_or_else(|| Failure::Usage("serve --control PORT".into()))?;
            let session = Arc::new(Mutex::new(Session::new(sample::sample_document())));
            pyrite_agent::control::serve(pyrite_agent::control::session_handler(session), port).map_err(Failure::Run)
        }
        other => Err(Failure::Usage(format!("unknown command `{other}`"))),
    }
}

fn cmd_run(args: &[OsString]) -> Result<(), Failure> {
    let mut s = Session::new(Document::new());
    let mut steps: Vec<(String, Value)> = Vec::new();
    let (mut save, mut print_text) = (None::<OsString>, false);
    let mut i = 1;
    while i < args.len() {
        let a = args.get(i).map(utf8).transpose()?.unwrap_or("");
        match a {
            "--file" => s = open(value_of(args, &mut i, "--file")?)?,
            "--sample" => s = Session::new(sample::sample_document()),
            "--author" => s.author = utf8(value_of(args, &mut i, "--author")?)?.to_string(),
            "--save" => save = Some(value_of(args, &mut i, "--save")?.clone()),
            "--print" => print_text = true,
            "--cmd" => {
                let spec = utf8(value_of(args, &mut i, "--cmd")?)?;
                let (id, params) = match spec.split_once('=') {
                    Some((id, json)) => (
                        id,
                        serde_json::from_str(json).map_err(|e| Failure::Usage(format!("--cmd {id}: bad JSON: {e}")))?,
                    ),
                    None => (spec, json!({})),
                };
                steps.push((id.to_string(), params));
            }
            other => return Err(Failure::Usage(format!("unknown option `{other}`"))),
        }
        i += 1;
    }
    for (n, (id, params)) in steps.iter().enumerate() {
        let r = s.run(id, params).map_err(|e| Failure::Run(format!("step {} ({id}): {e}", n + 1)))?;
        if !r.as_object().is_some_and(|o| o.is_empty()) {
            print(&r);
        }
    }
    if let Some(out) = save {
        s.run("file.saveAs", &json!({"path": out.to_string_lossy()})).map_err(|e| Failure::Run(e.to_string()))?;
    }
    if print_text {
        println!("{}", s.doc.plain_text());
    }
    Ok(())
}

fn cmd_mcp(args: &[OsString]) -> Result<(), Failure> {
    let (mut read, mut write, mut author) = (None::<PathBuf>, None::<PathBuf>, None::<String>);
    let mut i = 1;
    while i < args.len() {
        match args.get(i).map(utf8).transpose()?.unwrap_or("") {
            "--read-root" => read = Some(PathBuf::from(value_of(args, &mut i, "--read-root")?)),
            "--write-root" => write = Some(PathBuf::from(value_of(args, &mut i, "--write-root")?)),
            "--author" => author = Some(utf8(value_of(args, &mut i, "--author")?)?.to_string()),
            other => return Err(Failure::Usage(format!("unknown option `{other}`"))),
        }
        i += 1;
    }
    let mut s = Session::new(Document::new());
    if read.is_some() || write.is_some() {
        s.access = FileAccess::confined(read.as_deref(), write.as_deref()).map_err(Failure::Usage)?;
    }
    if let Some(a) = author {
        s.author = a;
    }
    pyrite_agent::mcp::serve_stdio(&mut s).map_err(Failure::Run)
}
