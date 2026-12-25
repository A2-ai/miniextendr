//! Strict conversion helpers for `#[miniextendr(strict)]`.
//!
//! These functions panic instead of silently widening when a value cannot be
//! exactly represented as an R integer (`INTSXP`). This provides an opt-in
//! alternative to the default `IntoR` behavior which silently falls back to
//! `REALSXP` (f64) for out-of-range values.
//!
//! # Motivation
//!
//! R has no native 64-bit integer type. The default `i64::into_sexp()` picks
//! `INTSXP` when the value fits and `REALSXP` otherwise — silently losing
//! precision for values outside `[-2^53, 2^53]`. With `#[miniextendr(strict)]`,
//! the macro generates calls to these helpers instead, which panic (→ R error)
//! if the value doesn't fit in i32.
//!
//! # Paired with
//!
//! This is the **strict outbound** path. Its lax counterpart is the bare
//! [`IntoR`] impls for `i64`/`u64`/`isize`/`usize` (see [`crate::into_r`]).
//! Failure mode of staying on the lax path when you cared about exact
//! representation: a counter / ID just above `i32::MAX` lands in R as
//! `REALSXP`, and anything above `2^53` starts colliding silently.
//!
//! There is **no `TryFromSexpStrict` trait** — inbound is already
//! strict-by-default because [`crate::from_r::TryFromSexp`] returns
//! `Result<T, SexpError>`. The looser inbound path is
//! [`crate::coerce::Coerce`] / [`crate::coerce::TryCoerce`].
//!
//! For storage-directed conversions (force `Vec<i64>` into `INTSXP` and error
//! if any element doesn't fit) see [`crate::into_r_as::IntoRAs`] — it's a
//! third path with value-based runtime checks.

use crate::coerce::TryCoerce;
use crate::expression::{RCall, RSymbol};
use crate::from_r::{BatchedErrors, SexpError, TryFromSexp};
use crate::gc_protect::OwnedProtect;
use crate::into_r::IntoR;
use crate::unwind_protect::Boundary;
use crate::{IsNA, SEXP, SEXPTYPE, SexpExt, Strict};

/// Fold a batched strict-vec [`BatchedErrors`] into the single panic every
/// `checked_vec_*_into_sexp` raises for the return value of Rust type
/// `container` (e.g. `"Vec<i64>"`).
///
/// Uses [`BatchedErrors::element_message`]'s grammar (#1192/#1097), each
/// reason with the 1-based positions of the elements in the returned vector:
/// `strict conversion failed for Vec<i64>: i64 value 3000000000 is outside R
/// integer range (-2147483647..=2147483647) (element 2); use a non-strict ...`.
/// A return value has no `e$rust_type`, so the message names the type.
fn panic_strict_vec_batched(container: &str, errors: BatchedErrors) -> ! {
    panic!(
        "strict conversion failed for {container}: {}; use a non-strict function to allow \
         lossy f64 widening",
        errors.element_message()
    );
}

// region: Strict OUTPUT helpers — panic when a value has no R integer
//
// Every helper converts through one `StrictRInt` element type, so the scalar,
// vector, `Vec<Option<_>>` and list-of-vectors shapes share the range check and
// the reason wording, and each names the Rust type it was given (`usize value
// ... exceeds R integer max`, `strict conversion failed for Vec<usize>`).

/// A lossy integer type for the strict outbound path: its R integer, if any,
/// and the reason it has none.
#[doc(hidden)]
pub trait StrictRInt: Copy + std::fmt::Display {
    /// The Rust type name the panic message uses.
    const NAME: &'static str;

    /// `Some` when the value is an R integer: it fits `i32` and is not
    /// `i32::MIN`, which is `NA_integer_` in R.
    fn to_r_int(self) -> Option<i32>;

    /// Why `self` has no R integer.
    fn range_reason(self) -> String;
}

macro_rules! impl_strict_r_int {
    (signed: $($t:ty),*) => {$(
        impl StrictRInt for $t {
            const NAME: &'static str = stringify!($t);
            #[inline]
            fn to_r_int(self) -> Option<i32> {
                i32::try_from(self).ok().filter(|&v| !v.is_na())
            }
            fn range_reason(self) -> String {
                format!(
                    "{} value {self} is outside R integer range ({}..={})",
                    Self::NAME,
                    i32::MIN + 1,
                    i32::MAX
                )
            }
        }
    )*};
    (unsigned: $($t:ty),*) => {$(
        impl StrictRInt for $t {
            const NAME: &'static str = stringify!($t);
            #[inline]
            fn to_r_int(self) -> Option<i32> {
                i32::try_from(self).ok()
            }
            fn range_reason(self) -> String {
                format!("{} value {self} exceeds R integer max ({})", Self::NAME, i32::MAX)
            }
        }
    )*};
}

impl_strict_r_int!(signed: i64, isize);
impl_strict_r_int!(unsigned: u64, usize);

/// The scalar strict conversion: the R integer, or the panic.
fn checked_scalar_into_sexp<T: StrictRInt>(val: T) -> SEXP {
    match val.to_r_int() {
        Some(v) => v.into_sexp(),
        None => panic!(
            "strict conversion failed: {}; use a non-strict function to allow lossy f64 widening",
            val.range_reason()
        ),
    }
}

/// The `Vec<T>` / `Vec<Option<T>>` strict conversion: `None` is `NA_integer_`.
///
/// Walks the whole vector, batching every out-of-range element into one
/// panic instead of aborting at the first — see `panic_strict_vec_batched`.
fn checked_elems_into_sexp<T: StrictRInt>(
    container: &str,
    elems: impl ExactSizeIterator<Item = Option<T>>,
) -> SEXP {
    match try_checked_elems_into_sexp(elems) {
        Ok(sexp) => sexp,
        Err(errors) => panic_strict_vec_batched(container, errors),
    }
}

/// Shared by the generated strict return and direct fallible conversions.
/// Allocate in R only once every element has passed the range check.
fn try_checked_elems_into_sexp<T: StrictRInt>(
    elems: impl ExactSizeIterator<Item = Option<T>>,
) -> Result<SEXP, BatchedErrors> {
    let mut coerced: Vec<Option<i32>> = Vec::with_capacity(elems.len());
    let mut errors = BatchedErrors::default();
    for (i, elem) in elems.enumerate() {
        match elem.map(|x| (x, x.to_r_int())) {
            Some((_, Some(v))) => coerced.push(Some(v)),
            Some((x, None)) => errors.push(i, || x.range_reason()),
            None => coerced.push(None),
        }
    }
    if errors.is_empty() {
        Ok(coerced.into_sexp())
    } else {
        Err(errors)
    }
}

/// Strict conversion shared by borrowed slices, boxed slices and arrays.
/// Generated wrappers supply the written return type for the diagnostic.
#[doc(hidden)]
pub fn checked_slice_into_sexp<T: StrictRInt>(container: &str, values: &[T]) -> SEXP {
    checked_elems_into_sexp(container, values.iter().copied().map(Some))
}

/// The list-of-vectors strict conversion (`Vec<Vec<T>>`, `Vec<Option<Vec<T>>>`):
/// validate every element of every row, then build the list of integer vectors
/// (`None` rows become `NULL`).
///
/// Walks every row before panicking, so one panic lists every out-of-range
/// element: its row is the `(element N)` position, and its place inside the
/// row is the `inner position`. Nothing is allocated in R until the whole
/// input has passed, so the panic leaves no partial list behind.
#[doc(hidden)]
pub fn checked_rows_into_sexp<T: StrictRInt, R: AsRef<[T]>>(
    container: &str,
    rows: impl ExactSizeIterator<Item = Option<R>>,
) -> SEXP {
    let mut coerced: Vec<Option<Vec<i32>>> = Vec::with_capacity(rows.len());
    let mut errors = BatchedErrors::default();
    for (i, row) in rows.enumerate() {
        coerced.push(row.map(|row| {
            let row = row.as_ref();
            let mut out = Vec::with_capacity(row.len());
            for (j, &x) in row.iter().enumerate() {
                match x.to_r_int() {
                    Some(v) => out.push(v),
                    None => errors.push(i, || {
                        format!("{} at inner position {}", x.range_reason(), j + 1)
                    }),
                }
            }
            out
        }));
    }
    if !errors.is_empty() {
        panic_strict_vec_batched(container, errors);
    }
    coerced.into_sexp()
}

/// Convert `i64` to R integer, panicking if outside i32 range.
///
/// The valid range is `(i32::MIN, i32::MAX]` — `i32::MIN` is excluded because
/// it is `NA_integer_` in R.
#[inline]
pub fn checked_into_sexp_i64(val: i64) -> SEXP {
    checked_scalar_into_sexp(val)
}

/// Convert `u64` to R integer, panicking if > i32::MAX.
#[inline]
pub fn checked_into_sexp_u64(val: u64) -> SEXP {
    checked_scalar_into_sexp(val)
}

/// Convert `isize` to R integer, panicking if outside i32 range.
#[inline]
pub fn checked_into_sexp_isize(val: isize) -> SEXP {
    checked_scalar_into_sexp(val)
}

/// Convert `usize` to R integer, panicking if > i32::MAX.
#[inline]
pub fn checked_into_sexp_usize(val: usize) -> SEXP {
    checked_scalar_into_sexp(val)
}

/// Convert `Vec<i64>` to R integer vector, panicking if any element is outside i32 range.
///
/// Walks the whole vector, batching every out-of-range element into one
/// panic instead of aborting at the first — see `panic_strict_vec_batched`.
pub fn checked_vec_i64_into_sexp(val: Vec<i64>) -> SEXP {
    checked_elems_into_sexp("Vec<i64>", val.into_iter().map(Some))
}

/// Convert `Vec<u64>` to R integer vector, panicking if any element > i32::MAX.
///
/// Walks the whole vector, batching every out-of-range element into one
/// panic instead of aborting at the first — see `panic_strict_vec_batched`.
pub fn checked_vec_u64_into_sexp(val: Vec<u64>) -> SEXP {
    checked_elems_into_sexp("Vec<u64>", val.into_iter().map(Some))
}

/// Convert `Vec<isize>` to R integer vector, panicking if any element is outside i32 range.
pub fn checked_vec_isize_into_sexp(val: Vec<isize>) -> SEXP {
    checked_elems_into_sexp("Vec<isize>", val.into_iter().map(Some))
}

/// Convert `Vec<usize>` to R integer vector, panicking if any element > i32::MAX.
pub fn checked_vec_usize_into_sexp(val: Vec<usize>) -> SEXP {
    checked_elems_into_sexp("Vec<usize>", val.into_iter().map(Some))
}

/// Convert `Vec<Option<i64>>` to R integer vector in strict mode.
///
/// Panics if any `Some(x)` value is outside i32 range. `None` becomes
/// `NA_INTEGER`. Walks the whole vector, batching every out-of-range `Some`
/// into one panic instead of aborting at the first — see
/// `panic_strict_vec_batched`.
pub fn checked_vec_option_i64_into_sexp(val: Vec<Option<i64>>) -> SEXP {
    checked_elems_into_sexp("Vec<Option<i64>>", val.into_iter())
}

/// Convert `Vec<Option<u64>>` to R integer vector in strict mode.
///
/// Walks the whole vector, batching every out-of-range `Some` into one
/// panic instead of aborting at the first — see `panic_strict_vec_batched`.
pub fn checked_vec_option_u64_into_sexp(val: Vec<Option<u64>>) -> SEXP {
    checked_elems_into_sexp("Vec<Option<u64>>", val.into_iter())
}

/// Convert `Vec<Option<isize>>` to R integer vector in strict mode.
pub fn checked_vec_option_isize_into_sexp(val: Vec<Option<isize>>) -> SEXP {
    checked_elems_into_sexp("Vec<Option<isize>>", val.into_iter())
}

/// Convert `Vec<Option<usize>>` to R integer vector in strict mode.
pub fn checked_vec_option_usize_into_sexp(val: Vec<Option<usize>>) -> SEXP {
    checked_elems_into_sexp("Vec<Option<usize>>", val.into_iter())
}

/// Convert `Option<i64>` to R integer in strict mode.
/// Panics if `Some(x)` is outside i32 range. `None` becomes `NA_integer_`.
#[inline]
pub fn checked_option_i64_into_sexp(val: Option<i64>) -> SEXP {
    match val {
        Some(x) => checked_into_sexp_i64(x),
        None => Option::<i32>::None.into_sexp(),
    }
}

/// Convert `Option<u64>` to R integer in strict mode.
/// Panics if `Some(x)` exceeds i32::MAX. `None` becomes `NA_integer_`.
#[inline]
pub fn checked_option_u64_into_sexp(val: Option<u64>) -> SEXP {
    match val {
        Some(x) => checked_into_sexp_u64(x),
        None => Option::<i32>::None.into_sexp(),
    }
}

/// Convert `Option<isize>` to R integer in strict mode.
#[inline]
pub fn checked_option_isize_into_sexp(val: Option<isize>) -> SEXP {
    match val {
        Some(x) => checked_into_sexp_isize(x),
        None => Option::<i32>::None.into_sexp(),
    }
}

/// Convert `Option<usize>` to R integer in strict mode.
#[inline]
pub fn checked_option_usize_into_sexp(val: Option<usize>) -> SEXP {
    match val {
        Some(x) => checked_into_sexp_usize(x),
        None => Option::<i32>::None.into_sexp(),
    }
}

/// Convert `Vec<Vec<i64>>` to an R list of integer vectors, panicking if any
/// element of any row is outside i32 range. Every failing element is listed in
/// one panic.
pub fn checked_vec_vec_i64_into_sexp(val: Vec<Vec<i64>>) -> SEXP {
    checked_rows_into_sexp("Vec<Vec<i64>>", val.into_iter().map(Some))
}

/// Convert `Vec<Vec<u64>>` to an R list of integer vectors, panicking if any
/// element of any row exceeds `i32::MAX`.
pub fn checked_vec_vec_u64_into_sexp(val: Vec<Vec<u64>>) -> SEXP {
    checked_rows_into_sexp("Vec<Vec<u64>>", val.into_iter().map(Some))
}

/// Convert `Vec<Vec<isize>>` to an R list of integer vectors, panicking if any
/// element of any row is outside i32 range.
pub fn checked_vec_vec_isize_into_sexp(val: Vec<Vec<isize>>) -> SEXP {
    checked_rows_into_sexp("Vec<Vec<isize>>", val.into_iter().map(Some))
}

/// Convert `Vec<Vec<usize>>` to an R list of integer vectors, panicking if any
/// element of any row exceeds `i32::MAX`.
pub fn checked_vec_vec_usize_into_sexp(val: Vec<Vec<usize>>) -> SEXP {
    checked_rows_into_sexp("Vec<Vec<usize>>", val.into_iter().map(Some))
}

/// Convert `Vec<Option<Vec<i64>>>` to an R list of integer vectors (`None` →
/// `NULL`), panicking if any element of any row is outside i32 range.
pub fn checked_vec_option_vec_i64_into_sexp(val: Vec<Option<Vec<i64>>>) -> SEXP {
    checked_rows_into_sexp("Vec<Option<Vec<i64>>>", val.into_iter())
}

/// Convert `Vec<Option<Vec<u64>>>` to an R list of integer vectors (`None` →
/// `NULL`), panicking if any element of any row exceeds `i32::MAX`.
pub fn checked_vec_option_vec_u64_into_sexp(val: Vec<Option<Vec<u64>>>) -> SEXP {
    checked_rows_into_sexp("Vec<Option<Vec<u64>>>", val.into_iter())
}

/// Convert `Vec<Option<Vec<isize>>>` to an R list of integer vectors (`None` →
/// `NULL`), panicking if any element of any row is outside i32 range.
pub fn checked_vec_option_vec_isize_into_sexp(val: Vec<Option<Vec<isize>>>) -> SEXP {
    checked_rows_into_sexp("Vec<Option<Vec<isize>>>", val.into_iter())
}

/// Convert `Vec<Option<Vec<usize>>>` to an R list of integer vectors (`None` →
/// `NULL`), panicking if any element of any row exceeds `i32::MAX`.
pub fn checked_vec_option_vec_usize_into_sexp(val: Vec<Option<Vec<usize>>>) -> SEXP {
    checked_rows_into_sexp("Vec<Option<Vec<usize>>>", val.into_iter())
}

// endregion

// region: Strict INPUT helpers — only accept INTSXP and REALSXP, reject RAWSXP/LGLSXP
//
// A rejected input is an argument error, not a panic (#1594): each helper
// returns `Result<_, SexpError>`, and the generated wrapper turns an `Err`
// into the same `kind = "conversion"` condition as any other conversion
// failure (`'x' must be a single whole number: got logical`, `e$param`,
// `e$rust_type`). The vector helpers walk the whole input and report every
// failing element at once, with R's 1-based positions. A double that is an R
// object must also pass R's own `is.numeric()` (`refuse_non_numeric_object`).

/// The element reason for an R `NA` in a strict input that cannot hold one.
const NA_NOT_ALLOWED: &str = "NA is not allowed";

/// Convert R SEXP to `i64` in strict mode.
///
/// Only INTSXP and REALSXP are accepted. RAWSXP and LGLSXP are rejected.
/// For REALSXP, uses `TryCoerce` to reject fractional, NaN, and out-of-range
/// values; `NA` is rejected too.
#[inline]
pub fn checked_try_from_sexp_i64(sexp: SEXP) -> Result<i64, SexpError> {
    checked_try_from_sexp_numeric_scalar::<i64>(sexp)
}

/// Convert R SEXP to `u64` in strict mode.
#[inline]
pub fn checked_try_from_sexp_u64(sexp: SEXP) -> Result<u64, SexpError> {
    checked_try_from_sexp_numeric_scalar::<u64>(sexp)
}

/// Convert R SEXP to `isize` in strict mode.
#[inline]
pub fn checked_try_from_sexp_isize(sexp: SEXP) -> Result<isize, SexpError> {
    let val = checked_try_from_sexp_i64(sexp)?;
    narrow::<i64, isize>(val).map_err(SexpError::InvalidValue)
}

/// Convert R SEXP to `usize` in strict mode.
#[inline]
pub fn checked_try_from_sexp_usize(sexp: SEXP) -> Result<usize, SexpError> {
    let val = checked_try_from_sexp_u64(sexp)?;
    narrow::<u64, usize>(val).map_err(SexpError::InvalidValue)
}

/// Convert R SEXP to `Vec<i64>` in strict mode.
pub fn checked_vec_try_from_sexp_i64(sexp: SEXP) -> Result<Vec<i64>, SexpError> {
    checked_vec_try_from_sexp_numeric::<i64>(sexp)
}

/// Convert R SEXP to `Vec<u64>` in strict mode.
pub fn checked_vec_try_from_sexp_u64(sexp: SEXP) -> Result<Vec<u64>, SexpError> {
    checked_vec_try_from_sexp_numeric::<u64>(sexp)
}

/// Convert R SEXP to `Vec<isize>` in strict mode.
pub fn checked_vec_try_from_sexp_isize(sexp: SEXP) -> Result<Vec<isize>, SexpError> {
    let vals = checked_vec_try_from_sexp_i64(sexp)?;
    batch_elements(&vals, narrow::<i64, isize>)
}

/// Convert R SEXP to `Vec<usize>` in strict mode.
pub fn checked_vec_try_from_sexp_usize(sexp: SEXP) -> Result<Vec<usize>, SexpError> {
    let vals = checked_vec_try_from_sexp_u64(sexp)?;
    batch_elements(&vals, narrow::<u64, usize>)
}

/// Convert R SEXP to `Vec<Option<i64>>` in strict mode.
///
/// Applies the same input-SEXP-type gate as [`checked_vec_try_from_sexp_i64`]
/// — only INTSXP and REALSXP are accepted; LGLSXP and RAWSXP are rejected.
/// NA elements become `None`; type strictness and missingness are orthogonal.
pub fn checked_vec_option_try_from_sexp_i64(sexp: SEXP) -> Result<Vec<Option<i64>>, SexpError> {
    checked_vec_option_try_from_sexp_numeric::<i64>(sexp)
}

/// Convert R SEXP to `Vec<Option<u64>>` in strict mode.
pub fn checked_vec_option_try_from_sexp_u64(sexp: SEXP) -> Result<Vec<Option<u64>>, SexpError> {
    checked_vec_option_try_from_sexp_numeric::<u64>(sexp)
}

/// Convert R SEXP to `Vec<Option<isize>>` in strict mode.
pub fn checked_vec_option_try_from_sexp_isize(sexp: SEXP) -> Result<Vec<Option<isize>>, SexpError> {
    let vals = checked_vec_option_try_from_sexp_i64(sexp)?;
    batch_elements(&vals, |opt| opt.map(narrow::<i64, isize>).transpose())
}

/// Convert R SEXP to `Vec<Option<usize>>` in strict mode.
pub fn checked_vec_option_try_from_sexp_usize(sexp: SEXP) -> Result<Vec<Option<usize>>, SexpError> {
    let vals = checked_vec_option_try_from_sexp_u64(sexp)?;
    batch_elements(&vals, |opt| opt.map(narrow::<u64, usize>).transpose())
}

/// Explicit strict conversion of one optional scalar. Preserve `Option`'s
/// missing values while keeping the checked scalar's input gate and errors.
#[doc(hidden)]
pub fn __mx_strict_option<T>(
    sexp: SEXP,
    read: fn(SEXP) -> Result<T, SexpError>,
) -> Result<Option<T>, SexpError> {
    if sexp.is_nil() {
        return Ok(None);
    }
    if sexp.type_of() == SEXPTYPE::LGLSXP {
        let value: crate::RLogical = TryFromSexp::try_from_sexp(sexp)?;
        if value.is_na() {
            return Ok(None);
        }
    }
    match read(sexp) {
        Ok(value) => Ok(Some(value)),
        Err(SexpError::Na(_)) => Ok(None),
        Err(err) => Err(err),
    }
}

/// Narrow a 64-bit value to the pointer-sized type, with the reason of a
/// failure (only reachable on a 32-bit target).
fn narrow<S, T>(val: S) -> Result<T, String>
where
    S: Copy + std::fmt::Display,
    T: TryFrom<S>,
{
    T::try_from(val).map_err(|_| format!("{val} does not fit in {}", std::any::type_name::<T>()))
}

/// The strict input-type gate: only INTSXP and REALSXP are accepted.
fn strict_type_error(actual: SEXPTYPE) -> SexpError {
    crate::from_r::SexpTypeError {
        expected: SEXPTYPE::INTSXP,
        actual,
    }
    .into()
}

/// R's rule for a double object: read its numbers only when R's own
/// `is.numeric(x)` is `TRUE`. A `Date`, `POSIXct` or `difftime`, or an object
/// whose class's `is.numeric` method says `FALSE`, is refused, as the R guard
/// of an ordinary integer parameter refuses it (#2830). The object bit is
/// tested first, so a plain double never calls R.
///
/// The call is set up like `as.character()`'s dispatch in
/// `convert/as_character.rs`: `is.numeric(x)` in a new environment whose
/// parent is the global environment, holding `x` and the base function, so R
/// finds the methods a top-level call would find and a global binding named
/// `is.numeric` does not replace the function. Inside a miniextendr boundary
/// (a wrapper's argument conversion) it keeps the caller's condition handlers
/// ([`RCall::try_eval_with_handlers`]); elsewhere it is isolated from them
/// ([`RCall::eval`]). Either way an error from a method comes back as a
/// conversion error and never jumps over Rust frames.
fn refuse_non_numeric_object(sexp: SEXP) -> Result<(), SexpError> {
    if !sexp.is_object() {
        return Ok(());
    }
    // SAFETY: argument conversion runs on R's main thread and the value is
    // the caller's (a `.Call()` argument or rooted). `is.numeric` is always
    // bound in the base environment, so `Rf_findFun` cannot fail. The result
    // is read before anything else allocates.
    let numeric = unsafe {
        let name = RSymbol::from_cstr(c"is.numeric").as_sexp();
        let x = RSymbol::from_cstr(c"x").as_sexp();
        let env = OwnedProtect::new(crate::sys::R_NewEnv(
            crate::sys::R_GlobalEnv,
            crate::Rboolean::FALSE,
            2,
        ));
        crate::sys::Rf_defineVar(
            name,
            crate::sys::Rf_findFun(name, crate::sys::R_BaseEnv),
            env.get(),
        );
        crate::sys::Rf_defineVar(x, sexp, env.get());
        let call = RCall::from_sexp(name).arg(x);
        let result = if Boundary::active() {
            call.try_eval_with_handlers(env.get())
        } else {
            call.eval(env.get())
        }
        .map_err(|e| SexpError::InvalidValue(format!("is.numeric() failed: {e}")))?;
        result.type_of() == SEXPTYPE::LGLSXP && result.len() == 1 && result.logical_elt(0) == 1
    };
    if numeric {
        return Ok(());
    }
    let class = <Vec<String>>::try_from_sexp(sexp.get_class())?
        .iter()
        .map(|c| format!("\"{c}\""))
        .collect::<Vec<_>>()
        .join(", ");
    Err(SexpError::InvalidValue(format!(
        "got an object of class {class}"
    )))
}

/// Convert every element of `slice`, batching every failure (its reason and
/// 1-based position) into one [`SexpError::InvalidValue`] instead of stopping
/// at the first.
fn batch_elements<S: Copy, U>(
    slice: &[S],
    convert: impl Fn(S) -> Result<U, String>,
) -> Result<Vec<U>, SexpError> {
    let mut out = Vec::with_capacity(slice.len());
    let mut errors = BatchedErrors::default();
    for (i, &v) in slice.iter().enumerate() {
        match convert(v) {
            Ok(x) => out.push(x),
            Err(reason) => errors.push(i, || reason),
        }
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors.into_element_error())
    }
}

/// One INTSXP element: `NA_integer_` is `None`; any other value coerces.
fn strict_int_elt<T>(v: i32) -> Result<Option<T>, String>
where
    i32: TryCoerce<T>,
    <i32 as TryCoerce<T>>::Error: std::fmt::Display,
{
    if v.is_na() {
        return Ok(None);
    }
    TryCoerce::<T>::try_coerce(v)
        .map(Some)
        .map_err(|e| e.to_string())
}

/// One REALSXP element: `NA_real_` is `None`; any other value coerces, so a
/// fractional, NaN or out-of-range double fails.
fn strict_real_elt<T>(v: f64) -> Result<Option<T>, String>
where
    f64: TryCoerce<T>,
    <f64 as TryCoerce<T>>::Error: std::fmt::Display,
{
    if v.is_na() {
        return Ok(None);
    }
    TryCoerce::<T>::try_coerce(v)
        .map(Some)
        .map_err(|e| e.to_string())
}

/// Generic strict scalar conversion: only INTSXP and REALSXP allowed (a
/// double object only when R calls it numeric), of length 1 and not `NA`.
#[inline]
pub(crate) fn checked_try_from_sexp_numeric_scalar<T>(sexp: SEXP) -> Result<T, SexpError>
where
    i32: TryCoerce<T>,
    f64: TryCoerce<T>,
    <i32 as TryCoerce<T>>::Error: std::fmt::Display,
    <f64 as TryCoerce<T>>::Error: std::fmt::Display,
{
    let actual = sexp.type_of();
    let value = match actual {
        SEXPTYPE::INTSXP => {
            let value: i32 = TryFromSexp::try_from_sexp(sexp)?;
            strict_int_elt::<T>(value)
        }
        SEXPTYPE::REALSXP => {
            refuse_non_numeric_object(sexp)?;
            let value: f64 = TryFromSexp::try_from_sexp(sexp)?;
            strict_real_elt::<T>(value)
        }
        _ => return Err(strict_type_error(actual)),
    };
    match value {
        Ok(Some(v)) => Ok(v),
        Ok(None) => Err(crate::from_r::SexpNaError { sexp_type: actual }.into()),
        Err(reason) => Err(SexpError::InvalidValue(reason)),
    }
}

/// Generic strict vector conversion: only INTSXP (not a factor) and REALSXP
/// allowed (a double object only when R calls it numeric), as in the scalar
/// reader; an `NA` element is an error, like any other element that does not
/// convert.
pub(crate) fn checked_vec_try_from_sexp_numeric<T>(sexp: SEXP) -> Result<Vec<T>, SexpError>
where
    i32: TryCoerce<T>,
    f64: TryCoerce<T>,
    <i32 as TryCoerce<T>>::Error: std::fmt::Display,
    <f64 as TryCoerce<T>>::Error: std::fmt::Display,
{
    let required = |v: Option<T>| v.ok_or_else(|| NA_NOT_ALLOWED.to_string());
    match sexp.type_of() {
        SEXPTYPE::INTSXP => {
            crate::from_r::native_slice_type::<i32>(sexp)?;
            let slice: &[i32] = unsafe { sexp.as_slice() };
            batch_elements(slice, |v| strict_int_elt::<T>(v).and_then(required))
        }
        SEXPTYPE::REALSXP => {
            refuse_non_numeric_object(sexp)?;
            let slice: &[f64] = unsafe { sexp.as_slice() };
            batch_elements(slice, |v| strict_real_elt::<T>(v).and_then(required))
        }
        actual => Err(strict_type_error(actual)),
    }
}

/// Generic strict `Vec<Option<T>>` conversion: only INTSXP and REALSXP allowed.
///
/// Mirrors [`checked_vec_try_from_sexp_numeric`] but maps R's NA sentinel
/// (`NA_INTEGER` for INTSXP, `NA_REAL` for REALSXP) to `None` instead of
/// erroring — missingness is orthogonal to the input-type gate.
pub(crate) fn checked_vec_option_try_from_sexp_numeric<T>(
    sexp: SEXP,
) -> Result<Vec<Option<T>>, SexpError>
where
    i32: TryCoerce<T>,
    f64: TryCoerce<T>,
    <i32 as TryCoerce<T>>::Error: std::fmt::Display,
    <f64 as TryCoerce<T>>::Error: std::fmt::Display,
{
    match sexp.type_of() {
        SEXPTYPE::INTSXP => {
            crate::from_r::native_slice_type::<i32>(sexp)?;
            let slice: &[i32] = unsafe { sexp.as_slice() };
            batch_elements(slice, strict_int_elt::<T>)
        }
        SEXPTYPE::REALSXP => {
            refuse_non_numeric_object(sexp)?;
            let slice: &[f64] = unsafe { sexp.as_slice() };
            batch_elements(slice, strict_real_elt::<T>)
        }
        actual => Err(strict_type_error(actual)),
    }
}

// endregion

// region: Direct checked conversion of marked values

// These standard conversions are explicit. Using TryFromSexp / IntoR would
// also enable the wrapper's ordinary fallback when a type alias hides the
// marker and would bypass validation of conflicting parameter policies.
macro_rules! strict_value {
    ($base:ty, $value:ty, |$input:ident| $read:expr, $read_vec:ident, $optional:path) => {
        impl Strict<$value> {
            /// Read the whole vector before wrapping its elements. Convert to
            /// the final width in one pass so even on 32-bit every failure
            /// is batched.
            #[doc(hidden)]
            pub fn __mx_read_elements(sexp: SEXP) -> Result<Vec<$value>, SexpError> {
                $read_vec::<$base>(sexp)
            }
        }

        impl TryFrom<SEXP> for Strict<$value> {
            type Error = SexpError;

            fn try_from($input: SEXP) -> Result<Self, Self::Error> {
                $read.map(Strict)
            }
        }

        impl TryFrom<SEXP> for Vec<Strict<$value>> {
            type Error = SexpError;

            fn try_from(sexp: SEXP) -> Result<Self, Self::Error> {
                Strict::<$value>::__mx_read_elements(sexp).map(Strict::__mx_wrap_elements)
            }
        }

        impl TryFrom<Strict<$value>> for SEXP {
            type Error = SexpError;

            fn try_from(value: Strict<$value>) -> Result<Self, Self::Error> {
                let value = $optional(value.into_inner());
                let checked = value
                    .map(|v| {
                        v.to_r_int()
                            .ok_or_else(|| SexpError::InvalidValue(v.range_reason()))
                    })
                    .transpose()?;
                Ok(checked.into_sexp())
            }
        }

        impl TryFrom<Vec<Strict<$value>>> for SEXP {
            type Error = SexpError;

            fn try_from(values: Vec<Strict<$value>>) -> Result<Self, Self::Error> {
                try_checked_elems_into_sexp::<$base>(
                    values.into_iter().map(|v| $optional(v.into_inner())),
                )
                .map_err(BatchedErrors::into_element_error)
            }
        }
    };
}

macro_rules! strict_values {
    ($t:ty, $read:ident) => {
        strict_value!(
            $t,
            $t,
            |sexp| $read(sexp),
            checked_vec_try_from_sexp_numeric,
            Some
        );
        strict_value!(
            $t,
            Option<$t>,
            |sexp| __mx_strict_option(sexp, $read),
            checked_vec_option_try_from_sexp_numeric,
            std::convert::identity
        );
    };
}

strict_values!(i64, checked_try_from_sexp_i64);
strict_values!(u64, checked_try_from_sexp_u64);
strict_values!(isize, checked_try_from_sexp_isize);
strict_values!(usize, checked_try_from_sexp_usize);

// endregion

#[cfg(test)]
mod tests;
