//! Rooted named lists. The first name lookup builds the index; collecting
//! pairs to return them to R never needs a Rust copy of the names.

use std::cell::OnceCell;
use std::collections::HashMap;

use crate::from_r::{SexpError, TryFromSexp};
use crate::into_r::IntoR;
use crate::named_vector::NamedPair;
use crate::{SEXP, SexpExt};

use super::{BuiltList, List, ListAccumulator};

/// A rooted named list with O(1) lookup after the first name query.
///
/// Collect `(name, value)` pairs or convert a named [`List`] or [`BuiltList`] with `try_from`.
/// Reading by position and returning the list to R do not build the index.
/// Do not change the names through an alias after the first name query.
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
    list: BuiltList,
    index: OnceCell<HashMap<String, usize>>,
}

/// Collect `(K, V)` or `&(K, V)` pairs in order, preserving repeated and empty
/// names. Keys implement `AsRef<str>`, values implement [`IntoR`]. Borrowed
/// pairs clone only the values, one at a time, and need `V: Clone`. Even
/// an empty iterator produces `names = character(0)`. As for [`BuiltList`],
/// keep any raw input SEXPs rooted until they are stored in the list.
///
/// ```no_run
/// use miniextendr_api::NamedList;
/// let list: NamedList = [("a", 1), ("a", 2)].into_iter().collect();
/// assert_eq!(list.len(), 2);
/// assert_eq!(list.get::<i32>("a").unwrap(), Some(1));
/// ```
impl<P: NamedPair<Value: IntoR>> FromIterator<P> for NamedList {
    fn from_iter<I: IntoIterator<Item = P>>(pairs: I) -> Self {
        let pairs = pairs.into_iter();
        let mut list = ListAccumulator::named(pairs.size_hint().0);
        for (name, value) in pairs.map(NamedPair::split) {
            list.push_named(name.as_ref(), value);
        }
        Self {
            list: list.into_list(),
            index: OnceCell::new(),
        }
    }
}

impl Default for NamedList {
    fn default() -> Self {
        std::iter::empty::<(&str, ())>().collect()
    }
}

impl TryFrom<List> for NamedList {
    type Error = SexpError;

    fn try_from(list: List) -> Result<Self, Self::Error> {
        // SAFETY: List is a VECSXP. Root it before inspecting its attributes.
        unsafe { BuiltList::from_root(crate::Preserved::new(list)) }.try_into()
    }
}

/// Move the existing root without copying the list or re-preserving it.
impl TryFrom<BuiltList> for NamedList {
    type Error = SexpError;

    fn try_from(list: BuiltList) -> Result<Self, Self::Error> {
        if list.names().is_none() {
            return Err(SexpError::InvalidValue(
                "list has no names attribute".into(),
            ));
        }
        Ok(Self {
            list,
            index: OnceCell::new(),
        })
    }
}

impl From<NamedList> for BuiltList {
    fn from(named: NamedList) -> Self {
        named.list
    }
}

impl NamedList {
    fn index(&self) -> &HashMap<String, usize> {
        self.index.get_or_init(|| {
            let mut index = HashMap::with_capacity(self.list.as_sexp().len());
            for (i, s) in self.list.text_names() {
                if !s.is_empty() && !index.contains_key(s) {
                    index.insert(
                        s.to_owned(),
                        usize::try_from(i).expect("non-negative position"),
                    );
                }
            }
            index
        })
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
        let &idx = self.index().get(name)?;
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
        self.index().contains_key(name)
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
        self.index().len()
    }

    /// Borrow the underlying view. Keep this owner alive while using it.
    #[inline]
    pub fn as_list(&self) -> List {
        *self.list
    }

    /// Iterate over indexed names (unordered).
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.index().keys().map(|s| s.as_str())
    }

    /// Iterate over `(name, position)` pairs (unordered).
    pub fn entries(&self) -> impl Iterator<Item = (&str, usize)> {
        self.index().iter().map(|(k, &v)| (k.as_str(), v))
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
        List::try_from_sexp(sexp)?.try_into()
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
