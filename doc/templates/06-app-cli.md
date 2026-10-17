# 06 · L'application en ligne de commande `{{app}}-cli`

La CLI est le premier client du moteur, avant même l'interface graphique : elle permet de
**tout** faire en script (convertir, inspecter, exécuter une suite de commandes, servir MCP), et
c'est par elle que `cargo xtask parity` mesure la parité. Voir
[`../doc/07-pilotage-par-agents.md`](../doc/07-pilotage-par-agents.md).

```sh
{{app}}-cli commands                               # every command as JSON
{{app}}-cli run --sample --cmd 'select.text={"text":"command"}' --cmd format.bold --save out.{{app}}
{{app}}-cli convert notes.txt notes.{{app}}       # by extension
{{app}}-cli inspect notes.{{app}}                  # structure as JSON
{{app}}-cli parity [--markdown]                    # catalog coverage
{{app}}-cli mcp [--read-root DIR] [--write-root DIR] [--author NAME]
{{app}}-cli serve --control 7981                   # headless control channel
```

Codes de sortie : `0` succès, `1` échec d'une commande, `2` usage incorrect. Les chemins sont
pris en `OsString` : un nom de fichier qui n'est pas de l'Unicode valide ne fait pas planter le
programme.

<!-- file: apps/{{app}}-cli/Cargo.toml -->
````toml
[package]
name = "{{app}}-cli"
version.workspace = true
edition.workspace = true
license.workspace = true
description = "{{App}} on the command line: convert, inspect, run commands, MCP"

[[bin]]
name = "{{app}}-cli"
path = "src/main.rs"

[dependencies]
{{app}}-engine = { workspace = true }
{{app}}-agent = { workspace = true }
serde_json = { workspace = true }

[lints]
workspace = true
````

<!-- file: apps/{{app}}-cli/src/main.rs -->
````rust
//! `{{app}}-cli`: every engine command from the shell.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use {{app}}_engine::model::Document;
use {{app}}_engine::{FileAccess, Session, catalog, sample};
use serde_json::{Value, json};

const USAGE: &str = "\
usage: {{app}}-cli <command> [options]

  commands                       list every command (JSON)
  run [--file F | --sample] [--cmd ID[=JSON]]... [--save OUT] [--print] [--author NAME]
                                 run commands in order; stops at the first error
  convert IN OUT                 convert by extension
  inspect FILE                   document structure (JSON)
  parity [--markdown]            catalog coverage against {{target}}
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
            println!("{{app}}-cli {}", env!("CARGO_PKG_VERSION"));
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
            {{app}}_agent::control::serve({{app}}_agent::control::session_handler(session), port).map_err(Failure::Run)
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
    {{app}}_agent::mcp::serve_stdio(&mut s).map_err(Failure::Run)
}
````

<!-- file: apps/{{app}}-cli/tests/cli.rs -->
````rust
//! End-to-end: the real binary, as an agent or a script would use it.

use std::process::Command;

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_{{app}}-cli"))
}

#[test]
fn run_commands_and_print() {
    let out = cli()
        .args(["run", "--sample", "--cmd", "caret.docEnd", "--cmd", r#"text.insert={"text":" (edited)"}"#, "--print"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("(edited)"));
}

#[test]
fn a_failing_step_exits_1_and_names_the_step() {
    let out = cli().args(["run", "--cmd", "nope.nope"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("step 1 (nope.nope)"));
}

#[test]
fn bad_usage_exits_2() {
    assert_eq!(cli().arg("bogus").output().unwrap().status.code(), Some(2));
    assert_eq!(cli().args(["serve", "--control", "99999"]).output().unwrap().status.code(), Some(2));
}

#[test]
fn convert_round_trip() {
    let dir = std::env::temp_dir().join(format!("{{app}}-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let txt = dir.join("in.txt");
    std::fs::write(&txt, "one\ntwo\n").unwrap();
    let native = dir.join("out.{{app}}");
    assert!(cli().arg("convert").arg(&txt).arg(&native).status().unwrap().success());
    let out = cli().arg("inspect").arg(&native).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("\"two\""));
    let _ = std::fs::remove_dir_all(&dir);
}
````
