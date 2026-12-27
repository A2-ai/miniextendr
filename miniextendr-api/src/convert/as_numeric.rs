//! [`AsNumeric`] / [`AsNumericVec`]: a number argument read the way R's
//! `as.numeric()` reads it, from numbers, text, or factor labels. The reading
//! rules are documented on [`AsNumericVec`].

use crate::from_r::TryFromSexpCoerced;
use crate::from_r::{
    BatchedErrors, SexpError, SexpLengthError, SexpNaError, SexpTypeError, TryFromSexp,
    charsxp_to_cow_lossy, checked_is_factor, impl_option_try_from_sexp, map_strsxp_with,
    native_scalar_elt, try_charsxp_to_str,
};
use crate::gc_protect::OwnedProtect;
use crate::into_r::IntoR;
use crate::rvector::{Codec, Physical, Provider, Report};
use crate::unwind_protect::call_r_callback;
use crate::{IsNA, RLogical, SEXP, SEXPTYPE, SexpExt};
use crate::{RObject, RVector};

// region: Marker types

/// A numeric scalar read like R's `as.numeric()`: from a double, integer,
/// logical, character, or factor (by its labels) of length 1. `NA` of any
/// type is `None`. It reads a single element or factor label directly, without
/// collecting a vector or requiring contiguous storage.
///
/// It follows the same reading rules as [`AsNumericVec`], and also requires
/// length 1 ([`SexpError::Length`] otherwise). A value that is not a number
/// fails with `non-numeric value(s): "n/a" (element 1)`. Under
/// `#[miniextendr(no_na)]` it refuses the same values as the vector marker
/// (see [`AsNumericVec`], "`no_na`"), with `'x' must not be NA`.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::{miniextendr, AsNumeric};
///
/// #[miniextendr]
/// fn half(x: AsNumeric) -> Option<f64> {
///     x.0.map(|v| v / 2.0)
/// }
/// // R: half(3L)            → 1.5
/// //    half(" 1e3 ")       → 500
/// //    half(factor("10"))  → 5   (the label, not the code)
/// //    half(NA_character_) → NA
/// //    half("n/a")         → error: non-numeric value(s): "n/a" (element 1)
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AsNumeric(pub Option<f64>);

/// A numeric vector read like R's `as.numeric()`: from a double, integer,
/// logical, character, or factor (by its labels) vector. `NA` of any type is
/// `None`.
///
/// Data read from CSV files or spreadsheets often arrives as character, with
/// numbers mixed with tokens such as `"n/a"` or `"<0.1"`, or as a factor whose
/// labels are the numbers. This marker takes any of those, maps every kind of
/// `NA` to `None`, and names the values that are not numbers in one error.
///
/// # Reading rules
///
/// | R input | Result |
/// |---------|--------|
/// | double | as is; `NA_real_` → `None`, `NaN` stays `Some(NaN)` |
/// | integer, logical | widened to `f64`; `NA` → `None` |
/// | character | parsed as `as.numeric()` does (see below) |
/// | factor | each *label* (`levels(x)[x]`) parsed as character, never the codes; code `NA` → `None` |
/// | anything else (list, raw, complex, …) | [`SexpError::Type`] |
///
/// With ALTREP factor levels only referenced labels are fetched. Repeated
/// codes reuse the parsed number or rejection, including across code regions.
///
/// Character parsing follows R's `String2Real` (`RealFromString` in
/// `src/main/coerce.c`):
///
/// - `NA_character_` → `None`.
/// - A blank string (empty, or whitespace only) → `None`, as `as.numeric("")`
///   gives `NA` without a warning.
/// - The token `"NA"`, with blanks around it at most, → `None`. This follows
///   `scan()` / `type.convert()`, which read `"NA"` as missing;
///   `as.numeric("NA")` also gives `NA`, but with a coercion warning.
/// - Otherwise R's own `R_strtod` reads a number, and the rest of the string
///   must be blank. That accepts surrounding spaces, `"Inf"`, `"-inf"`,
///   `"Infinity"`, `"NaN"`, `"1e3"`, `"+.5"`, `"5."`, and hex such as `"0x1A"`
///   or `"0x1p3"`, exactly as the running R does.
/// - Anything else fails. All failures are collected and reported together:
///   `non-numeric value(s): "n/a", "<0.1" (elements 2, 5)`, with 1-based
///   element numbers and at most 10 values listed (the rest as `"; and N more"`).
///
/// # `no_na`
///
/// `#[miniextendr(no_na)]` refuses everything this marker reads as missing,
/// not only what R's `anyNA()` sees: the R guard refuses `NA` (and a numeric
/// `NaN`) before the call, and the C wrapper checks the converted value
/// after it, refusing `None` (the token `"NA"`, blank strings, factor labels
/// among those) and `NaN` (from the text `"NaN"` too). Both raise the same
/// `'x' must not contain NA` argument error. `NULL` given to an
/// `Option<AsNumericVec>` is still `None`, as not given. A type alias or a
/// `#[derive(TryFromSexp)]` newtype of the marker is checked the same way.
///
/// `Option<AsNumericVec>` (and `Option<AsNumeric>`) also accept `NULL` as
/// `None`.
///
/// # `IntoR`
///
/// The markers convert to R as their inner `Vec<Option<f64>>` /
/// `Option<f64>`: a double vector with `NA` for `None`, which the marker
/// reads back unchanged (`NaN` stays `Some(NaN)`, though a NaN carrying R's
/// NA payload reads back as `None`, as `R_IsNA` says), and `Option<marker>`
/// gives `NULL` for `None`. That is what lets a `#[miniextendr]` trait method
/// take a marker parameter: the trait's View converts each argument with
/// `IntoR` and the implementing side reads it back with `TryFromSexp`. A
/// `#[miniextendr]` function returning a marker gives the same R value as
/// returning `.0`; returning `.0` stays the idiom.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::{miniextendr, AsNumericVec};
///
/// #[miniextendr]
/// fn total(x: AsNumericVec) -> f64 {
///     x.0.into_iter().flatten().sum()
/// }
/// // R: total(c(" 1.5 ", "NA", "", "0x10")) → 17.5
/// //    total(factor(c("10", "2")))         → 12  (labels, not codes)
/// //    total(c("1", "n/a", "3", "4", "<0.1"))
/// //    → error: non-numeric value(s): "n/a", "<0.1" (elements 2, 5)
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AsNumericVec(pub Vec<Option<f64>>);

/// An owned vector of doubles read like [`AsNumericVec`] with `no_na`.
/// The reader writes directly to a `Vec<f64>` and refuses missing values
/// and NaNs during conversion. Positive and negative infinity are allowed.
///
/// The generated wrapper leaves the check of ordinary doubles, integers
/// and logicals to the reader. It still calls R's `anyNA` for classed
/// inputs and text. This preserves class methods and the priority of a
/// missing string over a nonnumeric one. Invalid numbers are reported
/// together before missing values introduced by parsing (blank strings,
/// `"NA"`, `"NaN"` and factor labels). Direct [`TryFromSexp`] calls perform
/// the conversion and reject missing values without running R methods.
///
/// ```ignore
/// use miniextendr_api::{AsDenseNumericVec, miniextendr};
///
/// #[miniextendr]
/// fn total(x: AsDenseNumericVec) -> f64 {
///     x.0.iter().sum()
/// }
/// // R: total(factor(c("10", "2"))) → 12
/// //    total(c("1", ""))           → error, 'x' must not contain NA
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AsDenseNumericVec(pub Vec<f64>);

impl TryFromSexp for AsDenseNumericVec {
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let mut missing = false;
        // A bad number also leaves a missing slot. Finish collecting the
        // conversion errors before testing the flag, as `no_na` does.
        let values = read_numeric_with::<f64, _>(sexp, |value| {
            let number = value.unwrap_or(f64::NAN);
            missing |= number.is_nan();
            number
        })?;
        if missing {
            return Err(SexpNaError {
                sexp_type: sexp.type_of(),
            }
            .into());
        }
        Ok(Self(values))
    }
}

impl TryFromSexp for AsNumericVec {
    type Error = SexpError;
    #[inline]
    fn __mx_has_na(&self) -> bool {
        self.0.iter().copied().any(refused_by_no_na)
    }

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        read_numeric::<f64>(sexp).map(AsNumericVec)
    }
}

impl TryFromSexp for AsNumeric {
    type Error = SexpError;
    #[inline]
    fn __mx_has_na(&self) -> bool {
        refused_by_no_na(self.0)
    }

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        // The type is checked before the length, so a length-1 list reports
        // its type rather than passing the length check.
        read_scalar::<f64>(sexp).map(AsNumeric)
    }
}

impl_option_try_from_sexp!(AsNumeric);
impl_option_try_from_sexp!(AsNumericVec);
impl_option_try_from_sexp!(AsDenseNumericVec);

/// Whether `#[miniextendr(no_na)]` refuses a value the markers read: `None`
/// (every kind of `NA`, the text `"NA"`, a blank string) and `NaN` (also read
/// from the text `"NaN"`), as R's `anyNA()` refuses a numeric `NaN`.
fn refused_by_no_na(value: Option<f64>) -> bool {
    value.is_none_or(f64::is_nan)
}
// endregion

// region: IntoR (the inner value)

// A marker converts to R as its inner value, which the marker reads back
// unchanged: `None` is `NA_real_` and `Some(NaN)` stays `NaN` (a NaN carrying
// R's NA payload, as from a plain `f64` argument given `NA_real_`, reads back
// as `None`). A trait's View passes a marker argument to the implementing
// method this way.

impl IntoR for AsNumeric {
    type Error = <Option<f64> as IntoR>::Error;
    const OUTLIVES_CALL: bool = true;
    #[inline]
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        self.0.try_into_sexp()
    }
    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        unsafe { self.0.try_into_sexp_unchecked() }
    }
    #[inline]
    fn into_sexp(self) -> SEXP {
        self.0.into_sexp()
    }
    #[inline]
    unsafe fn into_sexp_unchecked(self) -> SEXP {
        unsafe { self.0.into_sexp_unchecked() }
    }
}

impl IntoR for AsNumericVec {
    type Error = <Vec<Option<f64>> as IntoR>::Error;
    const OUTLIVES_CALL: bool = true;
    #[inline]
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        self.0.try_into_sexp()
    }
    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        unsafe { self.0.try_into_sexp_unchecked() }
    }
    #[inline]
    fn into_sexp(self) -> SEXP {
        self.0.into_sexp()
    }
    #[inline]
    unsafe fn into_sexp_unchecked(self) -> SEXP {
        unsafe { self.0.into_sexp_unchecked() }
    }
}

impl_option_into_r_null!(AsNumeric);
impl_option_into_r_null!(AsNumericVec);

impl IntoR for AsDenseNumericVec {
    type Error = <Vec<f64> as IntoR>::Error;
    const OUTLIVES_CALL: bool = true;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        self.0.try_into_sexp()
    }
}

impl_option_into_r_null!(AsDenseNumericVec);
// endregion

// region: SEXP dispatch

impl RObject {
    /// Read numbers lazily using the rules of [`AsNumericVec`], including
    /// R's numeric syntax, missing tokens and factor labels rather than codes.
    /// Input type errors are immediate; invalid values fail only when read.
    /// The result is a plain numeric vector, without the input's attributes.
    pub fn parse_numeric(&self) -> Result<RVector<Option<f64>>, SexpError> {
        RVector::try_from(&self.parsed::<f64>()?)
    }

    /// Read integers lazily using the rules of [`crate::AsIntegerVec`].
    /// NaN is missing; fractions and values outside the nonmissing R integer
    /// range (including `i32::MIN`) fail at the requested positions.
    pub fn parse_integer(&self) -> Result<RVector<Option<i32>>, SexpError> {
        RVector::try_from(&self.parsed::<i32>()?)
    }

    // Produce native slots first: the integer reader rejects i32::MIN, so
    // it never needs the double storage of general Option<i32> maps.
    fn parsed<T>(&self) -> Result<RVector<T>, SexpError>
    where
        T: ReadNumber + Physical + Codec<Raw = T>,
        RVector<T>: TryFromSexpCoerced,
    {
        let x = self.as_sexp();
        let actual = x.type_of();
        check_type::<T>(actual)?;
        if actual == SEXPTYPE::REALSXP && T::STORAGE == SEXPTYPE::INTSXP {
            return Ok(self.vector::<f64>()?.try_map(|v| {
                T::from_number(v)
                    .map(|value| value.unwrap_or(T::R_NA))
                    .map_err(|Refused| format!("{} value: {v}", T::REFUSED))
            }));
        }
        // SAFETY: self roots the integer input through the class check.
        let factor = actual == SEXPTYPE::INTSXP && unsafe { checked_is_factor(x)? };
        if !factor && actual != SEXPTYPE::STRSXP {
            return RVector::try_from_sexp_coerced(x);
        }

        // Keep the original levels even if a Length or Elt callback replaces
        // the attribute. Both dependencies must be visible to R and to the
        // borrow check, not captured by the Rust closure.
        let pair;
        let source = if factor {
            let levels = factor_levels(x)?;
            pair = unsafe { OwnedProtect::new(call_r_callback(|| SEXP::alloc_list(2))?) };
            pair.get().set_vector_elt(0, x);
            pair.get().set_vector_elt(1, levels.get());
            pair.get()
        } else {
            x
        };
        let len = unsafe { call_r_callback(|| x.len())? };
        let fill = move |source: SEXP, start: usize, dst: &mut [T], report: &mut Report<'_>| {
            let labels = if factor { source.vector_elt(1) } else { source };
            let label = |row: usize, code: Option<i32>| {
                let check = || {
                    let n = labels.len();
                    if let Some(code) = code {
                        level_index(code, n).ok_or_else(|| {
                            SexpError::InvalidValue(format!(
                                "malformed factor: code {code} is outside levels 1..={n}"
                            ))
                        })
                    } else if row < n {
                        Ok(row)
                    } else {
                        Err(SexpError::InvalidValue(
                            "vector shortened after admission".into(),
                        ))
                    }
                };
                with_label(labels, check, true, |ch| {
                    parse_charsxp::<T>(ch)
                        .map(|v| v.unwrap_or(T::R_NA))
                        .map_err(|Refused| {
                            // SAFETY: with_label retains this exact CHARSXP.
                            let text = unsafe { charsxp_to_cow_lossy(ch) };
                            SexpError::InvalidValue(format!("{} value: {text:?}", T::REFUSED))
                        })
                })?
                .map_err(SexpError::InvalidValue)?
            };
            if factor {
                // Repeated runs cost one parse. Retain neither an unbounded
                // table nor stale values between separate requests.
                let mut last = None;
                let read =
                    |i, code: Result<i32, SexpError>, slot: &mut T| match code.and_then(|code| {
                        if code.is_na() {
                            return Ok(T::R_NA);
                        }
                        if let Some((previous, value)) = last
                            && code == previous
                        {
                            return Ok(value);
                        }
                        let value = label(i, Some(code))?;
                        last = Some((code, value));
                        Ok(value)
                    }) {
                        Ok(v) => *slot = v,
                        Err(e) => report.push(i, e),
                    };
                // SAFETY: the pair roots the INTSXP. Visit its physical codes
                // over the admitted range, not a semantic integer conversion.
                unsafe { <i32 as Provider>::visit(source.vector_elt(0), start, dst, read) };
            } else {
                for (offset, slot) in dst.iter_mut().enumerate() {
                    let i = start + offset;
                    match label(i, None) {
                        Ok(v) => *slot = v,
                        Err(e) => report.push(i, e),
                    }
                }
            }
        };
        // SAFETY: self or pair roots the source until the map takes it over.
        Ok(unsafe { T::mapped(source, len, fill) })
    }
}

/// What a reading marker stores: `f64` for [`AsNumeric`], `i32` for
/// [`AsInteger`](super::AsInteger). The reader below is shared; only the step
/// from a number to the stored value, and the words of a refusal, differ.
pub(super) trait ReadNumber: Copy {
    /// The storage named when an input type is refused.
    const STORAGE: SEXPTYPE;
    /// What a refused value is called: `non-numeric value(s): ...`.
    const REFUSED: &'static str;
    /// The stored value of a number that is not `NA`: a double, a widened
    /// integer or logical, or parsed text. `Ok(None)` reads it as missing.
    fn from_number(value: f64) -> Result<Option<Self>, Refused>;
}

impl ReadNumber for f64 {
    const STORAGE: SEXPTYPE = SEXPTYPE::REALSXP;
    const REFUSED: &'static str = "non-numeric";
    #[inline]
    fn from_number(value: f64) -> Result<Option<Self>, Refused> {
        Ok(Some(value))
    }
}

/// A value the marker can't store: `as.numeric()` would turn it into `NA`
/// with a coercion warning (and, for an integer, `as.integer()` would also
/// truncate it).
pub(super) struct Refused;

/// Keep the compact list of offending values unless an unreadable element
/// needs its own explanation. Positions stay in input order in both cases.
#[derive(Default)]
struct Rejected {
    batch: BatchedErrors,
    mixed: Option<&'static str>,
}

impl Rejected {
    fn push(&mut self, i: usize, value: impl FnOnce() -> String) {
        self.batch.push(i, || match self.mixed {
            Some(what) => format!("{what} value(s): {:?}", value()),
            None => value(),
        });
    }

    fn read_error<T: ReadNumber>(&mut self, i: usize, reason: impl FnOnce() -> String) {
        if self.mixed.is_none() {
            self.batch.describe_values(T::REFUSED);
            self.mixed = Some(T::REFUSED);
        }
        self.batch.push(i, reason);
    }

    fn finish<T: ReadNumber, V>(self, values: V) -> Result<V, SexpError> {
        if self.batch.is_empty() {
            Ok(values)
        } else if self.mixed.is_some() {
            Err(self.batch.into_element_error())
        } else {
            Err(self.batch.into_value_error(T::REFUSED))
        }
    }
}

/// Refuse every SEXPTYPE the markers do not read, naming `T`'s storage as the
/// expected type.
fn check_type<T: ReadNumber>(actual: SEXPTYPE) -> Result<(), SexpError> {
    match actual {
        SEXPTYPE::REALSXP | SEXPTYPE::INTSXP | SEXPTYPE::LGLSXP | SEXPTYPE::STRSXP => Ok(()),
        _ => Err(SexpTypeError {
            expected: T::STORAGE,
            actual,
        }
        .into()),
    }
}

/// Read a scalar marker's value: an accepted type (checked before the length,
/// so a length-1 list reports its type) of length 1.
pub(super) fn read_scalar<T: ReadNumber>(sexp: SEXP) -> Result<Option<T>, SexpError> {
    let actual = sexp.type_of();
    check_type::<T>(actual)?;
    let mut rejected = Rejected::default();
    // SAFETY: the matching native accessor checks length before reading
    // element zero, including on an ALTREP with no data pointer.
    let value = match actual {
        SEXPTYPE::REALSXP => read_real(unsafe { native_scalar_elt(sexp)? }, 0, &mut rejected),
        SEXPTYPE::INTSXP => {
            let code = unsafe { native_scalar_elt::<i32>(sexp)? };
            if unsafe { checked_is_factor(sexp)? } {
                let levels = factor_levels(sexp)?;
                if code.is_na() {
                    None
                } else {
                    let label = || {
                        let n = levels.len();
                        level_index(code, n).ok_or_else(|| {
                            SexpError::InvalidValue(format!(
                                "malformed factor: code {code} at element 1 is outside levels 1..={n}"
                            ))
                        })
                    };
                    with_label(levels.get(), label, false, |ch| {
                        read_text(ch, 0, &mut rejected)
                    })?
                    .map_err(SexpError::InvalidValue)?
                }
            } else {
                read_integer(code)
            }
        }
        SEXPTYPE::LGLSXP => read_integer(unsafe { native_scalar_elt::<RLogical>(sexp)? }.to_i32()),
        // STRSXP: `check_type` admitted nothing else.
        _ => {
            let only = || match sexp.len() {
                1 => Ok(0),
                actual => Err(SexpLengthError {
                    expected: 1,
                    actual,
                }
                .into()),
            };
            with_label(sexp, only, false, |ch| read_text(ch, 0, &mut rejected))?
                .map_err(SexpError::InvalidValue)?
        }
    };
    rejected.finish::<T, _>(value)
}

/// Parse the element that `index` names, after it checked the length, with the
/// exact CHARSXP alive through the callback and parser. An indexed provider can
/// refuse one position; an actual R exit still unwinds the read.
fn with_label<U>(
    labels: SEXP,
    index: impl FnOnce() -> Result<usize, SexpError> + Copy,
    batch: bool,
    parse: impl FnOnce(SEXP) -> U,
) -> Result<Result<U, String>, SexpError> {
    let position = || index().map(|k| isize::try_from(k).expect("index fits in R_xlen_t"));
    if !labels.is_altrep() {
        return Ok(Ok(parse(labels.string_elt(position()?))));
    }
    // SAFETY: `index` checks its result against this character vector's
    // length. Both the vector and its returned child stay rooted across R.
    let scope = unsafe { crate::gc_protect::ProtectScope::new() };
    let label = unsafe {
        scope.protect_raw(labels);
        let slot = scope.protect_with_index(SEXP::nil());
        crate::unwind_protect::call_r_callback(|| {
            position().map(|k| crate::rvector::child(labels, k, batch).map(|value| slot.set(value)))
        })??
    };
    Ok(label.map(parse))
}

fn read_integer<T: ReadNumber>(v: i32) -> Option<T> {
    if v.is_na() {
        return None;
    }
    T::from_number(f64::from(v))
        .unwrap_or_else(|Refused| unreachable!("an R integer or logical is stored by every marker"))
}

fn read_real<T: ReadNumber>(v: f64, i: usize, rejected: &mut Rejected) -> Option<T> {
    if v.is_na() {
        return None;
    }
    T::from_number(v).unwrap_or_else(|Refused| {
        // As R prints it: at most 15 significant digits,
        // fixed unless scientific is shorter (`3.5`, `Inf`,
        // `2147483648`, `3e+10`, `1e-300`).
        rejected.push(i, || {
            if v.is_infinite() {
                return if v > 0.0 { "Inf" } else { "-Inf" }.to_string();
            }
            let sci = format!("{v:.14e}");
            let (mantissa, exp) = sci.split_once('e').expect("`{:e}` writes an exponent");
            let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
            let exp: i32 = exp.parse().expect("`{:e}` writes an integer exponent");
            let digits = mantissa.bytes().filter(u8::is_ascii_digit).count();
            let digits = i32::try_from(digits).expect("`{:.14e}` writes 15 digits");
            let decimals = usize::try_from(digits - 1 - exp).unwrap_or(0);
            let fixed = format!("{v:.decimals$}");
            let sign = if exp < 0 { '-' } else { '+' };
            let sci = format!("{mantissa}e{sign}{:02}", exp.unsigned_abs());
            if fixed.len() <= sci.len() { fixed } else { sci }
        });
        None
    })
}

fn read_text<T: ReadNumber>(charsxp: SEXP, i: usize, rejected: &mut Rejected) -> Option<T> {
    parse_charsxp::<T>(charsxp).unwrap_or_else(|Refused| {
        rejected.push(i, || unsafe { charsxp_to_cow_lossy(charsxp) }.into_owned());
        None
    })
}

/// Read any accepted input into `Vec<Option<T>>`, collecting every refused
/// element into one error.
pub(super) fn read_numeric<T: ReadNumber>(sexp: SEXP) -> Result<Vec<Option<T>>, SexpError> {
    read_numeric_with(sexp, std::convert::identity)
}

/// Choose the destination element while decoding, so a dense consumer
/// allocates only its final vector. Every marker shares the label parser
/// and the same batched failure path.
fn read_numeric_with<T: ReadNumber, U>(
    sexp: SEXP,
    mut store: impl FnMut(Option<T>) -> U,
) -> Result<Vec<U>, SexpError> {
    let actual = sexp.type_of();
    check_type::<T>(actual)?;
    let mut rejected = Rejected::default();
    let values = match actual {
        SEXPTYPE::REALSXP => read_native(sexp, |values: &[f64], out, _| {
            let start = out.len();
            out.extend(
                values
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| store(read_real(v, start + i, &mut rejected))),
            );
            Ok(())
        })?,
        // SAFETY: this is a live INTSXP argument.
        SEXPTYPE::INTSXP if unsafe { checked_is_factor(sexp)? } => {
            use std::collections::hash_map::{Entry, HashMap};

            let levels = factor_levels(sexp)?;
            let lazy = levels.is_altrep();
            let n = if lazy {
                // SAFETY: the guard keeps this levels vector alive across callbacks.
                unsafe { crate::unwind_protect::call_r_callback(|| levels.len())? }
            } else {
                levels.len()
            };
            let mut dense = None;
            let mut sparse = HashMap::new();
            read_native(sexp, |codes: &[i32], out, rows| {
                // Only build a table if it can save parses over reading one
                // ordinary label per row. Compare with the whole input, not
                // this block. Lazy levels can run R code: cache by code only.
                if !lazy && n < rows && dense.is_none() {
                    dense = Some(map_strsxp_with(levels.get(), |ch, _| {
                        Ok(parse_charsxp::<T>(ch))
                    })?);
                }
                for &code in codes {
                    let i = out.len();
                    let value = if code.is_na() {
                        None
                    } else if let Some(k) = level_index(code, n) {
                        if let Some(parsed) = &dense {
                            parsed[k].as_ref().copied().unwrap_or_else(|Refused| {
                                rejected.push(i, || {
                                    let ch = levels.string_elt(
                                        isize::try_from(k)
                                            .expect("a level index is below an R length"),
                                    );
                                    unsafe { charsxp_to_cow_lossy(ch) }.into_owned()
                                });
                                None
                            })
                        } else if !lazy {
                            read_text(
                                levels.string_elt(isize::try_from(k).unwrap()),
                                i,
                                &mut rejected,
                            )
                        } else {
                            let cached = match sparse.entry(code) {
                                Entry::Occupied(entry) => entry.into_mut(),
                                Entry::Vacant(entry) => {
                                    entry.insert(with_label(
                                        levels.get(),
                                        || Ok(k),
                                        true,
                                        |ch| {
                                            parse_charsxp::<T>(ch).map_err(|Refused| {
                                                // SAFETY: the refused non-NA label is still rooted.
                                                unsafe { charsxp_to_cow_lossy(ch) }.into_owned()
                                            })
                                        },
                                    )?)
                                }
                            };
                            match cached {
                                Ok(Ok(v)) => *v,
                                Ok(Err(label)) => {
                                    rejected.push(i, || label.clone());
                                    None
                                }
                                Err(reason) => {
                                    rejected.read_error::<T>(i, || reason.clone());
                                    None
                                }
                            }
                        }
                    } else {
                        rejected.read_error::<T>(i, || {
                            format!("malformed factor: code {code} is outside levels 1..={n}")
                        });
                        None
                    };
                    out.push(store(value));
                }
                Ok(())
            })?
        }
        SEXPTYPE::INTSXP => read_native(sexp, |values: &[i32], out, _| {
            out.extend(values.iter().map(|&v| store(read_integer(v))));
            Ok(())
        })?,
        SEXPTYPE::LGLSXP => read_native(sexp, |values: &[RLogical], out, _| {
            out.extend(values.iter().map(|v| store(read_integer(v.to_i32()))));
            Ok(())
        })?,
        // A lazy string provider can reject one row without invalidating the rest.
        _ if sexp.is_altrep() => {
            // SAFETY: the live STRSXP argument, on R's thread.
            let scope = unsafe { crate::gc_protect::ProtectScope::new() };
            let children = crate::from_r::LazyChildren::open(&scope, sexp)?;
            let mut out = Vec::with_capacity(children.len());
            children.visit(|i, child| {
                let value = match child {
                    Ok(charsxp) => read_text(charsxp, i, &mut rejected),
                    Err(reason) => {
                        rejected.read_error::<T>(i, || reason);
                        None
                    }
                };
                out.push(store(value));
            })?;
            out
        }
        _ => map_strsxp_with(sexp, |charsxp, i| {
            Ok(store(read_text(charsxp, i, &mut rejected)))
        })?,
    };
    rejected.finish::<T, _>(values)
}

/// Read an ordinary native vector in place, or request bounded regions
/// from an ALTREP that may supply elements without a data pointer. R can
/// signal from either callback. Keep the output outside each callback so
/// its Rust owner unwinds before R resumes the error.
fn read_native<T: crate::RNativeType, U>(
    sexp: SEXP,
    mut append: impl FnMut(&[T], &mut Vec<U>, usize) -> Result<(), SexpError>,
) -> Result<Vec<U>, SexpError> {
    assert_eq!(sexp.type_of(), T::SEXP_TYPE);
    if !sexp.is_altrep() {
        // SAFETY: the caller dispatched on T's native storage, and the
        // ordinary vector stays rooted for the conversion.
        let values = unsafe { sexp.as_slice::<T>() };
        let mut out = Vec::with_capacity(values.len());
        append(values, &mut out, values.len())?;
        return Ok(out);
    }

    // SAFETY: root the source across callback dispatch. Only the plain
    // length and a pointer into initialized stack storage cross the bridge.
    let _root = unsafe { crate::gc_protect::OwnedProtect::new(sexp) };
    let n = unsafe { crate::unwind_protect::call_r_callback(|| sexp.xlength())? };
    let mut out = Vec::with_capacity(n.unsigned_abs());
    const BLOCK: crate::R_xlen_t = 1024;
    let mut scratch = [T::R_NA; BLOCK.unsigned_abs()];
    let mut start = 0;
    while start < n {
        let wanted = (n - start).min(BLOCK);
        let buf = scratch.as_mut_ptr();
        // SAFETY: the region fits the buffer and the receiver's type and
        // length are fixed for the duration of this read.
        let got = unsafe {
            crate::unwind_protect::call_r_callback(|| T::get_region(sexp, start, wanted, buf))?
        };
        if !(1..=wanted).contains(&got) {
            return Err(SexpError::InvalidValue(format!(
                "ALTREP numeric reader returned {got} values for a request of {wanted}"
            )));
        }
        append(&scratch[..got.unsigned_abs()], &mut out, n.unsigned_abs())?;
        start += got;
    }
    Ok(out)
}

fn factor_levels(sexp: SEXP) -> Result<OwnedProtect, SexpError> {
    let levels = sexp.get_levels();
    if levels.type_of() != SEXPTYPE::STRSXP {
        return Err(SexpError::InvalidValue(
            "malformed factor: levels are not a character vector".to_string(),
        ));
    }
    // SAFETY: the live factor still traces these levels. A later length, code
    // or label callback may detach them and run GC before the next lookup.
    Ok(unsafe { OwnedProtect::new(levels) })
}

/// Convert a nonmissing R factor code to a zero-based level index.
fn level_index(code: i32, n: usize) -> Option<usize> {
    usize::try_from(code)
        .ok()?
        .checked_sub(1)
        .filter(|&k| k < n)
}

// endregion

// region: String parsing (R's `String2Real`)

/// Read one CHARSXP the way `as.numeric()` parses it, then store the number
/// as `T`.
fn parse_charsxp<T: ReadNumber>(charsxp: SEXP) -> Result<Option<T>, Refused> {
    if charsxp == SEXP::na_string() {
        return Ok(None);
    }
    // A string marked as bytes (or one that is not valid UTF-8) is not a
    // number, as `as.numeric()` reads it: R gives `NA` with a coercion warning.
    // SAFETY: a non-NA CHARSXP; its data, or R's UTF-8 translation of it, is
    // NUL-terminated, which is what `parse_nul_terminated` needs.
    let text = unsafe { try_charsxp_to_str(charsxp) }.map_err(|_| Refused)?;
    match unsafe { parse_nul_terminated(text) }? {
        Some(value) => T::from_number(value),
        None => Ok(None),
    }
}

/// Parse `s` as R's `RealFromString` does, plus the `"NA"` token.
///
/// # Safety
///
/// The byte after `s` must be NUL (R's `CHAR()` data is), because `R_strtod`
/// reads a C string.
unsafe fn parse_nul_terminated(s: &str) -> Result<Option<f64>, Refused> {
    // Also covers `""`, whose `as_ptr()` would not point at R's data.
    if is_blank(s) || is_na_token(s) {
        return Ok(None);
    }
    let start = s.as_ptr().cast::<std::os::raw::c_char>();
    let mut end: *mut std::os::raw::c_char = std::ptr::null_mut();
    // SAFETY: `start` is a NUL-terminated C string (caller contract).
    // `R_strtod` allocates nothing and never signals an R condition.
    let value = unsafe { crate::sys::R_strtod(start, &mut end) };
    // SAFETY: `R_strtod` leaves `end` inside `s` (it stops at or before the NUL).
    let consumed = unsafe { end.cast_const().offset_from(start) };
    let rest_blank = usize::try_from(consumed)
        .ok()
        .and_then(|n| s.as_bytes().get(n..))
        .is_some_and(rest_is_blank);
    if rest_blank {
        Ok(Some(value))
    } else {
        Err(Refused)
    }
}

/// Whether `c` counts as blank for R's `isBlankString`, which uses `iswspace`
/// in a UTF-8 locale: Unicode whitespace except NEL (U+0085) and the no-break
/// spaces U+00A0, U+2007 and U+202F, which neither glibc nor macOS classes as
/// space.
fn is_blank_char(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\u{0085}' | '\u{00A0}' | '\u{2007}' | '\u{202F}')
}

/// R's `isBlankString`: empty, or only blank characters.
fn is_blank(s: &str) -> bool {
    s.chars().all(is_blank_char)
}

/// The missing-value token `"NA"`, with blanks around it at most.
fn is_na_token(s: &str) -> bool {
    s.trim_matches(is_blank_char) == "NA"
}

/// Whether the bytes `R_strtod` left unread are blank. They follow an ASCII
/// prefix of a valid UTF-8 string, so a failed UTF-8 check only happens for a
/// split multi-byte character, which is not blank either.
fn rest_is_blank(rest: &[u8]) -> bool {
    std::str::from_utf8(rest).is_ok_and(is_blank)
}
// endregion

#[cfg(test)]
mod tests;
