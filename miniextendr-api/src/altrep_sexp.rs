//! `AltrepSexp` — a rooted `!Send + !Sync` handle to an ALTREP vector.
//!
//! R uses ALTREP (Alternative Representations) for common idioms like `1:N`,
//! `seq_len(N)`, and `as.character(1:N)`. These vectors are lazily materialized:
//! calling `DATAPTR_RO` triggers allocation, GC, and C callbacks inside R's
//! runtime. This must only happen on the R main thread.
//!
//! This module provides two complementary tools:
//!
//! - **[`AltrepSexp`]** — a root that keeps an ALTREP vector alive
//!   and prevents it from crossing thread boundaries at compile time.
//! - **[`ensure_materialized`]** — prepares supported ALTREP vectors on the R
//!   main thread and returns the original handle. R API calls stay on that thread.
//!
//! # How ALTREP flows through miniextendr
//!
//! | Parameter type | ALTREP handling |
//! |---|---|
//! | [`RVector<T>`](crate::RVector) | Read on demand, element by element or in blocks |
//! | Typed (`Vec<i32>`, `&[f64]`) | Auto-materialized via `DATAPTR_RO` in `TryFromSexp` |
//! | `SEXP` | Auto-materialized via [`ensure_materialized`] in `TryFromSexp` |
//! | [`AltrepSexp`] | Rooted without materializing. `!Send + !Sync`. |
//! | `extern "C-unwind"` raw SEXP | No conversion — receives raw SEXP as-is |
//!
//! # Usage
//!
//! ```no_run
//! use miniextendr_api::{Altrep, AltrepSexp, SexpError, miniextendr};
//!
//! #[miniextendr]
//! pub fn altrep_length(x: AltrepSexp) -> usize {
//!     x.len()
//! }
//!
//! # fn example() -> Result<(), SexpError> {
//! let x: AltrepSexp = Altrep(vec![3_i32, 5, 7]).try_into()?;
//! assert_eq!(x.len(), 3);
//! # Ok(()) }
//! ```

use crate::externalptr::PoolRoot;
use crate::from_r::{NativeBorrow, r_slice};
use crate::{
    Altrep, IntoR, IntoRAltrep, Rcomplex, SEXP, SEXPTYPE, SexpError, SexpExt, TryFromSexp, sys,
};

/// A rooted ALTREP vector. Keeps the original R object alive, without
/// requesting a data pointer. Dropping the handle releases its root.
///
/// This type prevents ALTREP vectors from being accidentally sent to rayon
/// or other worker threads where `DATAPTR_RO` would invoke R internals
/// (undefined behavior).
///
/// # As a `#[miniextendr]` parameter
///
/// `AltrepSexp` implements [`TryFromSexp`], so it
/// can be used directly as a function parameter. It **only accepts ALTREP
/// vectors** — non-ALTREP input produces an error.
///
/// ```no_run
/// use miniextendr_api::{AltrepSexp, miniextendr};
/// #[miniextendr]
/// pub fn altrep_info(x: AltrepSexp) -> String {
///     format!("{:?}, len={}", x.sexptype(), x.len())
/// }
/// ```
///
/// ```r
/// altrep_info(1:10)          # OK — 1:10 is ALTREP
/// altrep_info(c(1L, 2L, 3L)) # Error: "expected an ALTREP vector"
/// ```
///
/// # Construction
///
/// Use `AltrepSexp::try_from(Altrep(owner))` for a Rust owner or
/// [`Self::try_from_sexp`] for a live R object. To check only the flag,
/// use [`SexpExt::is_altrep`] without constructing a handle.
///
/// # Materialization
///
/// All materialization methods must be called on the R main thread.
///
/// - [`AltrepSexp::materialize`] — prepares the elements and returns the original SEXP
/// - [`AltrepSexp::materialize_integer`] — materialize INTSXP and return `&[i32]`
/// - [`AltrepSexp::materialize_real`] — materialize REALSXP and return `&[f64]`
/// - [`AltrepSexp::materialize_logical`] — materialize LGLSXP and return `&[i32]`
/// - [`AltrepSexp::materialize_raw`] — materialize RAWSXP and return `&[u8]`
/// - [`AltrepSexp::materialize_complex`] — materialize CPLXSXP and return `&[Rcomplex]`
/// - [`AltrepSexp::materialize_strings`] — materialize STRSXP to `Vec<Option<String>>`
///
/// # Thread safety
///
/// `AltrepSexp` is `!Send + !Sync`. For parallel computation, extract Rust
/// values on the R main thread. For example, [`Self::materialize_strings`]
/// returns owned strings that can be moved into a worker.
///
/// ```compile_fail,E0277
/// fn requires_send<T: Send>() {}
/// requires_send::<miniextendr_api::AltrepSexp>();
/// ```
/// ```compile_fail,E0277
/// fn requires_sync<T: Sync>() {}
/// requires_sync::<miniextendr_api::AltrepSexp>();
/// ```
pub struct AltrepSexp(PoolRoot);

impl AltrepSexp {
    /// Prepare an ALTREP vector for access on R's main thread and return its handle.
    ///
    /// For integer, real, logical, raw and complex vectors this requests
    /// contiguous storage with `DATAPTR_RO`. For character vectors this reads
    /// each element with `STRING_ELT`. The ALTREP class controls its caching.
    /// Other types pass through. Subsequent R API calls still require the main thread.
    ///
    /// # Safety
    ///
    /// Must be called on the R main thread.
    pub unsafe fn materialize(&self) -> SEXP {
        unsafe { ensure_materialized(self.as_sexp()) }
    }

    /// Materialize and return a typed slice of `f64` (REALSXP).
    ///
    /// # Safety
    ///
    /// Keep the storage immutable for the lifetime of the slice. The SEXP must be REALSXP.
    pub unsafe fn materialize_real(&self) -> &[f64] {
        let ptr = unsafe { sys::DATAPTR_RO(self.as_sexp()) } as *const f64;
        let len = self.len();
        unsafe { r_slice(ptr, len) }
    }

    /// Materialize and return a typed slice of `i32` (INTSXP).
    ///
    /// # Safety
    ///
    /// Keep the storage immutable for the lifetime of the slice. The SEXP must be INTSXP.
    pub unsafe fn materialize_integer(&self) -> &[i32] {
        let ptr = unsafe { sys::DATAPTR_RO(self.as_sexp()) } as *const i32;
        let len = self.len();
        unsafe { r_slice(ptr, len) }
    }

    /// Materialize and return a typed slice of `i32` (LGLSXP, R's internal logical storage).
    ///
    /// # Safety
    ///
    /// Keep the storage immutable for the lifetime of the slice. The SEXP must be LGLSXP.
    pub unsafe fn materialize_logical(&self) -> &[i32] {
        let ptr = unsafe { sys::DATAPTR_RO(self.as_sexp()) } as *const i32;
        let len = self.len();
        unsafe { r_slice(ptr, len) }
    }

    /// Materialize and return a typed slice of `u8` (RAWSXP).
    ///
    /// # Safety
    ///
    /// Keep the storage immutable for the lifetime of the slice. The SEXP must be RAWSXP.
    pub unsafe fn materialize_raw(&self) -> &[u8] {
        let ptr = unsafe { sys::DATAPTR_RO(self.as_sexp()) } as *const u8;
        let len = self.len();
        unsafe { r_slice(ptr, len) }
    }

    /// Materialize and return a typed slice of `Rcomplex` (CPLXSXP).
    ///
    /// # Safety
    ///
    /// Keep the storage immutable for the lifetime of the slice. The SEXP must be CPLXSXP.
    pub unsafe fn materialize_complex(&self) -> &[Rcomplex] {
        let ptr = unsafe { sys::DATAPTR_RO(self.as_sexp()) } as *const Rcomplex;
        let len = self.len();
        unsafe { r_slice(ptr, len) }
    }

    /// Materialize strings into owned Rust data.
    ///
    /// Each element is `None` for `NA_character_`, or `Some(String)` otherwise.
    ///
    /// # Safety
    ///
    /// The SEXP must be STRSXP.
    pub unsafe fn materialize_strings(&self) -> Vec<Option<String>> {
        use crate::from_r::charsxp_to_str_or_panic;
        let x = self.as_sexp();
        let n = x.xlength();
        let mut out = Vec::with_capacity(usize::try_from(n).unwrap());
        for i in 0..n {
            let elt = x.string_elt(i);
            if elt == SEXP::na_string() {
                out.push(None);
            } else {
                out.push(Some(unsafe { charsxp_to_str_or_panic(elt) }.to_owned()));
            }
        }
        out
    }

    /// The original SEXP, rooted while this handle is alive. Does not materialize.
    #[inline]
    pub fn as_sexp(&self) -> SEXP {
        self.0.get()
    }

    /// Get the SEXPTYPE of the underlying vector.
    #[inline]
    pub fn sexptype(&self) -> SEXPTYPE {
        self.as_sexp().type_of()
    }

    /// Get the length of the underlying vector.
    #[inline]
    pub fn len(&self) -> usize {
        self.as_sexp().len()
    }

    /// Check if the underlying vector is empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl TryFromSexp for AltrepSexp {
    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> = Some(NativeBorrow::lazy());
    crate::owned_sexp!();

    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if !sexp.is_altrep() {
            return Err(SexpError::InvalidValue(
                "expected an ALTREP vector but got a non-ALTREP SEXP".to_owned(),
            ));
        }
        // SAFETY: conversion runs on R's thread. The pool protects the input
        // before any allocation, including when a fresh ALTREP has no other root.
        Ok(Self(unsafe { PoolRoot::new(sexp) }))
    }
}

impl<T: IntoRAltrep> TryFrom<Altrep<T>> for AltrepSexp {
    type Error = SexpError;

    fn try_from(owner: Altrep<T>) -> Result<Self, Self::Error> {
        Self::try_from_sexp(owner.into_sexp())
    }
}

impl IntoR for AltrepSexp {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.as_sexp())
    }
}

impl std::fmt::Debug for AltrepSexp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AltrepSexp")
            .field("sexptype", &self.sexptype())
            .field("len", &self.len())
            .finish()
    }
}

/// Prepare an ALTREP vector in place. Ordinary R objects pass through directly.
/// [`TryFromSexp`] calls this for a `SEXP` parameter
/// inside a generated wrapper.
/// Keep R API access on the R main thread, including later element reads.
///
/// # Safety
///
/// Call on the R main thread with `sexp` rooted across materialization.
#[inline]
pub unsafe fn ensure_materialized(sexp: SEXP) -> SEXP {
    if !sexp.is_altrep() {
        return sexp;
    }
    match sexp.type_of() {
        SEXPTYPE::STRSXP => {
            for i in 0..sexp.xlength() {
                let _ = sexp.string_elt(i);
            }
        }
        SEXPTYPE::INTSXP
        | SEXPTYPE::REALSXP
        | SEXPTYPE::LGLSXP
        | SEXPTYPE::RAWSXP
        | SEXPTYPE::CPLXSXP => {
            let _ = unsafe { sys::DATAPTR_RO(sexp) };
        }
        _ => {}
    }
    sexp
}

#[cfg(test)]
mod tests;
