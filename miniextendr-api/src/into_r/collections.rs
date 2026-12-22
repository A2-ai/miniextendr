//! Standard collections to R, eager and as `Altrep<C>`.
//!
//! - `HashMap<String, V>` / `BTreeMap<String, V>` / `IndexMap<String, V>` →
//!   named R list
//! - `VecDeque<T>`, `BinaryHeap<T>`, `LinkedList<T>`, `HashSet<T>`,
//!   `BTreeSet<T>` → the R vector `Vec<T>` makes
//!
//! Every collection keeps its own iteration order; a heap gives its backing
//! order, not a sorted one.
//!
//! # `Altrep<C>`
//!
//! The collection moves to R. A deque and a heap keep their allocation; a
//! list or set moves its elements into a `Vec` once, because it has no
//! element `i`. A map's names are a lazy character vector and its values
//! convert when R first reads them ([`IntoR::OUTLIVES_CALL`]).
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

use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet, LinkedList, VecDeque};

#[cfg(feature = "indexmap")]
use indexmap::IndexMap;

use crate::into_r::{IntoR, str_to_charsxp_unchecked};
use crate::into_r_error::{ElementFailures, IntoRError};
use crate::{IntoRAltrep, NamedVector, OwnedProtect, SEXP, SexpExt};

macro_rules! impl_map_into_r {
    ($(#[$meta:meta])* $map_ty:ident $(, $hasher:ident)?) => {
        $(#[$meta])*
        impl<V: IntoR $(, $hasher)?> IntoR for $map_ty<String, V $(,$hasher)?> {
            type Error = IntoRError;
            const OUTLIVES_CALL: bool = V::OUTLIVES_CALL;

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

        impl<V: IntoR $(, $hasher)?> IntoR for Option<$map_ty<String, V $(,$hasher)?>> {
            type Error = IntoRError;
            const OUTLIVES_CALL: bool = V::OUTLIVES_CALL;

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
    HashMap,
    S
);
impl_map_into_r!(
    /// Convert BTreeMap<String, V> to R named list (VECSXP).
    BTreeMap
);
#[cfg(feature = "indexmap")]
impl_map_into_r!(
    /// Convert IndexMap<String, V> to R named list (VECSXP), in insertion order.
    IndexMap,
    S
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
    let n = crate::into_r_error::r_length(iter.len())?;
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
        for (i, (idx, (key, value))) in (0..n).zip(iter).enumerate() {
            let name = key.as_ref();
            if i32::try_from(name.len()).is_err() {
                errors.push(i, &IntoRError::StringTooLong { len: name.len() });
                continue;
            }
            match convert(value) {
                Ok(child) => {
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

// A consumed heap already owns the desired allocation in traversal order.
// A deque can reuse its allocation, including when the ring wraps. Node
// collections need one move per element to provide random access, never
// iter().nth(i) per callback. Keep eager conversion delegated to Vec so
// fallible elements and factor metadata follow exactly the same policy.
macro_rules! sequence {
    ({$($gen:tt)*} $collection:ty, $this:ident => $values:expr) => {
        impl<$($gen)*> IntoR for Option<$collection> where Vec<T>: IntoR {
            type Error = <Vec<T> as IntoR>::Error;
            const OUTLIVES_CALL: bool = <Vec<T> as IntoR>::OUTLIVES_CALL;
            fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
                self.map_or_else(|| Ok(SEXP::nil()),IntoR::try_into_sexp)
            }
        }
        impl<$($gen)*> IntoR for $collection where Vec<T>: IntoR {
            type Error = <Vec<T> as IntoR>::Error;
            const OUTLIVES_CALL: bool = <Vec<T> as IntoR>::OUTLIVES_CALL;
            fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
                let $this = self;
                let values: Vec<T> = $values;
                values.try_into_sexp()
            }
            unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
                let $this = self;
                let values: Vec<T> = $values;
                unsafe { values.try_into_sexp_unchecked() }
            }
        }
    };
}
sequence!({T} VecDeque<T>, deque => deque.into());
sequence!({T} BinaryHeap<T>, heap => heap.into_vec());
sequence!({T} LinkedList<T>, list => list.into_iter().collect());
sequence!({T} BTreeSet<T>, set => set.into_iter().collect());
sequence!({T, S} HashSet<T, S>, set => set.into_iter().collect());

impl<T> IntoRAltrep for BinaryHeap<T>
where
    Vec<T>: IntoRAltrep,
{
    fn into_sexp_altrep(self) -> SEXP {
        self.into_vec().into_sexp_altrep()
    }
}
macro_rules! indexed {
    ({$($gen:tt)*} $collection:ty) => {
        impl<$($gen)*> IntoRAltrep for $collection where Vec<T>: IntoRAltrep {
            fn into_sexp_altrep(self) -> SEXP {
                self.into_iter().collect::<Vec<_>>().into_sexp_altrep()
            }
        }
    };
}
indexed!({T} LinkedList<T>);
indexed!({T} BTreeSet<T>);
indexed!({T, S} HashSet<T, S>);

// A present i32::MIN can change the R type. Reuse the Vec scan after
// rotating the ring in its existing allocation.
impl IntoRAltrep for VecDeque<Option<i32>> {
    fn into_sexp_altrep(self) -> SEXP {
        Vec::from(self).into_sexp_altrep()
    }
}

// Names and values must come from the *same* traversal. Moving String
// handles retains their buffers. No CHARSXP conversion or key lookup here.
impl<M, V> IntoRAltrep for NamedVector<M>
where
    M: IntoIterator<Item = (String, V)>,
    Vec<V>: IntoRAltrep,
{
    fn into_sexp_altrep(self) -> SEXP {
        let (names, values): (Vec<_>, Vec<_>) = self.0.into_iter().unzip();
        let values = unsafe { OwnedProtect::new(values.into_sexp_altrep()) };
        let names = unsafe { OwnedProtect::new(names.into_sexp_altrep()) };
        values.get().set_names(names.get());
        values.get()
    }
}

// Names and values come from the same traversal, as in `NamedVector`.
macro_rules! impl_map_into_r_altrep {
    ($map:ident $(, $hasher:ident)?) => {
        impl<V: IntoR + 'static $(, $hasher)?> IntoRAltrep for $map<String, V $(, $hasher)?> {
            fn into_sexp_altrep(self) -> SEXP {
                let (names, values) = self.into_iter().unzip();
                super::lazy_list::named_list(names, values)
            }
        }
    };
}
impl_map_into_r_altrep!(HashMap, S);
impl_map_into_r_altrep!(BTreeMap);
#[cfg(feature = "indexmap")]
impl_map_into_r_altrep!(IndexMap, S);
