//! End-to-end: the real binary, as an agent or a script would use it.

use std::process::Command;

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pyrite-cli"))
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
    let dir = std::env::temp_dir().join(format!("pyrite-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let txt = dir.join("in.txt");
    std::fs::write(&txt, "one\ntwo\n").unwrap();
    let native = dir.join("out.pyrite");
    assert!(cli().arg("convert").arg(&txt).arg(&native).status().unwrap().success());
    let out = cli().arg("inspect").arg(&native).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("\"two\""));
    let _ = std::fs::remove_dir_all(&dir);
}
