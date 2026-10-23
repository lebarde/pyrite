//! `cargo xtask bench [FILTER]`: the performance benchmarks, in release.
//!
//! Each benchmark is an ignored test named `bench_…` in `pyrite-engine` (`engine/src/bench.rs`:
//! commands on colossal vaults, notes, canvases) and `pyrite-ui` (`ui/src/bench.rs`: the time a
//! frame of the window takes). They print `BENCH <name> <median> <max> <budget> <runs>` lines
//! (`engine::synthetic::bench`); this command runs them one at a time, gathers the lines into
//! one table and marks every median over its budget. `PYRITE_BENCH_SCALE` scales every size.
//!
//! Not a CI gate: timings depend on the machine. The results worth keeping go in
//! `docs/performance.md`, with the machine they were taken on.

pub fn run(rest: &[&str]) -> Result<(), String> {
    let filter = rest.first().map_or("bench_", |f| f);
    let mut rows: Vec<(String, f64, f64, f64, String)> = Vec::new();
    for pkg in ["pyrite-engine", "pyrite-ui"] {
        let out = crate::cargo()
            .args(["test", "--release", "-p", pkg, "--lib", "--", "--ignored", "--nocapture", "--test-threads=1"])
            .arg(filter)
            .output()
            .map_err(|e| format!("cargo test -p {pkg}: {e}"))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() {
            return Err(format!("benchmarks of {pkg} failed:\n{stdout}\n{}", String::from_utf8_lossy(&out.stderr)));
        }
        for line in stdout.lines() {
            // `BENCH name with spaces <median> <max> <budget> <runs>`: the numbers are the last
            // four words. A test's own output may share the line (`--nocapture`), so start at
            // the marker.
            let Some(at) = line.find("BENCH ") else { continue };
            let words: Vec<&str> = line.get(at + 6..).unwrap_or("").split_whitespace().collect();
            let n = words.len();
            if n < 5 {
                continue;
            }
            let num = |i: usize| words.get(i).and_then(|w| w.parse::<f64>().ok()).unwrap_or(f64::NAN);
            let name = words.get(..n - 4).map(|w| w.join(" ")).unwrap_or_default();
            let runs = words.get(n - 1).copied().unwrap_or("").to_string();
            rows.push((
                format!("{} › {name}", pkg.trim_start_matches("pyrite-")),
                num(n - 4),
                num(n - 3),
                num(n - 2),
                runs,
            ));
        }
    }
    if rows.is_empty() {
        return Err(format!("no benchmark matched `{filter}`"));
    }
    let width = rows.iter().map(|r| r.0.chars().count()).max().unwrap_or(10);
    println!("{:<width$} {:>10} {:>10} {:>9} {:>5}", "benchmark", "median ms", "max ms", "budget", "runs");
    let mut over = 0usize;
    for (name, median, max, budget, runs) in &rows {
        let flag = if median > budget {
            over += 1;
            "  OVER"
        } else {
            ""
        };
        println!("{name:<width$} {median:>10.3} {max:>10.3} {budget:>9} {runs:>5}{flag}");
    }
    println!("\n{} benchmark(s), {over} over budget (scale {})", rows.len(), scale_shown());
    Ok(())
}

fn scale_shown() -> String {
    std::env::var("PYRITE_BENCH_SCALE").unwrap_or_else(|_| "1".into())
}
