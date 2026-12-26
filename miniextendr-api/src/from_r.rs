#![allow(rustdoc::private_intra_doc_links)]
//! Conversions from R SEXP to Rust types.
//!
//! This module provides [`TryFromSexp`] implementations for converting R values to Rust types:
//!
//! | R Type | Rust Type | Access Method |
//! |--------|-----------|---------------|
//! | INTSXP (non-factor) | `i32`, `&[i32]` | `INTEGER_ELT(x, 0)` / `DATAPTR_RO` |
//! | REALSXP | `f64`, `&[f64]` | `REAL_ELT(x, 0)` / `DATAPTR_RO` |
//! | LGLSXP | `RLogical`, `&[RLogical]` | `LOGICAL_ELT(x, 0)` / `DATAPTR_RO` |
//! | RAWSXP | `u8`, `&[u8]` | `RAW_ELT(x, 0)` / `DATAPTR_RO` |
//! | CPLXSXP | `Rcomplex`, `&[Rcomplex]` | `COMPLEX_ELT(x, 0)` / `DATAPTR_RO` |
//!
//! A scalar reads its one element through [`native_scalar_elt`], so an ALTREP
//! that supplies elements without a data pointer converts; an integer
//! conversion first refuses a factor ([`refuse_factor`]).
//! | STRSXP | `&str`, `String` | `STRING_ELT()` + encoding-aware UTF-8 extraction |
//!
//! # Submodules
//!
//! | Module | Contents |
//! |--------|----------|
//! | [`logical`] | `Rboolean`.string_elt(`bool`, `Option<bool>` |
//! | [`coerced_scalars`] | Multi-source numeric scalars (`i8`..`usize`) + large integers (`i64`, `u64`) |
//! | [`references`] | Borrowed views: `&T`, `&mut T`, `&[T]`, `Vec<&T>` |
//! | [`strings`] | `&str`, `String`, `char` from STRSXP |
//! | [`na_vectors`] | `Vec<Option<T>>`, `Box<[Option<T>]>` with NA awareness |
//! | [`collections`] | `HashMap`, `BTreeMap`, `HashSet`, `BTreeSet` |
//! | [`cow_and_paths`] | `Cow<[T]>`, `PathBuf`, `OsString`, string sets |
//!
//! `i128` and `u128` have no R type to match: they read decimal text or whole
//! numbers, see [`exact_numbers`](crate::exact_numbers).
//!
//! # Choosing the right inbound conversion
//!
//! [`TryFromSexp`] is the strict inbound path: it returns `Result<T, SexpError>`
//! and rejects mismatched [`SEXPTYPE`]s outright (no silent coercion). When you
//! need to *accept* arguments coming from multiple R native types, reach for
//! the [`crate::coerce::Coerce`] / [`crate::coerce::TryCoerce`] traits instead
//! — those are the looser inbound path and the entry point for the multi-source
//! scalars handled in [`coerced_scalars`].
//!
//! The strict-vs-lax pairing for *outbound* conversion lives on
//! [`crate::into_r::IntoR`] (lax, default) vs [`crate::strict`] (`#[miniextendr(strict)]`).
//! There is intentionally no `TryFromSexpStrict` trait — inbound is already
//! strict-by-default because it returns `Result`.
//!
//! # Access and thread safety
//!
//! [`TryFromSexp::try_from_sexp`] requires [`access::RawReadable`]. Owned
//! implementations use [`owned_sexp!`](crate::owned_sexp). Borrow with
//! [`TryFromRoot`] when a [`Root`](crate::Root) keeps the input alive.
//! Generated wrappers check the lifetimes of all borrowed leaves and
//! preflight conflicting native arguments before building references.
//!
//! [`TryFromSexp::try_from_sexp_unchecked`] additionally requires R's main
//! thread. Calling from that thread alone supplies no lifetime or alias proof.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::altrep_traits::NA_REAL;
use crate::coerce::TryCoerce;
use crate::{IsNA, RLogical, SEXP, SEXPTYPE, SexpExt};

/// [`any_na`] for generated code: the C wrapper's check of a `NonNa<T>`
/// argument before its conversion, which also covers a `.Call()` that skips
/// the R wrapper's `!anyNA()` guard.
#[doc(hidden)]
#[inline]
pub fn __mx_any_na(sexp: SEXP) -> bool {
    any_na(sexp)
}

/// Whether R's `anyNA(sexp)` is `TRUE`: the check `no_na`'s R guard makes,
/// done in Rust on an argument that the guard does not cover (see
/// [`TryFromSexp::__mx_input_has_na`]).
///
/// It follows R's rules (`anyNA` / `is.na` in `src/main/coerce.c`). A double
/// or complex value counts when it is `NaN` (`ISNAN`, so `NaN` counts as well
/// as `NA`). A logical or integer counts when it is `NA_INTEGER`, and a string
/// when it is `NA_STRING`. Raw vectors and `NULL` never count. A list counts
/// when one of its elements is a length-1 atomic `NA` (`anyNA()` is not
/// recursive by default), and a data frame when one of its columns counts
/// (`anyNA.data.frame`). Any other type (an external pointer, an environment,
/// ...) holds no `NA`. A classed value is read by its type. The one gap is a
/// class with its own `is.na()` method, such as `POSIXlt`.
///
/// Ask ALTREP classes for their no-NA hint before reading their values.
/// Native vectors without an exposed buffer are scanned in bounded regions.
pub(crate) fn any_na(sexp: SEXP) -> bool {
    if !sexp.is_vector() {
        return false;
    }
    let n = sexp.xlength();
    if sexp.is_data_frame() {
        return (0..n).any(|i| any_na(sexp.vector_elt(i)));
    }
    if n == 0 {
        return false;
    }
    let ty = sexp.type_of();
    if sexp.is_altrep() {
        // SAFETY: each accessor matches the rooted argument's storage type.
        let no_na = unsafe {
            match ty {
                SEXPTYPE::LGLSXP => crate::sys::LOGICAL_NO_NA(sexp),
                SEXPTYPE::INTSXP => crate::sys::INTEGER_NO_NA(sexp),
                SEXPTYPE::REALSXP => crate::sys::REAL_NO_NA(sexp),
                SEXPTYPE::STRSXP => crate::sys::STRING_NO_NA(sexp),
                _ => 0,
            }
        };
        if no_na == 1 {
            return false;
        }
    }
    // SAFETY: the positive length and element types match this live argument.
    match ty {
        SEXPTYPE::LGLSXP => unsafe { native_any::<RLogical>(sexp, n, |v| v.is_na()) },
        SEXPTYPE::INTSXP => unsafe { native_any(sexp, n, i32::is_na) },
        SEXPTYPE::REALSXP => unsafe { native_any::<f64>(sexp, n, |v| v.is_nan()) },
        SEXPTYPE::CPLXSXP => unsafe {
            native_any::<crate::Rcomplex>(sexp, n, |v| v.r.is_nan() || v.i.is_nan())
        },
        SEXPTYPE::STRSXP => (0..n).any(|i| sexp.string_elt(i).is_na_string()),
        SEXPTYPE::VECSXP => (0..n).any(|i| {
            let elt = sexp.vector_elt(i);
            elt.is_vector_atomic() && elt.len() == 1 && any_na(elt)
        }),
        _ => false,
    }
}

/// Scan a nonempty rooted vector of type `T` without forcing materialization.
/// The predicate only inspects its argument and must not call R.
unsafe fn native_any<T: crate::RNativeType>(
    sexp: SEXP,
    n: isize,
    matches: impl Fn(&T) -> bool,
) -> bool {
    let ptr = unsafe { T::dataptr_or_null(sexp) };
    if !ptr.is_null() {
        let values = unsafe { std::slice::from_raw_parts(ptr, n.unsigned_abs()) };
        return values.iter().any(matches);
    }
    let mut buffer = [T::R_NA; 256];
    let mut start = 0;
    while start < n {
        let wanted = (n - start).min(256);
        let got = unsafe { T::get_region(sexp, start, wanted, buffer.as_mut_ptr()) };
        if !(1..=wanted).contains(&got) {
            // A class that supplies no usable region can still implement Elt.
            return (start..n).any(|i| matches(&T::elt(sexp, i)));
        }
        if buffer[..got.unsigned_abs()].iter().any(&matches) {
            return true;
        }
        start += got;
    }
    false
}

// region: CHARSXP to string conversion

/// Why a string marked with R's `bytes` encoding is refused: its bytes are
/// not text in any encoding, so it has no Rust `str`. Worded as the reason of
/// an argument error (`'x' must be a single string: marked as bytes, not
/// text`), and of each element of a batched one (`marked as bytes, not text
/// (elements 2, 4)`).
pub(crate) const BYTES_REASON: &str = "marked as bytes, not text";

/// Why a string whose own bytes are not valid UTF-8 is refused: a UTF-8 string,
/// or a native one R reads without translation (any native string in a UTF-8
/// session).
pub(crate) const INVALID_UTF8_REASON: &str = "not valid UTF-8";

/// Read a CHARSXP as Rust text, translating it to UTF-8 when its encoding
/// requires.
///
/// UTF-8 strings, ASCII strings and native strings in a UTF-8 session borrow
/// directly from the CHARSXP via `R_CHAR` + `LENGTH`. Latin-1 strings, and
/// native non-ASCII strings in a session whose locale isn't UTF-8, use
/// `Rf_translateCharUTF8`; that buffer lives on R's memory stack for the
/// enclosing `.Call`. The first native translation of the session queues a
/// warning (`encoding::warn_native_translation`).
///
/// A string marked with R's `bytes` encoding is not text, and a string read
/// without translation whose bytes are not valid UTF-8 has no `str`: both are
/// an [`SexpError::InvalidValue`] ([`BYTES_REASON`], [`INVALID_UTF8_REASON`]),
/// which an argument conversion reports as an argument error. Every caller
/// that returns a `Result` reads strings through this;
/// [`charsxp_to_str_or_panic`] is for the few that cannot.
///
/// # Safety
///
/// - `charsxp` must be a valid CHARSXP (not NA_STRING, not null).
/// - The returned `&str` is only valid as long as R doesn't GC the CHARSXP,
///   and, for a translated string, until the enclosing `.Call` returns.
#[inline]
pub(crate) unsafe fn try_charsxp_to_str(charsxp: SEXP) -> Result<&'static str, SexpError> {
    unsafe {
        let encoding = crate::sys::Rf_getCharCE(charsxp);
        let text = utf8_text(encoding, charsxp.r_char(), charsxp.len(), || {
            crate::sys::Rf_translateCharUTF8(charsxp)
        })?;
        text.warn_if_native();
        Ok(text.as_str())
    }
}

/// Unchecked version of [`try_charsxp_to_str`] (skips R thread checks on R
/// API calls).
#[inline]
pub(crate) unsafe fn try_charsxp_to_str_unchecked(
    charsxp: SEXP,
) -> Result<&'static str, SexpError> {
    unsafe {
        let encoding = crate::sys::Rf_getCharCE_unchecked(charsxp);
        let text = utf8_text(
            encoding,
            charsxp.r_char_unchecked(),
            charsxp.len_unchecked(),
            || crate::sys::Rf_translateCharUTF8_unchecked(charsxp),
        )?;
        text.warn_if_native();
        Ok(text.as_str())
    }
}

/// Where a CHARSXP's UTF-8 text lives.
enum Utf8Text {
    /// The CHARSXP's own bytes: UTF-8-marked, ASCII, or native in a UTF-8
    /// session.
    Own(&'static str),
    /// R's translation, in a buffer on R's memory stack until the enclosing
    /// `.Call` returns. `native` when the string was unmarked (in the
    /// session's encoding) rather than marked Latin-1.
    Translated { text: &'static str, native: bool },
}

impl Utf8Text {
    #[inline]
    fn as_str(&self) -> &'static str {
        match *self {
            Utf8Text::Own(text) | Utf8Text::Translated { text, .. } => text,
        }
    }

    #[inline]
    fn warn_if_native(&self) {
        if let Utf8Text::Translated { native: true, .. } = self {
            crate::encoding::warn_native_translation();
        }
    }
}

/// A CHARSXP's text as UTF-8, given its encoding mark, its bytes and R's
/// `translateCharUTF8`.
///
/// R's translation returns the CHARSXP's own bytes when none is needed:
/// UTF-8 or ASCII strings, and native strings while the session's locale is
/// UTF-8 (R reads its current locale, so `Sys.setlocale()` is followed). The
/// bytes are then borrowed and validated ([`INVALID_UTF8_REASON`]). A string
/// marked as bytes is refused ([`BYTES_REASON`]) before `translate` runs,
/// because `Rf_translateCharUTF8` raises an R error for it.
///
/// # Safety
///
/// `own` / `len` are the CHARSXP's `R_CHAR` and `LENGTH`; `translate` returns
/// its `Rf_translateCharUTF8`.
#[inline]
unsafe fn utf8_text(
    encoding: crate::cetype_t,
    own: *const std::os::raw::c_char,
    len: usize,
    translate: impl FnOnce() -> *const std::os::raw::c_char,
) -> Result<Utf8Text, SexpError> {
    unsafe {
        match encoding {
            crate::cetype_t::CE_UTF8 => return charsxp_utf8_bytes(own, len).map(Utf8Text::Own),
            crate::cetype_t::CE_BYTES => return Err(bytes_refusal()),
            _ => {}
        }
        let utf8 = translate();
        if std::ptr::eq(utf8, own) {
            return charsxp_utf8_bytes(own, len).map(Utf8Text::Own);
        }
        Ok(Utf8Text::Translated {
            text: translated_charsxp_to_str(utf8),
            native: matches!(encoding, crate::cetype_t::CE_NATIVE),
        })
    }
}

/// [`try_charsxp_to_str`] as a `Cow`.
///
/// Strings whose bytes are their UTF-8 text borrow directly from R. Strings
/// that require encoding translation become owned Rust strings so the
/// translated buffer cannot be invalidated independently of the returned
/// value.
#[inline]
pub(crate) unsafe fn try_charsxp_to_cow(
    charsxp: SEXP,
) -> Result<std::borrow::Cow<'static, str>, SexpError> {
    unsafe {
        let encoding = crate::sys::Rf_getCharCE(charsxp);
        let text = utf8_text(encoding, charsxp.r_char(), charsxp.len(), || {
            crate::sys::Rf_translateCharUTF8(charsxp)
        })?;
        text.warn_if_native();
        Ok(match text {
            Utf8Text::Own(text) => std::borrow::Cow::Borrowed(text),
            Utf8Text::Translated { text, .. } => std::borrow::Cow::Owned(text.to_owned()),
        })
    }
}

/// [`try_charsxp_to_str`] for a caller that has no `Result` to return: an
/// accessor that returns `Option<&str>`, a symbol's print name. **Panics**
/// with the refusal's reason on a string marked as bytes or one that is not
/// valid UTF-8; a caller that returns a `Result` uses [`try_charsxp_to_str`].
///
/// # Safety
///
/// As [`try_charsxp_to_str`].
#[inline]
pub(crate) unsafe fn charsxp_to_str_or_panic(charsxp: SEXP) -> &'static str {
    unsafe { try_charsxp_to_str(charsxp) }.unwrap_or_else(|e| refuse_text(&e))
}

/// [`try_charsxp_to_cow`] for a caller that has no `Result` to return.
/// **Panics** as [`charsxp_to_str_or_panic`] does.
///
/// # Safety
///
/// As [`try_charsxp_to_str`].
#[inline]
pub(crate) unsafe fn charsxp_to_cow_or_panic(charsxp: SEXP) -> std::borrow::Cow<'static, str> {
    unsafe { try_charsxp_to_cow(charsxp) }.unwrap_or_else(|e| refuse_text(&e))
}

/// Borrow directly from a CHARSXP whose bytes are its UTF-8 text, for a caller
/// that has no `Result` to return.
///
/// Unlike [`try_charsxp_to_str`], this never returns R's temporary translation
/// buffer. Use it for views whose borrow may be tied to the source STRSXP
/// rather than merely to the enclosing `.Call`. **Panics** on a string that
/// needs translation (Latin-1, or native non-ASCII in a session whose locale
/// isn't UTF-8), and as [`charsxp_to_str_or_panic`] does.
#[inline]
pub(crate) unsafe fn charsxp_to_borrowed_str_or_panic(charsxp: SEXP) -> &'static str {
    unsafe {
        let encoding = crate::sys::Rf_getCharCE(charsxp);
        match utf8_text(encoding, charsxp.r_char(), charsxp.len(), || {
            crate::sys::Rf_translateCharUTF8(charsxp)
        })
        .unwrap_or_else(|e| refuse_text(&e))
        {
            Utf8Text::Own(text) => text,
            Utf8Text::Translated { .. } => panic!(
                "cannot borrow an R string that needs translation to UTF-8 (Latin-1, or native \
                 in a session whose locale isn't UTF-8); use Cow<str> or String to translate it"
            ),
        }
    }
}

/// Read a CHARSXP as text whatever it holds, for a read that must not fail
/// (a name in a message, a class attribute): as [`try_charsxp_to_str`], except
/// that a string marked as bytes, or one whose bytes are not valid UTF-8, is
/// decoded lossily (`U+FFFD` for each invalid sequence) instead of refused.
///
/// # Safety
///
/// As [`try_charsxp_to_str`].
#[inline]
pub(crate) unsafe fn charsxp_to_cow_lossy(charsxp: SEXP) -> std::borrow::Cow<'static, str> {
    unsafe {
        match try_charsxp_to_str(charsxp) {
            Ok(text) => std::borrow::Cow::Borrowed(text),
            Err(_) => {
                String::from_utf8_lossy(r_slice(charsxp.r_char().cast::<u8>(), charsxp.len()))
            }
        }
    }
}

/// The error for a string marked as bytes ([`BYTES_REASON`]).
fn bytes_refusal() -> SexpError {
    SexpError::InvalidValue(BYTES_REASON.to_string())
}

/// The error of a name that [`try_charsxp_to_str`] refused, for the element at
/// 0-based `index`: `the name of element 3 is marked as bytes, not text`.
pub(crate) fn name_refusal(index: usize, error: &SexpError) -> SexpError {
    SexpError::InvalidValue(format!(
        "the name of element {} is {}",
        index + 1,
        error.r_reason(false)
    ))
}

/// The panic of a `*_or_panic` read, with the refusal's reason.
#[cold]
fn refuse_text(error: &SexpError) -> ! {
    panic!(
        "cannot read an R string as Rust text: {}",
        error.r_reason(false)
    )
}

#[inline]
unsafe fn charsxp_utf8_bytes(
    ptr: *const std::os::raw::c_char,
    len: usize,
) -> Result<&'static str, SexpError> {
    let bytes = unsafe { r_slice(ptr.cast::<u8>(), len) };
    std::str::from_utf8(bytes).map_err(|_| SexpError::InvalidValue(INVALID_UTF8_REASON.to_string()))
}

#[inline]
unsafe fn translated_charsxp_to_str(ptr: *const std::os::raw::c_char) -> &'static str {
    assert!(!ptr.is_null(), "R returned a null UTF-8 translation");
    unsafe { std::ffi::CStr::from_ptr(ptr) }
        .to_str()
        .expect("R string translation produced invalid UTF-8")
}

/// Convert CHARSXP to an owned, lossy `String`.
///
/// NA/null-defensive: returns `None` for `NA_character_`, `R_NilValue`, or a
/// null SEXP. Text is read as [`charsxp_to_cow_lossy`] reads it: Latin-1 is
/// translated, and only a string marked as bytes or one that is not valid
/// UTF-8 is decoded lossily (`U+FFFD`) rather than rejected. Unlike
/// [`try_charsxp_to_str`] (the hot path for argument conversions), this is for
/// defensive reads of *arbitrary* R objects — S4 class attributes,
/// `geterrmessage()` output, vctrs field names, `tzone` attributes — where
/// the CHARSXP's origin and encoding aren't guaranteed.
///
/// # Safety
///
/// `charsxp` must be a valid SEXP. It may be `R_NilValue` or a null SEXP
/// (both map to `None`); if it is neither of those and not `NA_character_`,
/// it must actually be a CHARSXP.
#[inline]
pub(crate) unsafe fn charsxp_to_string_lossy(charsxp: SEXP) -> Option<String> {
    if charsxp.is_null_or_nil() || charsxp.is_na_string() {
        return None;
    }
    Some(unsafe { charsxp_to_cow_lossy(charsxp) }.into_owned())
}

/// Create a slice from an R data pointer, handling the zero-length case.
///
/// R returns a sentinel pointer (`0x1`) instead of null for empty vectors
/// (e.g., `LOGICAL(integer(0))` → `0x1`). Rust 1.93+ validates pointer
/// alignment in `slice::from_raw_parts` even for `len == 0`, so passing
/// R's sentinel directly causes a precondition-check abort.
///
/// This helper returns an empty slice for `len == 0` without touching the pointer.
///
/// # Safety
///
/// If `len > 0`, `ptr` must satisfy the requirements of [`std::slice::from_raw_parts`].
#[inline(always)]
pub(crate) unsafe fn r_slice<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(ptr, len) }
    }
}

/// Mutable version of [`r_slice`] for `from_raw_parts_mut`.
///
/// # Safety
///
/// If `len > 0`, `ptr` must satisfy the requirements of [`std::slice::from_raw_parts_mut`],
/// which include initialized elements: never pass a fresh `Rf_allocVector` payload.
#[inline(always)]
pub(crate) unsafe fn r_slice_mut<'a, T>(ptr: *mut T, len: usize) -> &'a mut [T] {
    if len == 0 {
        &mut []
    } else {
        unsafe { std::slice::from_raw_parts_mut(ptr, len) }
    }
}

#[derive(Debug, Clone, Copy)]
/// Error describing an unexpected R `SEXPTYPE`.
pub struct SexpTypeError {
    /// Expected R type.
    pub expected: SEXPTYPE,
    /// Actual R type encountered.
    pub actual: SEXPTYPE,
}

impl std::fmt::Display for SexpTypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "type mismatch: expected {:?}, got {:?}",
            self.expected, self.actual
        )
    }
}

impl std::error::Error for SexpTypeError {}

#[derive(Debug, Clone, Copy)]
/// Error describing a value that is not the kind of R object a conversion
/// reads, where that kind is a class rather than a `SEXPTYPE` (a data frame
/// is a list with a class).
pub struct SexpClassError {
    /// What the value should have been, in R terms, with its article:
    /// `"a data frame"`.
    pub expected: &'static str,
    /// Actual R type encountered.
    pub actual: SEXPTYPE,
}

impl std::fmt::Display for SexpClassError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "class mismatch: expected {}, got {:?}",
            self.expected, self.actual
        )
    }
}

impl std::error::Error for SexpClassError {}

#[derive(Debug, Clone, Copy)]
/// Error describing an unexpected R object length.
pub struct SexpLengthError {
    /// Required length.
    pub expected: usize,
    /// Actual length encountered.
    pub actual: usize,
}

impl std::fmt::Display for SexpLengthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "length mismatch: expected {}, got {}",
            self.expected, self.actual
        )
    }
}

impl std::error::Error for SexpLengthError {}

#[derive(Debug, Clone, Copy)]
/// Error for NA values in conversions that require non-missing values.
pub struct SexpNaError {
    /// R type where an NA was found.
    pub sexp_type: SEXPTYPE,
}

impl std::fmt::Display for SexpNaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unexpected NA value in {:?}", self.sexp_type)
    }
}

impl std::error::Error for SexpNaError {}

#[derive(Debug, Clone)]
/// Unified conversion error when decoding an R `SEXP`.
pub enum SexpError {
    /// `SEXPTYPE` did not match the expected one.
    Type(SexpTypeError),
    /// The value is not the kind of R object this conversion reads, where
    /// that kind is a class (a data frame is a list with a class), not a
    /// `SEXPTYPE`.
    Class(SexpClassError),
    /// Length did not match the expected one.
    Length(SexpLengthError),
    /// Missing value encountered where disallowed.
    Na(SexpNaError),
    /// Value is syntactically valid but semantically invalid (e.g. parse error).
    InvalidValue(String),
    /// A failed vector, list, tuple or row conversion. The message on
    /// `error` lists at most ten failures. All positions are available in
    /// `index`, numbered from one as in R.
    Elements {
        /// The aggregate reason, including a check's classes and fields.
        error: Box<SexpError>,
        /// Every failing position in input order.
        index: Vec<usize>,
    },
    /// An entry of a named list failed to convert. The message names the
    /// entry: `entry 'rate': expected numeric, got character`.
    Entry {
        /// The entry's name in the list.
        name: String,
        /// Why its value was refused.
        error: Box<SexpError>,
    },
    /// A required field was missing from a named list.
    MissingField(String),
    /// A named list has duplicate non-empty names.
    DuplicateName(String),
    /// A `match_arg` choice did not match (from `#[derive(MatchArg)]`'s
    /// `TryFromSexp`), kept whole so the argument error names the choices.
    MatchArg(crate::match_arg::MatchArgError),
    /// A value a check refused with its own message, classes and fields,
    /// typically a [`TryFromSexpElement::check_sexp`](crate::TryFromSexpElement::check_sexp)
    /// (`#[try_from_sexp(validate = ...)]`). Any
    /// [`RConditionData`](crate::condition::RConditionData) type, an
    /// [`RError`](crate::condition::RError) or a `#[derive(RCondition)]`
    /// type, converts into it with `?`.
    ///
    /// As an argument error it keeps the parameter context: the message is
    /// `'<p>' must be <expected>: <the RError's message>`, the classes come
    /// before the crate's `conversion_error_class`, the fields are spliced in
    /// next to `e$param` and `e$rust_type`, and the call is the wrapper's
    /// ([`RError::without_call`](crate::condition::RError::without_call) has
    /// no effect here, as for any argument error). Inside an `Either` it is
    /// reported, classes and fields included, whenever the other arm refused
    /// the kind of value.
    Condition(crate::condition::RError),
    /// Failed to convert to `Either<L, R>` - both branches failed.
    ///
    /// Contains the errors from attempting both conversions, so the argument
    /// error can word them for R (see [`SexpError::r_reason`]).
    #[cfg(feature = "either")]
    EitherConversion {
        /// Error from attempting to convert to the Left type
        left_error: Box<SexpError>,
        /// Error from attempting to convert to the Right type
        right_error: Box<SexpError>,
    },
}

impl SexpTypeError {
    /// The reason of this type error in R terms (#1591): `got character`, or
    /// `expected integer, got character` when `expected_known` is `false`
    /// (nothing before the reason says what the value should be). The type
    /// names are [`sexptype_name`](crate::typed_list::sexptype_name)'s
    /// (`numeric` for a double, `list`, `NULL`, ...), not SEXPTYPE names.
    ///
    /// A pairlist where a list was expected says how to fix it: `got
    /// pairlist, convert it with as.list()`. R's `is.list()` is `TRUE` for a
    /// pairlist, but a list conversion refuses one (#1866).
    pub(crate) fn r_reason(self, expected_known: bool) -> String {
        let got = crate::typed_list::sexptype_name(self.actual);
        let hint = if self.expected == SEXPTYPE::VECSXP && self.actual == SEXPTYPE::LISTSXP {
            ", convert it with as.list()"
        } else {
            ""
        };
        if expected_known {
            format!("got {got}{hint}")
        } else {
            format!(
                "expected {}, got {got}{hint}",
                crate::typed_list::sexptype_name(self.expected)
            )
        }
    }
}

impl SexpClassError {
    /// The reason of this class error in R terms: `got list`, or
    /// `expected a data frame, got list` when `expected_known` is `false`.
    pub(crate) fn r_reason(&self, expected_known: bool) -> String {
        let got = crate::typed_list::sexptype_name(self.actual);
        if expected_known {
            format!("got {got}")
        } else {
            format!("expected {}, got {got}", self.expected)
        }
    }
}

impl SexpLengthError {
    /// The reason of this length error in R terms: `got length 2`, or
    /// `expected length 1, got length 2` when `expected_known` is `false`.
    pub(crate) fn r_reason(&self, expected_known: bool) -> String {
        if expected_known {
            format!("got length {}", self.actual)
        } else {
            format!(
                "expected length {}, got length {}",
                self.expected, self.actual
            )
        }
    }
}

/// What one arm of an `Either` expected, when the value was not of that arm's
/// kind at all (see [`SexpError::kind_mismatch`]).
#[cfg(feature = "either")]
enum KindExpected {
    /// A kind in R terms: `numeric`, `a data frame`, or the joined
    /// expectation of a nested `Either`.
    Noun(String),
    /// A `match_arg` choice, which reads only a string or factor: the
    /// type's choices and aliases, whose listed ones the expectation names
    /// after the choices.
    Choices(
        &'static [&'static str],
        &'static [crate::match_arg::MatchArgAlias],
    ),
}

#[cfg(feature = "either")]
impl KindExpected {
    /// The expectation of an `Either` over this arm (left) and `right`:
    /// `numeric or a data frame`, `one of "a", "b", or numeric`,
    /// `numeric or one of "a", "b"`, and one `one of` over two choice lists
    /// (and their aliases).
    fn join(&self, right: &KindExpected) -> String {
        use crate::match_arg::choice_expectation;
        match (self, right) {
            (KindExpected::Noun(l), KindExpected::Noun(r)) if l == r => l.clone(),
            (KindExpected::Noun(l), KindExpected::Noun(r)) => format!("{l} or {r}"),
            (KindExpected::Choices(l, aliases), KindExpected::Noun(r)) => {
                choice_expectation(l, aliases, false, &format!(", or {r}"))
            }
            (KindExpected::Noun(l), KindExpected::Choices(r, aliases)) => {
                format!("{l} or {}", choice_expectation(r, aliases, false, ""))
            }
            (KindExpected::Choices(l, l_aliases), KindExpected::Choices(r, r_aliases)) => {
                let mut both: Vec<&str> = l.to_vec();
                both.extend(r.iter().filter(|c| !l.contains(c)));
                let mut aliases = l_aliases.to_vec();
                aliases.extend(
                    r_aliases
                        .iter()
                        .filter(|a| !l_aliases.iter().any(|seen| seen.alias == a.alias)),
                );
                choice_expectation(&both, &aliases, false, "")
            }
        }
    }

    /// This expectation on its own: the noun, or `one of "a", "b"`.
    fn text(&self) -> String {
        match self {
            KindExpected::Noun(noun) => noun.clone(),
            KindExpected::Choices(choices, aliases) => {
                crate::match_arg::choice_expectation(choices, aliases, false, "")
            }
        }
    }
}

/// What one side of an `Either` parameter accepts, as the generated wrapper
/// knows it, for [`either_expectation`]. Not public API.
#[cfg(feature = "either")]
#[doc(hidden)]
pub enum ExpectedArm<'a> {
    /// The macro's text for a type it knows (`a single number`).
    Known(&'a str),
    /// A type the macro does not know: what its
    /// [`TryFromSexp::R_EXPECTATION`] declares, else what the arm's own
    /// error says it expected, else `noun`, the arm's `@param` noun (the
    /// type's name in code format for a type without an R name).
    Opaque {
        /// `<T as TryFromSexp>::R_EXPECTATION`.
        declared: Option<&'a str>,
        /// The fallback name of the arm.
        noun: &'a str,
    },
    /// An `Option<T>` or `Result<T, ()>` arm: `NULL or <T>`.
    Nullable(&'a ExpectedArm<'a>),
    /// A nested `Either`, matched with the two sides of its error.
    Either(&'a ExpectedArm<'a>, &'a ExpectedArm<'a>),
}

#[cfg(feature = "either")]
impl ExpectedArm<'_> {
    /// This side's expectation against the error it gave, and whether
    /// anything but a fallback noun named it.
    fn resolve(&self, error: &SexpError) -> Option<(KindExpected, bool)> {
        match self {
            ExpectedArm::Known(text)
            | ExpectedArm::Opaque {
                declared: Some(text),
                ..
            } => Some((KindExpected::Noun((*text).to_string()), true)),
            ExpectedArm::Opaque {
                declared: None,
                noun,
            } => Some(match error.arm_expectation() {
                Some(expected) => (expected, true),
                None => (KindExpected::Noun((*noun).to_string()), false),
            }),
            ExpectedArm::Nullable(inner) => inner.resolve(error).map(|(expected, known)| {
                (
                    KindExpected::Noun(format!("NULL or {}", expected.text())),
                    known,
                )
            }),
            ExpectedArm::Either(left, right) => {
                let SexpError::EitherConversion {
                    left_error,
                    right_error,
                } = error
                else {
                    return None;
                };
                let (l, l_known) = left.resolve(left_error)?;
                let (r, r_known) = right.resolve(right_error)?;
                Some((KindExpected::Noun(l.join(&r)), l_known || r_known))
            }
        }
    }
}

/// Internal: the expectation of an `Either` parameter whose conversion failed
/// with `error`, from what the wrapper knows of each side (`arms`), for
/// `'<p>' must be <expected>: <reason>`. Not public API.
///
/// Each side says what its type accepts whatever the input, so the text stays
/// the same for every failure of the parameter: `a single number or a data
/// frame` for `Either<Dose, DataFrame>`, where `Dose` is a
/// `#[derive(TryFromSexp)]` newtype of `AsNumeric`. A side whose type says
/// nothing is named by its own error when that knows (`numeric` for a type
/// error, the choices of a `match_arg` enum), else by its fallback noun. `None`
/// when no side is named by more than that noun: the wrapper then reports
/// `invalid '<p>' argument`.
#[cfg(feature = "either")]
#[doc(hidden)]
pub fn either_expectation(error: &SexpError, arms: &ExpectedArm<'_>) -> Option<String> {
    match arms.resolve(error)? {
        (expected, true) => Some(expected.text()),
        (_, false) => None,
    }
}

impl SexpError {
    /// What the value should have been, in R terms, when the error itself
    /// knows and the argument's Rust type does not tell the macro (#1594): a
    /// `match_arg` choice (`one of "fast", "slow"`), a class (`a data
    /// frame`), or an `Either` whose arms both refused the kind of value
    /// (`one of "fast", "slow", or numeric`). The generated wrapper then
    /// writes `'<p>' must be <this>: <reason>` instead of
    /// `invalid '<p>' argument: <reason>`. A type error alone gives none: the
    /// `SEXPTYPE` it expected is the storage the conversion reads, which for
    /// an opaque type need not be all it accepts.
    pub(crate) fn r_expectation(&self) -> Option<String> {
        match self {
            SexpError::MatchArg(e) => Some(e.expectation()),
            SexpError::Class(e) => Some(e.expected.to_string()),
            #[cfg(feature = "either")]
            SexpError::EitherConversion {
                left_error,
                right_error,
            } => both_kind_mismatches(left_error, right_error).map(|(expected, _)| expected),
            _ => None,
        }
    }

    /// What this error expected and the value's `SEXPTYPE`, when it means the
    /// value was not of the conversion's kind at all: a type error, a class
    /// error, a `match_arg` refusal of a value that is not a string or factor,
    /// or an `Either` whose arms both mean that. `None` when the value was of
    /// the right kind and failed later (length, NA, value, a choice that did
    /// not match).
    #[cfg(feature = "either")]
    fn kind_mismatch(&self) -> Option<(KindExpected, SEXPTYPE)> {
        match self {
            SexpError::Type(e) => Some((
                KindExpected::Noun(crate::typed_list::sexptype_name(e.expected)),
                e.actual,
            )),
            SexpError::Class(e) => Some((KindExpected::Noun(e.expected.to_string()), e.actual)),
            SexpError::MatchArg(crate::match_arg::MatchArgError::InvalidType {
                actual,
                choices,
                aliases,
            }) => Some((KindExpected::Choices(choices, aliases), *actual)),
            SexpError::EitherConversion {
                left_error,
                right_error,
            } => both_kind_mismatches(left_error, right_error)
                .map(|(expected, actual)| (KindExpected::Noun(expected), actual)),
            _ => None,
        }
    }

    /// What this error says one `Either` side expected, whether or not the
    /// value was of that side's kind: the kind it refused ([`Self::kind_mismatch`]),
    /// or the choices of a `match_arg` refusal that got further (a string
    /// that matched no choice). `None` for an error that names no
    /// expectation (length, NA, an invalid value).
    #[cfg(feature = "either")]
    fn arm_expectation(&self) -> Option<KindExpected> {
        match self {
            SexpError::MatchArg(e) => Some(KindExpected::Choices(e.choices(), e.aliases())),
            _ => self.kind_mismatch().map(|(expected, _)| expected),
        }
    }

    /// The reason of this conversion error in R terms, the text after
    /// `'<p>' must be <expected>: ` in an argument error (#1591). `Display`
    /// is written for the package author (SEXPTYPE names, `invalid value: `);
    /// this says what was wrong with the value:
    ///
    /// | error | `expected_known` | reason |
    /// |-------|------------------|--------|
    /// | type | yes | `got character` |
    /// | type | no | `expected integer, got character` |
    /// | class | yes | `got list` |
    /// | class | no | `expected a data frame, got list` |
    /// | length | yes | `got length 2` |
    /// | length | no | `expected length 1, got length 2` |
    /// | NA | either | `NA is not allowed` |
    /// | invalid value | either | the value's own text, without `invalid value: ` |
    /// | list entry | either | `entry 'x': expected numeric, got character` |
    /// | missing field / duplicate name | either | `missing field 'x'` / `duplicate name 'x'` |
    /// | `match_arg` | yes | `got "zzz"`, `got numeric`, `got length 2`, `NA is not allowed` |
    /// | `match_arg` | no | `expected one of "a", "b", got "zzz"` |
    /// | a check's refusal ([`SexpError::Condition`]) | either | its own message |
    /// | `Either` | either | see below |
    ///
    /// `expected_known` says whether the text before the reason already
    /// states what the value should be (`'x' must be a single integer`); the
    /// reason then does not repeat it. A per-element reason inside a batched
    /// message is worded with `expected_known = false`.
    ///
    /// Both branches of an `Either` failed. A type or class error, or a
    /// `match_arg` refusal of a value that is not a string or factor, means
    /// the value was not of that branch's kind at all; any other error means
    /// it was, and failed later (length, NA, value), which is the more useful
    /// reason. So: when both branches refused the kind, one reason for the
    /// value's type (`got numeric`, or `expected integer or character, got
    /// numeric`, `expected one of "a", "b", or numeric, got logical`); when
    /// exactly one did, the other branch's reason; otherwise both branches'
    /// reasons, once if they agree, else joined with `; `.
    pub fn r_reason(&self, expected_known: bool) -> String {
        match self {
            SexpError::Type(e) => e.r_reason(expected_known),
            SexpError::Class(e) => e.r_reason(expected_known),
            SexpError::Length(e) => e.r_reason(expected_known),
            SexpError::Na(_) => "NA is not allowed".to_string(),
            SexpError::InvalidValue(msg) => msg.clone(),
            SexpError::Elements { error, .. } => error.r_reason(expected_known),
            SexpError::Entry { name, error } => {
                format!("entry '{name}': {}", error.r_reason(false))
            }
            SexpError::MissingField(name) => format!("missing field '{name}'"),
            SexpError::DuplicateName(name) => format!("duplicate name '{name}'"),
            SexpError::MatchArg(e) => e.r_reason(expected_known),
            SexpError::Condition(e) => e.message_str().to_string(),
            #[cfg(feature = "either")]
            SexpError::EitherConversion {
                left_error,
                right_error,
            } => {
                let (l, r) = (left_error.as_ref(), right_error.as_ref());
                if let Some((expected, actual)) = both_kind_mismatches(l, r) {
                    let got = crate::typed_list::sexptype_name(actual);
                    if expected_known {
                        format!("got {got}")
                    } else {
                        format!("expected {expected}, got {got}")
                    }
                } else if l.kind_mismatch().is_some() {
                    r.r_reason(expected_known)
                } else if r.kind_mismatch().is_some() {
                    l.r_reason(expected_known)
                } else {
                    let (l, r) = (l.r_reason(expected_known), r.r_reason(expected_known));
                    if l == r { l } else { format!("{l}; {r}") }
                }
            }
        }
    }

    /// The refusal of an object whose class says it is no number (R's
    /// `is.numeric()` is not `TRUE`): `got an object of class "Date"`. The
    /// frame entry's check and the strict readers share it.
    pub(crate) fn object_of_class(object: SEXP) -> Self {
        match <Vec<String>>::try_from_sexp(object.get_class()) {
            Ok(classes) => {
                let classes: Vec<_> = classes.iter().map(|c| format!("\"{c}\"")).collect();
                SexpError::InvalidValue(format!("got an object of class {}", classes.join(", ")))
            }
            Err(error) => error,
        }
    }

    /// The one-based positions to report on the R condition. A nested
    /// collection reports its outer positions. An Either can fail on
    /// distinct elements in both arms of the same input.
    pub(crate) fn element_indices(&self) -> std::borrow::Cow<'_, [usize]> {
        use std::borrow::Cow;
        match self {
            Self::Elements { index, .. } => Cow::Borrowed(index),
            Self::MatchArg(e) => Cow::Borrowed(e.element_indices()),
            #[cfg(feature = "either")]
            Self::EitherConversion {
                left_error,
                right_error,
            } => {
                let left = left_error.element_indices();
                let right = right_error.element_indices();
                if left.is_empty() {
                    return right;
                }
                if right.is_empty() {
                    return left;
                }
                let mut both = left.into_owned();
                both.extend_from_slice(&right);
                both.sort_unstable();
                both.dedup();
                Cow::Owned(both)
            }
            _ => Cow::Borrowed(&[]),
        }
    }

    /// The [`SexpError::Condition`] refusals whose reasons
    /// [`r_reason`](Self::r_reason) reports, left arm first: the error itself
    /// when it is one, and inside an `Either` the refusals of the arm (or
    /// arms) whose reason is reported. Their classes and fields go on the
    /// argument error.
    pub(crate) fn reported_conditions(&self) -> Vec<&crate::condition::RError> {
        match self {
            SexpError::Condition(e) => vec![e],
            SexpError::Elements { error, .. } | SexpError::Entry { error, .. } => {
                error.reported_conditions()
            }
            #[cfg(feature = "either")]
            SexpError::EitherConversion {
                left_error,
                right_error,
            } => {
                let (l, r) = (left_error.as_ref(), right_error.as_ref());
                if both_kind_mismatches(l, r).is_some() {
                    Vec::new()
                } else if l.kind_mismatch().is_some() {
                    r.reported_conditions()
                } else if r.kind_mismatch().is_some() {
                    l.reported_conditions()
                } else {
                    let mut both = l.reported_conditions();
                    both.extend(r.reported_conditions());
                    both
                }
            }
            _ => Vec::new(),
        }
    }
}

/// The joined expectation of an `Either` whose two branches both refused the
/// kind of value, with the value's `SEXPTYPE`; `None` if either branch got
/// further (see [`SexpError::r_reason`]).
#[cfg(feature = "either")]
fn both_kind_mismatches(left: &SexpError, right: &SexpError) -> Option<(String, SEXPTYPE)> {
    let (l, actual) = left.kind_mismatch()?;
    let (r, _) = right.kind_mismatch()?;
    Some((l.join(&r), actual))
}

impl std::fmt::Display for SexpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SexpError::Type(e) => write!(f, "{}", e),
            SexpError::Class(e) => write!(f, "{}", e),
            SexpError::Length(e) => write!(f, "{}", e),
            SexpError::Na(e) => write!(f, "{}", e),
            SexpError::Elements { error, .. } => write!(f, "{error}"),
            SexpError::InvalidValue(msg) => write!(f, "invalid value: {}", msg),
            // R words for the reason: this is the error a function returns to
            // R for a list it reads itself.
            SexpError::Entry { .. } => f.write_str(&self.r_reason(false)),
            SexpError::MissingField(name) => write!(f, "missing field: {}", name),
            SexpError::DuplicateName(name) => write!(f, "duplicate name in list: {:?}", name),
            SexpError::MatchArg(e) => write!(f, "{}", e),
            SexpError::Condition(e) => write!(f, "{}", e),
            #[cfg(feature = "either")]
            SexpError::EitherConversion {
                left_error,
                right_error,
            } => write!(
                f,
                "failed to convert to Either: Left failed ({}), Right failed ({})",
                left_error, right_error
            ),
        }
    }
}

impl std::error::Error for SexpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        // `Display` already prints the whole error a variant holds. As a source
        // it would print again, as a `caused by:` line, in an `RError` made
        // from this error with `?`. What that error was caused by is new.
        match self {
            SexpError::Elements { error, .. } => error.source(),
            SexpError::MatchArg(e) => e.source(),
            _ => None,
        }
    }
}

impl From<SexpTypeError> for SexpError {
    fn from(e: SexpTypeError) -> Self {
        SexpError::Type(e)
    }
}

impl From<SexpClassError> for SexpError {
    fn from(e: SexpClassError) -> Self {
        SexpError::Class(e)
    }
}

impl From<SexpLengthError> for SexpError {
    fn from(e: SexpLengthError) -> Self {
        SexpError::Length(e)
    }
}

impl From<SexpNaError> for SexpError {
    fn from(e: SexpNaError) -> Self {
        SexpError::Na(e)
    }
}

/// A plain message is a refusal with that message and no classes, as
/// [`RError::new`](crate::condition::RError::new) gives: a
/// `#[try_from_sexp(validate = check)]` function can return
/// `Result<(), &'static str>` (#1947).
impl From<&str> for SexpError {
    fn from(message: &str) -> Self {
        SexpError::Condition(crate::condition::RError::new(message))
    }
}

/// A plain message is a refusal with that message and no classes; see
/// `From<&str>`.
impl From<String> for SexpError {
    fn from(message: String) -> Self {
        SexpError::Condition(crate::condition::RError::new(message))
    }
}

pub mod borrow;
pub use borrow::NativeBorrow;

#[doc(hidden)]
pub mod prepared;

/// TryFrom-style trait for converting SEXP to Rust types.
///
/// Inbound counterpart of [`crate::into_r::IntoR`]. Strict by construction
/// (returns `Result`) — for a looser, multi-source coercion path use
/// [`crate::coerce::Coerce`] / [`crate::coerce::TryCoerce`].
///
/// # Examples
///
/// ```no_run
/// use miniextendr_api::SEXP;
/// use miniextendr_api::from_r::TryFromSexp;
///
/// fn example(sexp: SEXP) {
///     let value: i32 = TryFromSexp::try_from_sexp(sexp).unwrap();
///     let text: String = TryFromSexp::try_from_sexp(sexp).unwrap();
/// }
/// ```
pub trait TryFromSexp: Sized {
    /// Whether this conversion can read a bare SEXP. Use
    /// [`owned_sexp!`](crate::owned_sexp) for an owned result.
    type Access: access::Mode;

    /// Native vector storage retained by this conversion, if any.
    ///
    /// Generated wrappers use this before conversion to reject aliased mutable
    /// borrows. Owned and custom object conversions default to no native borrow.
    /// Conversions that retain native references must describe their leaf and
    /// forward this metadata and the inner conversion's
    /// [`Access`](Self::Access) through their containers. A newtype's
    /// `#[derive(TryFromSexp)]` does both.
    const NATIVE_BORROW: Option<NativeBorrow> = None;

    /// Whether this conversion accepts only character input: every value it
    /// converts, other than `NULL` (and the plain `NA` an optional string
    /// reads as `None`, #2305), is a character vector or a factor.
    ///
    /// `#[miniextendr]` reads it for choice parameters (`match_arg` /
    /// `choices`) typed `Either<T, R>`. Their R wrapper sends all character
    /// and factor input to the choice `T`, so an `R` with
    /// `CHARACTER_ONLY = true` could receive at most `NULL`, and the macro
    /// rejects the signature at compile time.
    ///
    /// Defaults to `false`, which is always safe: the check is skipped. Set it
    /// to `true` in an implementation that reads only strings or factors, and
    /// forward it (`<Inner as TryFromSexp>::CHARACTER_ONLY`) in one that
    /// delegates to another conversion. Do not set it on a type that also
    /// converts numbers, logicals or lists: that would reject valid
    /// parameters.
    ///
    /// The built-in string and factor conversions (including the types given
    /// [`try_from_sexp_via_str_parse!`](crate::try_from_sexp_via_str_parse),
    /// such as uuid, url, regex and num-bigint), `#[derive(MatchArg)]` and
    /// `#[derive(RFactor)]` set it. `Option<T>`, `Vec<T>`, `Box<[T]>`,
    /// [`Missing<T>`](crate::Missing) and `#[derive(TryFromSexp)]` newtypes
    /// forward it. [`AsCharacter`](crate::AsCharacter) leaves it `false`,
    /// since it also converts numbers.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use miniextendr_api::SEXP;
    /// use miniextendr_api::from_r::{SexpError, TryFromSexp};
    ///
    /// pub struct Username(String);
    ///
    /// impl TryFromSexp for Username {
    ///     miniextendr_api::owned_sexp!();
    ///     type Error = SexpError;
    ///     const CHARACTER_ONLY: bool = <String as TryFromSexp>::CHARACTER_ONLY;
    ///
    ///     fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
    ///         String::try_from_sexp(sexp).map(Username)
    ///     }
    /// }
    /// ```
    const CHARACTER_ONLY: bool = false;

    /// What an R argument must be, as a phrase after `'<name>' must be`.
    ///
    /// Use R terms and include any required length, such as `a single string`
    /// or `a list of length 2`. The conversion error supplies the reason after
    /// the colon. For example, a type mismatch adds `got integer` and a length
    /// mismatch adds `got length 3`. Leave this as `None` when the error must
    /// state its own expectation, such as a set of choices.
    ///
    /// The wrapper consults this constant on failure when it has no wording
    /// for the parameter or an `Either` arm. With `None` it asks the error,
    /// falling back to `invalid '<name>' argument` or the arm's parameter
    /// description. The constant changes neither conversion nor R-side checks.
    /// A derived newtype inherits its inner type's wording. Its vectors use
    /// the corresponding inner **vector** conversion's expectation.
    ///
    /// ```
    /// use miniextendr_api::{SEXP, TryFromSexp};
    /// use miniextendr_api::from_r::SexpError;
    ///
    /// struct Label(String);
    ///
    /// impl TryFromSexp for Label {
    ///     miniextendr_api::owned_sexp!();
    ///     type Error = SexpError;
    ///     const R_EXPECTATION: Option<&'static str> = Some("a single string");
    ///
    ///     fn try_from_sexp(x: SEXP) -> Result<Self, SexpError> {
    ///         String::try_from_sexp(x).map(Label)
    ///     }
    /// }
    ///
    /// assert_eq!(Label::R_EXPECTATION, Some("a single string"));
    /// ```
    const R_EXPECTATION: Option<&'static str> = None;

    /// The error type returned when conversion fails.
    type Error;

    /// Attempt to convert an R SEXP to this Rust type.
    ///
    /// In debug builds, may assert that we're on R's main thread.
    /// Only available when the result contains no references into the
    /// input. For borrowed values use [`TryFromRoot`].
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error>
    where
        Self::Access: access::RawReadable;

    /// Convert within a checked call or on behalf of an owned conversion.
    ///
    /// # Safety
    /// For borrowed results, keep the exact R storage rooted and stable
    /// for the whole borrow. Check all conflicting arguments before
    /// forming references and limit their lifetimes to the checked scope.
    #[doc(hidden)]
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error>;

    /// Convert from SEXP without thread safety checks.
    ///
    /// # Safety
    ///
    /// Must meet [`Self::__mx_read`] requirements and run on R's main thread. This still
    /// calls the checked version by default, but implementations may
    /// skip thread assertions for performance.
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        unsafe { Self::__mx_read(sexp) }
    }

    /// Convert with a scope able to retain uncached ALTREP elements.
    /// Custom reference converters keep their existing behavior by default.
    ///
    /// # Safety
    /// R's main thread. Any R-backed references in the result must be narrowed
    /// to the lifetime of `root`; this hook does not change `Self`'s lifetime.
    #[doc(hidden)]
    unsafe fn __mx_try_from_rooted(root: crate::Root<'_>) -> Result<Self, Self::Error> {
        unsafe { Self::__mx_read(root.get()) }
    }

    /// Run this conversion up to the point where it would build a native
    /// reference, for a generated wrapper whose alias check must learn which
    /// arm of an `Either` the conversion takes (#1504, see [`prepared`]).
    ///
    /// The default runs a conversion with no `NATIVE_BORROW` now and keeps
    /// its result, value or error. A borrowing conversion stays
    /// [`Undecided`](prepared::Prepared::Undecided): only building its
    /// reference could tell whether it succeeds, so the check takes all it
    /// may borrow and it converts after the check. The native slice and
    /// scalar references validate without building one, `Either` picks its
    /// arm, and the types that wrap one conversion (`Option<Either<..>>`,
    /// `Missing`, `Result<_, ()>`, `Nullable`, `#[derive(TryFromSexp)]`
    /// newtypes) forward it, with [`__mx_materialize`](Self::__mx_materialize).
    /// Tuples and maps, including those inside lists, prepare each child
    /// under the call root so their selected inputs survive until the call.
    /// Runs on R's main thread inside the wrapper's unwind protection; the
    /// argument is rooted by the call. Not public API.
    ///
    /// # Safety
    /// Keep the argument rooted for this call and describe every deferred
    /// borrow before constructing references.
    #[doc(hidden)]
    unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> prepared::Prepared<'call, Self>
    where
        Self: 'call,
    {
        let sexp = root.get();
        if Self::NATIVE_BORROW.is_none() {
            prepared::Prepared::from_result(unsafe { Self::__mx_read(sexp) })
        } else {
            prepared::Prepared::Undecided(Self::NATIVE_BORROW)
        }
    }

    /// Build the value a preparation deferred, after the alias check: follow
    /// `arms` through each `Either` down to the borrowing conversion. An
    /// override of [`__mx_prepare`](Self::__mx_prepare) that wraps another
    /// type's preparation must forward this to that type. The default
    /// converts. Not public API.
    ///
    /// # Safety
    /// Meet the storage and borrowing requirements of [`Self::__mx_read`].
    #[doc(hidden)]
    #[inline]
    unsafe fn __mx_materialize(sexp: SEXP, arms: prepared::Arms) -> Result<Self, Self::Error> {
        let _ = arms;
        unsafe { Self::__mx_read(sexp) }
    }

    /// Whether the converted argument holds a value `#[miniextendr(no_na)]`
    /// refuses after the conversion.
    ///
    /// The default is `false`, because `no_na`'s R guard (`!anyNA(x)`) already
    /// refuses R's `NA` before the conversion runs. The reading markers
    /// (`AsNumeric*`, `AsInteger*`, `AsCharacter*`) override it: they read more inputs as
    /// missing than `anyNA()` sees (the text `"NA"`, blank strings, a factor
    /// `NA` level, ...). The layers a marker can sit in (`Option`, `Missing`,
    /// the named-list maps, `Result<T, ()>`, `Either`, `#[derive(TryFromSexp)]`
    /// newtypes) forward it, so a type alias or a newtype of a marker is
    /// checked too. The generated C wrapper calls it on the value of every
    /// `no_na` parameter that has the R guard.
    #[doc(hidden)]
    #[inline]
    fn __mx_has_na(&self) -> bool {
        false
    }

    /// Whether `#[miniextendr(no_na)]` refuses this converted argument, read
    /// from `input` (the R value it converted from), when no R guard ran.
    ///
    /// An `Either` parameter gets no `!anyNA(x)` guard: one test on the whole
    /// argument is wrong for an arm with its own reading of `NA`, such as a
    /// data frame whose cells may be missing. Its C wrapper calls this instead
    /// of [`__mx_has_na`](Self::__mx_has_na). The default makes the guard's
    /// check in Rust (R's `anyNA(input)`), then asks `__mx_has_na` for what a
    /// marker reads as `NA` beyond it. `Either` asks the arm the value
    /// converted to, `Missing` asks its value, and `DataFrame` refuses
    /// nothing, so the NA cells of a data frame arm get through. The wrappers
    /// `Result<T, ()>`, `Option<DataFrame>`, `Option<Either<L, R>>` and
    /// `#[derive(TryFromSexp)]` newtypes ask their value too, so a
    /// `Result<DataFrame, ()>` or `Option<DataFrame>` arm, a newtype of a
    /// `DataFrame`, or the data frame arm of an `Option<Either<..>>` keeps its
    /// NA cells as well. Their `Err(())` / `None` comes only from `NULL`,
    /// which holds no `NA`, so it passes.
    ///
    /// An `Option` arm over a scalar (`Either<Option<AsNumeric>, DataFrame>`)
    /// keeps the default, which reads the input rather than the value: `NULL`
    /// holds no `NA` and passes as `None`, while an `NA` the arm reads as
    /// `None` (`Option<f64>`, `Option<String>`) is still refused. An override
    /// that answered `false` for `None` would let that `NA` through; the
    /// overrides above can, since their `None` is never an `NA`.
    #[doc(hidden)]
    #[inline]
    fn __mx_input_has_na(&self, input: SEXP) -> bool {
        any_na(input) || self.__mx_has_na()
    }

    /// Convert, running `check`, an element type's
    /// [`TryFromSexpElement::check_sexp`](crate::TryFromSexpElement::check_sexp),
    /// on the R value that carries an element's class (#1837).
    ///
    /// The newtype containers read `Vec<T>` through `Vec<T::Inner>` and
    /// `Vec<Option<T>>` through `Vec<Option<T::Inner>>` with this, passing
    /// `T::check_sexp`, so the inner container decides where the check runs:
    ///
    /// - The default runs it once, on the whole input, then converts. An
    ///   atomic vector carries its class on the vector.
    /// - A list of R objects runs it on each element instead, where each
    ///   object carries its own class: `Vec<List>` on every element,
    ///   `Vec<Option<List>>` on every element but `NULL`.
    /// - The newtype containers pass it on, with their own element's check
    ///   after it, so a newtype of a newtype checks outer then inner, as its
    ///   scalar does.
    ///
    /// An override must also override
    /// [`__mx_try_from_sexp_unchecked_with_check`](Self::__mx_try_from_sexp_unchecked_with_check).
    /// Not public API.
    ///
    /// # Safety
    /// Meet the storage and borrowing requirements of [`Self::__mx_read`].
    #[doc(hidden)]
    #[inline]
    unsafe fn __mx_try_from_sexp_with_check(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Self, SexpError>
    where
        Self::Error: Into<SexpError>,
    {
        check(sexp)?;
        unsafe { Self::__mx_read(sexp) }.map_err(Into::into)
    }

    /// [`__mx_try_from_sexp_with_check`](Self::__mx_try_from_sexp_with_check)
    /// through [`try_from_sexp_unchecked`](Self::try_from_sexp_unchecked).
    /// Not public API.
    ///
    /// # Safety
    ///
    /// As [`try_from_sexp_unchecked`](Self::try_from_sexp_unchecked).
    #[doc(hidden)]
    #[inline]
    unsafe fn __mx_try_from_sexp_unchecked_with_check(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Self, SexpError>
    where
        Self::Error: Into<SexpError>,
    {
        check(sexp)?;
        unsafe { Self::try_from_sexp_unchecked(sexp) }.map_err(Into::into)
    }
}

/// An element type's check on an R value, as the newtype containers pass it
/// to [`TryFromSexp::__mx_try_from_sexp_with_check`]: `T::check_sexp`, with
/// the checks of any enclosing newtypes before it. Not public API.
pub(crate) type ElementCheck<'a> = dyn Fn(SEXP) -> Result<(), SexpError> + 'a;

/// The [`ElementCheck`] that accepts every value: what a container starts
/// from when nothing encloses it. Not public API.
#[inline]
#[expect(
    clippy::unnecessary_wraps,
    reason = "an ElementCheck, whose signature returns a Result"
)]
pub(crate) fn no_element_check(_sexp: SEXP) -> Result<(), SexpError> {
    Ok(())
}

// A wrapper needs the mode of its input. Tuples and Either require
// every component, including arms skipped by the current conversion.
macro_rules! forward_access {
    ($ty:ty) => {
        $crate::from_r::access::scoped!(<$ty as $crate::TryFromSexp>::Access);
    };
    ($($ty:ty),+) => {
        $crate::from_r::access::scoped!(($(<$ty as $crate::TryFromSexp>::Access,)+));
    };
}
pub(crate) use forward_access;

// region: Box<[T]> delegates to Vec<T>
//
// A boxed slice converts exactly like the owned vector — read the vector, then
// `into_boxed_slice()` (an O(1), allocation-free shrink). This single blanket
// replaces every hand-rolled / macro-generated `Box<[X]>` impl: any element
// type whose `Vec<X>` is convertible gets `Box<[X]>` for free, inheriting the
// vector impl's error type and NA semantics by construction.

impl<T> TryFromSexp for Box<[T]>
where
    Vec<T>: TryFromSexp,
{
    crate::from_r::forward_access!(Vec<T>);
    const R_EXPECTATION: Option<&'static str> = <Vec<T> as TryFromSexp>::R_EXPECTATION;
    const NATIVE_BORROW: Option<NativeBorrow> = <Vec<T> as TryFromSexp>::NATIVE_BORROW;
    const CHARACTER_ONLY: bool = <Vec<T> as TryFromSexp>::CHARACTER_ONLY;

    type Error = <Vec<T> as TryFromSexp>::Error;

    unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> prepared::Prepared<'call, Self>
    where
        Self: 'call,
    {
        unsafe { Vec::<T>::__mx_prepare(root) }.map(Vec::into_boxed_slice, |e| e)
    }

    #[inline]
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        unsafe { <Vec<T> as TryFromSexp>::__mx_read(sexp) }.map(|v| v.into_boxed_slice())
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        unsafe { <Vec<T> as TryFromSexp>::try_from_sexp_unchecked(sexp) }
            .map(|v| v.into_boxed_slice())
    }
}
// endregion

// region: Native scalars and integer factors

/// Refuse a factor where a conversion reads an integer vector's values: they
/// are level codes, which an integer conversion would hand on as numbers
/// (#1660). Every native `INTSXP` conversion asks this after its type check:
/// `i32`, `Option<i32>`, `&[i32]` / `&mut [i32]` and the containers read
/// through them (`Vec<i32>`, sets, boxed slices), `Vec<Option<i32>>`,
/// `RArray<i32>`, and the numeric coercions of an integer input. R code gets
/// the codes with `as.integer(f)`; the `AsNumeric` markers read the labels.
///
/// # Safety
///
/// R's main thread. `sexp` is a rooted `INTSXP`.
pub(crate) unsafe fn refuse_factor(sexp: SEXP) -> Result<(), SexpError> {
    if unsafe { checked_is_factor(sexp)? } {
        Err(SexpError::InvalidValue("got a factor".to_string()))
    } else {
        Ok(())
    }
}

/// Only a classed value can be a factor. An S3 class held in an ordinary
/// character vector is read in place. For an S4 object, or a class attribute
/// that is itself ALTREP, `inherits()` can run R code, so the check goes
/// through [`call_r_callback`](crate::unwind_protect::call_r_callback): Rust
/// values the caller holds unwind before R resumes an error it raises.
///
/// # Safety
///
/// R's main thread; `sexp` is a valid `INTSXP` that stays reachable for the
/// call (a `.Call()` argument or a rooted value).
pub(crate) unsafe fn checked_is_factor(sexp: SEXP) -> Result<bool, SexpError> {
    if !sexp.is_object() {
        return Ok(false);
    }
    let is_factor = || sexp.is_factor();
    if sexp.is_s4() || sexp.get_class().is_altrep() {
        let _root = unsafe { crate::gc_protect::OwnedProtect::new(sexp) };
        Ok(unsafe { crate::unwind_protect::call_r_callback(is_factor)? })
    } else {
        Ok(is_factor())
    }
}

/// Read the one element of a length-one native vector through its `*_ELT`
/// accessor, so an ALTREP class that supplies elements but no data pointer
/// converts too. An ALTREP's `Length` and `Elt` methods can raise an R error,
/// so for an ALTREP the reads go through
/// [`call_r_callback`](crate::unwind_protect::call_r_callback). An ordinary
/// vector is read in place, without allocating.
///
/// # Safety
///
/// R's main thread; `sexp` is a valid vector of `T`'s `SEXPTYPE` that stays
/// reachable for the call.
pub(crate) unsafe fn native_scalar_elt<T: crate::RNativeType>(sexp: SEXP) -> Result<T, SexpError> {
    let read = || {
        let len = unsafe { sexp.len_unchecked() };
        if len != 1 {
            return Err(SexpError::from(SexpLengthError {
                expected: 1,
                actual: len,
            }));
        }
        Ok(T::elt(sexp, 0))
    };
    if sexp.is_altrep() {
        let _root = unsafe { crate::gc_protect::OwnedProtect::new(sexp) };
        unsafe { crate::unwind_protect::call_r_callback(read)? }
    } else {
        read()
    }
}

/// A native scalar (`f64`, `u8`, `RLogical`, `Rcomplex`): a length-one vector
/// of its `SEXPTYPE`, read with [`native_scalar_elt`]. NA passes through as
/// the type's NA value.
macro_rules! impl_try_from_sexp_scalar_native {
    ($t:ty, $sexptype:ident) => {
        impl TryFromSexp for $t {
            type Error = SexpError;

            crate::owned_sexp!();
            #[inline]
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                crate::with_r_thread(|| unsafe { Self::try_from_sexp_unchecked(sexp) })
            }

            #[inline]
            unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
                let actual = sexp.type_of();
                if actual != SEXPTYPE::$sexptype {
                    return Err(SexpTypeError {
                        expected: SEXPTYPE::$sexptype,
                        actual,
                    }
                    .into());
                }
                unsafe { native_scalar_elt::<$t>(sexp) }
            }
        }
    };
}

/// A length-one, non-factor integer vector ([`refuse_factor`]), read with
/// [`native_scalar_elt`]; R's NA sentinel is an error (`Option<i32>` reads it
/// as `None`).
impl TryFromSexp for i32 {
    type Error = SexpError;

    crate::owned_sexp!();
    #[inline]
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        crate::with_r_thread(|| unsafe { Self::try_from_sexp_unchecked(sexp) })
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::INTSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::INTSXP,
                actual,
            }
            .into());
        }
        unsafe { refuse_factor(sexp)? };
        let value = unsafe { native_scalar_elt::<i32>(sexp)? };
        if value.is_na() {
            return Err(SexpNaError {
                sexp_type: SEXPTYPE::INTSXP,
            }
            .into());
        }
        Ok(value)
    }
}

impl_try_from_sexp_scalar_native!(f64, REALSXP);
impl_try_from_sexp_scalar_native!(u8, RAWSXP);
impl_try_from_sexp_scalar_native!(RLogical, LGLSXP);
impl_try_from_sexp_scalar_native!(crate::Rcomplex, CPLXSXP);
// endregion

/// Pass-through conversion for raw SEXP values with ALTREP auto-materialization.
///
/// This allows `SEXP` to be used directly in `#[miniextendr]` function signatures.
/// When R passes an ALTREP vector (e.g., `1:10`, `seq_len(N)`),
/// [`ensure_materialized`](crate::altrep_sexp::ensure_materialized) is called
/// automatically to force materialization on the R main thread. After this,
/// the SEXP's data pointer is stable and safe to access from any thread.
///
/// # ALTREP handling
///
/// | Input | Result |
/// |---|---|
/// | Regular SEXP | Passed through unchanged |
/// | ALTREP SEXP | Materialized via `ensure_materialized`, then passed through |
///
/// To receive ALTREP without materializing, use
/// [`AltrepSexp`](crate::altrep_sexp::AltrepSexp) as the parameter type instead.
/// To receive the raw SEXP without any conversion (including no materialization),
/// use `extern "C-unwind"`.
///
/// # Safety
///
/// SEXP handles are only valid on R's main thread, where every
/// `#[miniextendr]` function runs.
impl TryFromSexp for SEXP {
    type Error = SexpError;

    crate::owned_sexp!();
    /// Converts a SEXP, auto-materializing ALTREP vectors.
    ///
    /// If the input is ALTREP, [`ensure_materialized`](crate::altrep_sexp::ensure_materialized)
    /// prepares its elements on R's main thread. Subsequent R API calls on the
    /// returned handle also belong on that thread.
    #[inline]
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        Ok(unsafe { crate::altrep_sexp::ensure_materialized(sexp) })
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Ok(unsafe { crate::altrep_sexp::ensure_materialized(sexp) })
    }
}

impl TryFromSexp for Option<SEXP> {
    type Error = SexpError;

    crate::owned_sexp!();
    #[inline]
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            Ok(None)
        } else {
            Ok(Some(unsafe {
                crate::altrep_sexp::ensure_materialized(sexp)
            }))
        }
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}
// endregion

mod logical;

mod coerced_scalars;
pub(crate) use coerced_scalars::{coerce_integer_value, coerce_real_value, coerce_value};

pub mod access;
mod references;
#[doc(hidden)]
pub use references::{BindCall as __MxBindCall, require_call_witness as __mx_require_call};

// region: Blanket implementations for slices with arbitrary lifetimes

/// The check of a native vector conversion: `sexp` has `T`'s R type, and an
/// integer vector is not a factor ([`refuse_factor`]). Shared with the slice
/// conversions' preparation, which defers the slice (#1504), and with the
/// other conversions that read a native vector's storage.
#[inline]
pub(crate) fn native_slice_type<T: crate::RNativeType>(sexp: SEXP) -> Result<(), SexpError> {
    let actual = sexp.type_of();
    if actual != T::SEXP_TYPE {
        return Err(SexpTypeError {
            expected: T::SEXP_TYPE,
            actual,
        }
        .into());
    }
    if T::SEXP_TYPE == SEXPTYPE::INTSXP {
        // Every conversion of an R value runs on the main thread, and the
        // value is the caller's (a .Call() argument or rooted).
        unsafe { refuse_factor(sexp) }
    } else {
        Ok(())
    }
}

/// Blanket impl for `&[T]` where T: RNativeType
///
/// This replaces the macro-generated `&'static [T]` impls with a more composable
/// blanket impl that works for any lifetime. This enables containers like TinyVec
/// to use blanket impls without needing helper functions.
impl<'a, T> TryFromSexp for &'a [T]
where
    T: crate::RNativeType + Copy,
{
    access::scoped!(access::Borrowed<'a>);
    const R_EXPECTATION: Option<&'static str> = match T::SEXP_TYPE {
        SEXPTYPE::INTSXP => Some("integer"),
        SEXPTYPE::REALSXP => Some("double"),
        SEXPTYPE::LGLSXP => Some("logical"),
        SEXPTYPE::RAWSXP => Some("raw"),
        SEXPTYPE::CPLXSXP => Some("complex"),
        _ => None,
    };
    const NATIVE_BORROW: Option<NativeBorrow> = Some(NativeBorrow::slice(T::SEXP_TYPE, false));

    type Error = SexpError;

    #[inline]
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        native_slice_type::<T>(sexp)?;
        Ok(unsafe { sexp.as_slice::<T>() })
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        native_slice_type::<T>(sexp)?;
        Ok(unsafe { sexp.as_slice_unchecked::<T>() })
    }

    unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> prepared::Prepared<'call, Self>
    where
        Self: 'call,
    {
        let sexp = root.get();
        prepared::native_leaf(native_slice_type::<T>(sexp))
    }
}

/// Blanket impl for `&mut [T]` where T: RNativeType
///
/// # Safety note (aliasing)
///
/// This impl hands out a `&mut` view over R's data pointer without copying, so
/// binding the same R vector to two slice parameters aliases one buffer. That is
/// undefined behavior whenever at least one borrow is mutable — two `&mut [T]`,
/// or a `&mut [T]` paired with a shared `&[T]` (which borrows the same buffer).
/// Generated wrappers reject repeated non-empty R vector identities before
/// conversion in every build, including scalar/slice pairs and borrowed leaves
/// inside optional, nested, and boxed containers (#1104, #1252, #1502). Direct callers of this conversion must ensure the
/// resulting borrow does not overlap another live mutable or shared borrow.
impl<'a, T> TryFromSexp for &'a mut [T]
where
    T: crate::RNativeType + Copy,
{
    access::scoped!(access::Borrowed<'a>);
    const R_EXPECTATION: Option<&'static str> = <&[T] as TryFromSexp>::R_EXPECTATION;
    const NATIVE_BORROW: Option<NativeBorrow> = Some(NativeBorrow::slice(T::SEXP_TYPE, true));

    type Error = SexpError;

    #[inline]
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        native_slice_type::<T>(sexp)?;
        let len = sexp.len();
        let ptr = unsafe { T::dataptr_mut(sexp) };
        Ok(unsafe { r_slice_mut(ptr, len) })
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        native_slice_type::<T>(sexp)?;
        let len = unsafe { sexp.len_unchecked() };
        let ptr = unsafe { T::dataptr_mut(sexp) };
        Ok(unsafe { r_slice_mut(ptr, len) })
    }

    unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> prepared::Prepared<'call, Self>
    where
        Self: 'call,
    {
        let sexp = root.get();
        prepared::native_leaf(native_slice_type::<T>(sexp))
    }
}

/// Blanket impl for `Option<&[T]>` where T: RNativeType
impl<'a, T> TryFromSexp for Option<&'a [T]>
where
    T: crate::RNativeType + Copy,
{
    access::scoped!(access::Borrowed<'a>);
    const NATIVE_BORROW: Option<NativeBorrow> = <&[T] as TryFromSexp>::NATIVE_BORROW;

    type Error = SexpError;

    #[inline]
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        let slice: &[T] = unsafe { TryFromSexp::__mx_read(sexp) }?;
        Ok(Some(slice))
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        let slice: &[T] = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        Ok(Some(slice))
    }

    unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> prepared::Prepared<'call, Self>
    where
        Self: 'call,
    {
        let sexp = root.get();
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return prepared::Prepared::Ready(None);
        }
        prepared::native_leaf(native_slice_type::<T>(sexp))
    }
}

/// Blanket impl for `Option<&mut [T]>` where T: RNativeType
impl<'a, T> TryFromSexp for Option<&'a mut [T]>
where
    T: crate::RNativeType + Copy,
{
    access::scoped!(access::Borrowed<'a>);
    const NATIVE_BORROW: Option<NativeBorrow> = <&mut [T] as TryFromSexp>::NATIVE_BORROW;

    type Error = SexpError;

    #[inline]
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        let slice: &mut [T] = unsafe { TryFromSexp::__mx_read(sexp) }?;
        Ok(Some(slice))
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        let slice: &mut [T] = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        Ok(Some(slice))
    }

    unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> prepared::Prepared<'call, Self>
    where
        Self: 'call,
    {
        let sexp = root.get();
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return prepared::Prepared::Ready(None);
        }
        prepared::native_leaf(native_slice_type::<T>(sexp))
    }
}
// endregion

mod strings;

mod str_parse;
pub use str_parse::{ParseRStr, ParsedRStr};

// region: Result conversions (NULL -> Err(()))

impl<T> TryFromSexp for Result<T, ()>
where
    T: TryFromSexp,
    T::Error: Into<SexpError>,
{
    crate::from_r::forward_access!(T);
    const NATIVE_BORROW: Option<crate::from_r::NativeBorrow> = T::NATIVE_BORROW;

    type Error = SexpError;
    // `NULL` (`Err(())`) is "not given" and passes `no_na`.
    #[inline]
    fn __mx_has_na(&self) -> bool {
        self.as_ref().is_ok_and(T::__mx_has_na)
    }

    // As an `Either` arm, a given value is read by `T` (a
    // `Result<DataFrame, ()>` arm keeps its `NA` cells); `NULL` holds no `NA`.
    #[inline]
    fn __mx_input_has_na(&self, input: SEXP) -> bool {
        match self {
            Ok(v) => T::__mx_input_has_na(v, input),
            Err(()) => false,
        }
    }

    #[inline]
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(Err(()));
        }
        let value = unsafe { T::__mx_read(sexp) }.map_err(Into::into)?;
        Ok(Ok(value))
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(Err(()));
        }
        let value = unsafe { T::try_from_sexp_unchecked(sexp).map_err(Into::into)? };
        Ok(Ok(value))
    }

    unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> prepared::Prepared<'call, Self>
    where
        Self: 'call,
    {
        let sexp = root.get();
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return prepared::Prepared::Ready(Err(()));
        }
        unsafe { T::__mx_prepare(root) }.map(Ok, Into::into)
    }

    unsafe fn __mx_materialize(sexp: SEXP, arms: prepared::Arms) -> Result<Self, Self::Error> {
        unsafe { T::__mx_materialize(sexp, arms) }
            .map(Ok)
            .map_err(Into::into)
    }
}
// endregion

mod na_vectors;

mod collections;

mod tuples;

// region: Fixed-size array conversions

/// Copy an R-native vector or read a derived enum array of exactly `N` elements.
impl<T: crate::newtype::ArrayElement, const N: usize> TryFromSexp for [T; N] {
    type Error = SexpError;
    const CHARACTER_ONLY: bool = T::CHARACTER_ONLY;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        T::array_from_sexp(sexp)
    }
}

/// Move decoded enums out of their Vec; copy only borrowed native slices.
pub(crate) fn array_from_values<T, const N: usize>(
    values: impl AsRef<[T]> + TryInto<[T; N]>,
) -> Result<[T; N], SexpError> {
    let actual = values.as_ref().len();
    values.try_into().map_err(|_| {
        SexpLengthError {
            expected: N,
            actual,
        }
        .into()
    })
}
// endregion

// region: VecDeque conversions

use std::collections::VecDeque;

/// Blanket impl: Convert R vector to `VecDeque<T>` where T: RNativeType.
impl<T> TryFromSexp for VecDeque<T>
where
    T: crate::RNativeType + Copy,
{
    const R_EXPECTATION: Option<&'static str> = <&[T] as TryFromSexp>::R_EXPECTATION;
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        // SAFETY: the slice is consumed locally while the input is live.
        let slice: &[T] = unsafe { TryFromSexp::__mx_read(sexp)? };
        Ok(VecDeque::from(slice.to_vec()))
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        let slice: &[T] = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        Ok(VecDeque::from(slice.to_vec()))
    }
}
// endregion

// region: BinaryHeap conversions

use std::collections::BinaryHeap;

/// Blanket impl: Convert R vector to `BinaryHeap<T>` where T: RNativeType + Ord.
///
/// Creates a binary heap from the R vector elements.
impl<T> TryFromSexp for BinaryHeap<T>
where
    T: crate::RNativeType + Copy + Ord,
{
    const R_EXPECTATION: Option<&'static str> = <&[T] as TryFromSexp>::R_EXPECTATION;
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        // SAFETY: the slice is consumed locally while the input is live.
        let slice: &[T] = unsafe { TryFromSexp::__mx_read(sexp)? };
        Ok(BinaryHeap::from(slice.to_vec()))
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        let slice: &[T] = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        Ok(BinaryHeap::from(slice.to_vec()))
    }
}
// endregion

mod cow_and_paths;
mod rooted;
pub use rooted::TryFromRoot;

// region: Option<Collection> conversions
//
// These convert NULL → None, and non-NULL to Some(collection).
// This differs from Option<scalar> which converts NA → None.

/// Convert R value to `Option<Vec<T>>`: NULL → None, otherwise Some(vec).
impl<T> TryFromSexp for Option<Vec<T>>
where
    Vec<T>: TryFromSexp,
    <Vec<T> as TryFromSexp>::Error: Into<SexpError>,
{
    crate::from_r::forward_access!(Vec<T>);
    const NATIVE_BORROW: Option<NativeBorrow> = <Vec<T> as TryFromSexp>::NATIVE_BORROW;
    const CHARACTER_ONLY: bool = <Vec<T> as TryFromSexp>::CHARACTER_ONLY;

    type Error = SexpError;

    unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> prepared::Prepared<'call, Self>
    where
        Self: 'call,
    {
        prepared::optional::<Vec<T>>(root)
    }

    #[inline]
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            Ok(None)
        } else {
            unsafe { Vec::<T>::__mx_read(sexp) }
                .map(Some)
                .map_err(Into::into)
        }
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            Ok(None)
        } else {
            unsafe {
                Vec::<T>::try_from_sexp_unchecked(sexp)
                    .map(Some)
                    .map_err(Into::into)
            }
        }
    }
}

macro_rules! impl_option_map_try_from_sexp {
    ($(#[$meta:meta])* $map_ty:ident) => {
        $(#[$meta])*
        impl<V: TryFromSexp> TryFromSexp for Option<$map_ty<String, V>>
        where
            V::Error: Into<SexpError>,
        {
            crate::from_r::forward_access!($map_ty<String, V>);
            const NATIVE_BORROW: Option<NativeBorrow> =
                <$map_ty<String, V> as TryFromSexp>::NATIVE_BORROW;

            unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> prepared::Prepared<'call, Self>
            where Self: 'call {
                prepared::optional::<$map_ty<String, V>>(root)
            }

            type Error = SexpError;
            #[inline]
            fn __mx_has_na(&self) -> bool {
                self.as_ref()
                    .is_some_and(<$map_ty<String, V> as TryFromSexp>::__mx_has_na)
            }

            #[inline]
            unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
                if sexp.type_of() == SEXPTYPE::NILSXP {
                    Ok(None)
                } else {
                    unsafe { $map_ty::<String, V>::__mx_read(sexp) }.map(Some)
                }
            }
        }
    };
}

impl_option_map_try_from_sexp!(
    /// Convert R value to `Option<HashMap<String, V>>`: NULL -> None, otherwise Some(map).
    HashMap
);
impl_option_map_try_from_sexp!(
    /// Convert R value to `Option<BTreeMap<String, V>>`: NULL -> None, otherwise Some(map).
    BTreeMap
);

macro_rules! impl_option_set_try_from_sexp {
    ($(#[$meta:meta])* $set_ty:ident) => {
        $(#[$meta])*
        impl<T> TryFromSexp for Option<$set_ty<T>>
        where
            $set_ty<T>: TryFromSexp<Access: crate::from_r::access::RawReadable>,
            <$set_ty<T> as TryFromSexp>::Error: Into<SexpError>,
        {
            const CHARACTER_ONLY: bool = <$set_ty<T> as TryFromSexp>::CHARACTER_ONLY;

            type Error = SexpError;

            crate::owned_sexp!();
            #[inline]
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                if sexp.type_of() == SEXPTYPE::NILSXP {
                    Ok(None)
                } else {
                    $set_ty::<T>::try_from_sexp(sexp)
                        .map(Some)
                        .map_err(Into::into)
                }
            }
        }
    };
}

impl_option_set_try_from_sexp!(
    /// Convert R value to `Option<HashSet<T>>`: NULL -> None, otherwise Some(set).
    HashSet
);
impl_option_set_try_from_sexp!(
    /// Convert R value to `Option<BTreeSet<T>>`: NULL -> None, otherwise Some(set).
    BTreeSet
);
// endregion

// region: Nested vector conversions (list of vectors)

/// Conversion methods for a vector whose rows are separate R objects.
macro_rules! list_element_conversions {
    ($elem:ty, $nullable:literal, $position:literal) => {
        unsafe fn __mx_prepare<'call>(
            root: $crate::Root<'call>,
        ) -> $crate::from_r::prepared::Prepared<'call, Self>
        where
            Self: 'call,
        {
            $crate::from_r::prepared::rows::<$elem>(root, $position)
        }

        unsafe fn __mx_read(sexp: $crate::SEXP) -> Result<Self, Self::Error> {
            unsafe { Self::__mx_try_from_sexp_with_check(sexp, &$crate::from_r::no_element_check) }
        }

        unsafe fn try_from_sexp_unchecked(sexp: $crate::SEXP) -> Result<Self, Self::Error> {
            unsafe {
                Self::__mx_try_from_sexp_unchecked_with_check(
                    sexp,
                    &$crate::from_r::no_element_check,
                )
            }
        }

        unsafe fn __mx_try_from_sexp_with_check(
            sexp: $crate::SEXP,
            check: &$crate::from_r::ElementCheck<'_>,
        ) -> Result<Self, $crate::from_r::SexpError> {
            $crate::from_r::map_vecsxp_batched_as(sexp, $position, Vec::with_capacity, |elem| {
                if !$nullable || !elem.is_nil() {
                    check(elem)?;
                }
                unsafe { <$elem as $crate::from_r::TryFromSexp>::__mx_read(elem) }
                    .map_err(Into::into)
            })
        }

        unsafe fn __mx_try_from_sexp_unchecked_with_check(
            sexp: $crate::SEXP,
            check: &$crate::from_r::ElementCheck<'_>,
        ) -> Result<Self, $crate::from_r::SexpError> {
            $crate::from_r::map_vecsxp_batched_as(sexp, $position, Vec::with_capacity, |elem| {
                if !$nullable || !elem.is_nil() {
                    check(elem)?;
                }
                unsafe { <$elem as $crate::from_r::TryFromSexp>::try_from_sexp_unchecked(elem) }
                    .map_err(Into::into)
            })
        }
    };
}
pub(crate) use list_element_conversions;

/// Convert R list (VECSXP) to `Vec<Vec<T>>`.
///
/// Each row must be convertible to `Vec<T>`. Failures identify the rows and
/// retain any element positions from the row conversion.
impl<T> TryFromSexp for Vec<Vec<T>>
where
    Vec<T>: TryFromSexp,
    <Vec<T> as TryFromSexp>::Error: Into<SexpError>,
{
    crate::from_r::forward_access!(Vec<T>);
    const NATIVE_BORROW: Option<NativeBorrow> =
        NativeBorrow::in_list(<Vec<T> as TryFromSexp>::NATIVE_BORROW);

    type Error = SexpError;

    list_element_conversions!(Vec<T>, false, "row");
}

/// Read an optional datetime vector per row. A missing cell is NULL, while
/// a typed vector of length zero is present. Enum fields use the same shape
/// for rows of other variants. The datetime adapters own their results.
impl<T: crate::markers::DataFrameDateTime> TryFromSexp for Vec<Option<Vec<T>>>
where
    Vec<T>: TryFromSexp<Error = SexpError>,
{
    crate::from_r::forward_access!(Option<Vec<T>>);
    const NATIVE_BORROW: Option<NativeBorrow> =
        NativeBorrow::in_list(<Vec<T> as TryFromSexp>::NATIVE_BORROW);

    type Error = SexpError;

    list_element_conversions!(Option<Vec<T>>, true, "row");
}
// endregion

// region: Coerced wrapper - bridge between TryFromSexp and TryCoerce

use crate::coerce::Coerced;

/// Convert R value to `Coerced<T, R>` by reading `R` and coercing to `T`.
///
/// This enables reading non-native Rust types from R with coercion:
///
/// ```ignore
/// // Read i64 from R integer (i32)
/// let val: Coerced<i64, i32> = TryFromSexp::try_from_sexp(sexp)?;
/// let i64_val: i64 = val.into_inner();
///
/// // Read only an R integer vector, widening each value to i64.
/// let vec: Vec<Coerced<i64, i32>> = TryFromSexp::try_from_sexp(sexp)?;
/// ```
impl<T, R> TryFromSexp for Coerced<T, R>
where
    R: TryFromSexp,
    R: TryCoerce<T>,
    <R as TryFromSexp>::Error: Into<SexpError>,
    <R as TryCoerce<T>>::Error: std::fmt::Display,
{
    // A user coercion may retain the source's native reference.
    forward_access!(R);
    const NATIVE_BORROW: Option<NativeBorrow> = R::NATIVE_BORROW;

    type Error = SexpError;

    #[inline]
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        let r_val: R = unsafe { R::__mx_read(sexp) }.map_err(Into::into)?;
        let value: T = r_val
            .try_coerce()
            .map_err(|e| SexpError::InvalidValue(format!("{e}")))?;
        Ok(Coerced::new(value))
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        let r_val: R = unsafe { R::try_from_sexp_unchecked(sexp).map_err(Into::into)? };
        let value: T = r_val
            .try_coerce()
            .map_err(|e| SexpError::InvalidValue(format!("{e}")))?;
        Ok(Coerced::new(value))
    }
}

// Each supported source is owned. Read all the values before running
// user TryCoerce code so no reference into R storage survives a callback.
// Sources whose scalar reader refuses NA use the optional vector reader
// to report missing values together with other failing positions.
macro_rules! impl_coerced_vec {
    ($source:ty, $element:ty, |$item:ident| $read:expr) => {
        impl<T> TryFromSexp for Vec<Coerced<T, $source>>
        where
            $source: TryCoerce<T>,
            <$source as TryCoerce<T>>::Error: std::fmt::Display,
        {
            type Error = SexpError;

            crate::owned_sexp!();
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                let values = Vec::<$element>::try_from_sexp(sexp)?;
                collect_coerced(
                    values.len(),
                    values.into_iter().map(|$item| {
                        let source: $source = $read;
                        source
                            .try_coerce()
                            .map(Coerced::new)
                            .map_err(|e| SexpError::InvalidValue(e.to_string()))
                    }),
                )
            }
        }
    };
}

impl_coerced_vec!(i32, Option<i32>, |item| item.ok_or(SexpNaError {
    sexp_type: SEXPTYPE::INTSXP
})?);
impl_coerced_vec!(bool, Option<bool>, |item| item.ok_or(SexpNaError {
    sexp_type: SEXPTYPE::LGLSXP
})?);
impl_coerced_vec!(crate::Rboolean, Option<crate::Rboolean>, |item| item
    .ok_or(SexpNaError {
        sexp_type: SEXPTYPE::LGLSXP
    })?);
impl_coerced_vec!(f64, f64, |item| item);
impl_coerced_vec!(u8, u8, |item| item);
impl_coerced_vec!(RLogical, RLogical, |item| item);
// endregion

/// The conversion `#[miniextendr(coerce)]` gives a parameter of a native
/// type (`bool`, `i32`, `f64`) whose plain [`TryFromSexp`] reads one R type,
/// eagerly for `T`, `Vec<T>`, `Option<T>` and `Vec<Option<T>>`, on demand
/// for `RVector<T>` and `RVector<Option<T>>` (a `Nullable<T>` reads as `Option<T>`, a `Missing<..>`
/// as its inner type). The other numeric types already read every numeric
/// source through `TryFromSexp`, so `coerce` keeps that for them.
#[doc(hidden)]
pub trait TryFromSexpCoerced: Sized {
    /// Convert `sexp`, widening the R types `coerce` accepts.
    fn try_from_sexp_coerced(sexp: SEXP) -> Result<Self, SexpError>;
}

/// Convert a `coerce` boolean parameter from a logical or integer zero/one.
/// Numeric parameters already have multi-source `TryFromSexp` implementations;
/// bool needs this extension while its ordinary conversion stays logical-only.
impl TryFromSexpCoerced for bool {
    fn try_from_sexp_coerced(sexp: SEXP) -> Result<Self, SexpError> {
        if sexp.type_of() == SEXPTYPE::INTSXP {
            Coerced::<bool, i32>::try_from_sexp(sexp).map(Coerced::into_inner)
        } else {
            bool::try_from_sexp(sexp)
        }
    }
}

/// Convert a `coerce` boolean vector, retaining indexed, batched diagnostics.
impl TryFromSexpCoerced for Vec<bool> {
    fn try_from_sexp_coerced(sexp: SEXP) -> Result<Self, SexpError> {
        if sexp.type_of() == SEXPTYPE::INTSXP {
            numeric_slots::<i32, _>(sexp, coerce_value)
        } else {
            Vec::<bool>::try_from_sexp(sexp)
        }
    }
}

/// Convert a `coerce` native `i32` parameter.
///
/// `INTSXP` takes exactly the bare conversion (NA rejected, as always for a
/// scalar `i32`). Whole-valued doubles, logicals, and raws go through the
/// checked multi-source path the non-native integers use, so `3` reaches an
/// `i32` parameter as `3L` while `3.5`, `NA`, and out-of-range values are errors.
impl TryFromSexpCoerced for i32 {
    fn try_from_sexp_coerced(sexp: SEXP) -> Result<Self, SexpError> {
        if sexp.type_of() == SEXPTYPE::INTSXP {
            i32::try_from_sexp(sexp)
        } else {
            coerced_scalars::try_from_sexp_numeric_scalar(sexp)
        }
    }
}

/// Convert a `coerce` native `f64` parameter.
///
/// `REALSXP` takes exactly the bare conversion (`NA_real_` passes through).
/// Integers, logicals, and raws widen losslessly, and an integer or logical NA
/// becomes `NA_real_` as `as.numeric()` would produce it: the declared type can
/// carry NA, so coercion propagates it rather than inventing an error.
impl TryFromSexpCoerced for f64 {
    fn try_from_sexp_coerced(sexp: SEXP) -> Result<Self, SexpError> {
        match sexp.type_of() {
            SEXPTYPE::INTSXP => {
                let v: Option<i32> = TryFromSexp::try_from_sexp(sexp)?;
                Ok(v.map_or(NA_REAL, f64::from))
            }
            SEXPTYPE::LGLSXP => {
                let v: RLogical = TryFromSexp::try_from_sexp(sexp)?;
                Ok(if v.is_na() {
                    NA_REAL
                } else {
                    f64::from(v.to_i32())
                })
            }
            SEXPTYPE::RAWSXP => {
                let v: u8 = TryFromSexp::try_from_sexp(sexp)?;
                Ok(f64::from(v))
            }
            _ => f64::try_from_sexp(sexp),
        }
    }
}

/// Convert a `coerce` `Vec<i32>` parameter.
///
/// `INTSXP` takes the bare conversion. Whole-valued doubles, logicals, and raws
/// widen element-wise with indexed, batched diagnostics. `NA_real_` and a
/// logical NA become `NA_integer_` (the vector can carry NA, unlike the scalar);
/// any other NaN, fractional, or out-of-range double is an error.
impl TryFromSexpCoerced for Vec<i32> {
    fn try_from_sexp_coerced(sexp: SEXP) -> Result<Self, SexpError> {
        if sexp.type_of() == SEXPTYPE::INTSXP {
            return Vec::<i32>::try_from_sexp(sexp);
        }
        from_numeric_vec_with(
            sexp,
            Ok,
            |v: f64| {
                if v.is_na() {
                    Ok(crate::altrep_traits::NA_INTEGER)
                } else {
                    coerced_scalars::coerce_value(v)
                }
            },
            |v: u8| Ok(i32::from(v)),
            // `NA_LOGICAL` and `NA_INTEGER` share the `i32::MIN` sentinel.
            |v: RLogical| Ok(v.to_i32()),
        )
    }
}

/// Convert a `coerce` `Vec<f64>` parameter.
///
/// `REALSXP` takes the bare conversion. Integers, logicals, and raws widen
/// element-wise; an integer or logical NA becomes `NA_real_`.
impl TryFromSexpCoerced for Vec<f64> {
    fn try_from_sexp_coerced(sexp: SEXP) -> Result<Self, SexpError> {
        if sexp.type_of() == SEXPTYPE::REALSXP {
            return Vec::<f64>::try_from_sexp(sexp);
        }
        from_numeric_vec_with(
            sexp,
            |v: i32| Ok(if v.is_na() { NA_REAL } else { f64::from(v) }),
            Ok,
            |v: u8| Ok(f64::from(v)),
            |v: RLogical| {
                Ok(if v.is_na() {
                    NA_REAL
                } else {
                    f64::from(v.to_i32())
                })
            },
        )
    }
}

// region: Optional scalars: `NULL` or a plain `NA` (#2305)

/// Whether `sexp` is `NULL` or a plain `NA`, R's untyped missing value: a
/// logical vector of length one holding `NA`. Its attributes are not looked
/// at, as the R-side check `is.null(x) || (is.logical(x) && length(x) == 1L
/// && is.na(x))` does not look at them.
///
/// An optional scalar argument reads either as "no value" (#2305), since R
/// users write `f(NA)` for that. The `Option<T>` conversions of the scalars
/// (integer, double, string, logical, complex and raw values, the
/// `match_arg` choice through
/// [`match_arg_option_from_sexp`](crate::match_arg_option_from_sexp), and
/// the scalar types of the optional features) start with this test, so a
/// `.Call()` that skips the R wrapper reads an argument as the wrapper's
/// own check does. An optional vector (`Option<Vec<T>>`) does not: there a
/// plain `NA` is a logical vector of length one, converted or refused as
/// such.
#[inline]
pub(crate) fn is_null_or_plain_na(sexp: SEXP) -> bool {
    match sexp.type_of() {
        SEXPTYPE::NILSXP => true,
        SEXPTYPE::LGLSXP => sexp.len() == 1 && RLogical::from_i32(sexp.logical_elt(0)).is_na(),
        _ => false,
    }
}

/// [`is_null_or_plain_na`] through the unchecked FFI variants, for the
/// `try_from_sexp_unchecked` bodies.
///
/// # Safety
///
/// As for [`TryFromSexp::try_from_sexp_unchecked`]: `sexp` is a live SEXP
/// and the caller is on R's main thread.
#[inline]
pub(crate) unsafe fn is_null_or_plain_na_unchecked(sexp: SEXP) -> bool {
    match sexp.type_of() {
        SEXPTYPE::NILSXP => true,
        SEXPTYPE::LGLSXP => unsafe {
            sexp.len_unchecked() == 1
                && RLogical::from_i32(crate::sys::LOGICAL_ELT_unchecked(sexp, 0)).is_na()
        },
        _ => false,
    }
}

// endregion

// region: Coerced optional parameters (`Option<T>` / `Vec<Option<T>>`, #2274)

/// The `Option` form of a `coerce` scalar: `NULL` reads `None`, any other
/// input goes through `read`, the type's coerced scalar helper, and an `NA`
/// that helper refuses reads `None`, as it does for the bare `Option<i32>`.
#[inline]
fn coerced_option<T>(
    sexp: SEXP,
    read: impl FnOnce(SEXP) -> Result<T, SexpError>,
) -> Result<Option<T>, SexpError> {
    if sexp.type_of() == SEXPTYPE::NILSXP {
        return Ok(None);
    }
    match read(sexp) {
        Ok(value) => Ok(Some(value)),
        Err(SexpError::Na(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Convert a `coerce` `Option<bool>` parameter.
///
/// `NULL` and a logical or integer `NA` read `None`. Any other input converts
/// as the `bool` conversion does: a logical, or integer `0` / `1`.
impl TryFromSexpCoerced for Option<bool> {
    fn try_from_sexp_coerced(sexp: SEXP) -> Result<Self, SexpError> {
        coerced_option(sexp, <bool as TryFromSexpCoerced>::try_from_sexp_coerced)
    }
}

/// #2722: an optional integer vector widens when a *present* value equals R's
/// integer sentinel. Preserve NA and reject fractional data.
pub(crate) fn optional_i32_from_real(n: f64) -> Result<Option<i32>, SexpError> {
    if n.is_na() {
        Ok(None)
    } else if n == f64::from(i32::MIN) {
        Ok(Some(i32::MIN))
    } else {
        coerce_value(n).map(Some)
    }
}

/// Convert a `coerce` `Option<i32>` parameter.
///
/// `NULL` and an integer, double, or logical `NA` read `None`. A double
/// `-2147483648` reads `Some(i32::MIN)`. Otherwise whole-valued doubles,
/// logicals, and raws widen, while `NaN`, `3.5`, and out-of-range values are
/// errors.
impl TryFromSexpCoerced for Option<i32> {
    fn try_from_sexp_coerced(sexp: SEXP) -> Result<Self, SexpError> {
        if sexp.type_of() == SEXPTYPE::REALSXP {
            return optional_i32_from_real(f64::try_from_sexp(sexp)?);
        }
        coerced_option(sexp, <i32 as TryFromSexpCoerced>::try_from_sexp_coerced)
    }
}

/// Convert a `coerce` `Option<f64>` parameter.
///
/// `NULL` reads `None`. Any other input converts as
/// the `f64` conversion does, and the `NA_real_` it gives for an
/// integer, double, or logical `NA` reads `None`. `NaN` stays a value, as for
/// the bare `Option<f64>`.
impl TryFromSexpCoerced for Option<f64> {
    fn try_from_sexp_coerced(sexp: SEXP) -> Result<Self, SexpError> {
        coerced_option(sexp, <f64 as TryFromSexpCoerced>::try_from_sexp_coerced)
            .map(|v| v.filter(|x| !x.is_na()))
    }
}

/// Convert a `coerce` `Vec<Option<bool>>` parameter.
///
/// A logical vector takes the bare conversion. An integer vector reads
/// `NA_integer_` as `None` and `0` / `1` as booleans; every other element is
/// an error, all of them reported in one diagnostic by reason and position.
impl TryFromSexpCoerced for Vec<Option<bool>> {
    fn try_from_sexp_coerced(sexp: SEXP) -> Result<Self, SexpError> {
        if sexp.type_of() != SEXPTYPE::INTSXP {
            return Vec::<Option<bool>>::try_from_sexp(sexp);
        }
        numeric_slots(sexp, |v: i32| {
            if v.is_na() {
                Ok(None)
            } else {
                coerce_value(v).map(Some)
            }
        })
    }
}

/// Convert a `coerce` `Vec<Option<i32>>` parameter.
///
/// An integer vector takes the bare conversion (`NA_integer_` reads `None`).
/// Whole-valued doubles (including `-2147483648`), logicals, and raws
/// convert element-wise; `NA_real_` and
/// a logical `NA` read `None`, and every `NaN`, fractional, or out-of-range
/// double is reported in one batched diagnostic.
impl TryFromSexpCoerced for Vec<Option<i32>> {
    fn try_from_sexp_coerced(sexp: SEXP) -> Result<Self, SexpError> {
        from_numeric_vec_with(
            sexp,
            |v: i32| Ok(if v.is_na() { None } else { Some(v) }),
            optional_i32_from_real,
            |v: u8| Ok(Some(i32::from(v))),
            |v: RLogical| Ok(if v.is_na() { None } else { Some(v.to_i32()) }),
        )
    }
}

/// Convert a `coerce` `Vec<Option<f64>>` parameter.
///
/// A double vector takes the bare conversion (`NA_real_` reads `None`).
/// Integers, logicals, and raws widen element-wise; an integer or logical `NA`
/// reads `None`.
impl TryFromSexpCoerced for Vec<Option<f64>> {
    fn try_from_sexp_coerced(sexp: SEXP) -> Result<Self, SexpError> {
        if sexp.type_of() == SEXPTYPE::REALSXP {
            return Vec::<Option<f64>>::try_from_sexp(sexp);
        }
        from_numeric_vec_with(
            sexp,
            |v: i32| Ok(if v.is_na() { None } else { Some(f64::from(v)) }),
            |v: f64| Ok(if v.is_na() { None } else { Some(v) }),
            |v: u8| Ok(Some(f64::from(v))),
            |v: RLogical| {
                Ok(if v.is_na() {
                    None
                } else {
                    Some(f64::from(v.to_i32()))
                })
            },
        )
    }
}

// endregion

// region: Direct Vec coercion conversions
//
// These provide direct `TryFromSexp for Vec<T>` where T is not an R native type
// but can be coerced from one. This mirrors the `impl_into_r_via_coerce!` pattern
// in into_r.rs for the reverse direction.

/// Read one admitted numeric storage type. Only built-in slot decoders run
/// here: user-defined coercions must use owned inputs (`impl_coerced_vec`).
#[inline]
fn numeric_slots<S: crate::RNativeType, T>(
    sexp: SEXP,
    decode: impl Fn(S) -> Result<T, SexpError>,
) -> Result<Vec<T>, SexpError> {
    native_slice_type::<S>(sexp)?;
    if sexp.is_altrep() {
        let _root = unsafe { crate::OwnedProtect::new(sexp) };
        let len = unsafe { crate::unwind_protect::call_r_callback(|| sexp.len())? };
        return crate::rvector::decode_blocks(sexp, 0..len, 1, decode);
    }
    // SAFETY: ordinary vectors have contiguous storage; no reference escapes
    // this conversion or crosses a user callback. r_slice handles empty inputs.
    let slots = unsafe { r_slice(S::dataptr_or_null(sexp), sexp.len()) };
    collect_coerced(slots.len(), slots.iter().copied().map(decode))
}

/// Drive a per-element coercion, batching every failure into one diagnostic.
///
/// On ordinary storage, [`numeric_slots`] sends successes into
/// the output `Vec`, failures accumulate by reason and position via
/// [`BatchedErrors`] (`value out of range (elements 2, 3)`, the grammar of
/// `Vec<T>` for a string-parsed type, see [`ParsedRStr`]). Each failure's reason is
/// [`SexpError::r_reason`]: an `InvalidValue`'s own text, `NA is not allowed`
/// for an NA. The happy path allocates nothing for diagnostics, and a large
/// all-failing vector never builds more than [`BATCHED_ERROR_CAP`] messages.
#[inline]
pub(crate) fn collect_coerced<U>(
    len: usize,
    iter: impl Iterator<Item = Result<U, SexpError>>,
) -> Result<Vec<U>, SexpError> {
    let mut result = Vec::with_capacity(len);
    let mut errors = BatchedErrors::default();
    for (i, item) in iter.enumerate() {
        match item {
            Ok(v) => result.push(v),
            Err(e) => errors.push(i, || e.r_reason(false)),
        }
    }
    if errors.is_empty() {
        Ok(result)
    } else {
        Err(errors.into_element_error())
    }
}

/// Shared SEXP-dispatch shell for coerced numeric/logical/raw vectors.
///
/// Reads INTSXP/REALSXP/RAWSXP/LGLSXP and applies the per-element map. The only
/// behavioural axis (NA policy) lives entirely in the four closures the caller
/// passes, so the NA-rejecting [`try_from_sexp_numeric_vec`] and the NA-aware
/// `try_from_sexp_numeric_option_vec` (in [`na_vectors`]) share one dispatch.
/// LGLSXP NA (`NA_LOGICAL`) and INTSXP NA (`i32::MIN`) round through as raw
/// sentinels here; any NA-to-`None` policy is the caller's closure to encode.
///
/// Per-element coercion failures are accumulated (not short-circuited) and
/// reported as one batched diagnostic, by reason and 1-based position (see
/// [`numeric_slots`]). Any other SEXPTYPE is a type error naming `numeric`,
/// as the `AsNumeric` markers do.
#[inline]
fn from_numeric_vec_with<U, FI, FD, FR, FL>(
    sexp: SEXP,
    map_i32: FI,
    map_f64: FD,
    map_u8: FR,
    map_lgl: FL,
) -> Result<Vec<U>, SexpError>
where
    FI: Fn(i32) -> Result<U, SexpError>,
    FD: Fn(f64) -> Result<U, SexpError>,
    FR: Fn(u8) -> Result<U, SexpError>,
    FL: Fn(RLogical) -> Result<U, SexpError>,
{
    let actual = sexp.type_of();
    match actual {
        SEXPTYPE::INTSXP => numeric_slots(sexp, map_i32),
        SEXPTYPE::REALSXP => numeric_slots(sexp, map_f64),
        SEXPTYPE::RAWSXP => numeric_slots(sexp, map_u8),
        SEXPTYPE::LGLSXP => numeric_slots(sexp, map_lgl),
        _ => Err(SexpTypeError {
            expected: SEXPTYPE::REALSXP,
            actual,
        }
        .into()),
    }
}

/// Shared SEXP-dispatch shell for the STRSXP (character vector) walk.
///
/// String-side counterpart of [`from_numeric_vec_with`]: checks `STRSXP`,
/// walks each element via `string_elt`, and applies the per-element `map`
/// closure to the raw CHARSXP. NA/blank-string policy (`""` vs `None` vs
/// error) and the target representation (`String` vs `&str` vs `Cow`) are
/// entirely the caller's closure to encode — this only centralizes the type
/// check and the walk.
///
/// Every element is read: the failures are reported in one error
/// ([`ElementErrors`]), each reason followed by the positions of the elements
/// that failed with it, numbered as R counts them (`marked as bytes, not text
/// (elements 2, 4)`).
///
/// Mirrors `from_numeric_vec_with`'s choice to route both the checked and
/// unchecked `TryFromSexp` paths through the same (checked-FFI) walk — none
/// of the current STRSXP vector impls define a distinct unchecked fast path
/// (they fall back to `TryFromSexp`'s default `try_from_sexp_unchecked`, which
/// just calls the checked version), so there is no unchecked-FFI twin here.
#[inline]
pub(crate) fn map_strsxp_with<U>(
    sexp: SEXP,
    mut map: impl FnMut(SEXP /* charsxp */, usize) -> Result<U, SexpError>,
) -> Result<Vec<U>, SexpError> {
    let actual = sexp.type_of();
    if actual != SEXPTYPE::STRSXP {
        return Err(SexpTypeError {
            expected: SEXPTYPE::STRSXP,
            actual,
        }
        .into());
    }

    if sexp.is_altrep() {
        return collect_lazy_children(sexp, "element", Vec::with_capacity, map);
    }

    let len = sexp.len();
    let mut result = Vec::with_capacity(len);
    let mut errors = ElementErrors::default();
    for i in 0..len {
        let charsxp = sexp.string_elt(i as crate::R_xlen_t);
        match map(charsxp, i) {
            Ok(value) => result.push(value),
            Err(e) => errors.push(i, e),
        }
    }
    errors.into_result(result, "element")
}

/// Shared scalar-STRSXP prologue: type-check + `len == 1` + `string_elt(0)`.
///
/// Returns the raw CHARSXP; NA (`SEXP::na_string()`) and blank-string
/// (`SEXP::blank_string()`) policy stay the caller's decision — some sites
/// error on NA, some map it to `""`, some to `None`, and `String`'s blank
/// handling has historically differed from `&str`'s (see audit D6 finding
/// #3), so this helper does not paper over that divergence.
#[inline]
pub(crate) fn scalar_charsxp(sexp: SEXP) -> Result<SEXP, SexpError> {
    let actual = sexp.type_of();
    if actual != SEXPTYPE::STRSXP {
        return Err(SexpTypeError {
            expected: SEXPTYPE::STRSXP,
            actual,
        }
        .into());
    }

    let len = sexp.len();
    if len != 1 {
        return Err(SexpLengthError {
            expected: 1,
            actual: len,
        }
        .into());
    }

    Ok(sexp.string_elt(0))
}

/// Unchecked-FFI variant of [`scalar_charsxp`] — uses `len_unchecked` /
/// `string_elt_unchecked`.
///
/// # Safety
///
/// Must be called from R's main thread (same contract as
/// [`TryFromSexp::try_from_sexp_unchecked`]).
#[inline]
pub(crate) unsafe fn scalar_charsxp_unchecked(sexp: SEXP) -> Result<SEXP, SexpError> {
    let actual = sexp.type_of();
    if actual != SEXPTYPE::STRSXP {
        return Err(SexpTypeError {
            expected: SEXPTYPE::STRSXP,
            actual,
        }
        .into());
    }

    let len = unsafe { sexp.len_unchecked() };
    if len != 1 {
        return Err(SexpLengthError {
            expected: 1,
            actual: len,
        }
        .into());
    }

    Ok(unsafe { sexp.string_elt_unchecked(0) })
}

/// Check a list before a positional or named conversion.
pub(crate) fn vecsxp_len(sexp: SEXP) -> Result<usize, SexpError> {
    let actual = sexp.type_of();
    if actual != SEXPTYPE::VECSXP {
        return Err(SexpTypeError {
            expected: SEXPTYPE::VECSXP,
            actual,
        }
        .into());
    }

    Ok(sexp.len())
}

/// Shared SEXP-dispatch shell for the VECSXP (list) walk.
///
/// List-side counterpart of [`from_numeric_vec_with`] / [`map_strsxp_with`]:
/// checks `VECSXP`, walks each element via `vector_elt`, and applies the
/// per-element `map` closure (which receives the element's index and SEXP).
/// Per-element policy (recursion, `NILSXP` → `None`, duplicate-pointer
/// aliasing checks, …) lives entirely in the closure.
#[inline]
pub(crate) fn map_vecsxp_with<U>(
    sexp: SEXP,
    mut map: impl FnMut(usize, SEXP) -> Result<U, SexpError>,
) -> Result<Vec<U>, SexpError> {
    let len = vecsxp_len(sexp)?;
    let mut result = Vec::with_capacity(len);
    for i in 0..len {
        let elem = sexp.vector_elt(i as crate::R_xlen_t);
        result.push(map(i, elem)?);
    }
    Ok(result)
}

/// Convert numeric/logical/raw vectors to `Vec<T>` with element-wise coercion.
///
/// An R `NA` is an error at its index, whichever storage carries it: `NA_integer_`
/// and a logical `NA` are caught here (the `i32::MIN` sentinel would otherwise
/// coerce to a finite number), and `NA_real_`, which an integer target refuses
/// as a NaN, is reported as NA by [`coerce_real_value`]. Bind
/// `Vec<Option<T>>` (see [`na_vectors`]) when the caller can pass NA. Per-element
/// failures batch into one diagnostic, by reason and 1-based position.
#[inline]
fn try_from_sexp_numeric_vec<T>(sexp: SEXP) -> Result<Vec<T>, SexpError>
where
    i32: TryCoerce<T>,
    f64: TryCoerce<T>,
    u8: TryCoerce<T>,
    <i32 as TryCoerce<T>>::Error: std::fmt::Display,
    <f64 as TryCoerce<T>>::Error: std::fmt::Display,
    <u8 as TryCoerce<T>>::Error: std::fmt::Display,
{
    from_numeric_vec_with(
        sexp,
        coerce_integer_value,
        // `NA_real_` fails an integer target's coercion as NaN; say NA, as for
        // the other storages. (A float target keeps it, as NaN.)
        coerce_real_value,
        coerce_value,
        |v: RLogical| {
            if v.is_na() {
                Err(SexpNaError {
                    sexp_type: SEXPTYPE::LGLSXP,
                }
                .into())
            } else {
                coerce_value(v.to_i32())
            }
        },
    )
}

/// Implement `TryFromSexp for Vec<$target>` by coercing from integer/real/logical/raw.
macro_rules! impl_vec_try_from_sexp_numeric {
    ($target:ty, $expected:literal) => {
        impl TryFromSexp for Vec<$target> {
            const R_EXPECTATION: Option<&'static str> = Some($expected);
            type Error = SexpError;

            crate::owned_sexp!();
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                try_from_sexp_numeric_vec(sexp)
            }
        }
    };
}

impl_vec_try_from_sexp_numeric!(i8, "integer or whole-number numeric");
impl_vec_try_from_sexp_numeric!(i16, "integer or whole-number numeric");
impl_vec_try_from_sexp_numeric!(i64, "integer or whole-number numeric");
impl_vec_try_from_sexp_numeric!(isize, "integer or whole-number numeric");
impl_vec_try_from_sexp_numeric!(u16, "non-negative integer or whole-number numeric");
impl_vec_try_from_sexp_numeric!(u32, "non-negative integer or whole-number numeric");
impl_vec_try_from_sexp_numeric!(u64, "non-negative integer or whole-number numeric");
impl_vec_try_from_sexp_numeric!(usize, "non-negative integer or whole-number numeric");
impl_vec_try_from_sexp_numeric!(f32, "numeric");

/// Convert R logical vector (LGLSXP) to `Vec<bool>` (errors on NA).
impl TryFromSexp for Vec<bool> {
    const R_EXPECTATION: Option<&'static str> = Some("logical");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        numeric_slots::<RLogical, _>(sexp, coerce_value)
    }
}
// endregion

// region: Direct HashSet / BTreeSet coercion conversions

macro_rules! impl_set_try_from_sexp_numeric {
    ($set_ty:ident, $target:ty) => {
        impl TryFromSexp for $set_ty<$target> {
            const R_EXPECTATION: Option<&'static str> =
                <Vec<$target> as TryFromSexp>::R_EXPECTATION;
            type Error = SexpError;

            crate::owned_sexp!();
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                Ok(Vec::<$target>::try_from_sexp(sexp)?.into_iter().collect())
            }
        }
    };
}

impl_set_try_from_sexp_numeric!(HashSet, i8);
impl_set_try_from_sexp_numeric!(HashSet, i16);
impl_set_try_from_sexp_numeric!(HashSet, i64);
impl_set_try_from_sexp_numeric!(HashSet, isize);
impl_set_try_from_sexp_numeric!(HashSet, u16);
impl_set_try_from_sexp_numeric!(HashSet, u32);
impl_set_try_from_sexp_numeric!(HashSet, u64);
impl_set_try_from_sexp_numeric!(HashSet, usize);

impl_set_try_from_sexp_numeric!(BTreeSet, i8);
impl_set_try_from_sexp_numeric!(BTreeSet, i16);
impl_set_try_from_sexp_numeric!(BTreeSet, i64);
impl_set_try_from_sexp_numeric!(BTreeSet, isize);
impl_set_try_from_sexp_numeric!(BTreeSet, u16);
impl_set_try_from_sexp_numeric!(BTreeSet, u32);
impl_set_try_from_sexp_numeric!(BTreeSet, u64);
impl_set_try_from_sexp_numeric!(BTreeSet, usize);

impl_set_try_from_sexp_numeric!(HashSet, bool);
impl_set_try_from_sexp_numeric!(BTreeSet, bool);
// endregion

// region: ExternalPtr conversions

use crate::externalptr::{ExternalPtr, TypeMismatchError, TypedExternal};

/// Map a downcast [`TypeMismatchError`] to the [`SexpError`] surfaced from
/// `ExternalPtr<T>` argument conversion. Shared by the checked and unchecked
/// `TryFromSexp` paths below.
fn type_mismatch_to_sexp_error(e: TypeMismatchError) -> SexpError {
    match e {
        TypeMismatchError::NullPointer => {
            SexpError::InvalidValue("external pointer is null".to_string())
        }
        TypeMismatchError::InvalidTypeId => {
            SexpError::InvalidValue("external pointer has no valid type id".to_string())
        }
        TypeMismatchError::Mismatch { expected, found } => SexpError::InvalidValue(format!(
            "type mismatch: expected `{}`, found `{}`",
            expected, found
        )),
        // A pointer restored from a saved session: the classed error, with
        // its message as the whole argument error.
        TypeMismatchError::Restored { .. } | TypeMismatchError::OtherVersion { .. } => {
            let message = e.to_string();
            let classes: Vec<String> = e
                .restored_classes()
                .map(|classes| classes.iter().map(|&class| class.to_owned()).collect())
                .unwrap_or_default();
            let mut error = crate::condition::RError::new(message.clone())
                .class(classes)
                .argument_message(message);
            if let TypeMismatchError::OtherVersion { saved, current, .. } = e {
                error = error
                    .data("saved_version", saved)
                    .data("current_version", current);
            }
            SexpError::Condition(error)
        }
    }
}

const HANDLE_EXPECTATION: &str = "an external pointer or a miniextendr class object wrapping one";

/// Error for an `ExternalPtr<T>` argument that is neither a bare `EXTPTRSXP`
/// nor a class handle wrapping one (audit A9 — class-wrapped handles like
/// `Foo$new(...)` are unwrapped automatically; this fires only when *no*
/// `.ptr`/slot/attribute could be recovered at all).
fn not_a_handle_error(actual: SEXPTYPE) -> SexpError {
    SexpClassError {
        expected: HANDLE_EXPECTATION,
        actual,
    }
    .into()
}

/// Convert a bare EXTPTRSXP or a class handle carrying one. The Rust handle
/// may outlive the R call or container that supplied it, so it takes a root.
fn external_ptr_from_sexp<T: TypedExternal>(sexp: SEXP) -> Result<ExternalPtr<T>, SexpError> {
    let actual = sexp.type_of();
    let ptr = if actual == SEXPTYPE::EXTPTRSXP {
        sexp
    } else {
        unsafe { crate::externalptr::unwrap_class_handle(sexp) }
            .ok_or_else(|| not_a_handle_error(actual))?
    };
    // A class binding can return a fresh pointer. Restoring its saved value
    // can allocate before the new handle takes its own pool root.
    let _root = (ptr != sexp).then(|| unsafe { crate::OwnedProtect::new(ptr) });
    unsafe { ExternalPtr::wrap_sexp_with_error(ptr) }
        .map(|handle| unsafe { handle.rooted() })
        .map_err(type_mismatch_to_sexp_error)
}

/// The handle a generated wrapper borrows for a `&T` / `&mut T` /
/// [`ExternalPtrRef`](crate::ExternalPtrRef) /
/// [`ExternalPtrMut`](crate::ExternalPtrMut) argument: converted like an
/// `ExternalPtr<T>` argument. A free function, so the generated `::<T>` is
/// spanned on `T` and a `T` that isn't `TypedExternal` gets one error.
#[doc(hidden)]
#[inline]
pub fn __mx_external_arg<T: TypedExternal>(sexp: SEXP) -> Result<ExternalPtr<T>, SexpError> {
    external_ptr_from_sexp(sexp)
}

/// [`__mx_external_arg`] for an `Option` argument: `NULL` is `None`.
#[doc(hidden)]
#[inline]
pub fn __mx_optional_external_arg<T: TypedExternal>(
    sexp: SEXP,
) -> Result<Option<ExternalPtr<T>>, SexpError> {
    if sexp.type_of() == SEXPTYPE::NILSXP {
        return Ok(None);
    }
    external_ptr_from_sexp(sexp).map(Some)
}

/// The handles a generated wrapper borrows for a `Vec<&T>`, `Vec<&mut T>` or
/// `Vec` of views argument (#2104): an R list, each element converted as by
/// [`__mx_external_arg`], with every failing element in one error.
#[doc(hidden)]
pub fn __mx_external_list_arg<T: TypedExternal>(
    sexp: SEXP,
) -> Result<Vec<ExternalPtr<T>>, SexpError> {
    map_vecsxp_batched(sexp, external_ptr_from_sexp)
}

/// [`__mx_external_list_arg`] for an `Option` argument: `NULL` is `None`.
#[doc(hidden)]
pub fn __mx_optional_external_list_arg<T: TypedExternal>(
    sexp: SEXP,
) -> Result<Option<Vec<ExternalPtr<T>>>, SexpError> {
    if sexp.type_of() == SEXPTYPE::NILSXP {
        return Ok(None);
    }
    __mx_external_list_arg(sexp).map(Some)
}

/// Convert R EXTPTRSXP to `ExternalPtr<T>`.
///
/// This enables using `ExternalPtr<T>` as parameter types in `#[miniextendr]`
/// functions, for a body that keeps or consumes the handle; a body that only
/// reads the value takes `&T`.
///
/// # Example
///
/// ```ignore
/// #[derive(ExternalPtr)]
/// struct MyData { value: i32 }
///
/// #[miniextendr]
/// fn process(data: ExternalPtr<MyData>) -> i32 {
///     data.borrow().value
/// }
/// ```
impl<T: TypedExternal> TryFromSexp for ExternalPtr<T> {
    const R_EXPECTATION: Option<&'static str> = Some(HANDLE_EXPECTATION);
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        external_ptr_from_sexp(sexp)
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        let ptr = if actual == SEXPTYPE::EXTPTRSXP {
            sexp
        } else {
            unsafe { crate::externalptr::unwrap_class_handle(sexp) }
                .ok_or_else(|| not_a_handle_error(actual))?
        };
        unsafe { ExternalPtr::wrap_sexp_unchecked(ptr) }
            .map(|handle| unsafe { handle.rooted() })
            .ok_or_else(|| {
                SexpError::InvalidValue(
                    "failed to convert external pointer: type mismatch or null pointer".to_string(),
                )
            })
    }
}

impl<T: TypedExternal> TryFromSexp for Option<ExternalPtr<T>> {
    const R_EXPECTATION: Option<&'static str> =
        Some("NULL or an external pointer or a miniextendr class object wrapping one");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        let ptr: ExternalPtr<T> = TryFromSexp::try_from_sexp(sexp)?;
        Ok(Some(ptr))
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        let ptr: ExternalPtr<T> = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        Ok(Some(ptr))
    }
}

/// Convert an R list (VECSXP) of external pointers to `Vec<ExternalPtr<T>>`.
///
/// Each element must be an `EXTPTRSXP` carrying a `T`; conversion delegates to
/// [`ExternalPtr::<T>::try_from_sexp`] per element. This lets `#[miniextendr]`
/// functions accept an R `list()` of opaque handles (issue #827). A user crate
/// can't write this impl itself — the orphan rule rejects
/// `impl TryFromSexp for Vec<ExternalPtr<T>>` there because both `Vec` and
/// `TryFromSexp` are foreign — so it lives here, keyed on `ExternalPtr<T>` to
/// avoid colliding with the atomic-vector impls.
impl<T: TypedExternal> TryFromSexp for Vec<ExternalPtr<T>> {
    const R_EXPECTATION: Option<&'static str> =
        Some("a list of external pointers or miniextendr class objects");
    type Error = SexpError;

    forward_access!(ExternalPtr<T>);
    list_element_conversions!(ExternalPtr<T>, false, "element");
}

/// Convert an R list (VECSXP) of external pointers / `NULL`s to
/// `Vec<Option<ExternalPtr<T>>>`. `NULL` elements map to `None`; every other
/// element must be an `EXTPTRSXP` carrying a `T` (issue #827).
impl<T: TypedExternal> TryFromSexp for Vec<Option<ExternalPtr<T>>> {
    const R_EXPECTATION: Option<&'static str> =
        Some("a list of external pointers, miniextendr class objects or NULLs");
    type Error = SexpError;

    forward_access!(Option<ExternalPtr<T>>);
    list_element_conversions!(Option<ExternalPtr<T>>, true, "element");
}
// endregion

// region: R connections — TryFromSexp impls (issue #175, #176)

#[cfg(feature = "connections")]
mod connections_from_r {
    use crate::SEXP;
    use crate::connection::access::{self, ConnState};
    use crate::connection::{RNullConnection, RStderr, RStdin, RStdout};
    use crate::from_r::{SexpError, TryFromSexp};

    // Strict validation: confirm description == expected_desc and class == "terminal".
    unsafe fn validate_terminal(sexp: SEXP, expected_desc: &str) -> Result<(), SexpError> {
        let ConnState {
            description: desc,
            class: cls,
            ..
        } = unsafe { access::state(sexp) };
        if desc != expected_desc {
            return Err(SexpError::InvalidValue(format!(
                "expected terminal connection with description {:?}, got {:?}",
                expected_desc, desc
            )));
        }
        if cls != "terminal" {
            return Err(SexpError::InvalidValue(format!(
                "expected class \"terminal\", got {:?}",
                cls
            )));
        }
        Ok(())
    }

    impl TryFromSexp for RStdin {
        type Error = SexpError;

        crate::owned_sexp!();
        fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
            unsafe { validate_terminal(sexp, "stdin") }?;
            Ok(RStdin)
        }

        unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
            Self::try_from_sexp(sexp)
        }
    }

    impl TryFromSexp for RStdout {
        type Error = SexpError;

        crate::owned_sexp!();
        fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
            unsafe { validate_terminal(sexp, "stdout") }?;
            Ok(RStdout)
        }

        unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
            Self::try_from_sexp(sexp)
        }
    }

    impl TryFromSexp for RStderr {
        type Error = SexpError;

        crate::owned_sexp!();
        fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
            unsafe { validate_terminal(sexp, "stderr") }?;
            Ok(RStderr)
        }

        unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
            Self::try_from_sexp(sexp)
        }
    }

    /// Accepts any open, write-capable connection — not just the null device.
    ///
    /// This is intentional: validating against `description == "/dev/null"` /
    /// `"NUL"` is brittle across platforms, and the type is a write target, not
    /// a specific device. Substituting a `file()` connection for
    /// `RNullConnection` is supported. The handle borrows the connection: the
    /// R caller owns it, and dropping the handle leaves it open.
    impl TryFromSexp for RNullConnection {
        type Error = SexpError;

        crate::owned_sexp!();
        fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
            let state = unsafe { access::state(sexp) };
            if !state.is_open {
                return Err(SexpError::InvalidValue(
                    "expected an open connection".to_string(),
                ));
            }
            if !state.can_write {
                return Err(SexpError::InvalidValue(
                    "expected a write-capable connection".to_string(),
                ));
            }
            Ok(RNullConnection::borrow(crate::Preserved::new(sexp)))
        }

        unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
            Self::try_from_sexp(sexp)
        }
    }
}

// endregion

// region: txtProgressBar — TryFromSexp (issue #177)

#[cfg(feature = "connections")]
mod txt_progress_bar_from_r {
    use crate::from_r::{SexpError, TryFromSexp};
    use crate::txt_progress_bar::RTxtProgressBar;
    use crate::{SEXP, SexpExt};

    /// The handle borrows the bar: the R caller owns it, and dropping the
    /// handle leaves it open.
    impl TryFromSexp for RTxtProgressBar {
        type Error = SexpError;

        crate::owned_sexp!();
        fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
            // Must be a list (VECSXP) with class "txtProgressBar".
            if !sexp.inherits_class(c"txtProgressBar") {
                return Err(SexpError::InvalidValue(
                    "expected a SEXP with class \"txtProgressBar\"".to_string(),
                ));
            }
            Ok(RTxtProgressBar::borrow(crate::Preserved::new(sexp)))
        }

        unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
            Self::try_from_sexp(sexp)
        }
    }
}

// endregion

// region: Helper macros for feature-gated modules

/// Implement `TryFromSexp for Option<T>` where T already implements TryFromSexp.
///
/// NULL → None, otherwise delegates to T::try_from_sexp and wraps in Some.
///
/// Crate-internal: the orphan rule forbids `impl TryFromSexp for Option<T>`
/// outside `miniextendr-api` (#1731), so this only expands here.
macro_rules! impl_option_try_from_sexp {
    ($t:ty) => {
        impl $crate::from_r::TryFromSexp for Option<$t> {
            $crate::from_r::forward_access!($t);
            const NATIVE_BORROW: Option<$crate::from_r::NativeBorrow> =
                <$t as $crate::from_r::TryFromSexp>::NATIVE_BORROW;
            const CHARACTER_ONLY: bool = <$t as $crate::from_r::TryFromSexp>::CHARACTER_ONLY;

            type Error = $crate::from_r::SexpError;
            // `NULL` (`None`) is "not given" and passes `no_na`.
            #[inline]
            fn __mx_has_na(&self) -> bool {
                self.as_ref()
                    .is_some_and(<$t as $crate::from_r::TryFromSexp>::__mx_has_na)
            }

            unsafe fn __mx_read(sexp: $crate::SEXP) -> Result<Self, Self::Error> {
                use $crate::{SEXPTYPE, SexpExt};
                if sexp.type_of() == SEXPTYPE::NILSXP {
                    return Ok(None);
                }
                unsafe { <$t as $crate::from_r::TryFromSexp>::__mx_read(sexp) }.map(Some)
            }

            unsafe fn try_from_sexp_unchecked(sexp: $crate::SEXP) -> Result<Self, Self::Error> {
                use $crate::{SEXPTYPE, SexpExt};
                if sexp.type_of() == SEXPTYPE::NILSXP {
                    return Ok(None);
                }
                unsafe {
                    <$t as $crate::from_r::TryFromSexp>::try_from_sexp_unchecked(sexp).map(Some)
                }
            }
        }
    };
}
pub(crate) use impl_option_try_from_sexp;

/// Implement `TryFromSexp for Vec<T>` from R list (VECSXP).
///
/// Each element is converted via T::try_from_sexp. Crate-internal, like
/// [`impl_option_try_from_sexp!`]: `Vec<T>` impls are orphans downstream.
#[allow(unused_macros)] // every caller is behind a feature
macro_rules! impl_vec_try_from_sexp_list {
    ($t:ty) => {
        impl $crate::from_r::TryFromSexp for Vec<$t> {
            $crate::from_r::forward_access!($t);
            const R_EXPECTATION: Option<&'static str> = Some("a list");
            const NATIVE_BORROW: Option<$crate::from_r::NativeBorrow> =
                $crate::from_r::NativeBorrow::in_list(
                    <$t as $crate::from_r::TryFromSexp>::NATIVE_BORROW,
                );

            type Error = $crate::from_r::SexpError;

            $crate::from_r::list_element_conversions!($t, false, "element");
        }
    };
}
// Every caller is a feature-gated integration (serde, aho-corasick, globset).
#[allow(unused_imports)]
pub(crate) use impl_vec_try_from_sexp_list;

/// Implement `TryFromSexp for Vec<Option<T>>` from R list (VECSXP).
///
/// NULL elements become None, others are converted via T::try_from_sexp.
/// Crate-internal, like [`impl_option_try_from_sexp!`].
#[allow(unused_macros)] // every caller is behind a feature
macro_rules! impl_vec_option_try_from_sexp_list {
    ($t:ty) => {
        impl $crate::from_r::TryFromSexp for Vec<Option<$t>> {
            $crate::from_r::forward_access!($t);
            const R_EXPECTATION: Option<&'static str> = Some("a list");
            const NATIVE_BORROW: Option<$crate::from_r::NativeBorrow> =
                $crate::from_r::NativeBorrow::in_list(
                    <$t as $crate::from_r::TryFromSexp>::NATIVE_BORROW,
                );

            type Error = $crate::from_r::SexpError;

            $crate::from_r::list_element_conversions!(Option<$t>, true, "element");
        }
    };
}
// Every caller is a feature-gated integration (serde, aho-corasick, globset).
#[allow(unused_imports)]
pub(crate) use impl_vec_option_try_from_sexp_list;

/// Cap on the number of per-element failures listed in a batched vector
/// conversion error; the remainder is summarized as `"and N more"`.
///
/// `pub(crate)` (rather than file-private) so [`crate::into_r_as`]'s
/// `StorageCoerceError::Batched` (#1097) shares the exact same cap instead of
/// drifting from the inbound [`BatchedErrors`] path.
pub(crate) const BATCHED_ERROR_CAP: usize = 10;

/// Accumulator that folds per-element conversion failures into one
/// [`SexpError::Elements`], with the elements numbered as R
/// counts them (1-based).
///
/// Backs every vector conversion that walks its input: `Vec<T>` /
/// `Vec<Option<T>>` for a string-parsed type ([`ParsedRStr`], #1143), the
/// numeric-coercion vector shells [`from_numeric_vec_with`] /
/// [`collect_coerced`] / [`numeric_slots`] (#1192), tuples, factors,
/// the `As*Vec` markers and the optional integrations. Instead of bailing on
/// the first NA or failing element, they walk the whole vector and record
/// each failure here with its 0-based index; the message says where each one
/// is, `(element 2)`.
///
/// Retain all one-based positions for `e$index`. Build reason strings only
/// for the first [`BATCHED_ERROR_CAP`] failures, so even an all-failing vector
/// needs at most ten formatted strings. The rest contribute to the count.
///
/// Two foldings:
/// - [`into_element_error`](Self::into_element_error): each entry is the
///   failure's reason (`NA is not allowed`, `value out of range`); entries
///   with the same reason share one position list:
///   `NA is not allowed (elements 2, 4); value out of range (element 3)`.
/// - [`into_value_error`](Self::into_value_error): each entry is the
///   offending value, listed with the positions after them, as
///   [`AsNumericVec`](crate::convert::AsNumericVec) does:
///   `non-numeric value(s): "n/a", "<0.1" (elements 2, 5)`.
///
/// Neither names the Rust type: an argument's conversion condition carries it
/// as `e$rust_type` (#1591).
#[derive(Default)]
pub(crate) struct BatchedErrors {
    /// One-based positions, including those omitted from the message.
    index: Vec<usize>,
    /// Reasons or values for the first positions, in the same order.
    listed: Vec<String>,
}

impl BatchedErrors {
    /// Record the failure of the element at 0-based `index`. `item` (its
    /// reason or value) is evaluated, with whatever it allocates, only for the
    /// first [`BATCHED_ERROR_CAP`] failures; later ones are counted for the
    /// `"and N more"` tail but never built.
    #[inline]
    pub fn push(&mut self, index: usize, item: impl FnOnce() -> String) {
        if self.listed.len() < BATCHED_ERROR_CAP {
            self.listed.push(item());
        }
        self.index.push(index + 1);
    }

    /// Whether any failure has been recorded.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Append the `"; and N more"` tail when failures past the cap were counted.
    fn write_more_tail(&self, msg: &mut String) {
        if self.index.len() > self.listed.len() {
            use std::fmt::Write;
            let _ = write!(msg, "; and {} more", self.index.len() - self.listed.len());
        }
    }

    fn finish(self, error: SexpError) -> SexpError {
        SexpError::Elements {
            error: Box::new(error),
            index: self.index,
        }
    }

    /// Fold the recorded `(index, reason)` failures into one
    /// [`SexpError::Elements`]. See [`element_message`](Self::element_message).
    pub fn into_element_error(self) -> SexpError {
        let message = self.element_message();
        self.finish(SexpError::InvalidValue(message))
    }

    /// The message behind [`into_element_error`](Self::into_element_error):
    /// each distinct reason once, in the order it first occurred, followed by
    /// the 1-based positions of the elements that failed with it:
    ///
    /// `NA is not allowed (elements 2, 4); value out of range (element 3)`
    pub fn element_message(&self) -> String {
        self.position_message("element")
    }

    pub(crate) fn position_message(&self, position: &str) -> String {
        debug_assert!(!self.index.is_empty(), "batching zero conversion errors");
        let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
        for (index, reason) in self.index.iter().zip(&self.listed) {
            match groups.iter_mut().find(|(r, _)| *r == reason.as_str()) {
                Some((_, indices)) => indices.push(*index),
                None => groups.push((reason.as_str(), vec![*index])),
            }
        }
        let mut msg = String::new();
        for (k, (reason, indices)) in groups.iter().enumerate() {
            if k > 0 {
                msg.push_str("; ");
            }
            msg.push_str(reason);
            push_positions(&mut msg, position, indices.iter().copied());
        }
        self.write_more_tail(&mut msg);
        msg
    }

    /// Fold recorded `(0-based index, offending value)` pairs into one
    /// [`SexpError::Elements`] that shows the values and where they are:
    ///
    /// `<what> value(s): "n/a", "<0.1" (elements 2, 5)`
    ///
    /// Values are quoted (Rust `Debug` escaping, so invisible characters show),
    /// and element numbers are 1-based, as R counts them. Past the cap, the
    /// `"; and N more"` tail matches [`into_element_error`](Self::into_element_error).
    pub fn into_value_error(self, what: &str) -> SexpError {
        let message = self.value_message(what);
        self.finish(SexpError::InvalidValue(message))
    }

    /// Switch a value-only batch to reason-based reporting when a later
    /// read fails before producing a value. Only the displayed prefix changes.
    pub(crate) fn describe_values(&mut self, what: &str) {
        for value in &mut self.listed {
            *value = format!("{what} value(s): {value:?}");
        }
    }

    /// The message behind [`into_value_error`](Self::into_value_error).
    fn value_message(&self, what: &str) -> String {
        use std::fmt::Write;
        debug_assert!(!self.index.is_empty(), "batching zero rejected values");
        let mut msg = format!("{what} value(s): ");
        for (k, value) in self.listed.iter().enumerate() {
            if k > 0 {
                msg.push_str(", ");
            }
            let _ = write!(msg, "{value:?}");
        }
        push_positions(
            &mut msg,
            "element",
            self.index.iter().copied().take(self.listed.len()),
        );
        self.write_more_tail(&mut msg);
        msg
    }
}

/// Append ` (element 2)` / ` (elements 2, 5)` for the given 1-based indices,
/// numbered as R counts them. The one spelling of an element position in a
/// conversion message.
fn push_positions(msg: &mut String, position: &str, indices: impl ExactSizeIterator<Item = usize>) {
    use std::fmt::Write;
    msg.push_str(" (");
    msg.push_str(position);
    msg.push_str(if indices.len() == 1 { " " } else { "s " });
    for (k, index) in indices.enumerate() {
        if k > 0 {
            msg.push_str(", ");
        }
        let _ = write!(msg, "{index}");
    }
    msg.push(')');
}

/// The failures of a list read element by element ([`map_vecsxp_batched`]),
/// folded into one error that keeps the classes and fields of the check
/// refusals among them.
///
/// Each failure's reason goes into a [`BatchedErrors`], so the message has the
/// grammar of every batched conversion: `got a data frame (element 2); expected
/// list, got numeric (elements 3, 5)`. A check's refusal
/// ([`SexpError::Condition`]) is worded by its
/// [`argument_message`](crate::condition::RError::argument_message) when it has
/// one (the type's own words for a value refused as an argument), else by its
/// message; any other error by [`SexpError::r_reason`].
///
/// Inside [`SexpError::Elements`], a batch with no refusal carries an
/// [`SexpError::InvalidValue`]. With one, it is a [`SexpError::Condition`]
/// with the batch's message, the classes of every refusal (in the order they
/// first occur) and their fields (the first of each name), so a handler for a
/// check's class catches a list of the type as it catches one value of it.
#[derive(Default)]
pub(crate) struct ElementErrors {
    batch: BatchedErrors,
    refused: bool,
    class: Vec<String>,
    data: crate::condition::ConditionData,
}

impl ElementErrors {
    /// Record the failure of the element at 0-based `index`.
    pub(crate) fn push(&mut self, index: usize, error: SexpError) {
        for refusal in error.reported_conditions() {
            self.refused = true;
            for class in refusal.classes() {
                if !self.class.contains(class) {
                    self.class.push(class.clone());
                }
            }
            for (name, value) in refusal.fields() {
                if !self.data.iter().any(|(seen, _)| seen == name) {
                    self.data.push((name.clone(), value.clone()));
                }
            }
        }
        self.batch.push(index, || match &error {
            SexpError::Condition(refusal) => refusal
                .argument_message_str()
                .unwrap_or(refusal.message_str())
                .to_string(),
            other => other.r_reason(false),
        });
    }

    /// The values read, or the one error for every failure recorded.
    pub(crate) fn into_result<T>(self, values: T, position: &str) -> Result<T, SexpError> {
        if self.batch.is_empty() {
            return Ok(values);
        }
        let message = self.batch.position_message(position);
        if !self.refused {
            return Err(self.batch.finish(SexpError::InvalidValue(message)));
        }
        let mut error = crate::condition::RError::new(message).class(self.class);
        for (name, value) in self.data {
            error = error.data(name, value);
        }
        Err(self.batch.finish(SexpError::Condition(error)))
    }
}

/// Read a list (`VECSXP`) element by element with `read`, which gets each
/// element's `SEXP`, and report every element that fails in one error
/// ([`ElementErrors`]), its position numbered as R counts it. Anything but a
/// `VECSXP` is a type error, and no element is read.
pub(crate) fn map_vecsxp_batched<U>(
    sexp: SEXP,
    read: impl FnMut(SEXP) -> Result<U, SexpError>,
) -> Result<Vec<U>, SexpError> {
    map_vecsxp_batched_as(sexp, "element", Vec::with_capacity, read)
}

/// Name the outer positions as rows when the elements have positions of their own.
/// Build the requested collection directly, reserving for the full input
/// even though filtering out failures removes the iterator's lower bound.
pub(crate) fn map_vecsxp_batched_as<U, C: Extend<U>>(
    sexp: SEXP,
    position: &str,
    make: impl FnOnce(usize) -> C,
    mut read: impl FnMut(SEXP) -> Result<U, SexpError>,
) -> Result<C, SexpError> {
    let actual = sexp.type_of();
    if actual != SEXPTYPE::VECSXP {
        return Err(SexpTypeError {
            expected: SEXPTYPE::VECSXP,
            actual,
        }
        .into());
    }
    if sexp.is_altrep() {
        return collect_lazy_children(sexp, position, make, |child, _| read(child));
    }
    let indices = 0..sexp.xlength();
    let mut values = make(indices.len());
    let mut errors = ElementErrors::default();
    values.extend(indices.enumerate().filter_map(|(i, index)| {
        match read(sexp.vector_elt(index)) {
            Ok(value) => Some(value),
            Err(e) => {
                errors.push(i, e);
                None
            }
        }
    }));
    errors.into_result(values, position)
}

/// Convert each child of a lazy character vector or list, whose source can
/// refuse one element. A reader that returns a borrow retains its own root in
/// the caller's scope.
fn collect_lazy_children<U, C: Extend<U>>(
    sexp: SEXP,
    position: &str,
    make: impl FnOnce(usize) -> C,
    mut read: impl FnMut(SEXP, usize) -> Result<U, SexpError>,
) -> Result<C, SexpError> {
    // SAFETY: a conversion's live argument, on R's thread.
    let scope = unsafe { crate::gc_protect::ProtectScope::new() };
    let children = LazyChildren::open(&scope, sexp)?;
    let mut values = make(children.len());
    let mut errors = ElementErrors::default();
    children.visit(|i, child| {
        match child
            .map_err(SexpError::InvalidValue)
            .and_then(|child| read(child, i))
        {
            Ok(value) => values.extend(Some(value)),
            Err(e) => errors.push(i, e),
        }
    })?;
    errors.into_result(values, position)
}

/// The children of a lazy character vector or list, read in order. An R exit
/// from the source unwinds the walk; one of our own lazy vectors can refuse one
/// element instead.
///
/// Every callback into R has a boundary, which costs more than reading a
/// string. Text from any other source (R's `as.character(1:n)` is lazy too)
/// can't refuse one element, so it is read in blocks, one boundary each. The
/// first comes with the length.
pub(crate) struct LazyChildren<'a> {
    sexp: SEXP,
    len: crate::R_xlen_t,
    /// Roots the block, or the child being visited.
    slot: crate::gc_protect::ReprotectSlot<'a>,
    block: Option<SEXP>,
}

impl<'a> LazyChildren<'a> {
    const BLOCK: crate::R_xlen_t = 256;

    /// `scope` keeps `sexp` rooted, which must be live.
    pub(crate) fn open(
        scope: &'a crate::gc_protect::ProtectScope,
        sexp: SEXP,
    ) -> Result<Self, SexpError> {
        let text = sexp.type_of() == SEXPTYPE::STRSXP;
        // SAFETY: the source and one replaceable slot are protected, and the
        // block is in the slot before anything else allocates.
        unsafe {
            scope.protect_raw(sexp);
            let slot = scope.protect_with_index(SEXP::nil());
            let (len, block) = crate::unwind_protect::call_r_callback(|| {
                let len = sexp.xlength();
                let block = (text && len > 0 && !crate::rvector::refuses_elements(sexp))
                    .then(|| slot.set(SEXP::alloc_strsxp(len.min(Self::BLOCK))));
                if let Some(block) = block {
                    Self::fill(block, sexp, 0..len.min(Self::BLOCK));
                }
                (len, block)
            })?;
            Ok(Self {
                sexp,
                len,
                slot,
                block,
            })
        }
    }

    pub(crate) fn len(&self) -> usize {
        (0..self.len).len()
    }

    /// SAFETY: inside an R exit boundary, with both vectors rooted, the range
    /// in bounds and no longer than the block.
    unsafe fn fill(block: SEXP, sexp: SEXP, range: std::ops::Range<crate::R_xlen_t>) {
        for (k, index) in range.enumerate() {
            unsafe {
                block.set_string_elt_unchecked(k.cast_signed(), sexp.string_elt_unchecked(index));
            }
        }
    }

    /// Hand every child to `visit`, or the reason why the source refused it.
    /// A child stays rooted until `visit` returns.
    pub(crate) fn visit(
        self,
        mut visit: impl FnMut(usize, Result<SEXP, String>),
    ) -> Result<(), SexpError> {
        use crate::unwind_protect::call_r_callback;

        let Self {
            sexp,
            len,
            slot,
            block,
        } = self;
        for (i, index) in (0..len).enumerate() {
            let child = if let Some(block) = block {
                let k = index % Self::BLOCK;
                // SAFETY: as in `open`; the block has every slot below `k`.
                unsafe {
                    if k == 0 && index > 0 {
                        let range = index..len.min(index + Self::BLOCK);
                        call_r_callback(|| Self::fill(block, sexp, range.start..range.end))?;
                    }
                    Ok(block.string_elt_unchecked(k))
                }
            } else {
                // SAFETY: as in `open`, and the index is in bounds.
                unsafe {
                    call_r_callback(|| {
                        crate::rvector::child(sexp, index, true).map(|child| slot.set(child))
                    })?
                }
            };
            visit(i, child);
        }
        Ok(())
    }
}

/// ` (element <k>)` for one 0-based `index`: the position suffix of a single
/// per-element failure, as [`BatchedErrors`] writes it.
pub(crate) fn element_position(index: usize) -> String {
    let mut s = String::new();
    push_positions(&mut s, "element", std::iter::once(index + 1));
    s
}

// endregion

#[cfg(test)]
mod tests;
