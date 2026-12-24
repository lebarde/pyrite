//! Work shared out between the processor's cores, for the few jobs that are long because there
//! is much of the same thing to do (reading every note of a vault for a search).
//!
//! The result is in the order of the input whatever the number of threads, so a job gives the
//! same answer on one core and on sixteen. On wasm (no threads) and for small inputs, the work
//! runs on the calling thread. Here, at the bottom, because the engine and the crates under it
//! share their work the same way (the engine offers it again as `pyrite_engine::parallel`).

/// Inputs below this run on the calling thread: starting threads would cost more.
const MIN_PARALLEL: usize = 64;

/// The most threads a job starts.
const MAX_THREADS: usize = 16;

/// How many threads a job of `n` items gets (one below `min` items).
pub fn threads(n: usize, min: usize) -> usize {
    if cfg!(target_arch = "wasm32") || n < min {
        return 1;
    }
    std::thread::available_parallelism().map_or(1, |p| p.get().min(MAX_THREADS))
}

/// `f` applied to every item, the results in the items' order.
pub fn map<T: Sync, R: Send>(items: &[T], f: &(impl Fn(&T) -> R + Sync)) -> Vec<R> {
    map_from(items, MIN_PARALLEL, f)
}

/// [`map`] for few items each long (a vault's folders): in parallel from `min` items.
pub fn map_from<T: Sync, R: Send>(items: &[T], min: usize, f: &(impl Fn(&T) -> R + Sync)) -> Vec<R> {
    let threads = threads(items.len(), min);
    if threads <= 1 {
        return items.iter().map(f).collect();
    }
    let chunk = items.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let handles: Vec<_> =
            items.chunks(chunk).map(|part| scope.spawn(move || part.iter().map(f).collect::<Vec<R>>())).collect();
        // A thread that panicked loses its part: `Session::run` turns the panic of a command
        // into an error, so pass it on rather than answer with notes missing.
        let mut out = Vec::with_capacity(items.len());
        for h in handles {
            match h.join() {
                Ok(part) => out.extend(part),
                Err(payload) => std::panic::resume_unwind(payload),
            }
        }
        out
    })
}

/// Fill `out` in parts, one per thread: `fill(start, part)` writes `out[start..start +
/// part.len()]`. `min`: below this many items, one part on the calling thread.
pub fn fill<T: Send>(out: &mut [T], min: usize, fill: &(impl Fn(usize, &mut [T]) + Sync)) {
    let threads = threads(out.len(), min);
    if threads <= 1 {
        fill(0, out);
        return;
    }
    let chunk = out.len().div_ceil(threads);
    std::thread::scope(|scope| {
        for (c, part) in out.chunks_mut(chunk).enumerate() {
            scope.spawn(move || fill(c * chunk, part));
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn results_keep_the_order_of_the_items() {
        let items: Vec<u64> = (0..10_000).collect();
        let out = super::map(&items, &|x| x * 2);
        assert_eq!(out, items.iter().map(|x| x * 2).collect::<Vec<_>>());
        assert_eq!(super::map(&[] as &[u8], &|x| *x), Vec::<u8>::new());
        let mut out = vec![0usize; 5_000];
        super::fill(&mut out, 10, &|start, part: &mut [usize]| {
            for (j, x) in part.iter_mut().enumerate() {
                *x = start + j;
            }
        });
        assert!(out.iter().enumerate().all(|(i, x)| i == *x));
    }
}
