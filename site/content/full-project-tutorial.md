+++
title = "Full Project Tutorial"
weight = 4
description = "Build pigworld, a small R package with a class written in Rust, from an empty directory to a passing R CMD check."
+++

This tutorial builds an R package from an empty directory. The package is called pigworld. It simulates pigs on an endless plane that walk, eat, compete for food, have piglets and die. The simulation is written in Rust, and R users get it as one class, `World`.

You will write one function, one class, one method that returns a data frame, and tests. The finished package is in the repository, in [`examples/pigworld/`](https://github.com/A2-ai/miniextendr/tree/main/examples/pigworld). The Rust code below is copied from there line for line.

## Before you start

You need what [Getting Started](/getting-started/) lists: Rust 1.88 or newer, R 4.4 or newer and devtools. You also need `autoconf`, which your system's package manager has, and `minirextendr`, the package that creates and builds miniextendr packages:

```r
# install.packages("pak")
pak::pak("A2-ai/miniextendr/minirextendr")
```

## Step 1: Create the package

Start R in the directory that should hold the package, and run:

```r
minirextendr::create_miniextendr_package("pigworld")
```

This creates an ordinary R package with a Rust crate in `src/rust/`. These are the files you will work with:

```text
pigworld/
├── DESCRIPTION
├── NAMESPACE
├── R/
│   └── pigworld-package.R
└── src/
    └── rust/
        ├── Cargo.toml        # the Rust dependencies
        └── lib.rs            # your Rust code
```

The other files are the build system. [Step 8](#step-8-know-the-files) says what they do.

Start R in the new `pigworld` directory for the remaining steps.

## Step 2: Write a function

`src/rust/lib.rs` comes with two example functions, `add()` and `hello()`. Replace both with this one:

<!-- from: src/rust/lib.rs -->
```rust
/// @title Distance between two points
/// @description The length of a straight line between two points on a plane.
/// @param x1,y1 Coordinates of the first point.
/// @param x2,y2 Coordinates of the second point.
/// @return The distance, a single number.
/// @examples
/// distance(0, 0, 3, 4)
#[miniextendr]
pub fn distance(x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    ((x1 - x2).powi(2) + (y1 - y2).powi(2)).sqrt()
}
```

The attribute `#[miniextendr]` exports the function to R. The comment above it becomes the help page. Its `@` tags are the ones you know from roxygen2. Build the package:

```r
minirextendr::miniextendr_build()
```

This one command compiles the Rust code, writes the R functions that call it, updates `NAMESPACE` and the help pages, and installs the package. The first build also compiles miniextendr itself and takes a few minutes. Then try the function:

```r
library(pigworld)
distance(0, 0, 3, 4)
#> [1] 5
```

The Rust types are the argument checks. An `f64` parameter takes one double and nothing else:

```r
distance("a", 0, 3, 4)
#> Error in distance("a", 0, 3, 4) : 'x1' must be double
```

## Step 3: Add Rust dependencies

The simulation uses four crates from [crates.io](https://crates.io): itertools for counting, rand and rand_distr for random numbers, and rayon to use all CPU cores. Add them to the `[dependencies]` table in `src/rust/Cargo.toml`, which then reads:

<!-- from: src/rust/Cargo.toml -->
```toml
[dependencies]
miniextendr-api = { git = "https://github.com/A2-ai/miniextendr" }
itertools = "0.14"
rand = "0.10"
rand_distr = "0.6"
rayon = "1.10"
```

## Step 4: Write a class

The class goes into a file of its own. Tell Rust about it with one line in `src/rust/lib.rs`, below the `use` line:

<!-- from: src/rust/lib.rs -->
```rust
mod world;
```

Now create `src/rust/world.rs`. The blocks in this step and the next one are the whole file, in order. It starts with a description and the names it uses from other crates and from `lib.rs`:

<!-- all of: src/rust/world.rs -->
```rust
//! The simulation. In every tick, the pigs
//!
//! 1. take a random step, which costs energy, and eat;
//! 2. lose energy to every other pig within the interaction radius;
//! 3. have a piglet if they are well fed;
//! 4. die if they are starved or too old.

use itertools::Itertools;
use miniextendr_api::{
    BuiltDataFrame, DataFrameError, DataFrameRow, ExternalPtr, IntoDataFrame, check_user_interrupt,
    miniextendr,
};
use rand::{SeedableRng, rngs::StdRng};
use rand_distr::{Distribution, StandardNormal};
use rayon::prelude::*;

use crate::distance;
```

Two structs hold the data. A `Pig` is one animal. `World` is the simulation: the pigs, the clock, the random number generator and the parameters.

<!-- all of: src/rust/world.rs -->
```rust
/// One pig, and one row of the data frame that `World$snapshot()` returns.
#[derive(DataFrameRow)]
struct Pig {
    id: usize,
    x: f64,
    y: f64,
    energy: f64,
    age: usize,
}
```

<!-- all of: src/rust/world.rs -->
```rust
/// The state and the parameters of one simulation.
#[derive(ExternalPtr)]
pub struct World {
    pigs: Vec<Pig>,
    next_id: usize,
    tick: usize,
    rng: StdRng,
    food_per_tick: f64,
    move_cost: f64,
    reproduction_threshold: f64,
    max_age: usize,
    interaction_radius: f64,
}

/// Draw from a normal distribution with mean 0.
fn gaussian(rng: &mut StdRng, sd: f64) -> f64 {
    let z: f64 = StandardNormal.sample(rng);
    sd * z
}
```

The two derives connect the structs to R:

- `ExternalPtr` lets R hold a `World`. R only gets a pointer. The struct stays in Rust and is freed when R no longer uses it.
- `DataFrameRow` turns a list of `Pig`s into a data frame with one column per field. [Step 5](#step-5-run-the-simulation) uses it.

The small function `gaussian()` has no `#[miniextendr]`, so it stays private to Rust.

The methods go into one `impl` block. The comment above it is the top of the help page. Every `pub fn` inside becomes a method of the R class, and `new()` becomes its constructor, `World$new()`.

<!-- all of: src/rust/world.rs -->
```rust
/// @title A world of pigs
/// @description
/// A `World` holds the pigs, the clock, the random number generator and the
/// parameters of one simulation. Create one with `World$new()`, move it
/// forward with `$step()` or `$run()`, and look at it with the other methods.
///
/// A world changes in place: after `b <- a`, both names stand for the same
/// pigs.
#[miniextendr]
impl World {
    /// Create a world. The pigs start around the origin with 50 energy each.
    ///
    /// @param n_initial Number of pigs at the start.
    /// @param food_per_tick Energy each pig gains per tick.
    /// @param move_cost Energy each pig spends per tick.
    /// @param reproduction_threshold A pig with more energy than this has a
    ///   piglet.
    /// @param max_age Age, in ticks, at which a pig dies.
    /// @param interaction_radius Pigs closer than this compete for food.
    /// @param seed Seed of the random number generator. The same seed gives the
    ///   same world.
    /// @return `World$new()`: a `World`.
    /// @examples
    /// world <- World$new(
    ///   n_initial = 50,
    ///   food_per_tick = 4,
    ///   move_cost = 1,
    ///   reproduction_threshold = 80,
    ///   max_age = 100,
    ///   interaction_radius = 2,
    ///   seed = 42
    /// )
    /// world$run(100)
    /// world$summary()
    /// head(world$snapshot())
    pub fn new(
        n_initial: usize,
        food_per_tick: f64,
        move_cost: f64,
        reproduction_threshold: f64,
        max_age: usize,
        interaction_radius: f64,
        seed: u64,
    ) -> Self {
        let mut rng = StdRng::seed_from_u64(seed);
        let pigs = (0..n_initial)
            .map(|id| Pig {
                id,
                x: gaussian(&mut rng, 5.0),
                y: gaussian(&mut rng, 5.0),
                energy: 50.0,
                age: 0,
            })
            .collect();
        World {
            pigs,
            next_id: n_initial,
            tick: 0,
            rng,
            food_per_tick,
            move_cost,
            reproduction_threshold,
            max_age,
            interaction_radius,
        }
    }
```

`usize` is Rust's type for counts. miniextendr accepts any whole number that is not negative for it, so `World$new(n_initial = 50, ...)` works, and `n_initial = -1` or `n_initial = 1.5` is an error before the function runs.

## Step 5: Run the simulation

`step()` advances the world by one tick, and `run()` calls it many times. Both take `&mut self`, because they change the world. A method that takes `&mut self` and returns nothing gives the object back to R, so calls can be chained: `world$run(10)$summary()`. With `#[miniextendr(invisible)]`, R doesn't print it.

<!-- all of: src/rust/world.rs -->
```rust
    /// Move the world forward by one tick.
    ///
    /// @return `$step()` and `$run()`: the world itself, invisibly.
    #[miniextendr(invisible)]
    pub fn step(&mut self) {
        self.tick += 1;

        // 1. Walk and eat.
        for pig in &mut self.pigs {
            pig.x += gaussian(&mut self.rng, 1.0);
            pig.y += gaussian(&mut self.rng, 1.0);
            pig.energy += self.food_per_tick - self.move_cost;
            pig.age += 1;
        }

        // 2. Compete. Every pig looks at every other pig, so rayon spreads the
        // work over the CPU cores. The closure only touches Rust data: R's own
        // functions may be called from R's main thread alone.
        let lost: Vec<f64> = self
            .pigs
            .par_iter()
            .map(|pig| {
                let competitors = self.pigs.iter().filter(|other| {
                    other.id != pig.id
                        && distance(pig.x, pig.y, other.x, other.y) < self.interaction_radius
                });
                competitors.map(|_| 1.0).sum()
            })
            .collect();
        for (pig, lost) in self.pigs.iter_mut().zip(lost) {
            pig.energy -= lost;
        }

        // 3. Reproduce.
        let mut piglets = Vec::new();
        for pig in &mut self.pigs {
            if pig.energy > self.reproduction_threshold {
                piglets.push(Pig {
                    id: self.next_id,
                    x: pig.x + gaussian(&mut self.rng, 0.5),
                    y: pig.y + gaussian(&mut self.rng, 0.5),
                    energy: 0.3 * pig.energy,
                    age: 0,
                });
                pig.energy *= 0.5;
                self.next_id += 1;
            }
        }
        self.pigs.append(&mut piglets);

        // 4. Die.
        self.pigs
            .retain(|pig| pig.energy > 0.0 && pig.age < self.max_age);
    }

    /// Move the world forward by several ticks, in one call from R to Rust.
    ///
    /// @param steps Number of ticks.
    #[miniextendr(invisible)]
    pub fn run(&mut self, steps: usize) {
        for _ in 0..steps {
            check_user_interrupt(); // Lets the R user stop a long run.
            self.step();
        }
    }
```

`par_iter()` is all that rayon needs to run the loop on several threads. The threads read all pigs at once, so the loop only collects what each pig loses, and the pigs change afterwards. Code on these threads must not call R, and this loop has no reason to: it works on Rust data alone.

`check_user_interrupt()` in `run()` does call R, on R's own thread. It lets you stop a long run with Ctrl-C or Esc.

The next methods look at the world. They take `&self` and return ordinary Rust values, which miniextendr converts: a `usize` becomes an integer, a `Vec<f64>` a numeric vector.

<!-- all of: src/rust/world.rs -->
```rust
    /// The number of ticks so far.
    ///
    /// @return `$get_tick()` and `$population()`: an integer.
    pub fn get_tick(&self) -> usize {
        self.tick
    }

    /// The number of living pigs.
    pub fn population(&self) -> usize {
        self.pigs.len()
    }

    /// The x coordinates of the living pigs.
    ///
    /// @return `$x_positions()`, `$y_positions()`, `$energies()` and `$ages()`: a
    ///   numeric vector with one element per pig.
    pub fn x_positions(&self) -> Vec<f64> {
        self.pigs.iter().map(|pig| pig.x).collect()
    }

    /// The y coordinates of the living pigs.
    pub fn y_positions(&self) -> Vec<f64> {
        self.pigs.iter().map(|pig| pig.y).collect()
    }

    /// The energy of the living pigs.
    pub fn energies(&self) -> Vec<f64> {
        self.pigs.iter().map(|pig| pig.energy).collect()
    }

    /// The ages of the living pigs, in ticks.
    pub fn ages(&self) -> Vec<usize> {
        self.pigs.iter().map(|pig| pig.age).collect()
    }

    /// The number of living pigs per ten ticks of age.
    ///
    /// @return `$age_histogram()`: an integer vector with the pigs aged 0 to 9, 10
    ///   to 19 and so on, up to the oldest pig. It is empty when no pig is alive.
    pub fn age_histogram(&self) -> Vec<usize> {
        let counts = self.pigs.iter().counts_by(|pig| pig.age / 10);
        let bins = counts.keys().max().map_or(0, |oldest| oldest + 1);
        (0..bins)
            .map(|bin| counts.get(&bin).copied().unwrap_or(0))
            .collect()
    }
```

R users would rather have a data frame than four vectors. `Pig` derives `DataFrameRow`, so one call converts all pigs. If the conversion fails, the `Err` becomes an R error.

<!-- all of: src/rust/world.rs -->
```rust
    /// All living pigs as a data frame.
    ///
    /// @return `$snapshot()`: a data frame with one row per pig and the columns
    ///   `id`, `x`, `y`, `energy` and `age`. Later ticks don't change it.
    pub fn snapshot(&self) -> Result<BuiltDataFrame, DataFrameError> {
        self.pigs.as_slice().into_dataframe()
    }
```

The last method describes the world in one line. Its closing brace is followed by the one that ends the `impl` block.

<!-- all of: src/rust/world.rs -->
```rust
    /// The tick, the number of pigs and their mean energy in one line of text.
    ///
    /// @return `$summary()`: a string.
    pub fn summary(&self) -> String {
        if self.pigs.is_empty() {
            return format!("Tick {}: 0 pigs", self.tick);
        }
        let energy: f64 = self.pigs.iter().map(|pig| pig.energy).sum();
        let mean = energy / self.pigs.len() as f64;
        format!(
            "Tick {}: {} pigs, mean energy {mean:.1}",
            self.tick,
            self.pigs.len()
        )
    }
}
```

## Step 6: Use the class

Build again, and restart R to load the new version:

```r
minirextendr::miniextendr_build()
```

<!-- from: README.md -->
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

`?World` shows the help page made from the comments in `world.rs`.

A world changes in place, like an environment. `world$snapshot()` is a copy, so save one per tick to keep a history.

The build wrote three things that you never edit:

- `R/pigworld-wrappers.R` has the R functions and the class. Open it to see how R calls into Rust.
- `NAMESPACE` has the exports, one for the function and three for the class.
- `man/` has the help pages.

<!-- from: NAMESPACE -->
```r
S3method("$",World)
S3method("[[",World)
export(World)
export(distance)
useDynLib(pigworld, .registration = TRUE)
```

## Step 7: Test it

Tests are written in R, as for any package:

```r
usethis::use_testthat()
```

Put the tests of the class into `tests/testthat/test-world.R`. A small function creates the world, and each test changes only what it is about:

<!-- from: tests/testthat/test-world.R -->
```r
# The world of the README and the tutorial, with single parameters replaced.
new_world <- function(...) {
  arguments <- list(
    n_initial = 50,
    food_per_tick = 4,
    move_cost = 1,
    reproduction_threshold = 80,
    max_age = 100,
    interaction_radius = 2,
    seed = 42
  )
  do.call(World$new, utils::modifyList(arguments, list(...)))
}
```

This test checks the conversion to a data frame against the other methods:

<!-- from: tests/testthat/test-world.R -->
```r
test_that("snapshot() has one row per pig", {
  world <- new_world()$run(20)
  pigs <- world$snapshot()

  expect_s3_class(pigs, "data.frame", exact = TRUE)
  expect_identical(
    vapply(pigs, typeof, ""),
    c(id = "integer", x = "double", y = "double", energy = "double", age = "integer")
  )
  expect_identical(nrow(pigs), world$population())
  expect_identical(pigs$x, world$x_positions())
  expect_identical(pigs$y, world$y_positions())
  expect_identical(pigs$energy, world$energies())
  expect_identical(pigs$age, world$ages())
  expect_identical(anyDuplicated(pigs$id), 0L)

  # A copy: the next tick leaves it alone.
  before <- pigs$x + 0
  world$step()
  expect_identical(pigs$x, before)
})
```

Run them:

```r
devtools::test()
```

The finished package has [a test for every method](https://github.com/A2-ai/miniextendr/tree/main/examples/pigworld/tests/testthat).

## Step 8: Know the files

`create_miniextendr_package()` wrote the build system. You rarely edit these files, but it helps to know what they are for:

| File | What it does |
|------|--------------|
| `configure.ac` | Finds R and Rust and chooses how Cargo gets the dependencies. `autoconf` makes the `configure` script from it. |
| `src/Makevars.in` | Runs `cargo build`, links the result into the package's shared library and writes the R wrappers. `configure` makes `src/Makevars` from it. |
| `src/stub.c` | The one C file. R needs it to link the library. |
| `src/rust/build.rs` | Checks the use of `#[miniextendr]` during compilation. |
| `bootstrap.R` | Copies Rust crates that live outside the package into it before a build. pigworld has none. |
| `tools/` | R scripts that `configure` and `Makevars` call. |

When a new version of miniextendr changes the build system, `minirextendr::upgrade_miniextendr_package(configure_ac = TRUE)` updates all of them.

`DESCRIPTION` has a few lines for the build too, such as `Config/build/bootstrap: TRUE`. [DESCRIPTION Fields for miniextendr Packages](/manual/description-fields/) explains them. The title, the description and the author are still placeholders. Fill them in before you share the package.

## Step 9: Check it

CRAN builds packages without internet access, so a release has to bring its Rust dependencies along. `cargo-revendor` collects them. Install it once, in a terminal:

```sh
cargo install --git https://github.com/A2-ai/miniextendr cargo-revendor
```

`R CMD check` also runs `autoreconf` on `configure.ac`, which needs `automake` next to `autoconf`. Without it, the check ends with a warning about `aclocal`.

Then build the release tarball and check it:

```r
minirextendr::miniextendr_check()
```

The check should end with no errors and no warnings. It reports one note, because the package is new to CRAN and its `DESCRIPTION` still has placeholders.

To get only the tarball, call `minirextendr::miniextendr_build_tarball()`.

## Compare with the finished package

Your package and `examples/pigworld/` differ in a few places:

- The finished package has more tests, a README and a filled-in `DESCRIPTION`.
- It tracks `R/pigworld-wrappers.R` in git, so you can read it on GitHub. Your `.gitignore` leaves the file out, because every build writes it.
- Inside the repository, `configure` finds the miniextendr sources next to the package and builds against them. Your package gets miniextendr from GitHub.

## Where to go next

- [Class Systems](/class-systems/) shows the same kind of `impl` block as an R6, S3, S4, S7 or vctrs class.
- [Type Conversions](/type-conversions/) lists what R values become in Rust and back.
- [Data Frame Conversion](/manual/dataframe/) covers missing values, factors and reading data frames.
- [Error Handling](/error-handling/) covers `Result`, panics and condition classes.
- [CRAN Compatibility](/manual/cran-compatibility/) covers releases.
- [Packages](/packages/) maps the crates and packages of the repository.
