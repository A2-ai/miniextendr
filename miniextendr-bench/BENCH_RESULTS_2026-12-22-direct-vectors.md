# Direct native vector generation and first R read

Revision `9f066c60b`, macOS arm64, Rust 1.100.0, R 4.6.1. Divan, optimized
build, one iteration per sample. Each case generates the same `i32` values
from `0..n`, returns the vector as a SEXP, protects it, and reads slot zero
through R. The two `Vec` cases include creating the Rust allocation, not just
converting a pre-existing input. The ALTREP read does not request a pointer.

```sh
just bench --bench into_r -- generate_i32 --sample-count 21 --sample-size 1
```

Median elapsed time (µs) in an uninstrumented run:

| Values | `RVector::from_fn` | Eager `Vec` | `Altrep(Vec)` |
| ---: | ---: | ---: | ---: |
| 1,000 | 10.54 | 0.917 | 1.041 |
| 10,000 | 17.83 | 8.791 | 5.416 |
| 100,000 | 84.7 | 102.7 | 82.58 |
| 1,000,000 | 765.5 | 819.1 | 487.8 |

This is embedded R, not a package `.Call`: the direct constructor pays for
an R error boundary outside a wrapper. A package build was running during
the experiment. The numbers illustrate tradeoffs, not a crossover rule.

For a separate allocation run, insert the following above `fn main` in
`benches/into_r.rs` and repeat the command:

```rust
#[global_allocator]
static ALLOC: divan::AllocProfiler = divan::AllocProfiler::system();
```

The median direct call allocated **32 Rust bytes** at each of the four
lengths. The eager case allocated `4 * n` Rust bytes, or 4 MB at a million
values, then copied the contents into R. The transfer case also allocated
about 4 MB at that size, but the `Vec` itself becomes the backing storage.
Divan counts Rust allocations only. Both ordinary-vector cases need the final
R integer buffer, and none of these figures measure total resident memory.
