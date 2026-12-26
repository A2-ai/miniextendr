+++
title = "miniextendr"
sort_by = "weight"
description = "Ship R packages with Rust backends using generated wrappers, ALTREP support, and CRAN-minded packaging."
+++

## Why teams pick miniextendr

miniextendr is a Rust-R interoperability framework built for packages that need to survive real tooling, real release processes, and real data sizes.

- **Macro-first exports**: mark functions and impl blocks with `#[miniextendr]` and keep R wrappers generated from Rust docs.
- **Runtime built for R's constraints**: unwind protection, GC-aware pointer types, and checked main-thread FFI.
- **Packaging that respects CRAN**: [vendoring](/vendor/), configure-based builds, and template-driven scaffolding via `minirextendr`. The [`justfile`](https://github.com/A2-ai/miniextendr/blob/main/justfile) provides all monorepo build recipes.

## What a finished package looks like

[pigworld](https://github.com/A2-ai/miniextendr/tree/main/examples/pigworld) is a small R package whose one class is a Rust struct. The [Full Project Tutorial](/full-project-tutorial/) builds it from an empty directory.

```r
library(pigworld)

world <- World$new(
  n_initial = 50,
  food_per_tick = 4,
  move_cost = 1,
  reproduction_threshold = 80,
  max_age = 100,
  interaction_radius = 2,
  seed = 42
)
world$run(100)
world$summary()
#> [1] "Tick 100: 346 pigs, mean energy 48.4"
head(world$snapshot(), 3)
#>   id          x         y   energy age
#> 1 50 -24.981152 -27.40233 65.15313  89
#> 2 51   2.943566 -29.12798 68.80625  89
#> 3 52   3.702316  15.24499 69.66250  89
```

## What the documentation covers

The guide pages below start broad and then narrow into specific subsystems. Use the manual when you want exhaustive behavior, feature switches, packaging details, or edge-case references. Curated entry pages link to the [user manual](/manual/) for full reference.
