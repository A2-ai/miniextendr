# Static typed-list specifications (#2332)

The baseline is `8310b49b7`. The updated implementation is the revision
adding this file. Both ran the same three-field workloads from
`benches/typed_list.rs` with a prebuilt named R list.

## Median time per validation

Times are in nanoseconds. Parentheses give the range of the six process
medians for each revision.

| Workload | Before | After | Time saved |
| --- | ---: | ---: | ---: |
| `typed_call` | 321.1 (319.5–327.6) | 235.0 (233.5–239.2) | 26.8% |
| `exact_typed_call` | 356.3 (352.5–363.9) | 337.5 (334.0–338.5) | 5.3% |

## Rust heap use per validation

| Workload | Allocations before | Allocations after | Requested bytes before | Requested bytes after |
| --- | ---: | ---: | ---: | ---: |
| `typed_call` | 7 | 4 | 510 | 146 |
| `exact_typed_call` | 7 | 5 | 510 | 222 |

Both paths now borrow a static spec. This removes the vector of entries
and its copy in the validated result. Only strict validation needs the set
of declared names. Both paths still index the names of the input list.

## Method

The host ran macOS arm64, rustc 1.100.0 and R 4.6.1. The two focused
native libraries used optimization level 3 and 24 codegen units. Each
included its revision’s runtime and proc macros plus the same
`typed_dots` and `exact_typed_dots` benchmark bodies. The focused run timed
a native loop called from R. It excluded the rest of the Divan suite.

Each of six pairs of fresh R processes ran both revisions, alternating
which ran first. Within each process the two modes ran in randomized
order. After one warm-up batch, each mode timed 11 batches of 100,000
calls with `std::time::Instant`. Each call validated two required numeric
scalars and a present optional numeric scalar. The input and result passed
through `std::hint::black_box`. R list construction and the R call boundary
were outside the measured loop.

Separate 100-call batches used a counting allocator around Rust’s
`System` allocator. The counter recorded successful workloads’ allocation
requests, including reallocations, and requested bytes. Counting was off
during timing. All batches produced the same per-call counts for their
respective mode and revision. These counts exclude R’s own allocations.

To exercise the checked-in cases with Divan, run
`just bench --bench typed_list -- typed_call` from the repository root.
