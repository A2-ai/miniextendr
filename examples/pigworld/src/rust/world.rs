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

/// One pig, and one row of the data frame that `World$snapshot()` returns.
#[derive(DataFrameRow)]
struct Pig {
    id: usize,
    x: f64,
    y: f64,
    energy: f64,
    age: usize,
}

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

    /// All living pigs as a data frame.
    ///
    /// @return `$snapshot()`: a data frame with one row per pig and the columns
    ///   `id`, `x`, `y`, `energy` and `age`. Later ticks don't change it.
    pub fn snapshot(&self) -> Result<BuiltDataFrame, DataFrameError> {
        self.pigs.as_slice().into_dataframe()
    }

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
