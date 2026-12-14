//! End-to-end: the real binary, as an agent or a script would use it.

use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The binary with an empty list of recent vaults of its own: it never opens the user's.
fn cli() -> Command {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let cache = std::env::temp_dir().join(format!("pyrite-cli-cache-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cache);
    with_cache(&cache)
}

fn with_cache(cache: &std::path::Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_pyrite-cli"));
    c.env("PYRITE_CACHE_DIR", cache);
    // The tests read English output, whatever the machine's language.
    c.env("PYRITE_LANG", "en");
    c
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
fn both_spellings_of_verbose_leave_the_command_line() {
    for option in ["-v", "--verbose"] {
        for args in [[option, "--version"], ["--version", option]] {
            let out = cli().args(args).output().unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
            assert!(String::from_utf8_lossy(&out.stdout).starts_with("pyrite-cli "), "{args:?}");
        }
    }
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

#[test]
fn cli_vault_workflow_end_to_end() {
    let dir = std::env::temp_dir().join(format!("pyrite-cli-vault-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("daily")).unwrap();

    let note_path = dir.join("daily/today.md");
    let cmd_insert = r##"text.insert={"text":"# Today\nCheck [[tasks]] note"}"##;
    // (`/`: a Windows path's `\` would be an escape in the JSON.)
    let saved_to = note_path.display().to_string().replace('\\', "/");
    let cmd_save = format!(r#"file.save={{"path":"{saved_to}"}}"#);

    let run_out = cli().args(["run", "--cmd", "file.new", "--cmd", cmd_insert, "--cmd", &cmd_save]).output().unwrap();
    assert!(run_out.status.success(), "{}", String::from_utf8_lossy(&run_out.stderr));
    assert!(note_path.exists());

    let inspect_out = cli().args(["inspect", note_path.to_str().unwrap()]).output().unwrap();
    assert!(inspect_out.status.success());
    let inspect_str = String::from_utf8_lossy(&inspect_out.stdout);
    assert!(inspect_str.contains("\"today\""));
    assert!(inspect_str.contains("heading1"));

    let _ = std::fs::remove_dir_all(&dir);
}

/// Themes work without a window: an agent sets one and reads computed styles from the CLI.
#[test]
fn themes_apply_without_a_window() {
    let out = cli()
        .args([
            "run",
            "--sample",
            "--cmd",
            r#"appearance.setTheme={"css":"h1 { color: #123456; font-size: 40px }"}"#,
            "--cmd",
            r#"appearance.inspect={"path":"editor > h1"}"#,
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("#123456") && stdout.contains("40"), "{stdout}");
}

/// Owner's bug « Default vault »: `pyrite-cli` starts in the last vault opened; `--vault-here`
/// opens the current folder; `--no-vault` and `--file` open none.
#[test]
fn the_last_vault_opened_is_the_default() {
    let base = std::env::temp_dir().join(format!("pyrite-cli-last-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (vault, cache) = (base.join("notes"), base.join("cache"));
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::write(vault.join("hello.md"), "# Hello\n").unwrap();
    let root = |out: std::process::Output| -> String {
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).to_string()
    };

    // Nothing remembered yet: no vault.
    let out = with_cache(&cache).args(["run", "--cmd", "vault.tree"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));

    // The current folder as the vault: remembered.
    let out = root(
        with_cache(&cache).current_dir(&vault).args(["run", "--vault-here", "--cmd", "vault.tree"]).output().unwrap(),
    );
    assert!(out.contains("hello.md"), "{out}");

    // Next launch, anywhere: the same vault.
    let out = root(with_cache(&cache).current_dir(&base).args(["run", "--cmd", "vault.tree"]).output().unwrap());
    assert!(out.contains("hello.md"), "{out}");
    let out = root(
        with_cache(&cache).args(["run", "--cmd", "file.open={\"path\":\"hello.md\"}", "--print"]).output().unwrap(),
    );
    assert!(out.contains("# Hello"), "{out}");

    // Opting out.
    let out = with_cache(&cache).args(["run", "--no-vault", "--cmd", "vault.tree"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let out = with_cache(&cache).args(["run", "--sample", "--cmd", "vault.tree"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let _ = std::fs::remove_dir_all(&base);
}

/// Bug "pyrite-cli commands renvoie du JSON": the list reads as a UNIX listing, one command a
/// line (id, label, shortcut); the full JSON stays behind `--json`.
#[test]
fn commands_list_one_per_line_and_json_on_request() {
    let out = cli().args(["commands", "file"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!text.trim_start().starts_with('['), "not JSON: {text}");
    let new = text.lines().find(|l| l.starts_with("file.new ")).unwrap();
    assert!(new.contains("New Note") && new.ends_with("Mod+N"), "{new}");
    assert!(text.lines().all(|l| l.starts_with("file.")), "{text}");

    let out = cli().args(["commands", "file.new", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v[0]["id"], "file.new");
    assert!(v[0]["schema"].is_object());

    assert_eq!(cli().args(["commands", "--bogus"]).output().unwrap().status.code(), Some(2));
}

/// The long options named in a text.
fn long_options(text: &str) -> std::collections::BTreeSet<String> {
    text.split(|c: char| !(c.is_ascii_lowercase() || c == '-'))
        .filter(|word| word.starts_with("--") && word.len() > 2)
        .map(String::from)
        .collect()
}

#[test]
fn completions_offer_exactly_the_options_of_the_help() {
    let script = cli().args(["--completions", "bash"]).output().unwrap();
    assert!(script.status.success(), "{}", String::from_utf8_lossy(&script.stderr));
    let script = String::from_utf8_lossy(&script.stdout).into_owned();
    let mut documented = long_options(&String::from_utf8_lossy(&cli().arg("--help").output().unwrap().stdout));
    // The help doesn't name itself.
    documented.insert("--help".to_string());
    assert_eq!(long_options(&script), documented);
}

#[test]
fn completions_know_the_commands_of_this_build() {
    let out = cli().args(["--completions", "bash"]).output().unwrap();
    let script = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(script.contains("-F _pyrite_cli pyrite-cli"), "{script}");
    for word in ["file.open", "caret.docEnd"] {
        assert!(script.contains(word), "{word} is missing");
    }
}

#[test]
fn completions_for_another_shell_are_a_usage_error() {
    assert_eq!(cli().args(["--completions", "tcsh"]).output().unwrap().status.code(), Some(2));
    assert_eq!(cli().arg("--completions").output().unwrap().status.code(), Some(2));
}
