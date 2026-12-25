//! `ListAccumulator`: a list built one value at a time, of any length.

use crate::from_r::SexpError;
use crate::gc_protect::OwnedProtect;
use crate::into_r::IntoR;
use crate::{Preserved, SEXP, SexpExt};

use super::{BuiltList, ListMut};

/// A list built one value at a time, for when the length is unknown upfront.
///
/// Each pushed value goes straight into one growing `VECSXP` (doubling when
/// full), which the accumulator roots, so a value needs no root of its own
/// once pushed, and pushing any number of values takes no protect-stack entry
/// per value. [`List::from_values`](super::List::from_values) and
/// [`List::from_pairs`](super::List::from_pairs) collect an iterator this way.
///
/// A [`named`](Self::named) accumulator also grows a names vector: `""` for a
/// value pushed with [`push`](Self::push), and `character(0)` when nothing was
/// pushed (#1907), so an empty result can still become a zero-column data
/// frame.
///
/// Finish with [`IntoR`] (the list, now unrooted: the caller takes it over) or
/// [`into_list`](Self::into_list) (a rooted [`BuiltList`]). Both cut the list
/// to the pushed values.
///
/// The list is rooted by a [`Preserved`] handle, not a protect-stack entry:
/// build, move and drop the accumulator in any order, on R's main thread
/// (`!Send + !Sync`), whatever code runs between pushes. That costs one
/// precious-list cell (two when named).
///
/// # Example
///
/// ```ignore
/// let mut positives = ListAccumulator::new(0);
/// for &item in items {
///     if item > 0 {
///         positives.push(item);
///     }
/// }
/// positives.into_list()
/// ```
pub struct ListAccumulator {
    list: Preserved,
    /// The names vector of a [`named`](Self::named) accumulator, as long as
    /// `list`.
    names: Option<Preserved>,
    /// Values pushed so far.
    len: usize,
    /// The length of `list` (and `names`): the room before the next growth.
    capacity: usize,
}

impl ListAccumulator {
    /// An accumulator for an unnamed list, with room for `capacity` values
    /// before it grows. Call it on R's main thread.
    pub fn new(capacity: usize) -> Self {
        Self::with_capacity(capacity, false)
    }

    /// An accumulator for a named list, with room for `capacity` values
    /// before it grows. Call it on R's main thread.
    pub fn named(capacity: usize) -> Self {
        Self::with_capacity(capacity, true)
    }

    fn with_capacity(capacity: usize, named: bool) -> Self {
        let length = super::list_length(capacity);
        // Each vector is preserved before the next one allocates.
        // SAFETY: R's main thread (the accumulator's contract).
        let list = Preserved::new(unsafe { SEXP::alloc_list(length) });
        let names = named.then(|| Preserved::new(unsafe { SEXP::alloc_strsxp(length) }));
        Self {
            list,
            names,
            len: 0,
            capacity,
        }
    }

    /// Finish as a rooted list: the handle takes the accumulator's root over.
    pub fn into_list(mut self) -> BuiltList {
        self.finish();
        // SAFETY: `self.list` roots a VECSXP.
        unsafe { BuiltList::from_root(self.list) }
    }

    /// Convert `value` and append it. On a named accumulator its name is `""`.
    ///
    /// A [`SEXP`] converts to itself: a fresh, unrooted value can be pushed,
    /// since the accumulator roots it before anything allocates.
    pub fn push(&mut self, value: impl IntoR) {
        self.insert(value.into_sexp(), SEXP::blank_string);
    }

    /// Convert `value` and append it under `name`.
    ///
    /// Panics on an accumulator made without names ([`new`](Self::new)).
    pub fn push_named(&mut self, name: &str, value: impl IntoR) {
        assert!(
            self.names.is_some(),
            "`push_named` on a ListAccumulator without names: make it with `named`"
        );
        self.insert(value.into_sexp(), || SEXP::charsxp(name));
    }

    /// Append a generated column under a literal name, even when other
    /// columns' names and positions depend on the input rows.
    #[doc(hidden)]
    #[inline]
    pub fn push_static(&mut self, names: &'static super::StaticStrings, index: usize, value: SEXP) {
        assert!(self.names.is_some());
        // The first lookup can allocate. Do it only after storing the column.
        self.insert(value, || names.element(index));
    }

    /// Store `sexp` as the next value, growing the list first when it is full.
    #[inline]
    fn insert(&mut self, sexp: SEXP, name: impl FnOnce() -> SEXP) {
        if self.len == self.capacity {
            self.grow(sexp);
        }
        let index = super::list_length(self.len);
        // SET_VECTOR_ELT on an ordinary VECSXP doesn't allocate.
        self.list.set_vector_elt(index, sexp);
        if let Some(names) = &self.names {
            // Every slot is set: growth fills the new ones with `NA`. Making
            // the CHARSXP allocates, with the value already in the list.
            names.set_string_elt(index, name());
        }
        self.len += 1;
    }

    /// Double the room. `pending`, the value about to be stored, is not in
    /// the list yet, so it waits on the protect stack while the copies
    /// allocate; nothing else runs meanwhile.
    #[cold]
    fn grow(&mut self, pending: SEXP) {
        // SAFETY: R's main thread; `pending` is live.
        let _pending = unsafe { OwnedProtect::new(pending) };
        let capacity = self.capacity.saturating_mul(2).max(4);
        let length = super::list_length(capacity);
        // Each copy is preserved before the vector it replaces is released.
        let list = Preserved::new(self.list.resize(length));
        let names = self
            .names
            .as_ref()
            .map(|names| Preserved::new(names.resize(length)));
        self.list = list;
        self.names = names;
        self.capacity = capacity;
    }

    /// The number of values pushed so far.
    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether nothing was pushed.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Cut the list (and names) to the pushed values and set `names`, with
    /// both still rooted.
    fn finish(&mut self) {
        let len = super::list_length(self.len);
        let cut = self.len != self.capacity;
        // The old vectors stay preserved until the cut copies are.
        if cut {
            self.list = Preserved::new(self.list.resize(len));
        }
        if let Some(names) = &mut self.names {
            if cut {
                *names = Preserved::new(names.resize(len));
            }
            self.list.set_names(names.as_sexp());
        }
        self.capacity = self.len;
    }
}

impl IntoR for ListAccumulator {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;

    fn try_into_sexp(mut self) -> Result<SEXP, Self::Error> {
        self.finish();
        // Releasing the roots doesn't allocate: the caller takes the list
        // over, as with `NamedListBuilder`.
        Ok(self.list.as_sexp())
    }

    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        self.try_into_sexp()
    }
}

impl ListMut {
    /// Wrap an existing `VECSXP` without additional checks.
    ///
    /// # Safety
    ///
    /// Caller must ensure `sexp` is a valid `VECSXP` and remains managed by R.
    #[inline]
    pub const unsafe fn from_raw(sexp: SEXP) -> Self {
        ListMut(sexp)
    }

    /// Get the underlying `SEXP`.
    #[inline]
    pub const fn as_sexp(&self) -> SEXP {
        self.0
    }

    /// Length of the list (number of elements).
    #[inline]
    pub fn len(&self) -> isize {
        self.0.xlength()
    }

    /// Returns true if the list is empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Get raw SEXP element at 0-based index. Returns `None` if out of bounds.
    #[inline]
    pub fn get(&self, idx: isize) -> Option<SEXP> {
        if idx < 0 || idx >= self.len() {
            return None;
        }
        Some(self.0.vector_elt(idx))
    }

    /// Set raw SEXP element at 0-based index.
    #[inline]
    #[expect(
        clippy::needless_pass_by_ref_mut,
        reason = "writes the list's R memory through FFI; &mut says so"
    )]
    pub fn set(&mut self, idx: isize, value: SEXP) -> Result<(), SexpError> {
        if idx < 0 || idx >= self.len() {
            return Err(SexpError::InvalidValue("index out of bounds".into()));
        }
        self.0.set_vector_elt(idx, value);
        Ok(())
    }
}
// endregion
