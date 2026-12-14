//! Integration with the `indexmap` crate.
//!
//! Provides conversions between R named lists and `IndexMap<String, T>` types,
//! preserving insertion order in both directions.
//!
//! | R Type | Rust Type | Notes |
//! |--------|-----------|-------|
//! | named `list()` | `IndexMap<String, T>` | Order preserved |
//!
//! **Unnamed elements:** When converting from R, unnamed list elements receive
//! auto-generated names ("V1", "V2", ...) similar to R's behavior.
//!
//! # Features
//!
//! Enable this module with the `indexmap` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["indexmap"] }
//! ```
//!
//! # Example
//!
//! ```ignore
//! use indexmap::IndexMap;
//!
//! #[miniextendr]
//! fn get_config() -> IndexMap<String, i32> {
//!     let mut map = IndexMap::new();
//!     map.insert("width".to_string(), 800);
//!     map.insert("height".to_string(), 600);
//!     map.insert("depth".to_string(), 24);
//!     map
//! }
//!
//! #[miniextendr]
//! fn process_options(opts: IndexMap<String, String>) -> String {
//!     opts.into_iter()
//!         .map(|(k, v)| format!("{}={}", k, v))
//!         .collect::<Vec<_>>()
//!         .join(", ")
//! }
//! ```
//!
//! # Why IndexMap?
//!
//! Use `IndexMap` instead of `HashMap` when:
//! - Order matters (R lists preserve insertion order)
//! - You need deterministic iteration order for reproducibility
//! - You're round-tripping data through R and want stable ordering

pub use indexmap::IndexMap;

use crate::from_r::prepared::{Elements, Prepared};
use crate::from_r::{SexpError, TryFromSexp, charsxp_to_string_lossy, vecsxp_len};
use crate::gc_protect::OwnedProtect;
use crate::into_r::IntoR;
use crate::sys::Rf_allocVector;
use crate::{R_xlen_t, SEXP, SEXPTYPE, SexpExt};

// region: TryFromSexp for IndexMap<String, T>

impl<T> TryFromSexp for IndexMap<String, T>
where
    T: TryFromSexp<Error = SexpError>,
{
    crate::from_r::forward_access!(T);
    const R_EXPECTATION: Option<&'static str> = Some("a list");
    const NATIVE_BORROW: Option<crate::from_r::NativeBorrow> =
        crate::from_r::NativeBorrow::in_list(T::NATIVE_BORROW);

    type Error = SexpError;
    // Each value is a top-level element of the named list, read by its own
    // type: `no_na` stays top-level on a map.
    #[inline]
    fn __mx_has_na(&self) -> bool {
        self.values().any(T::__mx_has_na)
    }

    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        let len = vecsxp_len(sexp)?;
        let mut map = IndexMap::with_capacity(len);
        visit_indexed_values(sexp, len, |name, elem| {
            let value = unsafe { T::__mx_read(elem) }.map_err(|e| element_error(&name, &e))?;
            map.insert(name, value);
            Ok(())
        })?;
        Ok(map)
    }

    unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> Prepared<'call, Self>
    where
        Self: 'call,
    {
        let mut elements = Elements::default();
        let mut entries = Vec::new();
        let status = vecsxp_len(root.get()).and_then(|len| {
            entries.reserve_exact(len);
            visit_indexed_values(root.get(), len, |name, elem| {
                let value = elements
                    .read::<T>(root, elem)
                    .map_err(|e| element_error(&name, &e))?;
                entries.push((name, value));
                Ok(())
            })
        });
        elements.sequence(status, move || {
            entries
                .into_iter()
                .map(|(name, value)| {
                    let value = value.finish().map_err(|e| element_error(&name, &e))?;
                    Ok((name, value))
                })
                .collect()
        })
    }
}

fn element_error(name: &str, error: &SexpError) -> SexpError {
    SexpError::InvalidValue(format!("failed to convert element '{name}': {error}"))
}

fn visit_indexed_values(
    sexp: SEXP,
    len: usize,
    mut read: impl FnMut(String, SEXP) -> Result<(), SexpError>,
) -> Result<(), SexpError> {
    // Get names attribute (may be NULL if no names)
    let names_sexp = sexp.get_names();
    // Only use names if present and length matches the list length
    let has_names = names_sexp != SEXP::nil() && names_sexp.len() == len;

    for i in 0..len {
        // Get name for this element
        let name = if has_names {
            let name_charsxp = names_sexp.string_elt(i as R_xlen_t);
            // NA, missing, or empty name -> generate auto name. Non-UTF-8
            // bytes are lossily decoded rather than falling back.
            match unsafe { charsxp_to_string_lossy(name_charsxp) } {
                Some(s) if !s.is_empty() => s,
                _ => format!("V{}", i + 1),
            }
        } else {
            // No names attribute -> generate auto name
            format!("V{}", i + 1)
        };

        // Get and convert element
        let elem_sexp = sexp.vector_elt(i as R_xlen_t);
        read(name, elem_sexp)?;
    }
    Ok(())
}
// endregion

// region: IntoR for IndexMap<String, T>

impl<T> IntoR for IndexMap<String, T>
where
    T: IntoR,
{
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        let n = self.len();
        let list = unsafe { OwnedProtect::new(Rf_allocVector(SEXPTYPE::VECSXP, n as R_xlen_t)) };
        let names = unsafe { OwnedProtect::new(Rf_allocVector(SEXPTYPE::STRSXP, n as R_xlen_t)) };

        for (i, (key, value)) in self.into_iter().enumerate() {
            // `value.into_sexp()` and `checked_mkchar` can trigger GC;
            // `list` and `names` are protected for the duration by OwnedProtect.
            unsafe {
                list.get().set_vector_elt(i as R_xlen_t, value.into_sexp());
                let charsxp = crate::altrep_impl::checked_mkchar(&key);
                names.get().set_string_elt(i as R_xlen_t, charsxp);
            }
        }

        list.get().set_names(names.get());
        // Guards drop here; the returned SEXP is rooted by the caller.
        Ok(list.get())
    }
}
// endregion

// region: RIndexMapOps adapter trait

/// Adapter trait for [`IndexMap`] operations.
///
/// Provides ordered dictionary operations.
/// Requires `T: Clone + IntoR` for some methods that return values.
///
/// # Example
///
/// ```
/// use miniextendr_api::indexmap_impl::{IndexMap, RIndexMapOps};
///
/// let scores = IndexMap::from([(String::from("red"), 3), (String::from("blue"), 5)]);
/// assert_eq!(RIndexMapOps::keys(&scores), ["red", "blue"]);
/// ```
pub trait RIndexMapOps<T> {
    /// Get the number of entries.
    fn len(&self) -> i32;

    /// Check if the map is empty.
    fn is_empty(&self) -> bool;

    /// Get all keys in order.
    fn keys(&self) -> Vec<String>;

    /// Check if a key exists.
    fn contains_key(&self, key: &str) -> bool;

    /// Get the value at an index (0-based).
    fn get_index(&self, index: i32) -> Option<(String, T)>
    where
        T: Clone;

    /// Get the key at an index (0-based).
    fn get_key_at(&self, index: i32) -> Option<String>;

    /// Get the first key-value pair.
    fn first(&self) -> Option<(String, T)>
    where
        T: Clone;

    /// Get the last key-value pair.
    fn last(&self) -> Option<(String, T)>
    where
        T: Clone;

    /// Get the index of a key, or -1 if not found.
    fn get_index_of(&self, key: &str) -> i32;
}

impl<T> RIndexMapOps<T> for IndexMap<String, T> {
    fn len(&self) -> i32 {
        // R lengths are 32-bit `int`. A map with more than `i32::MAX` entries
        // can't be represented exactly; saturate rather than silently wrap.
        i32::try_from(IndexMap::len(self)).unwrap_or(i32::MAX)
    }

    fn is_empty(&self) -> bool {
        IndexMap::is_empty(self)
    }

    fn keys(&self) -> Vec<String> {
        IndexMap::keys(self).cloned().collect()
    }

    fn contains_key(&self, key: &str) -> bool {
        IndexMap::contains_key(self, key)
    }

    fn get_index(&self, index: i32) -> Option<(String, T)>
    where
        T: Clone,
    {
        if index < 0 {
            return None;
        }
        // SAFETY: `index >= 0` checked above, so the sign cast cannot lose data.
        #[allow(clippy::cast_sign_loss)]
        let index = index as usize;
        IndexMap::get_index(self, index).map(|(k, v)| (k.clone(), v.clone()))
    }

    fn get_key_at(&self, index: i32) -> Option<String> {
        if index < 0 {
            return None;
        }
        // SAFETY: `index >= 0` checked above, so the sign cast cannot lose data.
        #[allow(clippy::cast_sign_loss)]
        let index = index as usize;
        IndexMap::get_index(self, index).map(|(k, _)| k.clone())
    }

    fn first(&self) -> Option<(String, T)>
    where
        T: Clone,
    {
        IndexMap::first(self).map(|(k, v)| (k.clone(), v.clone()))
    }

    fn last(&self) -> Option<(String, T)>
    where
        T: Clone,
    {
        IndexMap::last(self).map(|(k, v)| (k.clone(), v.clone()))
    }

    fn get_index_of(&self, key: &str) -> i32 {
        IndexMap::get_index_of(self, key)
            // R `int` index; saturate at `i32::MAX` for maps too large to index
            // exactly (rather than silently wrapping into a bogus index).
            .map(|i| i32::try_from(i).unwrap_or(i32::MAX))
            .unwrap_or(-1)
    }
}

#[cfg(test)]
mod tests;
// endregion
