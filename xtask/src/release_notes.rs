//! `cargo xtask release-notes`: the text of a release on GitHub, made by the Release workflow
//! when a tag `vX.Y.Z` is pushed. The page of [packaging/release-notes.md] (how to install, what
//! was checked), then « What's Changed », one line per commit since the previous release with
//! its author's GitHub name, and the link to the full comparison. GitHub shows the authors
//! named there under « Contributors », with their pictures.
//!
//! The commits come from GitHub's comparison of the two tags, as tab-separated lines (`sha`,
//! login, author's name, subject): the workflow asks for them with `gh api`, which knows each
//! author's login; this module only writes the text, so it can be tested.

use std::path::Path;

pub const HELP: &str = "\
usage: cargo xtask release-notes --version X.Y.Z --repo OWNER/NAME [--previous vA.B.C]
                                 [--commits FILE]

Writes a release's notes on the standard output: packaging/release-notes.md, then « What's
Changed » (one line per commit of FILE: sha, login, name and subject, separated by tabs) and the
link comparing the previous tag with this one.
";

/// One commit of the release.
#[derive(Debug, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    /// The author's GitHub name (empty when GitHub doesn't know the address).
    pub login: String,
    pub name: String,
    pub subject: String,
}

/// The commits of a tab-separated file: `sha`, login, name, subject (blank lines skipped).
pub fn parse_commits(text: &str) -> Result<Vec<Commit>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let mut cols = line.splitn(4, '\t');
        let (Some(sha), Some(login), Some(name), Some(subject)) = (cols.next(), cols.next(), cols.next(), cols.next())
        else {
            return Err(format!("line {}: four columns expected (sha, login, name, subject)", n + 1));
        };
        if sha.is_empty() || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("line {}: `{sha}` is not a commit", n + 1));
        }
        out.push(Commit {
            sha: sha.to_string(),
            login: login.trim().to_string(),
            name: name.trim().to_string(),
            subject: subject.trim().to_string(),
        });
    }
    Ok(out)
}

/// A commit's subject as Markdown that names no one: an `@` outside code would call someone on
/// GitHub (`@types/node` in a subject).
fn quiet(subject: &str) -> String {
    let mut out = String::with_capacity(subject.len());
    let mut in_code = false;
    for c in subject.chars() {
        match c {
            '`' => {
                in_code = !in_code;
                out.push(c);
            }
            '@' if !in_code => out.push_str("&#64;"),
            _ => out.push(c),
        }
    }
    out
}

/// Whether a login is one GitHub could have given (letters, digits, `-`, and `[bot]` at the end).
fn plausible_login(login: &str) -> bool {
    let core = login.strip_suffix("[bot]").unwrap_or(login);
    !core.is_empty() && core.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The release's notes: `intro` (the install page), the changes, the comparison link.
pub fn notes(intro: &str, version: &str, repo: &str, previous: Option<&str>, commits: &[Commit]) -> String {
    let tag = format!("v{version}");
    let mut out = intro.replace("<owner>/<repository>", repo).trim_end().to_string();
    out.push_str("\n\n## What's Changed\n\n");
    if commits.is_empty() {
        out.push_str(if previous.is_some() { "Nothing since the previous release.\n" } else { "The first release.\n" });
    }
    for c in commits {
        let by = if plausible_login(&c.login) {
            format!("@{}", c.login)
        } else if c.name.is_empty() {
            "an unknown author".to_string()
        } else {
            quiet(&c.name)
        };
        out.push_str(&format!("* {} by {by} in https://github.com/{repo}/commit/{}\n", quiet(&c.subject), c.sha));
    }
    out.push('\n');
    match previous {
        Some(p) => out.push_str(&format!("**Full Changelog**: https://github.com/{repo}/compare/{p}...{tag}\n")),
        None => out.push_str(&format!("**Full Changelog**: https://github.com/{repo}/commits/{tag}\n")),
    }
    out
}

pub fn run(root: &Path, args: &[&str]) -> Result<(), String> {
    if args.iter().any(|a| matches!(*a, "-h" | "--help")) {
        print!("{HELP}");
        return Ok(());
    }
    let mut version = None;
    let mut repo = None;
    let mut previous = None;
    let mut commits = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let slot = match *arg {
            "--version" => &mut version,
            "--repo" => &mut repo,
            "--previous" => &mut previous,
            "--commits" => &mut commits,
            other => return Err(format!("unknown argument `{other}`\n\n{HELP}")),
        };
        *slot = Some(it.next().ok_or_else(|| format!("`{arg}` needs a value"))?.to_string());
    }
    let version = version.ok_or("`--version` is required")?;
    let version = version.strip_prefix('v').unwrap_or(&version).to_string();
    let repo = repo.ok_or("`--repo` is required")?;
    if repo.split('/').count() != 2 || repo.chars().any(char::is_whitespace) {
        return Err(format!("`{repo}` is not OWNER/NAME"));
    }
    let previous = previous.filter(|p| !p.is_empty());
    let commits = match commits {
        Some(f) => parse_commits(&std::fs::read_to_string(&f).map_err(|e| format!("{f}: {e}"))?)?,
        None => Vec::new(),
    };
    let intro_path = root.join("packaging/release-notes.md");
    let intro = std::fs::read_to_string(&intro_path).map_err(|e| format!("{}: {e}", intro_path.display()))?;
    print!("{}", notes(&intro, &version, &repo, previous.as_deref(), &commits));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "1c59f3f0123456789abcdef0123456789abcdef0";

    #[test]
    fn the_notes_list_each_commit_by_its_author_and_link_the_comparison() {
        let commits = parse_commits(&format!(
            "{SHA}\tlebarde\tlebarde\tSaved tabs a session couldn't read are never written over\n\n\
             abcdef1\t\tSomeone Else\tMention `@types/node`, not @everyone\n"
        ))
        .unwrap();
        let text = notes(
            "Intro.\n\n`gh attestation verify <file> --repo <owner>/<repository>`\n\n",
            "0.7.4",
            "lebarde/pyrite",
            Some("v0.7.3"),
            &commits,
        );
        assert_eq!(
            text,
            format!(
                "Intro.\n\n`gh attestation verify <file> --repo lebarde/pyrite`\n\n## What's Changed\n\n\
                 * Saved tabs a session couldn't read are never written over by @lebarde in https://github.com/lebarde/pyrite/commit/{SHA}\n\
                 * Mention `@types/node`, not &#64;everyone by Someone Else in https://github.com/lebarde/pyrite/commit/abcdef1\n\n\
                 **Full Changelog**: https://github.com/lebarde/pyrite/compare/v0.7.3...v0.7.4\n"
            )
        );
    }

    #[test]
    fn a_first_release_links_its_history_and_odd_input_is_refused() {
        let text = notes("Intro.", "0.1.0", "o/r", None, &[]);
        assert!(text.contains("The first release."), "{text}");
        assert!(text.ends_with("**Full Changelog**: https://github.com/o/r/commits/v0.1.0\n"), "{text}");
        assert!(parse_commits("abc\tlogin").is_err(), "too few columns");
        assert!(parse_commits("not-a-sha\tl\tn\ts").is_err());
        // A login GitHub can't have given is not written as one (it would call someone).
        let odd = parse_commits(&format!("{SHA}\tx y\tName\tSubject")).unwrap();
        assert!(notes("", "1.0.0", "o/r", Some("v0.9.0"), &odd).contains("by Name in"));
    }
}
