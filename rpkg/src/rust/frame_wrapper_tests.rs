//! Wrappers that pass their frame (`miniextendr_api::frame`): a function whose
//! arguments are all plain formals is called as
//! `.Call(C_<crate>__mx_frame_<fn>, environment())`. That routine, the frame
//! entry, forces the formals from the frame in signature order, calls the
//! function's C wrapper with them, and raises a condition it returns, so the
//! R function checks nothing after the call.
//!
//! The fixtures spell `no_preconditions` where the test is about the forcing:
//! an R-side check would read the argument first. Tests live in
//! `rpkg/tests/testthat/test-frame-wrappers.R`.

use miniextendr_api::prelude::{SEXP, SexpExt};
use miniextendr_api::{defer_warning, message, miniextendr, rust_condition, rust_error, warning};

/// Two integers no R code reads before the frame entry forces them.
#[miniextendr(noexport, no_preconditions)]
pub fn frame_add(x: i32, y: i32) -> i32 {
    x + y
}

/// The same with the R-side checks, which read the arguments first.
#[miniextendr(noexport)]
pub fn frame_add_checked(x: i32, y: i32) -> i32 {
    x + y
}

/// Three arguments, forced in the order of the signature whatever order the
/// call names them in.
#[miniextendr(noexport, no_preconditions)]
pub fn frame_order(first: i32, second: i32, third: i32) -> Vec<i32> {
    vec![first, second, third]
}

/// A default that reads an earlier formal is evaluated in the frame.
#[miniextendr(noexport, no_preconditions)]
pub fn frame_default_reads(x: i32, #[miniextendr(default = "x + 1L")] y: i32) -> i32 {
    x + y
}

/// No arguments: the frame is still the call a condition reports.
#[miniextendr(noexport)]
pub fn frame_no_args(fail: bool) -> i32 {
    if fail {
        panic!("frame_no_args failed");
    }
    1
}

/// A unit return is invisible, after the frame call as after any other.
#[miniextendr(noexport, no_preconditions)]
pub fn frame_unit(_x: i32) {}

/// Every way out of a function: `0` the value, `1` a panic, `2` a classed
/// `error!`, `3` an `Err`, `4` `warning!`, `5` `message!`, `6` `condition!`,
/// `7` a deferred warning followed by the value.
#[miniextendr(noexport)]
pub fn frame_exit(how: i32) -> Result<i32, String> {
    match how {
        1 => panic!("frame panic"),
        2 => rust_error!(class = "frame_error", "frame error"),
        3 => Err("frame err".to_string()),
        4 => warning!(class = "frame_warning", "frame warning"),
        5 => message!("frame message"),
        6 => rust_condition!(class = "frame_condition", "frame condition"),
        7 => {
            defer_warning!(class = "frame_deferred", "frame deferred");
            Ok(7)
        }
        _ => Ok(how),
    }
}

/// A value that carries the transport class without its marker attribute is
/// an ordinary value: the frame entry returns it.
#[miniextendr(noexport)]
pub fn frame_lookalike() -> SEXP {
    let value = vec![1_i32, 2];
    let value = miniextendr_api::into_r::IntoR::into_sexp(value);
    // SAFETY: R's main thread; `value` is rooted while its class is built.
    unsafe {
        let value = miniextendr_api::prelude::OwnedProtect::new(value);
        value
            .get()
            .set_class(SEXP::scalar_string_from_str("rust_condition_value"));
        value.get()
    }
}

/// The value of `x` is reachable only from the frame entry's roots once the
/// default of `y` has rebound `x` and collected: `x`'s own default is a
/// promise the frame alone holds. No arguments needed, so the gctorture
/// sweep over the `gc_stress_*` fixtures calls it too.
#[miniextendr(noexport, no_preconditions)]
pub fn gc_stress_frame_default_rebinds(
    #[miniextendr(default = "c(1, 2, 3) + 0")] x: Vec<f64>,
    #[miniextendr(default = "{ x <- NULL; gc(); 2 }")] y: f64,
) -> f64 {
    x.iter().sum::<f64>() * y
}
