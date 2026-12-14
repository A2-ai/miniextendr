# DataFrameRow tag allocation (#2331)

The comparison uses `8310b49b7` as the baseline and the revision adding
this file for the new implementation. Struct tags now repeat one name at
column assembly. Enum companions keep the static variant names.

## Median time per 100,000 rows

Times are in milliseconds. Parentheses give the range of the five process
medians for each revision.

| Workload | Before | After | Time saved |
| --- | ---: | ---: | ---: |
| Rust event rows to companion | 3.322 (3.247–3.451) | 2.050 (1.992–2.134) | 38.3% |
| R return with alternating variants | 6.604 (6.526–6.691) | 5.399 (5.350–5.529) | 18.2% |
| R return with a constant struct tag | 1.967 (1.953–2.008) | 0.314 (0.311–0.372) | 84.1% |

## Method

The host ran macOS arm64, rustc 1.100.0 and R 4.6.1. Each revision ran
in five separate R processes in alternating pairs. Each process loaded
only its own focused native library, built at optimization level 2 with
24 codegen units. The small build let both libraries fit on the test host.

- The Rust workload uses `EventRow` and `make_events` from
  `benches/dataframe.rs`. It times the body of `event_enum`, including
  row creation, transposition and dropping the companion, with
  `std::time::Instant` and `std::hint::black_box`. It discards the first
  iteration and takes the median of the next 11. This focused run did
  not build the full Divan suite.
- The R workloads used the generated wrappers and
  `bench::mark(iterations = 11, check = FALSE, memory = FALSE, filter_gc = FALSE)`.
  One called `create_large_par_events(100000L)` from the package fixture,
  which uses the sequential `into_dataframe()` path. The other returned
  rows with this shape through the same conversion.

```rust
#[derive(DataFrameRow)]
#[dataframe(tag = "kind")]
pub struct Constant {
    id: i32,
}
```

Outside the timed loops, the checks compared the complete tag vectors at
0, 3 and 100,000 rows. They also compared owned and borrowed tag-only
structs. Separate tests exercised the Rayon fill. No timing here measures
parallel throughput.
