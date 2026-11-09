//! The real binary's command line, for what answers without opening a window.

use std::collections::BTreeSet;
use std::process::Command;

/// The binary in English, with a list of recent vaults of its own.
fn pyrite(args: &[&str]) -> Command {
    let cache = std::env::temp_dir().join(format!("pyrite-command-line-{}", std::process::id()));
    let mut command = Command::new(env!("CARGO_BIN_EXE_pyrite"));
    command.args(args).env("PYRITE_CACHE_DIR", cache).env("PYRITE_LANG", "en");
    command
}

/// The long options named in a text.
fn long_options(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !(c.is_ascii_lowercase() || c == '-'))
        .filter(|word| word.starts_with("--") && word.len() > 2)
        .map(String::from)
        .collect()
}

#[test]
fn completions_offer_exactly_the_options_of_the_help() {
    let script = pyrite(&["--completions", "bash"]).output().unwrap();
    assert!(script.status.success(), "{}", String::from_utf8_lossy(&script.stderr));
    let script = String::from_utf8_lossy(&script.stdout).into_owned();
    assert!(script.contains("-F _pyrite pyrite"), "{script}");

    let help = pyrite(&["--help"]).output().unwrap();
    let mut documented = long_options(&String::from_utf8_lossy(&help.stdout));
    // The help doesn't name itself.
    documented.insert("--help".to_string());
    assert_eq!(long_options(&script), documented);
}

#[test]
fn completions_for_another_shell_are_a_usage_error() {
    assert_eq!(pyrite(&["--completions", "tcsh"]).output().unwrap().status.code(), Some(2));
    assert_eq!(pyrite(&["--completions"]).output().unwrap().status.code(), Some(2));
}
