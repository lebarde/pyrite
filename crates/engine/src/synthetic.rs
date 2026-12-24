//! Synthetic vaults, notes and canvases of any size, for the performance benchmarks
//! (`cargo xtask bench`) and the tests that need volume.
//!
//! Everything is generated text, our own (no copied content), and deterministic: the same
//! sizes and seed give the same bytes on every machine, so two runs of a benchmark measure the
//! same work. The generators return text; `bench`(mod) writes the benchmarks' fixtures (through
//! [`crate::io`], like everything that touches the disk) and keeps them for the next run.
//!
//! The notes look like real ones on purpose: frontmatter, headings, paragraphs with emphasis,
//! links and tags, lists, tasks, quotes and callouts, fenced code, tables and math. A note made
//! only of plain lines would leave most of the renderer's and the indexer's work unmeasured.

use std::fmt::Write;

/// A small deterministic pseudo-random generator (SplitMix64): enough to spread links and
/// shapes, never for anything secret.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    /// Numbers that look random, always the same for a `seed`.
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    /// The next one (SplitMix64).
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n` (0 when `n` is 0).
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        usize::try_from(self.next_u64() % (n as u64)).unwrap_or(0)
    }
}

/// The words paragraphs are made of.
const WORDS: [&str; 24] = [
    "pyrite", "garden", "river", "lantern", "harbour", "meadow", "copper", "signal", "orbit", "ledger", "quiet",
    "amber", "thread", "summit", "willow", "engine", "canvas", "atlas", "ember", "cipher", "falcon", "prairie",
    "beacon", "marble",
];

fn word(rng: &mut Rng) -> &'static str {
    WORDS.get(rng.below(WORDS.len())).copied().unwrap_or("word")
}

/// The vault path of note `i` among `count`: spread over folders of about 200 notes, two
/// levels deep, as people file them.
pub fn note_path(i: usize, count: usize) -> String {
    let folders = count.div_ceil(200).max(1);
    let f = i % folders;
    format!("area {}/topic {}/Note {i}.md", f / 10, f)
}

/// The name a wikilink uses for note `i` (unique, so it resolves without its folder).
pub fn note_name(i: usize) -> String {
    format!("Note {i}")
}

/// One note of a synthetic vault: `lines` lines or so, `links` wikilinks to other notes of the
/// `count` notes, tags among 100.
pub fn note(i: usize, count: usize, lines: usize, links: usize, rng: &mut Rng) -> String {
    let mut out = String::with_capacity(lines.saturating_mul(60));
    let _ = writeln!(out, "---\ntags: [area{}]\nstatus: draft\n---", i % 10);
    let _ = writeln!(out, "# {}", note_name(i));
    let mut links_left = links;
    let mut line = 0usize;
    while line < lines {
        let kind = rng.below(20);
        let linked = if links_left > 0 && rng.below(2) == 0 {
            links_left -= 1;
            format!(" see [[{}]]", note_name(rng.below(count)))
        } else {
            String::new()
        };
        match kind {
            0 => {
                let _ = writeln!(out, "## {} {}", word(rng), word(rng));
            }
            1..=3 => {
                let _ = writeln!(out, "- {} {}{linked}", word(rng), word(rng));
            }
            4 => {
                let done = if rng.below(2) == 0 { "x" } else { " " };
                let _ = writeln!(out, "- [{done}] {} the {}{linked}", word(rng), word(rng));
            }
            5 => {
                let _ = writeln!(out, "> [!note] {}\n> {} {}{linked}", word(rng), word(rng), word(rng));
                line += 1;
            }
            6 if lines - line > 4 => {
                let _ = writeln!(out, "```rust\nfn {}() -> u32 {{\n    {}\n}}\n```", word(rng), rng.below(1000));
                line += 4;
            }
            7 if lines - line > 2 => {
                let _ = writeln!(
                    out,
                    "| {} | {} |\n|---|---|\n| {} | {} |",
                    word(rng),
                    word(rng),
                    rng.below(99),
                    word(rng)
                );
                line += 2;
            }
            8 => {
                let _ = writeln!(out, "The sum $\\sum_{{k=1}}^{{n}} k^{} = x$ holds.{linked}", rng.below(4));
            }
            _ => {
                let _ = writeln!(
                    out,
                    "The {} {} **{}** near the *{}* with `{}` #tag{}{linked}",
                    word(rng),
                    word(rng),
                    word(rng),
                    word(rng),
                    word(rng),
                    rng.below(100)
                );
            }
        }
        line += 1;
    }
    for _ in 0..links_left {
        let _ = writeln!(out, "Related: [[{}]]", note_name(rng.below(count)));
    }
    out
}

/// A vault of `count` notes, each about `lines` lines long with `links` links: `(path, text)`
/// pairs, paths relative to the vault.
pub fn vault(count: usize, lines: usize, links: usize, seed: u64) -> Vec<(String, String)> {
    let mut rng = Rng::new(seed);
    (0..count).map(|i| (note_path(i, count), note(i, count, lines, links, &mut rng))).collect()
}

/// Subjects of [`told_vault`], and words each has of its own, and words all share.
const SUBJECTS: usize = 40;
const OWN_WORDS: usize = 400;
const SHARED_WORDS: usize = 5000;

/// The `k`th word of a language that doesn't exist: pronounceable, and never another's.
fn invented(k: usize) -> String {
    const HEADS: [&str; 12] = ["b", "d", "f", "g", "l", "m", "n", "p", "r", "s", "t", "v"];
    const TAILS: [&str; 5] = ["a", "e", "i", "o", "u"];
    let mut left = k + 60;
    let mut out = String::new();
    while left > 0 {
        out.push_str(HEADS.get(left % 12).copied().unwrap_or("k"));
        left /= 12;
        out.push_str(TAILS.get(left % 5).copied().unwrap_or("a"));
        left /= 5;
    }
    out
}

/// A number under `n`, small ones the more often, as words come in a language (Zipf's law).
fn often_small(n: usize, rng: &mut Rng) -> usize {
    let at = rng.below(1_000_000) as f64 / 1e6;
    ((n as f64).powf(at) - 1.0) as usize
}

/// A vault for the map: `count` notes of 60 to 300 words, each on one of forty subjects of unlike sizes,
/// a third of its words that subject's own, the others everybody's; two links to notes around it, one of ten
/// anywhere. ([`vault`]'s twenty-four words would make one subject of all.)
pub fn told_vault(count: usize, seed: u64) -> Vec<(String, String)> {
    let mut rng = Rng::new(seed);
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let subject = often_small(SUBJECTS, &mut rng);
        let mut text = String::new();
        for k in 0..60 + rng.below(240) {
            let word = if rng.below(3) == 0 {
                SHARED_WORDS + subject * OWN_WORDS + often_small(OWN_WORDS, &mut rng)
            } else {
                often_small(SHARED_WORDS, &mut rng)
            };
            text.push_str(&invented(word));
            text.push(if k % 14 == 13 { '\n' } else { ' ' });
        }
        let near = if rng.below(10) == 0 { rng.below(count) } else { (i + 1 + rng.below(20)) % count };
        let _ = writeln!(text, "\n[[{}]] [[{}]]", note_name(near), note_name((i + 7) % count));
        out.push((note_path(i, count), text));
    }
    out
}

/// One huge note of about `lines` lines, mixing every kind of line (its links name notes of a
/// vault of `count` notes).
pub fn huge_note(lines: usize, count: usize, seed: u64) -> String {
    let mut rng = Rng::new(seed);
    note(0, count.max(1), lines, lines / 10, &mut rng)
}

/// A `.canvas` file (JSON Canvas) of `cards` text cards on a grid and `arrows` arrows between
/// random cards.
pub fn canvas(cards: usize, arrows: usize, seed: u64) -> String {
    let mut rng = Rng::new(seed);
    let side = (cards as f64).sqrt().ceil().max(1.0) as usize;
    let mut out = String::from("{\"nodes\":[");
    for i in 0..cards {
        let (x, y) = ((i % side) * 300, (i / side) * 200);
        let sep = if i == 0 { "" } else { "," };
        let _ = write!(
            out,
            "{sep}{{\"id\":\"c{i}\",\"type\":\"text\",\"text\":\"# Card {i}\\n{} **{}** [[{}]]\",\"x\":{x},\"y\":{y},\"width\":250,\"height\":150}}",
            word(&mut rng),
            word(&mut rng),
            note_name(rng.below(cards))
        );
    }
    out.push_str("],\"edges\":[");
    for i in 0..arrows {
        let sep = if i == 0 { "" } else { "," };
        let (a, b) = (rng.below(cards), rng.below(cards));
        let _ = write!(out, "{sep}{{\"id\":\"e{i}\",\"fromNode\":\"c{a}\",\"toNode\":\"c{b}\"}}");
    }
    out.push_str("]}");
    out
}

/// Measuring for the benchmarks: sizes scaled by `PYRITE_BENCH_SCALE`, timings gathered and
/// reported in the one line format `cargo xtask bench` reads.
///
/// A benchmark is an ignored test named `bench_…` (in `engine::bench` and `ui::bench`): it
/// builds its data with the generators above, times the operation with `Samples`, and
/// `Samples::report` prints
///
/// ```text
/// BENCH <name> <median ms> <max ms> <budget ms> <runs>
/// ```
///
/// The budget is what the operation may cost on a developer's machine before a person feels
/// it (a frame: 16 ms; a keystroke: a few ms; opening a vault: seconds). It is compared with
/// the median; going over is a finding to look at, not a test failure.
pub mod bench {
    use std::path::{Path, PathBuf};

    use crate::{CmdError, FileAccess, io};

    /// The factor every benchmark size is multiplied by (`PYRITE_BENCH_SCALE`, default 1;
    /// 0.1 for a quick run, 5 to look for the next wall).
    pub fn scale() -> f64 {
        std::env::var("PYRITE_BENCH_SCALE")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|f| f.is_finite() && *f > 0.0)
            .unwrap_or(1.0)
    }

    /// `n` scaled, at least 1.
    pub fn sized(n: usize) -> usize {
        ((n as f64) * scale()).round().max(1.0) as usize
    }

    /// Notes in the big vault: 20,000, each of 60 lines with 10 links (200,000 links).
    pub fn notes() -> usize {
        sized(20_000)
    }

    /// A fixture folder under the system's temporary folder, made by `fill` once and kept for
    /// the next runs: the data is deterministic, so the name (with its sizes) says what is
    /// inside, and a finished fixture is marked by a `.complete` file written last.
    fn fixture(name: &str, fill: impl FnOnce(&Path) -> Result<(), CmdError>) -> Result<PathBuf, CmdError> {
        let dir = std::env::temp_dir().join("pyrite-bench").join(name);
        let done = dir.join(".complete");
        if done.exists() {
            return Ok(dir);
        }
        fill(&dir)?;
        io::write_text(&FileAccess::Unrestricted, &done, "")?;
        Ok(dir)
    }

    /// Mark a fixture as changed: a benchmark that saves into it calls this first, so the next
    /// run starts again from the generated data.
    pub fn spoil(dir: &Path) -> Result<(), CmdError> {
        let done = dir.join(".complete");
        if done.exists() { io::delete_file(&FileAccess::Unrestricted, &done) } else { Ok(()) }
    }

    /// The big vault ([`notes`]), its folder; `copy` names a second one, for the benchmarks
    /// that change files (they [`spoil`] it).
    pub fn big_vault_named(copy: &str) -> Result<PathBuf, CmdError> {
        let n = notes();
        fixture(&format!("vault{copy}-{n}"), |dir| {
            for (path, text) in super::vault(n, 60, 10, 1) {
                io::write_text(&FileAccess::Unrestricted, &dir.join(path), &text)?;
            }
            Ok(())
        })
    }

    /// The big vault, read only.
    pub fn big_vault() -> Result<PathBuf, CmdError> {
        big_vault_named("")
    }

    /// A vault of `count` notes on known subjects ([`super::told_vault`]), its folder.
    pub fn told_vault(count: usize) -> Result<PathBuf, CmdError> {
        fixture(&format!("told-{count}"), |dir| {
            for (path, text) in super::told_vault(count, 5) {
                io::write_text(&FileAccess::Unrestricted, &dir.join(path), &text)?;
            }
            Ok(())
        })
    }

    /// The most memory this process has held since [`forget_peak`], in megabytes (Linux; elsewhere 0).
    pub fn peak_mb() -> f64 {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"));
        line.and_then(|l| l.trim().trim_end_matches(" kB").parse::<f64>().ok()).map_or(0.0, |kb| kb / 1024.0)
    }

    /// Count the peak from now on.
    pub fn forget_peak() {
        let _ = std::fs::write("/proc/self/clear_refs", "5");
    }

    /// A note of about `lines` lines (`Huge.md`), its file.
    pub fn huge_note_file(lines: usize) -> Result<PathBuf, CmdError> {
        let dir = fixture(&format!("note-{lines}"), |dir| {
            io::write_text(&FileAccess::Unrestricted, &dir.join("Huge.md"), &super::huge_note(lines, 1000, 2))
                .map(|_| ())
        })?;
        Ok(dir.join("Huge.md"))
    }

    /// A vault holding one canvas of `cards` cards and half as many arrows (`Board.canvas`),
    /// its folder.
    pub fn canvas_vault(cards: usize) -> Result<PathBuf, CmdError> {
        fixture(&format!("canvas-{cards}"), |dir| {
            io::write_text(&FileAccess::Unrestricted, &dir.join("Board.canvas"), &super::canvas(cards, cards / 2, 3))
                .map(|_| ())
        })
    }

    /// Timings of one operation, in milliseconds.
    #[derive(Debug, Default)]
    pub struct Samples(Vec<f64>);

    impl Samples {
        /// No measure yet.
        pub fn new() -> Samples {
            Samples::default()
        }

        /// Run `f` once and keep its time.
        pub fn time<T>(&mut self, f: impl FnOnce() -> T) -> T {
            let started = std::time::Instant::now();
            let out = f();
            self.0.push(started.elapsed().as_secs_f64() * 1000.0);
            out
        }

        /// The time in the middle, which one slow run doesn't move.
        pub fn median(&self) -> f64 {
            let mut v = self.0.clone();
            v.sort_by(f64::total_cmp);
            v.get(v.len() / 2).copied().unwrap_or(0.0)
        }

        /// The worst.
        pub fn max(&self) -> f64 {
            self.0.iter().copied().fold(0.0, f64::max)
        }

        /// Print the `BENCH` line; returns the median.
        pub fn report(&self, name: &str, budget_ms: f64) -> f64 {
            let median = self.median();
            println!("BENCH {name} {median:.3} {:.3} {budget_ms} {}", self.max(), self.0.len());
            median
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic_and_parses() {
        assert_eq!(vault(30, 40, 5, 7), vault(30, 40, 5, 7));
        let notes = vault(30, 40, 5, 7);
        assert_eq!(notes.len(), 30);
        for (path, text) in &notes {
            assert!(path.ends_with(".md"));
            assert!(text.lines().count() >= 40, "{path}: {} lines", text.lines().count());
            assert!(pyrite_model::VaultPath::new(path).is_ok(), "{path}");
        }
        let doc = pyrite_model::Document::from_text(&huge_note(2_000, 100, 1)).unwrap();
        assert!(doc.blocks.len() >= 2_000, "{} blocks", doc.blocks.len());
        let c = crate::canvas::Canvas::parse(&canvas(50, 40, 3)).unwrap();
        assert_eq!((c.nodes.len(), c.edges.len()), (50, 40));
    }
}
