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
//! Inbound, the generated wrapper uses `Strict::<T>::try_from(sexp)`. Only
//! integers and whole-valued doubles are admitted. An optional element maps
//! `NA` to `None`, and a vector reports all rejected positions together.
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
/// strict vector writer raises for the return value of Rust type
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
#[doc(hidden)]
pub fn checked_scalar_into_sexp<T: StrictRInt>(val: Option<T>) -> SEXP {
    let Some(val) = val else {
        return Option::<i32>::None.into_sexp();
    };
    match val.to_r_int() {
        Some(v) => v.into_sexp(),
        None => panic!(
            "strict conversion failed: {}; use a non-strict function to allow lossy f64 widening",
            val.range_reason()
        ),
    }
}

/// Checked output for slices, arrays and vectors of required or nullable integers.
/// Only a missing value may use R's integer NA sentinel.
#[doc(hidden)]
pub fn checked_slice_into_sexp<T: StrictRInt>(
    container: &str,
    values: &[impl Copy + Into<Option<T>>],
) -> SEXP {
    match try_checked_elems_into_sexp::<T>(values.iter().copied().map(Into::into)) {
        Ok(sexp) => sexp,
        Err(errors) => panic_strict_vec_batched(container, errors),
    }
}

/// Shared by the generated strict return and direct fallible conversions.
/// Allocate in R only once every element has passed the range check.
fn try_checked_elems_into_sexp<T: StrictRInt>(
    elems: impl ExactSizeIterator<Item = Option<T>>,
) -> Result<SEXP, BatchedErrors> {
    // `to_r_int` excludes NA_INTEGER, so only a missing element can write it.
    let mut coerced = Vec::with_capacity(elems.len());
    let mut errors = BatchedErrors::default();
    for (i, elem) in elems.enumerate() {
        match elem.map(|x| (x, x.to_r_int())) {
            Some((_, Some(v))) => coerced.push(v),
            Some((x, None)) => errors.push(i, || x.range_reason()),
            None => coerced.push(crate::altrep_traits::NA_INTEGER),
        }
    }
    if errors.is_empty() {
        Ok(coerced.into_sexp())
    } else {
        Err(errors)
    }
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
    match try_checked_rows_into_sexp(rows) {
        Ok(value) => value,
        Err(errors) => panic_strict_vec_batched(container, errors),
    }
}

fn try_checked_rows_into_sexp<T: StrictRInt, R: AsRef<[T]>>(
    rows: impl ExactSizeIterator<Item = Option<R>>,
) -> Result<SEXP, BatchedErrors> {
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
    if errors.is_empty() {
        Ok(coerced.into_sexp())
    } else {
        Err(errors)
    }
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

/// Convert the only slot of a vector. `NA` is an error of its own.
#[inline]
fn strict_scalar<S: IsNA + TryCoerce<T>, T>(value: S, sexp_type: SEXPTYPE) -> Result<T, SexpError>
where
    S::Error: std::fmt::Display,
{
    if value.is_na() {
        return Err(crate::from_r::SexpNaError { sexp_type }.into());
    }
    value
        .try_coerce()
        .map_err(|e| SexpError::InvalidValue(e.to_string()))
}

/// Decode one physical slot. NA and ordinary NaN are distinct.
fn strict_slot<S: IsNA + TryCoerce<T>, T>(value: S) -> Result<Option<T>, SexpError>
where
    S::Error: std::fmt::Display,
{
    if value.is_na() {
        return Ok(None);
    }
    value
        .try_coerce()
        .map(Some)
        .map_err(|e| SexpError::InvalidValue(e.to_string()))
}

/// The caller checks the storage type and excludes factors or nonnumeric objects.
/// No R call runs while a slice of ordinary storage is borrowed. `store` gives
/// `None` to refuse a missing value.
fn strict_slots<S, T, U>(
    x: SEXP,
    store: impl Fn(Option<T>) -> Option<U>,
) -> Result<Vec<U>, SexpError>
where
    S: Copy + IsNA + TryCoerce<T>,
    S::Error: std::fmt::Display,
{
    let decode = |slot: S| {
        store(strict_slot(slot)?).ok_or_else(|| SexpError::InvalidValue(NA_NOT_ALLOWED.to_owned()))
    };
    // A Rust producer reports each failing slot and needs no buffer. R's own
    // compact vectors can't fail and are cheaper to read as a slice.
    // SAFETY: data1 of a live ALTREP vector, compared by type only.
    if x.is_altrep() && unsafe { x.altrep_data1_raw() }.is_external_ptr() {
        // SAFETY: root the source across both length and region callbacks.
        let _root = unsafe { OwnedProtect::new(x) };
        let len = unsafe { crate::unwind_protect::call_r_callback(|| x.len())? };
        return crate::rvector::decode_blocks(x, 0..len, 1, decode);
    }
    // SAFETY: ordinary vector of S slots, rooted by the caller.
    let slice = unsafe { x.as_slice::<S>() };
    let mut values = Vec::with_capacity(slice.len());
    for &slot in slice {
        // `decode` without its error, which is larger than the value.
        let value = if slot.is_na() {
            Some(None)
        } else {
            slot.try_coerce().ok().map(Some)
        };
        match value.and_then(&store) {
            Some(value) => values.push(value),
            None => return Err(strict_failures(slice, decode)),
        }
    }
    Ok(values)
}

/// Every failure of a slice that has one. Apart from the loop above, so that a
/// valid vector pays for no diagnostics.
#[cold]
#[inline(never)]
fn strict_failures<S: Copy, U>(
    slice: &[S],
    decode: impl Fn(S) -> Result<U, SexpError>,
) -> SexpError {
    let mut errors = crate::from_r::ElementErrors::default();
    for (i, &slot) in slice.iter().enumerate() {
        if let Err(error) = decode(slot) {
            errors.push(i, error);
        }
    }
    errors
        .into_result((), "element")
        .expect_err("the caller saw a failure")
}

/// Read one number: an integer or a double R calls numeric, of length 1 and
/// not `NA`. Shared by `Strict<T>` and the types of
/// [`exact_numbers`](crate::exact_numbers).
#[inline]
pub(crate) fn read_number<T>(x: SEXP) -> Result<T, SexpError>
where
    i32: TryCoerce<T, Error: std::fmt::Display>,
    f64: TryCoerce<T, Error: std::fmt::Display>,
{
    let actual = x.type_of();
    match actual {
        SEXPTYPE::INTSXP => strict_scalar(i32::try_from_sexp(x)?, actual),
        SEXPTYPE::REALSXP => {
            refuse_non_numeric_object(x)?;
            strict_scalar(f64::try_from_sexp(x)?, actual)
        }
        _ => Err(strict_type_error(actual)),
    }
}

/// [`read_number`], with `None` for `NULL` and an `NA` of any type.
#[inline]
pub(crate) fn read_optional_number<T>(x: SEXP) -> Result<Option<T>, SexpError>
where
    i32: TryCoerce<T, Error: std::fmt::Display>,
    f64: TryCoerce<T, Error: std::fmt::Display>,
{
    if x.is_nil() || (x.type_of() == SEXPTYPE::LGLSXP && crate::RLogical::try_from_sexp(x)?.is_na())
    {
        return Ok(None);
    }
    match read_number(x) {
        Ok(value) => Ok(Some(value)),
        Err(SexpError::Na(_)) => Ok(None),
        Err(err) => Err(err),
    }
}

/// Read every element as [`read_number`] reads one and report the failing
/// ones together. `store` gives `None` to refuse a missing element.
#[inline]
pub(crate) fn read_numbers<T, U>(
    x: SEXP,
    store: impl Fn(Option<T>) -> Option<U>,
) -> Result<Vec<U>, SexpError>
where
    i32: TryCoerce<T, Error: std::fmt::Display>,
    f64: TryCoerce<T, Error: std::fmt::Display>,
{
    match x.type_of() {
        SEXPTYPE::INTSXP => {
            crate::from_r::native_slice_type::<i32>(x)?;
            strict_slots::<i32, T, U>(x, store)
        }
        SEXPTYPE::REALSXP => {
            refuse_non_numeric_object(x)?;
            strict_slots::<f64, T, U>(x, store)
        }
        actual => Err(strict_type_error(actual)),
    }
}

// endregion

// region: Direct checked conversion of marked values

// TryFromSexp / IntoR would let aliases bypass validation of conflicting policies.
macro_rules! strict_value {
    ($base:ty, $value:ty, $store:expr, $optional:path) => {
        impl TryFrom<SEXP> for Strict<Vec<$value>> {
            type Error = SexpError;

            #[inline]
            fn try_from(x: SEXP) -> Result<Self, Self::Error> {
                read_numbers::<$base, _>(x, $store).map(Strict)
            }
        }

        impl TryFrom<Strict<Vec<$value>>> for SEXP {
            type Error = SexpError;

            fn try_from(Strict(values): Strict<Vec<$value>>) -> Result<Self, Self::Error> {
                try_checked_elems_into_sexp::<$base>(values.into_iter().map($optional))
                    .map_err(BatchedErrors::into_element_error)
            }
        }

        impl TryFrom<SEXP> for Vec<Strict<$value>> {
            type Error = SexpError;

            fn try_from(sexp: SEXP) -> Result<Self, Self::Error> {
                Strict::<Vec<$value>>::try_from(sexp)
                    .map(|Strict(values)| values.into_iter().map(Strict).collect())
            }
        }

        impl TryFrom<Strict<$value>> for SEXP {
            type Error = SexpError;

            fn try_from(value: Strict<$value>) -> Result<Self, Self::Error> {
                let value = $optional(value.0);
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
                try_checked_elems_into_sexp::<$base>(values.into_iter().map(|v| $optional(v.0)))
                    .map_err(BatchedErrors::into_element_error)
            }
        }
    };
}

macro_rules! strict_values {
    ($t:ty) => {
        impl TryFrom<Strict<Vec<Vec<$t>>>> for SEXP {
            type Error = SexpError;

            fn try_from(Strict(rows): Strict<Vec<Vec<$t>>>) -> Result<Self, Self::Error> {
                try_checked_rows_into_sexp::<$t, _>(rows.into_iter().map(Some))
                    .map_err(BatchedErrors::into_element_error)
            }
        }

        impl TryFrom<Strict<Vec<Option<Vec<$t>>>>> for SEXP {
            type Error = SexpError;

            fn try_from(Strict(rows): Strict<Vec<Option<Vec<$t>>>>) -> Result<Self, Self::Error> {
                try_checked_rows_into_sexp::<$t, _>(rows.into_iter())
                    .map_err(BatchedErrors::into_element_error)
            }
        }

        impl TryFrom<SEXP> for Strict<$t> {
            type Error = SexpError;

            #[inline]
            fn try_from(x: SEXP) -> Result<Self, Self::Error> {
                read_number(x).map(Strict)
            }
        }

        impl TryFrom<SEXP> for Strict<Option<$t>> {
            type Error = SexpError;

            #[inline]
            fn try_from(x: SEXP) -> Result<Self, Self::Error> {
                read_optional_number(x).map(Strict)
            }
        }

        strict_value!($t, $t, std::convert::identity, Some);
        strict_value!($t, Option<$t>, Some, std::convert::identity);
    };
}

strict_values!(i64);
strict_values!(u64);
strict_values!(isize);
strict_values!(usize);

// endregion

#[cfg(test)]
mod tests;
