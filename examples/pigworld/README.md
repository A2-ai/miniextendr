# pigworld

pigworld simulates pigs on an endless plane. The pigs take random steps, eat,
compete with their neighbors for food, have piglets and die. The simulation is
written in Rust, and R gets it as one class, `World`.

It is a small, finished example of an R package built with
[miniextendr](https://a2-ai.github.io/miniextendr/). The
[Full Project Tutorial](https://a2-ai.github.io/miniextendr/full-project-tutorial/)
builds it step by step, starting from an empty directory.

## Install it

You need R 4.4 or newer, [Rust](https://rustup.rs) 1.88 or newer and an internet
connection. The first build compiles the Rust dependencies and takes a few
minutes.

```r
# install.packages("pak")
pak::pak("A2-ai/miniextendr/examples/pigworld")
```

## Use it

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
head(world$snapshot())
#>   id          x          y   energy age
#> 1 50 -24.981152 -27.402328 65.15313  89
#> 2 51   2.943566 -29.127976 68.80625  89
#> 3 52   3.702316  15.244991 69.66250  89
#> 4 53  10.643465  15.634419 57.89375  89
#> 5 54  -5.412662  -2.903346 67.30000  88
#> 6 55  11.930982  -7.557765 54.15000  88
```

`?World` describes the parameters and all methods.

## Where things are

| File | What it is | Written by |
|------|------------|------------|
| `src/rust/lib.rs` | The package's entry point and the function `distance()` | you |
| `src/rust/world.rs` | The class `World` | you |
| `src/rust/Cargo.toml` | The Rust dependencies | you |
| `tests/testthat/` | The tests | you |
| `DESCRIPTION`, `LICENSE` | The package metadata | you |
| `R/pigworld-wrappers.R` | The R functions that call the Rust code | miniextendr, at every build |
| `NAMESPACE`, `man/` | The exports and help pages, from the Rust doc comments | roxygen2 |
| everything else | The build system | `minirextendr::create_miniextendr_package()` |

## Change it

Clone the [miniextendr repository](https://github.com/A2-ai/miniextendr), edit
`examples/pigworld/src/rust/world.rs`, then build and test the package from the
top directory of the repository. The build also needs `autoconf`.

```r
# install.packages("devtools")
devtools::install("minirextendr")
minirextendr::miniextendr_build("examples/pigworld")
devtools::test("examples/pigworld")
```

`miniextendr_build()` compiles the Rust code, writes the R functions and help
pages again and installs the package. Inside the repository it uses the
repository's own copy of miniextendr.

The R functions in `R/pigworld-wrappers.R` are tracked in git here, so that you
can read them on GitHub. A package made by minirextendr leaves that file out of
git, because every build writes it.
