//! `pyrite-cli`: every engine command from the shell.

mod acp;
mod completions;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use pyrite_engine::i18n::{fill, tr};
use pyrite_engine::model::Document;
use pyrite_engine::{FileAccess, Session, catalog, sample};
use serde_json::{Value, json};

const USAGE: &str = "\
usage: pyrite-cli <command> [options]

  commands [ID | AREA] [--summary | --json]
                                 list the commands, one per line: id, label, shortcut; one
                                 command, or an area's (`file`); --summary: id and parameters;
                                 --json: each in full, with its parameters' JSON Schema
  run [--file F | --sample] [VAULT] [--cmd ID[=JSON]]... [--save OUT] [--print] [--author NAME]
                                 run commands in order; stops at the first error
  convert IN OUT                 convert by extension
  inspect FILE                   document structure (JSON)
  parity [--markdown]            catalog coverage against Obsidian 1.15.1
  mcp [--read-root D] [--write-root D] [--author NAME] [VAULT]
                                 MCP server on stdio (confined to the roots if given)
  acp [--vault DIR]              Pyrite's assistant for an editor that speaks the Agent Client
                                 Protocol (Zed), on stdio: in the vault given, else the one the
                                 editor's folder is in, else the last vault opened
  serve --control PORT [VAULT]   headless control channel on 127.0.0.1:PORT
  --completions bash             print the Bash completion script
  --version

  --verbose (anywhere)           print diagnostics on standard error: each command run, its
                                 time and result (or set PYRITE_VERBOSE=1)

  VAULT is one of:
    --vault DIR                  open DIR as the vault
    --vault-here                 open the current folder as the vault
    --no-vault                   open none
  By default `run` (without --file or --sample), `mcp` (without roots) and `serve` open the
  last vault opened, which every vault opened is remembered as (PYRITE_CACHE_DIR moves the list).
";

/// Which vault a command starts in.
#[derive(Clone, Debug, PartialEq)]
enum Vault {
    /// The last vault opened, if any still exists.
    Last,
    Dir(OsString),
    None,
}

impl Vault {
    /// Reads a vault option at `args[*i]`; `Ok(false)`: not one.
    fn parse(&mut self, args: &[OsString], i: &mut usize) -> Result<bool, Failure> {
        match args.get(*i).map(utf8).transpose()? {
            Some("--vault") => *self = Vault::Dir(value_of(args, i, "--vault")?.clone()),
            Some("--vault-here") => *self = Vault::Dir(".".into()),
            Some("--no-vault") => *self = Vault::None,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Open it in `s` (which remembers the vaults it opens).
    fn open(&self, s: &mut Session) -> Result<(), Failure> {
        s.remember_vaults();
        s.remember_spell();
        // The model that reads the notes for the map, and the connectors it may be at.
        s.remember_chat();
        s.remember_embeddings();
        s.keep_snapshots();
        let r = match self {
            Vault::None => return Ok(()),
            Vault::Dir(d) => s.run("vault.open", &json!({"path": d.to_string_lossy()})),
            Vault::Last => match s.run("vault.openLast", &json!({})) {
                Err(pyrite_engine::CmdError::Disabled(_)) => return Ok(()),
                r => r,
            },
        };
        r.map(|_| ()).map_err(|e| Failure::Run(format!("vault: {e}")))
    }
}

enum Failure {
    Usage(String),
    Run(String),
}

fn main() -> ExitCode {
    pyrite_engine::cmd::about::set_build(pyrite_build::ID);
    let mut args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let verbose = pyrite_engine::log::take_verbose(&mut args) || pyrite_engine::log::verbose_from_env();
    pyrite_engine::log::set_verbose(verbose);
    // The help and messages in the user's language (PYRITE_LANG, the choice made in the
    // window, else the system's); JSON output stays as it is.
    pyrite_engine::cmd::language::startup(sys_locale::get_locale().as_deref());
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(e)) => {
            eprintln!("{}\n\n{}", fill(tr("error: {message}"), &[("message", &e)]), tr(USAGE));
            ExitCode::from(2)
        }
        Err(Failure::Run(e)) => {
            eprintln!("{}", fill(tr("error: {message}"), &[("message", &e)]));
            ExitCode::FAILURE
        }
    }
}

/// A UTF-8 argument (options and command ids); paths stay `OsString`.
fn utf8(a: &OsString) -> Result<&str, Failure> {
    a.to_str()
        .ok_or_else(|| Failure::Usage(fill(tr("argument {arg} is not valid Unicode"), &[("arg", &format!("{a:?}"))])))
}

fn value_of<'a>(args: &'a [OsString], i: &mut usize, flag: &str) -> Result<&'a OsString, Failure> {
    *i += 1;
    args.get(*i).ok_or_else(|| Failure::Usage(fill(tr("{flag} needs a value"), &[("flag", &flag)])))
}

fn print(v: &Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

/// The commands as a table, one per line: id, label, shortcut (columns aligned; no header,
/// so `grep`, `cut` and `awk` read it).
fn table(specs: &[&pyrite_engine::CommandSpec]) -> String {
    let id_w = specs.iter().map(|c| c.id.chars().count()).max().unwrap_or(0);
    let label_w = specs.iter().map(|c| tr(c.label).chars().count()).max().unwrap_or(0);
    let mut out = String::new();
    for c in specs {
        let line = format!("{:id_w$}  {:label_w$}  {}", c.id, tr(c.label), c.shortcut);
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

fn open(path: &OsString) -> Result<Session, Failure> {
    let mut s = Session::new(Document::new());
    let p = path.to_string_lossy().to_string();
    s.run("file.open", &json!({"path": p})).map_err(|e| Failure::Run(e.to_string()))?;
    Ok(s)
}

fn run(args: &[OsString]) -> Result<(), Failure> {
    let Some(first) = args.first() else { return Err(Failure::Usage(tr("no command").into())) };
    match utf8(first)? {
        "--version" | "-V" => {
            println!("pyrite-cli {}", pyrite_engine::cmd::about::version());
            Ok(())
        }
        "-h" | "--help" | "help" => {
            print!("{}", tr(USAGE));
            Ok(())
        }
        "--completions" => {
            let shell = utf8(value_of(args, &mut 0, "--completions")?)?;
            if shell != "bash" {
                return Err(Failure::Usage(fill(tr("unknown option `{name}`"), &[("name", &shell)])));
            }
            print!("{}", completions::bash());
            Ok(())
        }
        "commands" => cmd_commands(args),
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
                eprintln!("{}", tr("note: the output format loses some formatting"));
            }
            Ok(())
        }
        "run" => cmd_run(args),
        "mcp" => cmd_mcp(args),
        "acp" => cmd_acp(args),
        "serve" => cmd_serve(args),
        other => Err(Failure::Usage(fill(tr("unknown command `{name}`"), &[("name", &other)]))),
    }
}

/// `commands [AREA|ID] [--summary|--json]`: the registry's commands.
fn cmd_commands(args: &[OsString]) -> Result<(), Failure> {
    let rest: Vec<&str> = args.iter().skip(1).map(utf8).collect::<Result<_, _>>()?;
    let summary = rest.contains(&"--summary");
    let as_json = rest.contains(&"--json");
    if let Some(bad) = rest.iter().find(|a| a.starts_with("--") && !matches!(**a, "--summary" | "--json")) {
        return Err(Failure::Usage(fill(tr("unknown option `{name}`"), &[("name", &bad)])));
    }
    let only = rest.iter().find(|a| !a.starts_with("--")).copied();
    let s = Session::new(Document::new());
    let specs: Vec<_> = s
        .registry()
        .all()
        .iter()
        .filter(|c| only.is_none_or(|o| c.id == o || c.id.split('.').next() == Some(o)))
        .collect();
    if specs.is_empty() {
        return Err(Failure::Usage(fill(tr("no command or area `{name}`"), &[("name", &only.unwrap_or(""))])));
    }
    if summary {
        for c in specs {
            println!("{}  {}", c.id, c.params);
        }
    } else if !as_json {
        print!("{}", table(&specs));
    } else {
        let ids: Vec<&str> = specs.iter().map(|c| c.id).collect();
        let all = s.registry().describe();
        let listed: Vec<Value> = all.as_array().map_or(Vec::new(), |a| {
            a.iter().filter(|c| c["id"].as_str().is_some_and(|id| ids.contains(&id))).cloned().collect()
        });
        print(&Value::Array(listed));
    }
    Ok(())
}

/// `serve --control PORT`: a session without a window, answering on the control channel.
fn cmd_serve(args: &[OsString]) -> Result<(), Failure> {
    let mut port = None;
    let mut vault = Vault::Last;
    let mut i = 1;
    while i < args.len() {
        if vault.parse(args, &mut i)? {
            i += 1;
            continue;
        }
        match args.get(i).map(utf8).transpose()? {
            Some("--control") => {
                let v = utf8(value_of(args, &mut i, "--control")?)?;
                port = Some(v.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| {
                    Failure::Usage(fill(tr("--control: `{value}` is not a port (1-65535)"), &[("value", &v)]))
                })?);
            }
            Some(other) => {
                return Err(Failure::Usage(fill(tr("unknown option `{name}`"), &[("name", &other)])));
            }
            None => {}
        }
        i += 1;
    }
    let port = port.ok_or_else(|| Failure::Usage("serve --control PORT".into()))?;
    let mut session = Session::new(sample::sample_document());
    vault.open(&mut session)?;
    session.agents.channel = Some(pyrite_agent::control::channel(port));
    let session = Arc::new(Mutex::new(session));
    pyrite_agent::control::serve(pyrite_agent::control::session_handler(session), port).map_err(Failure::Run)
}

fn cmd_run(args: &[OsString]) -> Result<(), Failure> {
    let mut s = Session::new(Document::new());
    let mut steps: Vec<(String, Value)> = Vec::new();
    let (mut save, mut print_text) = (None::<OsString>, false);
    let mut vault = Vault::Last;
    let mut chosen = false;
    let mut i = 1;
    while i < args.len() {
        if vault.parse(args, &mut i)? {
            chosen = true;
            i += 1;
            continue;
        }
        let a = args.get(i).map(utf8).transpose()?.unwrap_or("");
        match a {
            "--file" => {
                let author = std::mem::take(&mut s.author);
                s = open(value_of(args, &mut i, "--file")?)?;
                s.author = author;
                if !chosen {
                    vault = Vault::None;
                }
            }
            "--sample" => {
                s.tab.doc = sample::sample_document();
                if !chosen {
                    vault = Vault::None;
                }
            }
            "--author" => s.author = utf8(value_of(args, &mut i, "--author")?)?.to_string(),
            "--save" => save = Some(value_of(args, &mut i, "--save")?.clone()),
            "--print" => print_text = true,
            "--cmd" => {
                let spec = utf8(value_of(args, &mut i, "--cmd")?)?;
                let (id, params) = match spec.split_once('=') {
                    Some((id, json)) => (
                        id,
                        serde_json::from_str(json).map_err(|e| {
                            Failure::Usage(fill(tr("--cmd {id}: bad JSON: {error}"), &[("id", &id), ("error", &e)]))
                        })?,
                    ),
                    None => (spec, json!({})),
                };
                steps.push((id.to_string(), params));
            }
            other => return Err(Failure::Usage(fill(tr("unknown option `{name}`"), &[("name", &other)]))),
        }
        i += 1;
    }
    vault.open(&mut s)?;
    for (n, (id, params)) in steps.iter().enumerate() {
        let r = s.run(id, params).map_err(|e| {
            Failure::Run(fill(tr("step {n} ({id}): {error}"), &[("n", &(n + 1)), ("id", &id), ("error", &e)]))
        })?;
        if !r.as_object().is_some_and(|o| o.is_empty()) {
            print(&r);
        }
    }
    if let Some(out) = save {
        s.run("file.saveAs", &json!({"path": out.to_string_lossy()})).map_err(|e| Failure::Run(e.to_string()))?;
    }
    if print_text {
        println!("{}", s.tab.doc.plain_text());
    }
    Ok(())
}

/// `acp [--vault DIR]`: the assistant for an editor, until it closes the input.
fn cmd_acp(args: &[OsString]) -> Result<(), Failure> {
    let mut vault = Vault::Last;
    let mut i = 1;
    while i < args.len() {
        if !vault.parse(args, &mut i)? {
            let name = args.get(i).map(utf8).transpose()?.unwrap_or("");
            return Err(Failure::Usage(fill(tr("unknown option `{name}`"), &[("name", &name)])));
        }
        i += 1;
    }
    let vault = match vault {
        Vault::Dir(dir) => Some(PathBuf::from(dir)),
        Vault::Last | Vault::None => None,
    };
    pyrite_assistant::acp::serve_stdio(&acp::Desk { vault }).map_err(Failure::Run)
}

fn cmd_mcp(args: &[OsString]) -> Result<(), Failure> {
    let (mut read, mut write, mut author) = (None::<PathBuf>, None::<PathBuf>, None::<String>);
    let mut vault = Vault::Last;
    let mut i = 1;
    while i < args.len() {
        if vault.parse(args, &mut i)? {
            i += 1;
            continue;
        }
        match args.get(i).map(utf8).transpose()?.unwrap_or("") {
            "--read-root" => read = Some(PathBuf::from(value_of(args, &mut i, "--read-root")?)),
            "--write-root" => write = Some(PathBuf::from(value_of(args, &mut i, "--write-root")?)),
            "--author" => author = Some(utf8(value_of(args, &mut i, "--author")?)?.to_string()),
            other => return Err(Failure::Usage(fill(tr("unknown option `{name}`"), &[("name", &other)]))),
        }
        i += 1;
    }
    let mut s = Session::new(Document::new());
    if read.is_some() || write.is_some() {
        s.access = FileAccess::confined(read.as_deref(), write.as_deref()).map_err(Failure::Usage)?;
        // A confined agent only opens the vault it is given, and leaves the user's list alone.
        if let Vault::Dir(d) = &vault {
            s.run("vault.open", &json!({"path": d.to_string_lossy()}))
                .map_err(|e| Failure::Run(format!("vault: {e}")))?;
        }
    } else {
        vault.open(&mut s)?;
    }
    if let Some(a) = author {
        s.author = a;
    }
    s.agents.channel = Some(pyrite_engine::agents::Channel { kind: "mcp".into(), port: None, key_file: None });
    pyrite_agent::mcp::serve_stdio(&mut s).map_err(Failure::Run)
}
