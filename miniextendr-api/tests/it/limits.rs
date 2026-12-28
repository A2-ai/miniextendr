//! `range` and `finite` through the generated wrapper: the author's own
//! message, and limits that a pair of `Bound`s leaves out.

use crate::r_test_utils;

use std::ops::Bound::{self, Excluded, Included, Unbounded};

use miniextendr_api::condition::{ConditionKind, RCondition};
use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::gc_protect::OwnedProtect;
use miniextendr_api::{SEXP, miniextendr};

const PROBABILITY: (Bound<f64>, Bound<f64>) = (Excluded(0.0), Excluded(1.0));
const WORKERS: &str = "`workers` must be from 1 to 24";

#[miniextendr]
pub fn lim_range(
    #[miniextendr(range(1..=24, message = "`workers` must be from 1 to 24"))] workers: u32,
) -> f64 {
    f64::from(workers)
}

#[miniextendr]
pub fn lim_finite(#[miniextendr(finite(message = "no infinite {xs}"))] xs: Vec<f64>) -> f64 {
    xs.iter().sum()
}

#[miniextendr]
pub fn lim_both(
    #[miniextendr(
        range(message = "not negative", 0.0..),
        finite(message = "not infinite")
    )]
    x: f64,
) -> f64 {
    x
}

#[miniextendr]
pub fn lim_one_message(
    #[miniextendr(range = 0.0.., finite(message = "not infinite"))] x: f64,
) -> f64 {
    x
}

#[miniextendr]
pub fn lim_open(#[miniextendr(range = (Excluded(0.0), Excluded(1.0)))] level: f64) -> f64 {
    level
}

#[miniextendr]
pub fn lim_open_const(
    #[miniextendr(range(PROBABILITY, message = "a level is between 0 and 1"))] level: f64,
) -> f64 {
    level
}

#[miniextendr]
pub fn lim_positive(#[miniextendr(range = (Excluded(0.0), Unbounded))] sd: f64) -> f64 {
    sd
}

#[miniextendr]
pub fn lim_open_whole(#[miniextendr(range = (Excluded(0), Included(5)))] n: i32) -> i32 {
    n
}

#[derive(miniextendr_api::ExternalPtr)]
pub struct LimPool;

#[miniextendr(env)]
impl LimPool {
    #[miniextendr(range(workers(1..=24, message = "`workers` must be from 1 to 24")))]
    pub fn lim_method(workers: i32) -> i32 {
        workers
    }

    #[miniextendr(finite(scale(message = "not infinite")))]
    pub fn lim_method_finite(scale: f64) -> f64 {
        scale
    }
}

#[miniextendr]
pub trait LimResize {
    fn lim_resized(to: i32) -> i32;
}

#[miniextendr(env)]
impl LimResize for LimPool {
    #[miniextendr(range(to(1..=24, message = "`workers` must be from 1 to 24")))]
    fn lim_resized(to: i32) -> i32 {
        to
    }
}

/// The condition that the C wrapper ending with `suffix` returns for the R
/// value of `arg`, or `None` when it takes the argument.
fn refusal(suffix: &str, arg: &str) -> Option<RCondition> {
    let entry = miniextendr_api::registry::call_defs()
        .into_iter()
        .find(|entry| {
            // SAFETY: the collector omits the null sentinel. A frame routine
            // shares the suffix but takes a single environment, not values.
            let name = unsafe { std::ffi::CStr::from_ptr(entry.name) }
                .to_str()
                .unwrap();
            !name.contains("__mx_frame_") && name.ends_with(suffix)
        })
        .unwrap_or_else(|| panic!("`{suffix}` must be registered"));
    assert_eq!(entry.numArgs, 2);
    unsafe {
        let call = std::mem::transmute::<
            unsafe extern "C-unwind" fn() -> *mut core::ffi::c_void,
            unsafe extern "C-unwind" fn(SEXP, SEXP) -> SEXP,
        >(entry.fun.unwrap());
        let arg = OwnedProtect::new(r_eval_str_global(arg).unwrap());
        let value = OwnedProtect::new(call(SEXP::nil(), arg.get()));
        RCondition::from_tagged_sexp(value.get())
    }
}

#[test]
fn a_custom_message_replaces_the_sentence_and_keeps_the_fields() {
    r_test_utils::with_r_thread(|| {
        for (entry, input, message) in [
            ("_lim_range", "25", WORKERS),
            ("_lim_finite", "c(1, Inf, NA)", "no infinite {xs}"),
            ("_lim_both", "-1", "not negative"),
            ("_lim_both", "-Inf", "not negative"),
            ("_lim_both", "NaN", "not negative"),
            ("_lim_both", "Inf", "not infinite"),
            ("_lim_one_message", "Inf", "not infinite"),
            (
                "_lim_one_message",
                "-1",
                "'x' must be a single double, at least 0 and finite: got -1",
            ),
            ("_lim_open_const", "1", "a level is between 0 and 1"),
            ("__lim_method", "0L", WORKERS),
            ("__lim_method_finite", "Inf", "not infinite"),
            ("__lim_resized", "25L", WORKERS),
        ] {
            let error = refusal(entry, input).unwrap_or_else(|| panic!("{entry}({input})"));
            assert_eq!(error.message, message, "{entry}({input})");
            assert_eq!(error.kind, ConditionKind::Conversion);
            let fields = error.data.unwrap();
            for field in ["param", "rust_type"] {
                assert!(fields.iter().any(|(name, _)| name == field), "{fields:?}");
            }
            assert_eq!(
                fields.iter().any(|(name, _)| name == "index"),
                entry == "_lim_finite"
            );
        }
    });
}

#[test]
fn a_failed_conversion_keeps_its_own_message() {
    r_test_utils::with_r_thread(|| {
        let error = refusal("_lim_range", "'a'").unwrap();
        assert_ne!(error.message, WORKERS);
    });
}

#[test]
fn a_pair_of_bounds_leaves_out_its_limits() {
    r_test_utils::with_r_thread(|| {
        for (entry, input, expected) in [
            ("_lim_open", "0.95", None),
            (
                "_lim_open",
                "0",
                Some("a single double, above 0 and below 1: got 0"),
            ),
            (
                "_lim_open",
                "1",
                Some("a single double, above 0 and below 1: got 1"),
            ),
            ("_lim_open_const", "1e-300", None),
            ("_lim_positive", "Inf", None),
            (
                "_lim_positive",
                "0",
                Some("a single double, above 0: got 0"),
            ),
            ("_lim_open_whole", "5L", None),
            (
                "_lim_open_whole",
                "0L",
                Some("a single integer, above 0 and at most 5: got 0"),
            ),
        ] {
            let message = refusal(entry, input).map(|error| error.message);
            match expected {
                None => assert_eq!(message, None, "{entry}({input})"),
                Some(end) => assert!(
                    message.as_ref().is_some_and(|m| m.ends_with(end)),
                    "{entry}({input}): {message:?}"
                ),
            }
        }
    });
}
