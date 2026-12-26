//! What is freed goes back to the system: asked of the system itself, which counts it.
#![cfg(all(target_os = "linux", target_env = "gnu"))]

use crate::memory::{give_back, last_of_pool};

/// The memory the system counts as this program's, in MB.
fn held() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("VmRSS")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse::<usize>().unwrap() / 1000
}

/// Small blocks freed around a few that stay, as a model leaves them; then threads that end, as those that read the notes
/// do, whose pools `malloc_trim` alone leaves whole. (One test: two at once would count each other's.)
#[test]
fn the_memory_freed_goes_back_to_the_system() {
    let blocks: Vec<Vec<u8>> = (0..200_000).map(|i| vec![i as u8; 1000]).collect();
    let kept: Vec<Vec<u8>> = blocks.into_iter().enumerate().filter(|(i, _)| i % 100 == 0).map(|(_, b)| b).collect();
    let before = held();
    give_back();
    // (The other tests use some meanwhile.)
    let after = held();
    assert!(after + 100 < before, "{before} MB, then {after}");
    assert!(kept.iter().enumerate().all(|(i, b)| b.iter().all(|x| *x == (i * 100) as u8)), "what stays is untouched");

    // A big block freed, as a model's are, and glibc keeps the end of its pools from then on.
    drop(std::hint::black_box(vec![1u8; (32 << 20) - 100_000]));
    let before = held();
    let all_there = std::sync::Barrier::new(8);
    let sums = || {
        let used: Vec<Vec<u8>> = (0..600).map(|_| std::hint::black_box(vec![1; 50_000])).collect();
        // (Each has a pool of its own as long as they are there together: 30 MB.)
        all_there.wait();
        drop(used);
        last_of_pool()
    };
    let ended: Vec<Vec<u8>> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8).map(|_| scope.spawn(sums)).collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });
    give_back();
    let after = held();
    assert!(after < before + 60, "{before} MB, then {after}");
    drop(ended);
}
