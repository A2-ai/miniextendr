//! Inline parameter attributes across signatures and trait metadata (#2130).
#![allow(dead_code)]
use miniextendr_api::prelude::*;
#[derive(Clone, Copy, MatchArg)]
pub enum Mode { Fast, Safe }
#[derive(ExternalPtr)]
pub struct Task;
#[miniextendr(env)]
impl Task {
    pub fn new() -> Self { Task }
    pub fn check(&self, #[miniextendr(match_arg)] mode: Mode) -> bool { matches!(mode,Mode::Fast) }
}

type Values = [i32];

#[miniextendr]
pub trait Read {
    fn read(&self, #[miniextendr(convert)] values: &Values) -> i32;
    fn first(&self, #[miniextendr(convert)] values: &Values) -> i32 {
        values.first().copied().unwrap_or_default()
    }
}

#[miniextendr(env)]
impl Read for Task {
    fn read(&self, #[miniextendr(no_na)] xs: &Values) -> i32 {
        xs.iter().sum()
    }
}

#[derive(ExternalPtr)]
pub struct Blanket;

#[miniextendr(env)]
impl Blanket {
    pub fn new() -> Self { Self }

    pub fn marked(
        &self,
        #[miniextendr(no_strict)] x: Lax<i32>,
        #[cfg_attr(all(), miniextendr(strict))] y: Checked<i64>,
        #[cfg(any())] #[miniextendr(unknown)] removed: Absent,
        #[allow(unused_variables)] #[miniextendr(convert)] view: Unchecked<&str>,
    ) -> Strict<i64> {
        Strict(i64::from(*x) + *y)
    }
}

impl Read for Blanket {
    fn read(&self, xs: &Values) -> i32 { xs.iter().sum() }
}

#[miniextendr(env)]
impl Read for Blanket {}

/// A marked element type, returned: the wrapper unwraps the elements first.
#[miniextendr]
pub fn strict_elements(x: Vec<Strict<i64>>) -> Vec<Strict<i64>> {
    x
}

#[miniextendr]
pub fn strict_optional_elements(x: Vec<Strict<Option<u64>>>) -> Vec<Strict<Option<u64>>> {
    x
}

fn main() {}
