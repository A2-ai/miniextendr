---
name: miniextendr-parallel
description: Use when writing multi-threaded Rust inside a miniextendr package — rayon parallel iterators feeding R vectors, which R handles can cross threads, "cannot be sent between threads safely" compile errors, panics from R API calls off the main thread, or R stack-limit errors from spawned threads.
---

# Parallel Rust in an R package

The one rule everything follows from: **R's C API is single-threaded.** Every
R allocation, every read/write of R memory, and R's garbage collector must
happen on the thread R owns. Rust threads may do arbitrary computation — they
just cannot touch R.

miniextendr enforces this in two places. Every R API call checks the thread
and panics off R's main thread. And the handles that own R state
(`ExternalPtr<T>`, `RArray` / `RMatrix`, `RRng`, `Preserved`) are `!Send`, so a
closure that captures one won't compile for another thread. A bare `SEXP` is
only a pointer and does compile there, but an R call through it panics. Either
way, the fix is to convert to plain Rust data *first*, then parallelize.

## The standard pattern

```
R input → Rust-owned data (Vec, slices)   [main thread]
        → parallel compute (rayon/threads) [any threads]
        → single R output conversion       [main thread]
```

`#[miniextendr]` functions already run their argument conversions on the main
thread, so inside the function body you hold plain Rust types and can fan out
freely.

## Rayon (enable the `rayon` pass-through feature)

Run `minirextendr::use_rayon()` at the package root. It adds
`rayon = ["miniextendr-api/rayon"]` to `[features]` and a feature-gated
`thread_control.rs` module. Run it again on older scaffolds to pick up the
controls. It leaves existing modules and hand-written controls in place.
Build with `rayon` in the default features or `CARGO_FEATURES` and run
`minirextendr::miniextendr_build()` to export the wrappers.

**Best default — `.collect_r()`**: parallel iterator writes directly into a
freshly allocated R vector, zero intermediate copy:

```rust
use miniextendr_api::rayon_bridge::{rayon::prelude::*, ParCollectR};
use miniextendr_api::{miniextendr, SEXP};

#[miniextendr]
pub fn parallel_sqrt(x: &[f64]) -> SEXP {
    x.par_iter().map(|&v| v.sqrt()).collect_r()
}
```

**Closure style** — `par_map` for element-wise, `with_r_vec` when you need
per-chunk state (RNG seeds, scratch buffers):

```rust
use miniextendr_api::rayon_bridge::{par_map, with_r_vec};

#[miniextendr]
pub fn scaled(x: &[f64], k: f64) -> SEXP {
    par_map(x, move |&v| v * k)
}

#[miniextendr]
pub fn noise(n: i32, seed: i64) -> SEXP {
    with_r_vec(n as usize, move |chunk: &mut [f64], offset| {
        let mut rng = make_rng(seed as u64 + offset as u64); // Rust RNG, per chunk
        for slot in chunk.iter_mut() { *slot = rng.random(); }
    })
}
```

**Variable-length output** (filtering, flat-mapping): collect to `Vec<T>` and
return it — the framework converts on the way out:

```rust
#[miniextendr]
pub fn positives(x: &[f64]) -> Vec<f64> {
    miniextendr_api::optionals::parallel::ensure_pool();
    x.par_iter().copied().filter(|&v| v > 0.0).collect()
}
```

**DataFrames**: extract rows first (rows are plain Rust data), then rayon is
unrestricted — and the conversions themselves have parallel variants
(`into_dataframe_par`, `from_dataframe_par`; see `miniextendr-dataframe`).

### Rayon rules

- **Never call R from a rayon closure.** No R API, no R's RNG — the R API
  panics on non-main threads, and `RngGuard` / `RRng` are `!Send`, so a
  closure that draws from them does not compile. Use a Rust RNG crate (`rand`,
  `rand_chacha`), seeded per chunk via the `offset` argument for
  reproducibility.
- **Respect user and CRAN thread limits.** Call
  `miniextendr_api::optionals::parallel::ensure_pool()` before raw Rayon
  operations. The bridge helpers do this for you. See "Controlling Parallelism
  from R" in the Rayon manual for thread-count precedence.
- **Chunk boundaries depend on thread count.** For reproducible chunk-seeded
  results, R callers can use your package's `miniextendr_set_threads(2L)` in a
  fresh session before any parallel work. Query the count with
  `miniextendr_num_threads()` afterwards. A query also creates the pool if
  needed, and the setter errors once the pool exists.

## Long-lived / hand-rolled threads

`std::thread::spawn` from package code works for pure Rust, with one R-side
rule: the spawned closure must not touch R. Use the standard library directly;
set a larger stack with `std::thread::Builder` if the Rust workload needs it:

```rust
let handle = std::thread::Builder::new()
    .stack_size(8 * 1024 * 1024)
    .spawn(heavy_pure_rust)?;
```

Join the thread and convert its Rust result on R's main thread.

## Debugging

- **"`… cannot be sent between threads safely`"** naming an R handle
  (`ExternalPtr`, `RArray`, `RRng`, `Preserved`) — you captured R data in a
  parallel closure. Convert to `Vec`/slice before the parallel region.
- **Panic: "R's C API was called from a thread other than R's main thread"** —
  some code path called the R API off-thread; find the R call inside your
  closure and hoist it out, before or after the parallel region.
- **Crash only under parallel load** — if any `unsafe` R access exists in the
  parallel region, that's the suspect. Also run the GC-torture recipe from
  `miniextendr-debugging`.
- **R CMD check hangs on Windows** — a dependency's multi-threaded Tokio
  runtime keeps stdout open; use a `current_thread` runtime (recipe in
  `miniextendr-debugging`).

Full manual (Rayon and threads chapters): https://a2-ai.github.io/miniextendr
