//! A `&RngGuard` parameter turns `rng` on, so `rng = false` contradicts it.
use miniextendr_api::miniextendr;

#[miniextendr(rng = false)]
pub fn draw(n: i32, rng: &miniextendr_api::RngGuard) -> Vec<f64> {
    (0..n).map(|_| rng.unif_rand()).collect()
}

fn main() {}
