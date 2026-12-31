# Summing selected values in a lazy column

Runtime revision `836244abb`, macOS arm64, Rust 1.101.0, R 4.6.1. The
benchmark in `benches/rarray.rs` compares two ways to compute a single
positive subtotal. It does not measure reuse of a filtered vector.

```sh
just bench --bench rarray -- positive_sum --sample-count 51
```

Both layouts contain the same 131,072 doubles: `1` through `65536` and
their negatives. `false` puts the positives first; `true` alternates signs.
Both visit the positives in ascending order. Four lazy maps add one,
double, halve and subtract one. Constructing the input and the map chain
is outside the timer. The filtered case builds the selection inside it.

Median elapsed milliseconds for two runs of 51 samples each, one operation
per sample. Other builds were running on the host. Compare within each run,
not across runs or machines.

| Positive values | Conditional `try_fold`, runs 1 / 2 | `filter` then `try_fold`, runs 1 / 2 |
| --- | ---: | ---: |
| Contiguous | 0.503 / 0.697 | 0.795 / 1.090 |
| Alternating | 0.503 / 0.692 | 19.09 / 24.89 |

`filter` scans the source to find positions. Folding the view reads the
selected values again. A continuous run can be read in blocks. Alternating
positions require isolated reads through all four maps because fetching
skipped positions could invoke callbacks or raise errors. The conditional
fold scans once and computes the subtotal as it goes. It does not produce
a vector or preserve positions for use after an edit.

## Block-size experiment

A separate local probe varied only `rvector::BLOCK` in optimized builds.
For each size it summed 131,072 values `0..131072` using `try_fold` with
an `i64` accumulator for integers and `f64` for doubles. Indexed inputs
returned the index; mapped inputs applied the four operations above to
ordinary vectors. Each result was checked against the arithmetic sum.
Times are microseconds, median of 12 process medians, with one warm-up
and seven measurements per process. Size order rotated and reversed.

| Slots | Ordinary i32 | Ordinary f64 | Indexed i32 | Indexed f64 | Mapped i32 | Mapped f64 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 64 | 63.2 | 114.8 | 341.0 | 401.5 | 1055.9 | 1028.2 |
| 128 | 36.8 | 121.5 | 178.0 | 265.2 | 470.9 | 586.7 |
| 256 | 23.3 | 126.6 | 93.7 | 201.9 | 264.4 | 419.8 |
| 512 | 18.2 | 136.8 | 54.1 | 174.3 | 159.6 | 314.9 |
| 1024 | 16.9 | 135.2 | 32.7 | 159.3 | 107.5 | 261.2 |
| 4096 | 16.3 | 139.0 | 17.9 | 140.1 | 65.0 | 239.6 |

Larger blocks reduce the number of provider calls, but not every workload
benefited. An indexed source supplied a full block before a reducer that
failed on the first value, at **every** tested size. Sizes above 256 would
break the documented read-ahead limit. At 4096 slots one `f64` buffer alone
needs 32 KiB instead of 2 KiB. Keep 256 as the default.
