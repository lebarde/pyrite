//! The memory a model leaves, given back to the system.
//!
//! A model is made of many blocks, and so are its sums. Freed, most of them stay with the C library, which keeps them
//! for the program's next needs: on Linux with glibc, hundreds of megabytes stay counted as Pyrite's until it closes.
//! (Fewer pools for the whole program, which glibc can be told, would do too, and was tried: with 4, a search of 20,000
//! notes took eight times as long, its threads waiting for one another.)
//!
//! glibc gives them back when asked by `malloc_trim`, a function of C: calling it is `unsafe` to Rust, one of the few
//! the owner allowed (2026-12-26, `UNSAFE_ALLOWED` in `cargo xtask layers`).

/// Give the memory that is free back to the system. It takes some 5 to 15 ms, during which the other threads may wait for
/// memory: called when a batch of notes was read or a model dropped, beside the window. Nothing where the C library
/// isn't glibc.
#[cfg_attr(all(target_os = "linux", target_env = "gnu"), allow(unsafe_code))]
pub fn give_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: it takes a number, any will do, and no pointer; it may be called from any thread at any time, and leaves
    // every block in use where it is. It says whether something was given back, which changes nothing here.
    unsafe {
        libc::malloc_trim(0);
    }
}

/// How long each block of [`last_of_pool`] is. glibc takes one of 128 KB or more from the system apart from the
/// others, and frees one of 64 KB or more at once.
const BLOCK: usize = 96 * 1024;
/// How much they are together: the most that the free end of a thread's pool can be, in glibc.
const POOL: usize = 64 * 1024 * 1024;

/// What a thread that did big sums and is about to end leaves, to be kept until [`give_back`] was called.
///
/// glibc has each thread take its memory from a pool, and keeps the pool when the thread ends. `malloc_trim` gives back
/// what is free between two blocks of a pool, but not its end, after the last one: here, all of it, 50 MB for
/// each thread, and more threads at each batch of notes (measured: 1,100 MB left of 1,500, where 1 was in use). So
/// blocks are taken until the pool is full, holes first, and all are freed but the last, which is then at its very end:
/// the pool is free between two blocks. Nothing is written in them, so the system never has to find memory for them.
/// (A smaller one asked for after them went into any hole that a pool that served before had, and left its end whole.)
#[must_use]
pub(crate) fn last_of_pool() -> Vec<u8> {
    if !cfg!(all(target_os = "linux", target_env = "gnu")) {
        return Vec::new();
    }
    let blocks: Vec<Vec<u8>> = (0..POOL / BLOCK).map(|_| Vec::with_capacity(BLOCK)).collect();
    // (`black_box`: used by nobody, they would be left out.)
    std::hint::black_box(blocks).pop().unwrap_or_default()
}
