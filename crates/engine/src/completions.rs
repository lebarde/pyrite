//! Bash completion for the command lines (`pyrite`, `pyrite-cli`).
//!
//! Each program declares its options as a [`Program`] and asks for the script with
//! [`Program::bash`]: `--completions bash` prints it, and the Nix package installs it. Names are
//! plain words (options, subcommands, command ids), so the script needs no quoting of them.

use std::collections::BTreeMap;

/// What the word after an option is.
pub enum Takes<'a> {
    /// The option stands alone.
    Nothing,
    /// A file, a number, a name: Bash's default, the file names.
    Anything,
    /// A folder.
    Folder,
    /// One of these words.
    OneOf(&'a [&'a str]),
}

/// An option and what follows it. An option means the same wherever a program accepts it.
pub struct Flag<'a>(pub &'a str, pub Takes<'a>);

/// What a subcommand takes besides its options.
pub enum Operands<'a> {
    /// Nothing else: Tab lists the options at once.
    Nothing,
    /// Files: Tab lists them; the options wait for a `-`.
    Files,
    /// One of these words; the options wait for a `-`.
    OneOf(&'a [&'a str]),
}

/// A word that selects what the program does (`pyrite-cli run`).
pub struct Subcommand<'a> {
    /// What is typed.
    pub name: &'a str,
    /// Its options.
    pub flags: &'a [Flag<'a>],
    /// What else it takes.
    pub operands: Operands<'a>,
}

/// A command line to complete.
pub struct Program<'a> {
    /// The executable's name.
    pub name: &'a str,
    /// The options before any subcommand.
    pub flags: &'a [Flag<'a>],
    /// The subcommands; a program without any takes files.
    pub subcommands: &'a [Subcommand<'a>],
}

impl Program<'_> {
    /// The script to `source`, or to install as the program's Bash completion.
    pub fn bash(&self) -> String {
        let name = self.name;
        let function = format!("_{}", name.replace('-', "_"));
        let value_arms = self.value_arms();
        let find_subcommand = self.find_subcommand();
        let candidate_arms = self.candidate_arms();
        format!(
            r#"# Bash completion for {name}, written by `{name} --completions bash`.
{function}() {{
    local cur=${{COMP_WORDS[COMP_CWORD]}} prev=${{COMP_WORDS[COMP_CWORD-1]}}
    case $prev in
{value_arms}
    esac
    local subcommand=
{find_subcommand}
    local options operands
    case $subcommand in
{candidate_arms}
    esac
    [[ $cur == -* ]] && operands=$options
    COMPREPLY=($(compgen -W "$operands" -- "$cur"))
}}
complete -o bashdefault -o default -F {function} {name}
"#
        )
    }

    /// The `case` arms for the word after an option. Returning with no reply leaves the word to
    /// Bash's default, the file names (`-o default`).
    fn value_arms(&self) -> String {
        let flags = self.flags_by_name();
        let names_taking = |wanted: fn(&Takes) -> bool| {
            let names: Vec<&str> = flags.iter().filter(|(_, t)| wanted(t)).map(|(n, _)| *n).collect();
            names.join("|")
        };
        let mut arms = Vec::new();
        let anything = names_taking(|t| matches!(t, Takes::Anything));
        if !anything.is_empty() {
            arms.push(format!("        {anything}) return ;;"));
        }
        let folders = names_taking(|t| matches!(t, Takes::Folder));
        if !folders.is_empty() {
            // One reply per line, as a folder's name can hold spaces; `filenames` quotes them.
            arms.push(format!(
                r#"        {folders}) local IFS=$'\n'; COMPREPLY=($(compgen -d -- "$cur")); compopt -o filenames; return ;;"#
            ));
        }
        for (name, takes) in &flags {
            if let Takes::OneOf(words) = takes {
                let words = words.join(" ");
                arms.push(format!(r#"        {name}) COMPREPLY=($(compgen -W '{words}' -- "$cur")); return ;;"#));
            }
        }
        arms.join("\n")
    }

    /// Every option of the program, once each and in a stable order.
    fn flags_by_name(&self) -> BTreeMap<&str, &Takes<'_>> {
        let nested = self.subcommands.iter().flat_map(|s| s.flags);
        self.flags.iter().chain(nested).map(|Flag(name, takes)| (*name, takes)).collect()
    }

    /// The loop that finds which subcommand the line has reached; none for a program without.
    fn find_subcommand(&self) -> String {
        if self.subcommands.is_empty() {
            return String::new();
        }
        let names = self.subcommands.iter().map(|s| s.name).collect::<Vec<_>>();
        let pattern = names.join("|");
        format!(
            r#"    local word
    for word in "${{COMP_WORDS[@]:1:COMP_CWORD-1}}"; do
        case $word in
            {pattern}) subcommand=$word; break ;;
        esac
    done"#
        )
    }

    /// The `case` arms that set the candidates, before any subcommand and after each one.
    fn candidate_arms(&self) -> String {
        let names = self.subcommands.iter().map(|s| s.name).collect::<Vec<_>>();
        let first_word = if names.is_empty() { Operands::Files } else { Operands::OneOf(&names) };
        let mut arms = vec![candidate_arm("''", self.flags, &first_word)];
        arms.extend(self.subcommands.iter().map(|s| candidate_arm(s.name, s.flags, &s.operands)));
        arms.join("\n")
    }
}

/// The candidates of one `case` arm: `options` once the word starts with `-`, else `operands`.
fn candidate_arm(pattern: &str, flags: &[Flag], operands: &Operands) -> String {
    let options = flags.iter().map(|Flag(name, _)| *name).collect::<Vec<_>>().join(" ");
    let operands = match operands {
        Operands::Nothing => "$options".to_string(),
        Operands::Files => String::new(),
        Operands::OneOf(words) => format!("'{}'", words.join(" ")),
    };
    format!("        {pattern}) options='{options}'; operands={operands} ;;")
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use super::*;

    const DEMO: Program = Program {
        name: "my-tool",
        flags: &[Flag("--color", Takes::OneOf(&["auto", "never"])), Flag("--version", Takes::Nothing)],
        subcommands: &[
            Subcommand {
                name: "serve",
                flags: &[
                    Flag("--port", Takes::Anything),
                    Flag("--root", Takes::Folder),
                    Flag("--quiet", Takes::Nothing),
                ],
                operands: Operands::Nothing,
            },
            Subcommand {
                name: "show",
                flags: &[Flag("--json", Takes::Nothing)],
                operands: Operands::OneOf(&["a.b", "a.c"]),
            },
            Subcommand { name: "copy", flags: &[Flag("--force", Takes::Nothing)], operands: Operands::Files },
        ],
    };

    /// A Bash that has `compgen`. Nix's plain `bash` is built without it, and a machine may have
    /// no Bash at all: the tests that need one then say so and stop.
    fn bash() -> Option<String> {
        let found = std::env::var("SHELL").ok().filter(|s| s.ends_with("bash")).into_iter().chain(["bash".to_string()]);
        let usable =
            |b: &String| Command::new(b).args(["-c", "type compgen"]).output().is_ok_and(|o| o.status.success());
        let bash = found.into_iter().find(usable);
        if bash.is_none() {
            eprintln!("no Bash with programmable completion here: the generated script was not run");
        }
        bash
    }

    /// What Tab offers for the last of `words`, in `dir`; the real function in a real Bash.
    fn complete(bash: &str, program: &Program, dir: &Path, words: &[&str]) -> Vec<String> {
        let function = format!("_{}", program.name.replace('-', "_"));
        let quoted: Vec<String> = words.iter().map(|w| format!("'{w}'")).collect();
        let driver = format!(
            "{}\nCOMP_WORDS=({}); COMP_CWORD={}; {function} 2>/dev/null\nprintf '%s\\n' \"${{COMPREPLY[@]}}\"",
            program.bash(),
            quoted.join(" "),
            words.len() - 1,
        );
        let out = Command::new(bash).args(["-c", &driver]).current_dir(dir).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.is_empty()).map(String::from).collect()
    }

    #[test]
    fn the_function_is_a_valid_name_and_registered_for_the_program() {
        let script = DEMO.bash();
        assert!(script.contains("_my_tool() {"), "{script}");
        assert!(script.ends_with("complete -o bashdefault -o default -F _my_tool my-tool\n"), "{script}");
    }

    #[test]
    fn tab_offers_what_the_program_declares() {
        let Some(bash) = bash() else { return };
        let dir = std::env::temp_dir();
        let tab = |words: &[&str]| complete(&bash, &DEMO, &dir, words);
        // The first word: the subcommands, or the options after a dash.
        assert_eq!(tab(&["my-tool", "s"]), ["serve", "show"]);
        assert_eq!(tab(&["my-tool", "--v"]), ["--version"]);
        // A subcommand's options, at once when it takes nothing else.
        assert_eq!(tab(&["my-tool", "serve", ""]), ["--port", "--root", "--quiet"]);
        assert_eq!(tab(&["my-tool", "serve", "--q"]), ["--quiet"]);
        // Its operands, and its options after a dash.
        assert_eq!(tab(&["my-tool", "show", "a."]), ["a.b", "a.c"]);
        assert_eq!(tab(&["my-tool", "show", "-"]), ["--json"]);
        // An option's value, even for an option before the subcommand.
        assert_eq!(tab(&["my-tool", "--color", "n"]), ["never"]);
        // Nothing to offer: Bash's file names take over.
        assert!(tab(&["my-tool", "serve", "--port", ""]).is_empty());
        assert!(tab(&["my-tool", "copy", ""]).is_empty());
    }

    #[test]
    fn a_folder_with_a_space_is_one_candidate_and_files_are_not_offered() {
        let Some(bash) = bash() else { return };
        let dir = tempfile_dir("folders");
        std::fs::create_dir(dir.join("My Notes")).unwrap();
        std::fs::write(dir.join("My file.md"), "").unwrap();
        let offered = complete(&bash, &DEMO, &dir, &["my-tool", "serve", "--root", "M"]);
        assert_eq!(offered, ["My Notes"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn tempfile_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("pyrite-completions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
