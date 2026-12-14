//! Collection conversions (HashMap, BTreeMap, HashSet, BTreeSet) to R.
//!
//! - `HashMap<String, V>` / `BTreeMap<String, V>` → named R list
//! - `HashSet<T>` / `BTreeSet<T>` → unnamed R vector (via Vec intermediary)
//!
//! # Tradeoff
//!
//! Choose `BTreeMap` over `HashMap` when stable element order in the resulting
//! R list matters (testthat snapshots, deterministic file output) — `HashMap`
//! iteration order is unspecified and varies between runs. The same applies
//! to `BTreeSet` vs `HashSet`. Failure mode of using `HashMap` for a result
//! the user `expect_equal()`s by position: flaky tests across runs / R
//! versions.
//!
//! Inbound counterpart: `crate::from_r::collections`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;

use crate::SexpExt;
use crate::into_r::{IntoR, str_to_charsxp_unchecked};
use crate::into_r_error::{ElementFailures, IntoRError};

macro_rules! impl_map_into_r {
    ($(#[$meta:meta])* $map_ty:ident) => {
        $(#[$meta])*
        impl<V: IntoR> IntoR for $map_ty<String, V> {
            type Error = IntoRError;

            fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
                crate::with_r_thread(|| unsafe {
                    map_to_named_list(self.into_iter(), IntoR::try_into_sexp)
                })
            }

            unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
                unsafe {
                    map_to_named_list(self.into_iter(), |value| value.try_into_sexp_unchecked())
                }
            }

            unsafe fn into_sexp_unchecked(self) -> crate::SEXP {
                unsafe { self.try_into_sexp_unchecked() }
                    .unwrap_or_else(|error| panic!("IntoR conversion failed: {error}"))
            }
        }

        impl<V: IntoR> IntoR for Option<$map_ty<String, V>> {
            type Error = IntoRError;

            fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
                self.map_or_else(|| Ok(crate::SEXP::nil()), IntoR::try_into_sexp)
            }

            unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
                self.map_or_else(|| Ok(crate::SEXP::nil()), |map| unsafe {
                    map.try_into_sexp_unchecked()
                })
            }

            unsafe fn into_sexp_unchecked(self) -> crate::SEXP {
                self.map_or_else(crate::SEXP::nil, |map| unsafe { map.into_sexp_unchecked() })
            }
        }
    };
}

impl_map_into_r!(
    /// Convert HashMap<String, V> to R named list (VECSXP).
    HashMap
);
impl_map_into_r!(
    /// Convert BTreeMap<String, V> to R named list (VECSXP).
    BTreeMap
);

/// Entries of one named list cell in a borrowed data-frame column. Preserve
/// the map's traversal order without rebuilding the map or copying its keys.
#[doc(hidden)]
pub struct BorrowedMap<'a, V>(pub Vec<(&'a str, V)>);

impl<V: IntoR> IntoR for BorrowedMap<'_, V> {
    type Error = IntoRError;

    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        crate::with_r_thread(|| unsafe {
            map_to_named_list(self.0.into_iter(), IntoR::try_into_sexp)
        })
    }

    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        unsafe { map_to_named_list(self.0.into_iter(), |value| value.try_into_sexp_unchecked()) }
    }
}

/// Collect every failed value, preserving the key and its position in the R list.
/// The caller selects the checked or unchecked conversion for each value.
///
/// # Safety
///
/// Must be called on R's main thread.
unsafe fn map_to_named_list<K: AsRef<str> + Into<String>, V: IntoR>(
    iter: impl ExactSizeIterator<Item = (K, V)>,
    convert: impl Fn(V) -> Result<crate::SEXP, V::Error>,
) -> Result<crate::SEXP, IntoRError> {
    let len = iter.len();
    let n = crate::R_xlen_t::try_from(len).map_err(|_| IntoRError::LengthOverflow { len })?;
    unsafe {
        let scope = crate::ProtectScope::new();
        let list = scope.protect_raw(crate::sys::Rf_allocVector_unchecked(
            crate::SEXPTYPE::VECSXP,
            n,
        ));
        let names = scope.protect_raw(crate::sys::Rf_allocVector_unchecked(
            crate::SEXPTYPE::STRSXP,
            n,
        ));
        let mut errors = ElementFailures::default();
        for (i, (key, value)) in iter.enumerate() {
            let name = key.as_ref();
            if i32::try_from(name.len()).is_err() {
                errors.push(i, &IntoRError::StringTooLong { len: name.len() });
                continue;
            }
            match convert(value) {
                Ok(child) => {
                    let idx = crate::R_xlen_t::try_from(i)
                        .expect("index is within the checked map length");
                    list.set_vector_elt_unchecked(idx, child);
                    names.set_string_elt_unchecked(idx, str_to_charsxp_unchecked(name));
                }
                Err(error) => errors.push_entry(i, Some(key.into()), &error),
            }
        }
        if !errors.is_empty() {
            return Err(errors.into_error());
        }
        list.set_attr_unchecked(crate::SEXP::names_symbol(), names);
        Ok(list)
    }
}

/// Convert `HashSet<T>` to R vector.
impl<T> IntoR for HashSet<T>
where
    T: crate::RNativeType + Eq + Hash,
{
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        Ok(unsafe { self.into_sexp_unchecked() })
    }
    fn into_sexp(self) -> crate::SEXP {
        let vec: Vec<T> = self.into_iter().collect();
        vec.into_sexp()
    }
    unsafe fn into_sexp_unchecked(self) -> crate::SEXP {
        let vec: Vec<T> = self.into_iter().collect();
        unsafe { vec.into_sexp_unchecked() }
    }
}

/// Convert `BTreeSet<T>` to R vector.
impl<T> IntoR for BTreeSet<T>
where
    T: crate::RNativeType + Ord,
{
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        Ok(unsafe { self.into_sexp_unchecked() })
    }
    fn into_sexp(self) -> crate::SEXP {
        let vec: Vec<T> = self.into_iter().collect();
        vec.into_sexp()
    }
    unsafe fn into_sexp_unchecked(self) -> crate::SEXP {
        let vec: Vec<T> = self.into_iter().collect();
        unsafe { vec.into_sexp_unchecked() }
    }
}

macro_rules! impl_set_string_into_r {
    ($(#[$meta:meta])* $set_ty:ident) => {
        $(#[$meta])*
        impl IntoR for $set_ty<String> {
            type Error = crate::into_r_error::IntoRError;
            fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
                Ok(self.into_sexp())
            }
            unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
                Ok(unsafe { self.into_sexp_unchecked() })
            }
            fn into_sexp(self) -> crate::SEXP {
                let vec: Vec<String> = self.into_iter().collect();
                vec.into_sexp()
            }
            unsafe fn into_sexp_unchecked(self) -> crate::SEXP {
                let vec: Vec<String> = self.into_iter().collect();
                unsafe { vec.into_sexp_unchecked() }
            }
        }
    };
}

impl_set_string_into_r!(
    /// Convert `HashSet<String>` to R character vector.
    HashSet
);
impl_set_string_into_r!(
    /// Convert `BTreeSet<String>` to R character vector.
    BTreeSet
);
// endregion
