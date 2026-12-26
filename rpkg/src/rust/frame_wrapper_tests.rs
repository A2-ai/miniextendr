//! Wrappers that pass their frame (`miniextendr_api::frame`): a function whose
//! arguments are all plain formals is called as
//! `.Call(C_<crate>__mx_frame_<fn>, environment())`. That routine, the frame
//! entry, forces the formals from the frame in signature order, calls the
//! function's C wrapper with them, and raises a condition it returns, so the
//! R function checks nothing after the call.
//!
//! The frame entry also checks each formal's type and length before it forces
//! the next one. Tests live in `rpkg/tests/testthat/test-frame-wrappers.R` and
//! `test-frame-checks.R`.

use miniextendr_api::convert::{AsCharacter, AsNumeric, AsNumericVec};
use miniextendr_api::prelude::{SEXP, SexpExt};
use miniextendr_api::{
    List, RFunction, RVector, Rcomplex, Strict, defer_warning, message, miniextendr,
    rust_condition, rust_error, warning,
};

/// Two integers, which the frame entry forces and checks one after the other.
#[miniextendr(noexport)]
pub fn frame_add(x: i32, y: i32) -> i32 {
    x + y
}

/// Two values whose types say nothing about them: the frame entry forces
/// both, and the conversions refuse.
#[miniextendr(noexport)]
pub fn frame_add_opaque(x: FrameWhole, y: FrameWhole) -> i32 {
    x.0 + y.0
}

/// A type `#[miniextendr]` knows only by its conversion.
#[derive(miniextendr_api::TryFromSexp)]
pub struct FrameWhole(i32);

/// Three arguments, forced in the order of the signature whatever order the
/// call names them in.
#[miniextendr(noexport)]
pub fn frame_order(first: i32, second: i32, third: i32) -> Vec<i32> {
    vec![first, second, third]
}

/// A default that reads an earlier formal is evaluated in the frame.
#[miniextendr(noexport)]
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
#[miniextendr(noexport)]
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
#[miniextendr(noexport)]
pub fn gc_stress_frame_default_rebinds(
    #[miniextendr(default = "c(1, 2, 3) + 0")] x: Vec<f64>,
    #[miniextendr(default = "{ x <- NULL; gc(); 2 }")] y: f64,
) -> f64 {
    x.iter().sum::<f64>() * y
}

// region: checks between two formals
//
// One function per kind of check. `later` is any value: a refusal of `x`
// comes before it is forced, and what only the conversion of `x` refuses
// comes after.

/// `i32`: a non-factor integer of length one.
#[miniextendr(noexport)]
pub fn frame_check_integer(_x: i32, later: SEXP) -> SEXP {
    later
}

/// `&[i32]`: a non-factor integer.
#[miniextendr(noexport)]
pub fn frame_check_integers(_x: &[i32], later: SEXP) -> SEXP {
    later
}

/// `f64`: a double of length one.
#[miniextendr(noexport)]
pub fn frame_check_double(_x: f64, later: SEXP) -> SEXP {
    later
}

/// `bool`: a logical of length one.
#[miniextendr(noexport)]
pub fn frame_check_logical(_x: bool, later: SEXP) -> SEXP {
    later
}

/// `&str`: a character vector of length one.
#[miniextendr(noexport)]
pub fn frame_check_string(_x: &str, later: SEXP) -> SEXP {
    later
}

/// `u8`: a raw vector of length one.
#[miniextendr(noexport)]
pub fn frame_check_raw(_x: u8, later: SEXP) -> SEXP {
    later
}

/// `Rcomplex`: a complex vector of length one.
#[miniextendr(noexport)]
pub fn frame_check_complex(_x: Rcomplex, later: SEXP) -> SEXP {
    later
}

/// `AsCharacter`: any atomic vector of length one.
#[miniextendr(noexport)]
pub fn frame_check_atomic(_x: AsCharacter, later: SEXP) -> SEXP {
    later
}

/// `List`: a list.
#[miniextendr(noexport)]
pub fn frame_check_list(_x: List, later: SEXP) -> SEXP {
    later
}

/// `RFunction`: a function.
#[miniextendr(noexport)]
pub fn frame_check_function(_x: RFunction, later: SEXP) -> SEXP {
    later
}

/// `u32`: a number, logical or raw of length one. The sign is the
/// conversion's to check.
#[miniextendr(noexport)]
pub fn frame_check_count(_x: u32, later: SEXP) -> SEXP {
    later
}

/// `Vec<i64>`: integers, logicals, raws or numbers. The whole-number test is
/// the conversion's.
#[miniextendr(noexport)]
pub fn frame_check_wholes(_x: Vec<i64>, later: SEXP) -> SEXP {
    later
}

/// A coerced `bool`: a logical or integer of length one.
#[miniextendr(noexport, coerce)]
pub fn frame_check_flag(_x: bool, later: SEXP) -> SEXP {
    later
}

/// A coerced `i32`: as `Vec<i64>`, of length one.
#[miniextendr(noexport, coerce)]
pub fn frame_check_whole(_x: i32, later: SEXP) -> SEXP {
    later
}

/// A strict `i64`: a number of length one, no logical or raw.
#[miniextendr(noexport)]
pub fn frame_check_strict(_x: Strict<i64>, later: SEXP) -> SEXP {
    later
}

/// Strict elements: integer or double storage. The class rule and the
/// elements are the reader's.
#[miniextendr(noexport)]
pub fn frame_check_strict_elements(_x: Vec<Strict<i64>>, later: SEXP) -> SEXP {
    later
}

/// `AsNumeric`: a number, logical, text or factor of length one.
#[miniextendr(noexport)]
pub fn frame_check_number_or_text(_x: AsNumeric, later: SEXP) -> SEXP {
    later
}

/// A coerced `RVector`: an integer that is not a factor, or a double, logical
/// or raw of any class.
#[miniextendr(noexport)]
pub fn frame_check_lazy(#[miniextendr(coerce)] _x: RVector<f64>, later: SEXP) -> SEXP {
    later
}

/// `Option<i32>`: `NULL`, a plain `NA`, or a non-factor integer of length
/// one.
#[miniextendr(noexport)]
pub fn frame_check_optional(_x: Option<i32>, later: SEXP) -> SEXP {
    later
}

/// `Option<Vec<i32>>`: `NULL` or a non-factor integer. A plain `NA` is a
/// logical vector here.
#[miniextendr(noexport)]
pub fn frame_check_optional_vector(_x: Option<Vec<i32>>, later: SEXP) -> SEXP {
    later
}

/// `Vec<Option<u32>>`, returned: a missing element is `None`.
#[miniextendr(noexport)]
pub fn frame_check_optional_counts(x: Vec<Option<u32>>) -> Vec<Option<u32>> {
    x
}

/// The type check of `x` stays in R, in front of `later`'s NA check: the
/// frame entry runs after the whole R body.
#[miniextendr(noexport)]
pub fn frame_check_stays_in_r(x: i32, #[miniextendr(no_na)] later: f64) -> f64 {
    f64::from(x) + later
}

/// Ten checked formals: for the timings, and for a refusal in the middle.
#[miniextendr(noexport)]
#[expect(clippy::too_many_arguments, reason = "one check per formal")]
pub fn frame_check_ten(
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
    g: f64,
    h: f64,
    i: f64,
    j: f64,
) -> f64 {
    a + b + c + d + e + f + g + h + i + j
}

/// The checks of `x` and `y` call the class's `length()` and `is.numeric()`,
/// which allocate and may rebind a formal: the forced values are reachable
/// only from the frame entry's roots then. `x`'s default is a value nothing
/// else holds.
#[miniextendr(noexport)]
pub fn gc_stress_frame_check_methods(
    #[miniextendr(default = "structure(c(1, 2, 3) + 0, class = \"mx_frame_number\")")]
    x: AsNumericVec,
    #[miniextendr(default = "structure(2 + 0, class = \"mx_frame_number\")")] y: AsNumeric,
) -> f64 {
    x.0.iter().flatten().sum::<f64>() * y.0.unwrap_or(0.0)
}

// endregion
