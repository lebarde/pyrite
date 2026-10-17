//! `cargo xtask stats`: lines of Rust, `#[test]` functions and registered commands per crate.
//! These are the "measured" numbers of ROADMAP.md (never estimate what you can count).

use std::path::Path;

#[derive(Default)]
struct Count {
    lines: usize,
    tests: usize,
    commands: usize,
}

fn walk(dir: &Path, c: &mut Count, depth: usize) {
    if depth > 32 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            walk(&p, c, depth + 1);
        } else if p.extension().is_some_and(|x| x == "rs")
            && let Ok(text) = std::fs::read_to_string(&p)
        {
            c.lines += text.lines().count();
            c.tests += text.matches("#[test]").count();
            c.commands += text.matches("CommandSpec::new(").count();
        }
    }
}

pub fn run(root: &Path) -> Result<(), String> {
    let mut rows = Vec::new();
    for group in ["crates", "apps"] {
        let Ok(entries) = std::fs::read_dir(root.join(group)) else { continue };
        let mut dirs: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for d in dirs {
            let mut c = Count::default();
            walk(&d, &mut c, 0);
            rows.push((format!("{group}/{}", d.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()), c));
        }
    }
    let mut x = Count::default();
    walk(&root.join("xtask"), &mut x, 0);
    rows.push(("xtask".into(), x));
    println!("{:<28} {:>8} {:>7} {:>9}", "crate", "lines", "tests", "commands");
    let (mut l, mut t, mut k) = (0, 0, 0);
    for (name, c) in &rows {
        println!("{:<28} {:>8} {:>7} {:>9}", name, c.lines, c.tests, c.commands);
        l += c.lines;
        t += c.tests;
        k += c.commands;
    }
    println!("{:<28} {:>8} {:>7} {:>9}", "total", l, t, k);
    Ok(())
}
