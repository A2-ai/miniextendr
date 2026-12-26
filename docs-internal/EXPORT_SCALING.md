# Measuring rebuilds of scaffolded packages
<!-- maintainer-only -->

Use `just bench-exports` to measure a warm-dependency **rebuild**, including LLVM,
archive creation, the R link and wrapper generation. This does not measure a cold
install, roxygen, or the time to run the R checks. The existing `bench-compile`
recipe measures something different: `cargo check` omits LLVM code generation.

```sh
just bench-exports --sizes 10 --rounds 1   # smoke test
just bench-exports --runtime ../control --runtime . --rounds 2 > releases.tsv
just bench-exports --core --profile dev --rounds 2 > core-dev.tsv
just bench-exports --core --profile release --rounds 2 > core-release.tsv
```

Run from the checkout whose **templates** you want to test. Each `--runtime`
selects a local checkout for the API and lint dependencies. The default is this
checkout. Use a Unix host with Python 3, R, Autoconf, make and Rust. The recipe
prints the scratch directory to stderr (under `CARGO_TARGET_DIR`, default
`~/.cargo-target`). It retains each rendered package, its log, and its own
`rust-target` for inspection. Check for active builds and trash that scratch
directory when done. Do not share a Cargo target between the cases: Cargo can
reuse another checkout's API when the crate name and version are identical.

The fixture renders the relevant `minirextendr` templates directly. On hosts
where `R CMD SHLIB` sets `R_DEFAULT_PACKAGES=NULL`, use templates containing
the [base R wrapper fix](https://github.com/A2-ai/miniextendr/pull/3060). The loop warms
each case with one export, then generates 10, 100, 1,000 and 5,000 Rust functions
by default. Each sums squared distances from a constant over a borrowed `&[f64]`.
The first constant changes on every edit. A fresh R process checks the set of
wrapper names, calls **each** wrapper and checks the value. The recipe only emits
a row after this succeeds. Repeat a size (`--sizes 100 100`) to measure an edit
without changing the number of exports. The case order reverses each round.

`core_s` and `bridge_s` time the corresponding rustc invocations, not Cargo.
`build_s` times `R CMD SHLIB` through the scaffold Makevars and includes both
crates. Rust compiler caches are bypassed. `dll_bytes` is the linked file size.
In `--core` mode the functions live in up to 32 modules in a separate pure Rust
library. The `one` case sets `codegen-units = 1` for the core in both profiles;
the `default` case leaves it to Cargo. The bridge and API retain one unit for
registration in both cases, regardless of the template’s core setting.

## Linux experiment

Linux x86_64, Threadripper PRO 3955WX (16 cores, 32 threads), rustc 1.101.0,
R 4.6.1 and GCC 16.2.0. Two passes. Other builds ran on the host. Read these
as observations for this workload, not stable performance thresholds.

The original runtime was based on `1be7ec03d`. The intermediate version shared
only the raising guard’s error path. “Both” also shared the `R_UnwindProtect`
trampoline, as in [the runtime PR](https://github.com/A2-ai/miniextendr/pull/3058).

### Standalone release

`build_s` in seconds, first / second pass. All 24 timed samples used the same
templates and separate warm dependency builds. This initial run reversed order
between **sizes** rather than between rounds, so each size had the same order
on both passes. The recipe now reverses between rounds instead.

| Exports | Original | Shared errors | Both | Mean time saved vs original |
| ---: | ---: | ---: | ---: | ---: |
| 10 | 1.42 / 1.55 | 1.44 / 1.53 | 1.36 / 1.44 | 5.8% |
| 100 | 4.62 / 3.99 | 5.46 / 4.08 | 3.61 / 3.47 | 17.8% |
| 1,000 | 32.42 / 28.55 | 28.87 / 28.09 | 21.71 / 21.73 | 28.7% |
| 5,000 | 146.21 / 145.82 | 168.25 / 168.29 | 110.51 / 135.94 | 15.6% |

Both changes together were faster than the original in every pair. Sharing
only the error branch did not consistently save time. At 1,000 exports the mean bridge
compile alone went from 29.44 to 20.70 s. At 5,000 exports the linked library
shrank from 38,620,720 to 36,332,560 bytes. Host load varied substantially during
the second pass, particularly at 5,000 exports.

### Monorepo core profiles

Both cases use both runtime changes. Means of two passes in opposite orders, in seconds.
Each cell shows **one codegen unit / Cargo default**, with only the pure Rust
core changed. The 10-export dev repeat follows a reduction from 5,000 exports,
so the absolute time includes incremental invalidation from the large build.

| Exports | Dev core | Dev build | Release core | Release build |
| ---: | ---: | ---: | ---: | ---: |
| 10 | 0.10 / 0.11 | 3.66 / 3.68 | 0.05 / 0.05 | 1.34 / 1.37 |
| 100 | 0.12 / 0.11 | 4.00 / 4.02 | 0.29 / 0.15 | 3.10 / 3.01 |
| 1,000 | 1.02 / 0.82 | 12.58 / 12.57 | 2.60 / 0.87 | 21.58 / 19.61 |
| 5,000 | 4.98 / 3.95 | 52.78 / 51.65 | 14.13 / 4.24 | 106.90 / 97.15 |

A separate test kept 5,000 exports and edited one line of one core function,
checking that the bridge source stayed byte-identical. Two further dev passes
in opposite order took 3.00 / 0.82 s in the core and 26.87 / 25.19 s overall
(6.3% saved). To try this from scratch, warm each case at the desired size,
then compare the subsequent rows:

```sh
just bench-exports --core --profile dev --sizes 5000 --rounds 3
```

With many small independent functions, using Cargo defaults for the pure Rust
core saved 9.1% of release rebuild time at 1,000 and 5,000
exports. The linked release DLL at 5,000 exports grew by 880 bytes. This does
not test whether splitting a computation-heavy core affects its run time or
inlining. Do not extrapolate to crates contributing registration-only sections.
The [core profile change](https://github.com/A2-ai/miniextendr/pull/3059) is separate.

### Guard runtime cost

Run `just bench --locked --bench c_side_attribution --no-run` in each checkout
with its own `CARGO_TARGET_DIR`. Check that the binaries are distinct. After the
builds finish, run each with `R_HOME` from `R RHOME` and the following arguments:

```sh
taskset -c 6 "$binary" --bench --color never --threads 1 \
    --sample-count 200 --sample-size 1024 'l[345]_unwind'
```

Medians of 12 rounds, cycling through all six orders twice, in ns. The final
column is the median of within-round differences, not the difference of medians.

| C-side operation | Original | Shared errors | Both | Both minus original, paired |
| --- | ---: | ---: | ---: | ---: |
| Raising guard | 39.27 | 39.68 | 45.98 | +7.40 |
| Tagged guard | 30.37 | 30.85 | 34.72 | +3.57 |
| Tagged integer round trip | 88.56 | 87.67 | 92.34 | +3.29 |

These isolate the guard, not a call from R. They measure the tradeoff of the
runtime changes, not a cost of changing core codegen units. Across the standalone,
monorepo and fixed-size rebuilds, 60 measured libraries passed 105,540 wrapper
calls, excluding warm-ups and smoke tests.
