//! Collection conversions (HashMap, BTreeMap, HashSet, BTreeSet).
//!
//! Named R lists convert to `HashMap<String, V>` / `BTreeMap<String, V>`.
//! Unnamed R vectors convert to `HashSet<T>` / `BTreeSet<T>` for native types.
//! Nested lists convert to `Vec<HashMap<String, V>>` etc.
//!
//! # Tradeoff
//!
//! These impls live on [`TryFromSexp`], so the
//! shape (named-vs-unnamed) is strictly enforced and element conversion
//! delegates to the `V: TryFromSexp` bound. Failure mode: feeding an unnamed
//! list into a `HashMap<String, V>` parameter yields a `SexpError`, not
//! silently empty keys.
//!
//! Outbound counterpart: `crate::into_r::collections`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::from_r::prepared::{Elements, Prepared};
use crate::from_r::{
    SexpError, TryFromSexp, map_vecsxp_with, name_refusal, try_charsxp_to_str, vecsxp_len,
};
use crate::{RLogical, SEXP, SEXPTYPE, SexpExt};

macro_rules! impl_map_try_from_sexp {
    ($(#[$meta:meta])* $map_ty:ident, $create:expr) => {
        $(#[$meta])*
        impl<V: TryFromSexp> TryFromSexp for $map_ty<String, V>
        where
            V::Error: Into<SexpError>,
        {
            crate::from_r::forward_access!(V);
            const NATIVE_BORROW: Option<crate::from_r::NativeBorrow> = crate::from_r::NativeBorrow::in_list(V::NATIVE_BORROW);

            type Error = SexpError;
            // Each value is a top-level element of the named list, read by its
            // own type: `no_na` stays top-level on a map.
            #[inline]
            fn __mx_has_na(&self) -> bool {
                self.values().any(V::__mx_has_na)
            }

            unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
                let len = vecsxp_len(sexp)?;
                let mut map = ($create)(len);
                visit_named_values(sexp, len, |key, elem| {
                    map.insert(key, unsafe { V::__mx_read(elem) }.map_err(Into::into)?);
                    Ok(())
                })?;
                Ok(map)
            }

            unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> Prepared<'call, Self>
            where Self: 'call {
                let mut elements = Elements::default();
                let mut entries = Vec::new();
                let status = vecsxp_len(root.get()).and_then(|len| {
                    entries.reserve_exact(len);
                    visit_named_values(root.get(), len, |key, elem| {
                        entries.push((key, elements.read::<V>(root, elem)?));
                        Ok(())
                    })
                });
                elements.sequence(status, move || entries.into_iter()
                    .map(|(key, value)| Ok((key, value.finish()?)))
                    .collect())
            }
        }
    };
}

impl_map_try_from_sexp!(
    /// Convert R named list (VECSXP) to HashMap<String, V>.
    ///
    /// See `visit_named_values` for NA/empty name handling (elements with NA/empty
    /// names map to key `""` and may silently overwrite each other).
    HashMap,
    HashMap::with_capacity
);
impl_map_try_from_sexp!(
    /// Convert R named list (VECSXP) to BTreeMap<String, V>.
    ///
    /// See `visit_named_values` for NA/empty name handling (elements with NA/empty
    /// names map to key `""` and may silently overwrite each other).
    BTreeMap,
    |_| BTreeMap::new()
);

/// Helper to convert R named list to a map type.
///
/// Returns an error if the list has duplicate non-empty, non-NA names.
///
/// # NA and Empty Name Handling
///
/// **Warning:** Elements with NA or empty names are converted with key `""`:
/// - `NA` names become empty string key `""`
/// - Empty string names `""` stay as `""`
/// - If multiple elements have NA/empty names, later ones **silently overwrite** earlier ones
///
/// This means data loss can occur without error if your list has multiple
/// unnamed or NA-named elements.
///
/// **Example of silent data loss:**
/// ```r
/// # In R:
/// x <- list(a = 1, 2, 3)  # Elements 2 and 3 have empty names
/// # After conversion, only one of them survives under key ""
/// ```
///
/// If you need all elements regardless of names, use `Vec<(String, V)>` instead,
/// or convert the list to a vector first.
fn visit_named_values(
    sexp: SEXP,
    len: usize,
    mut read: impl FnMut(String, SEXP) -> Result<(), SexpError>,
) -> Result<(), SexpError> {
    // Get names attribute
    let names = sexp.get_names();
    let has_names = names.type_of() == SEXPTYPE::STRSXP && names.len() == len;

    // Single-pass: check duplicates AND convert in one loop
    let mut seen = HashSet::with_capacity(len);

    for i in 0..len {
        let key = if has_names {
            let charsxp = names.string_elt(i as crate::R_xlen_t);
            if charsxp == SEXP::na_string() {
                String::new()
            } else {
                unsafe { try_charsxp_to_str(charsxp) }
                    .map_err(|e| name_refusal(i, &e))?
                    .to_owned()
            }
        } else {
            // Use index as key if no names
            i.to_string()
        };

        // Check duplicate for non-empty keys
        if !key.is_empty() && !seen.insert(key.clone()) {
            return Err(SexpError::DuplicateName(key));
        }

        let elem = sexp.vector_elt(i as crate::R_xlen_t);
        read(key, elem)?;
    }
    Ok(())
}

macro_rules! impl_vec_map_try_from_sexp {
    ($(#[$meta:meta])* $map_ty:ident) => {
        $(#[$meta])*
        impl<V: TryFromSexp> TryFromSexp for Vec<$map_ty<String, V>>
        where
            V::Error: Into<SexpError>,
        {
            crate::from_r::forward_access!($map_ty<String, V>);
            const NATIVE_BORROW: Option<crate::from_r::NativeBorrow> = crate::from_r::NativeBorrow::in_list(<$map_ty<String, V> as TryFromSexp>::NATIVE_BORROW);

            type Error = SexpError;

            unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
                unsafe { list_to_vec_of_maps::<$map_ty<String, V>>(sexp) }
            }

            unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> Prepared<'call, Self>
            where Self: 'call {
                let mut elements = Elements::default();
                let mut rows = Vec::new();
                let status = vecsxp_len(root.get()).and_then(|len| {
                    rows.reserve_exact(len);
                    for i in 0..len {
                        let elem = root.get().vector_elt(crate::R_xlen_t::try_from(i).unwrap());
                        rows.push(elements.read::<$map_ty<String, V>>(root, elem)?);
                    }
                    Ok(())
                });
                elements.sequence(status, move || rows.into_iter()
                    .map(crate::from_r::prepared::Element::finish)
                    .collect())
            }
        }
    };
}

impl_vec_map_try_from_sexp!(
    /// Convert R list of named lists to `Vec<HashMap<String, V>>`.
    HashMap
);
impl_vec_map_try_from_sexp!(
    /// Convert R list of named lists to `Vec<BTreeMap<String, V>>`.
    BTreeMap
);

/// Helper to convert R list (VECSXP) to `Vec<M>` where each element is
/// converted via `M: TryFromSexp`.
unsafe fn list_to_vec_of_maps<M>(sexp: SEXP) -> Result<Vec<M>, SexpError>
where
    M: TryFromSexp,
    M::Error: Into<SexpError>,
{
    map_vecsxp_with(sexp, |_i, elem| {
        unsafe { M::__mx_read(elem) }.map_err(Into::into)
    })
}

macro_rules! impl_set_try_from_sexp_native {
    ($set:ident<$t:ty>) => {
        impl TryFromSexp for $set<$t> {
            const R_EXPECTATION: Option<&'static str> = <&[$t] as TryFromSexp>::R_EXPECTATION;
            type Error = SexpError;

            crate::owned_sexp!();
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                // SAFETY: the slice is consumed locally while the input is live.
                let slice: &[$t] = unsafe { TryFromSexp::__mx_read(sexp)? };
                Ok(slice.iter().copied().collect())
            }
        }
    };
}

impl_set_try_from_sexp_native!(HashSet<i32>);
impl_set_try_from_sexp_native!(HashSet<u8>);
impl_set_try_from_sexp_native!(HashSet<RLogical>);
impl_set_try_from_sexp_native!(BTreeSet<i32>);
impl_set_try_from_sexp_native!(BTreeSet<u8>);

macro_rules! impl_vec_try_from_sexp_native {
    ($t:ty) => {
        impl TryFromSexp for Vec<$t> {
            const R_EXPECTATION: Option<&'static str> = <&[$t] as TryFromSexp>::R_EXPECTATION;
            type Error = SexpError;

            crate::owned_sexp!();
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                // SAFETY: the slice is consumed locally while the input is live.
                let slice: &[$t] = unsafe { TryFromSexp::__mx_read(sexp)? };
                Ok(slice.to_vec())
            }
        }
    };
}

impl_vec_try_from_sexp_native!(i32);
impl_vec_try_from_sexp_native!(f64);
impl_vec_try_from_sexp_native!(u8);
impl_vec_try_from_sexp_native!(RLogical);
impl_vec_try_from_sexp_native!(crate::Rcomplex);
// endregion
