//! `NamedList` — O(1) name-indexed access to R lists.
//!
//! Wraps a [`List`] and builds a `HashMap<String, usize>` index
//! on construction. Use when accessing multiple elements by name from the
//! same list — each lookup is O(1) instead of O(n).

use std::collections::HashMap;

use crate::from_r::{SexpError, TryFromSexp};
use crate::into_r::IntoR;
use crate::{SEXP, SexpExt};

use super::List;

/// A named list with O(1) name-based element lookup.
///
/// Wraps a [`List`] and builds a `HashMap<String, usize>` index of element names
/// on construction. Use this when you need to access multiple elements by name
/// from the same list — each lookup is O(1) instead of O(n).
///
/// # When to Use
///
/// | Pattern | Type |
/// |---------|------|
/// | Single named lookup | [`List::get_named`] is fine |
/// | Multiple named lookups | `NamedList` (O(n) build + O(1) per lookup) |
/// | Positional access only | [`List`] — no indexing overhead |
///
/// # Name Handling
///
/// - A Latin-1 name is indexed by its UTF-8 translation; `NA`, empty-string
///   and non-text names (marked as bytes, or not valid UTF-8) are excluded
///   from the index
/// - If a name appears more than once, the **first** occurrence wins, as with
///   R's `x[["name"]]` and [`List::get_named`]; check
///   [`List::first_duplicate_name`] to refuse such a list instead
/// - Positional access via [`get_index`](Self::get_index) is always available
pub struct NamedList {
    list: List,
    index: HashMap<String, usize>,
}

impl NamedList {
    /// Build a `NamedList` from a `List`, indexing all non-empty, non-NA names.
    /// A repeated name indexes its first element.
    ///
    /// Returns `None` if the list has no `names` attribute.
    pub fn new(list: List) -> Option<Self> {
        // No `names` attribute, no `NamedList`.
        list.names()?;
        let mut index = HashMap::with_capacity(list.as_sexp().len());

        for (i, s) in list.text_names() {
            if !s.is_empty() && !index.contains_key(s) {
                // text_names yields only positions in 0..list.len().
                index.insert(s.to_owned(), i.unsigned_abs());
            }
        }

        Some(NamedList { list, index })
    }

    /// Get an element by name with O(1) lookup, converting to type `T`.
    ///
    /// `Ok(None)` means that no element has the name.
    ///
    /// # Errors
    ///
    /// As [`List::get_named`]: [`SexpError::Entry`] if `T` refuses the
    /// element.
    #[inline]
    pub fn get<T>(&self, name: &str) -> Result<Option<T>, SexpError>
    where
        T: TryFromSexp<Access: crate::from_r::access::RawReadable>,
        SexpError: From<T::Error>,
    {
        let Some(elem) = self.get_raw(name) else {
            return Ok(None);
        };
        match T::try_from_sexp(elem) {
            Ok(value) => Ok(Some(value)),
            Err(e) => Err(SexpError::Entry {
                name: name.to_owned(),
                error: Box::new(e.into()),
            }),
        }
    }

    /// Get a raw SEXP element by name with O(1) lookup.
    #[inline]
    pub fn get_raw(&self, name: &str) -> Option<SEXP> {
        let &idx = self.index.get(name)?;
        let idx_isize: isize = idx.try_into().ok()?;
        Some(self.list.as_sexp().vector_elt(idx_isize))
    }

    /// Get element at 0-based index and convert to type `T`.
    ///
    /// Falls through to [`List::get_index`] — no name lookup involved.
    ///
    /// # Errors
    ///
    /// As [`List::get_index`].
    #[inline]
    pub fn get_index<T>(&self, idx: isize) -> Result<Option<T>, SexpError>
    where
        T: TryFromSexp<Access: crate::from_r::access::RawReadable>,
        SexpError: From<T::Error>,
    {
        self.list.get_index(idx)
    }

    /// Check if a name exists in the index.
    #[inline]
    pub fn contains(&self, name: &str) -> bool {
        self.index.contains_key(name)
    }

    /// Number of elements in the list (including unnamed ones).
    #[inline]
    pub fn len(&self) -> isize {
        self.list.len()
    }

    /// Returns `true` if the list is empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Number of indexed (named) elements.
    #[inline]
    pub fn named_len(&self) -> usize {
        self.index.len()
    }

    /// Get the underlying `List`.
    #[inline]
    pub fn as_list(&self) -> List {
        self.list
    }

    /// Consume and return the underlying `List`.
    #[inline]
    pub fn into_list(self) -> List {
        self.list
    }

    /// Iterate over indexed names (unordered).
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.index.keys().map(|s| s.as_str())
    }

    /// Iterate over `(name, position)` pairs (unordered).
    pub fn entries(&self) -> impl Iterator<Item = (&str, usize)> {
        self.index.iter().map(|(k, &v)| (k.as_str(), v))
    }
}

impl IntoR for NamedList {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        self.try_into_sexp()
    }
    #[inline]
    fn into_sexp(self) -> SEXP {
        self.list.into_sexp()
    }
}

impl TryFromSexp for NamedList {
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let list = List::try_from_sexp(sexp)?;
        NamedList::new(list)
            .ok_or_else(|| SexpError::InvalidValue("list has no names attribute".into()))
    }
}

impl TryFromSexp for Option<NamedList> {
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp == SEXP::nil() {
            return Ok(None);
        }
        let named = NamedList::try_from_sexp(sexp)?;
        Ok(Some(named))
    }
}

// IntoList and TryFromList traits are defined in the parent list.rs module.
