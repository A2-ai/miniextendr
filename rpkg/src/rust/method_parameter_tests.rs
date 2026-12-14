//! Parameter options share their spelling with functions (#2130).

use miniextendr_api::prelude::*;

#[derive(Clone, Copy, MatchArg)]
pub enum InlineMode {
    Fast,
    Safe,
}

type Integers = [i32];

#[derive(ExternalPtr)]
pub struct InlineParams {
    base: i32,
}

#[miniextendr(r6, noexport)]
impl InlineParams {
    pub fn new(#[miniextendr(default = "3L")] base: i32) -> Self {
        Self { base }
    }

    pub fn mode(&self, #[miniextendr(match_arg)] mode: InlineMode) -> InlineMode {
        mode
    }

    pub fn modes(
        &self,
        #[miniextendr(match_arg, several_ok)] modes: Vec<InlineMode>,
    ) -> Vec<String> {
        modes
            .into_iter()
            .map(|m| m.to_choice().to_owned())
            .collect()
    }

    pub fn label(
        &self,
        #[miniextendr(choices("low", "high"), no_default)]
        #[miniextendr(formal = "label.value")]
        label: Missing<String>,
    ) -> String {
        label.unwrap_or_else(|| "absent".to_owned())
    }

    // Configure different parameters in the two locations.
    #[miniextendr(no_preconditions, coerce(step))]
    pub fn adjusted(
        &self,
        #[miniextendr(strict, preconditions, formal = "wide.value")] value: i64,
        step: i32,
    ) -> Strict<i64> {
        Strict(value + i64::from(self.base) + i64::from(step))
    }

    pub fn total(&self, #[miniextendr(convert)] values: &Integers) -> i32 {
        self.base + values.iter().sum::<i32>()
    }
}

#[miniextendr]
pub trait InlineOptions {
    fn choose(&self, levels: Vec<String>) -> Vec<String>;
    fn check(&self, data: Vec<i32>) -> i32;
    fn add(&self, count: i64, step: i32) -> String;
    fn sum(&self, #[miniextendr(convert)] values: &Integers) -> i32;
    fn first(&self, #[miniextendr(convert)] values: &Integers) -> i32 {
        values.first().copied().unwrap_or_default()
    }
}

#[miniextendr(r6, noexport)]
impl InlineOptions for InlineParams {
    fn choose(
        &self,
        #[miniextendr(choices("red", "blue"), several_ok)] colors: Vec<String>,
    ) -> Vec<String> {
        colors
    }

    fn check(
        &self,
        #[miniextendr(
            inherits = "marked",
            not_inherits = "stale",
            no_na(message = "missing values")
        )]
        values: Vec<i32>,
    ) -> i32 {
        values.iter().sum()
    }

    #[miniextendr(no_strict, no_coerce)]
    fn add(
        &self,
        #[miniextendr(strict)] n: i64,
        #[miniextendr(coerce, default = "1")] delta: i32,
    ) -> String {
        (n + i64::from(delta)).to_string()
    }

    fn sum(&self, #[miniextendr(convert)] numbers: &Integers) -> i32 {
        numbers.iter().sum()
    }
}
