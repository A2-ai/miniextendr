//! Logical type conversions (Rboolean, bool, Option variants).
//!
//! **`LGLSXP` literals here are the source of truth (#882).** `bool`/`Rboolean`
//! are deliberately *not* `RNativeType` — R logical vectors are stored as `i32`
//! (that's `RLogical`), and these impls translate the three-state TRUE/FALSE/NA
//! `LGLSXP` payload into a two-state Rust `bool`. There is no `T::SEXP_TYPE` to
//! derive the tag from for `bool`; the literal is the boundary, leave it.
//!
//! Handles the three R logical states (TRUE, FALSE, NA) and maps them to Rust:
//!
//! | Rust Type | NA Handling |
//! |-----------|-------------|
//! | `Rboolean` | Error on NA |
//! | `bool` | Error on NA |
//! | `Option<Rboolean>` | `None` on NA |
//! | `Option<bool>` | `None` on NA |
//!
//! # Tradeoff
//!
//! Use `Option<bool>` / `Option<Rboolean>` if R might pass `NA` — the plain
//! `bool` / `Rboolean` impls treat NA as a conversion failure. Failure mode
//! of binding a plain `bool` when callers can pass `NA`: every NA argument
//! surfaces as `SexpNaError` at the call site, which is usually not what you
//! want for an interactive R API.
//!
//! The optional native scalars live here too: `Option<i32>`, `Option<f64>`,
//! `Option<u8>` and `Option<Rcomplex>` read `NULL`, their own type's `NA`
//! (raw has none) and a plain `NA`, R's untyped missing value, as `None`
//! (#2305, [`is_null_or_plain_na`]). A logical `NA` is already `None` for
//! the logical forms.
//!
//! Outbound counterpart: `bool` / `Option<bool>` impls in
//! [`crate::into_r`].

use crate::from_r::{
    SexpError, SexpNaError, TryFromSexp, is_null_or_plain_na, is_null_or_plain_na_unchecked,
};
use crate::{IsNA, RLogical, Rboolean, SEXP, SEXPTYPE, SexpExt};

impl TryFromSexp for Rboolean {
    type Error = SexpError;

    crate::owned_sexp!();
    #[inline]
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let raw: RLogical = TryFromSexp::try_from_sexp(sexp)?;
        match raw.to_option_bool() {
            Some(false) => Ok(Rboolean::FALSE),
            Some(true) => Ok(Rboolean::TRUE),
            None => Err(SexpNaError {
                sexp_type: SEXPTYPE::LGLSXP,
            }
            .into()),
        }
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        let raw: RLogical = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        match raw.to_option_bool() {
            Some(false) => Ok(Rboolean::FALSE),
            Some(true) => Ok(Rboolean::TRUE),
            None => Err(SexpNaError {
                sexp_type: SEXPTYPE::LGLSXP,
            }
            .into()),
        }
    }
}

impl TryFromSexp for Option<Rboolean> {
    type Error = SexpError;

    crate::owned_sexp!();
    #[inline]
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        let raw: RLogical = TryFromSexp::try_from_sexp(sexp)?;
        match raw.to_option_bool() {
            Some(false) => Ok(Some(Rboolean::FALSE)),
            Some(true) => Ok(Some(Rboolean::TRUE)),
            None => Ok(None),
        }
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        let raw: RLogical = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        match raw.to_option_bool() {
            Some(false) => Ok(Some(Rboolean::FALSE)),
            Some(true) => Ok(Some(Rboolean::TRUE)),
            None => Ok(None),
        }
    }
}

impl TryFromSexp for bool {
    type Error = SexpError;

    crate::owned_sexp!();
    #[inline]
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let raw: RLogical = TryFromSexp::try_from_sexp(sexp)?;
        raw.to_option_bool().ok_or_else(|| {
            SexpNaError {
                sexp_type: SEXPTYPE::LGLSXP,
            }
            .into()
        })
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        let raw: RLogical = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        raw.to_option_bool().ok_or_else(|| {
            SexpNaError {
                sexp_type: SEXPTYPE::LGLSXP,
            }
            .into()
        })
    }
}

impl TryFromSexp for Option<bool> {
    type Error = SexpError;

    crate::owned_sexp!();
    #[inline]
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        // NULL -> None
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        let raw: RLogical = TryFromSexp::try_from_sexp(sexp)?;
        Ok(raw.to_option_bool())
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        // NULL -> None
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        let raw: RLogical = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        Ok(raw.to_option_bool())
    }
}

impl TryFromSexp for Option<RLogical> {
    type Error = SexpError;

    crate::owned_sexp!();
    #[inline]
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        let raw: RLogical = TryFromSexp::try_from_sexp(sexp)?;
        if raw.is_na() { Ok(None) } else { Ok(Some(raw)) }
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        let raw: RLogical = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        if raw.is_na() { Ok(None) } else { Ok(Some(raw)) }
    }
}

impl TryFromSexp for Option<i32> {
    type Error = SexpError;

    crate::owned_sexp!();
    #[inline]
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if is_null_or_plain_na(sexp) {
            return Ok(None);
        }
        // The i32 TryFromSexp impl now returns SexpNaError for NA_integer_.
        // Treat that as None here; propagate all other errors.
        match TryFromSexp::try_from_sexp(sexp) {
            Ok(value) => Ok(Some(value)),
            Err(SexpError::Na(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        if unsafe { is_null_or_plain_na_unchecked(sexp) } {
            return Ok(None);
        }
        match unsafe { TryFromSexp::try_from_sexp_unchecked(sexp) } {
            Ok(value) => Ok(Some(value)),
            Err(SexpError::Na(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

impl TryFromSexp for Option<f64> {
    type Error = SexpError;

    crate::owned_sexp!();
    #[inline]
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if is_null_or_plain_na(sexp) {
            return Ok(None);
        }
        let value: f64 = TryFromSexp::try_from_sexp(sexp)?;
        if value.is_na() {
            Ok(None)
        } else {
            Ok(Some(value))
        }
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        if unsafe { is_null_or_plain_na_unchecked(sexp) } {
            return Ok(None);
        }
        let value: f64 = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        if value.is_na() {
            Ok(None)
        } else {
            Ok(Some(value))
        }
    }
}

impl TryFromSexp for Option<u8> {
    type Error = SexpError;

    crate::owned_sexp!();
    #[inline]
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if is_null_or_plain_na(sexp) {
            return Ok(None);
        }
        let value: u8 = TryFromSexp::try_from_sexp(sexp)?;
        Ok(Some(value))
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        if unsafe { is_null_or_plain_na_unchecked(sexp) } {
            return Ok(None);
        }
        let value: u8 = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        Ok(Some(value))
    }
}

impl TryFromSexp for Option<crate::Rcomplex> {
    type Error = SexpError;

    crate::owned_sexp!();
    #[inline]
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if is_null_or_plain_na(sexp) {
            return Ok(None);
        }
        let value: crate::Rcomplex = TryFromSexp::try_from_sexp(sexp)?;
        // R's complex `NA` check: either part is `NA_real_` (`R_IsNA`).
        if value.is_na() {
            Ok(None)
        } else {
            Ok(Some(value))
        }
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        if unsafe { is_null_or_plain_na_unchecked(sexp) } {
            return Ok(None);
        }
        let value: crate::Rcomplex = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        if value.is_na() {
            Ok(None)
        } else {
            Ok(Some(value))
        }
    }
}
// endregion
