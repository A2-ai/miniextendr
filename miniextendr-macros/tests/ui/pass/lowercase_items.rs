//! #1677: an item of the module, such as `const e: f64`, does not replace a
//! binding of the generated wrappers. In a pattern (`Err(e)`, `let args`, a
//! function parameter) Rust reads the name of a constant, static or unit
//! struct in scope as that item, whatever the span's hygiene, so the wrappers
//! and shims name theirs `__mx_*`. The derives sit in a module of their own:
//! their generated trait impls still have plain parameter names, as does the
//! View's `from_sexp(sexp)` (#2986).
#![allow(dead_code, non_upper_case_globals)]
use miniextendr_api::dots::Dots;
use miniextendr_api::{Missing, miniextendr, typed_list};
use types::{Gauge, Scale};

mod types {
    #[derive(Copy, Clone, miniextendr_api::MatchArg)]
    pub enum Scale {
        Linear,
        Log,
    }

    #[derive(Clone, miniextendr_api::ExternalPtr)]
    pub struct Gauge {
        pub level: f64,
    }
}

#[derive(Copy, Clone)]
pub struct Taken;

macro_rules! taken {
    ($($name:ident)*) => { $(const $name: Taken = Taken;)* };
}
taken! {
    a b c d e f g h i j k l m n o p q r s t u v w x y z
    arg args argc argv borrow borrowed call cell choice class code cond data elt entry err error
    expected frame guard handle idx index init inner input item iter key len list map message meth
    method name names obj object out owner param params parts payload pos prefix present ptr raw
    reason receiver res result ret root roots row rows self_ptr self_ref self_sexp self_slot
    source state status tag target text this ty val value values var vec vtable wrapped
}

#[miniextendr]
pub fn fallible(first: i32, _second: Option<f64>, _third: &str) -> Result<i32, String> {
    Ok(first)
}

#[miniextendr(rng, check_interrupt)]
pub fn optional(_first: &[f64], _second: Vec<String>) -> Option<()> {
    Some(())
}

#[miniextendr]
pub fn described(first: i32) -> Result<(), std::fmt::Error> {
    let _ = first;
    Ok(())
}

#[miniextendr(dots = typed_list!(alpha => numeric()))]
pub fn typed_dots(_rest: &Dots) -> i32 {
    dots_typed.get("alpha").unwrap_or(0)
}

#[miniextendr(strict)]
pub fn choices(
    #[miniextendr(match_arg)] _scale: Scale,
    #[miniextendr(match_arg, several_ok)] _scales: Vec<Scale>,
    #[miniextendr(choices("low", "high"))] _side: &str,
    #[miniextendr(coerce)] _count: Vec<i32>,
    #[miniextendr(no_na)] _weights: Vec<f64>,
    _level: Missing<f64>,
    _rest: &Dots,
) -> i64 {
    0
}

#[miniextendr]
impl Gauge {
    pub fn new(level: f64) -> Self {
        Self { level }
    }
    pub fn read(&self, _other: &Gauge, _maybe: Option<&Gauge>, _all: Vec<&Gauge>) -> f64 {
        self.level
    }
    pub fn set(&mut self, level: f64) -> &mut Self {
        self.level = level;
        self
    }
    pub fn checked(&mut self, level: f64) -> Result<&mut Self, String> {
        self.level = level;
        Ok(self)
    }
    pub fn maybe(&mut self, _level: f64) -> Option<&mut Self> {
        None
    }
    pub fn step(self, _by: f64) -> Self {
        self
    }
    pub fn try_step(self, _by: f64) -> Result<Self, String> {
        Ok(self)
    }
    pub fn finish(self) -> f64 {
        self.level
    }
    pub fn copies(&self) -> Option<Self> {
        None
    }
    pub fn parse(_text: String) -> Result<Self, String> {
        Err(String::new())
    }
}

#[miniextendr]
pub trait Measure {
    fn measure(&self, first: f64, second: Option<i32>, third: &[f64]) -> f64;
    fn compare(&self, other: &Self) -> bool;
    fn reset(&mut self);
}

#[miniextendr]
impl Measure for Gauge {
    fn measure(&self, first: f64, _second: Option<i32>, _third: &[f64]) -> f64 {
        first + self.level
    }
    fn compare(&self, other: &Self) -> bool {
        self.level == other.level
    }
    fn reset(&mut self) {
        self.level = 0.0;
    }
}

#[miniextendr]
pub trait Convert<Out> {
    fn convert(&self, first: Out) -> Out;
}

#[miniextendr]
impl Convert<f64> for Gauge {
    fn convert(&self, first: f64) -> f64 {
        first
    }
}

fn main() {}
