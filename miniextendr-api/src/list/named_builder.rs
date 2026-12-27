//! Owned construction of heterogeneous named lists and data frames.

use crate::dataframe::{DataFrame, DataFrameError};
use crate::{IntoR, Preserved, SEXP, SexpExt};

/// A safe, owned builder for a named R list of mixed [`IntoR`] values.
///
/// One growing `VECSXP` holds the values and is rooted by a [`Preserved`] handle.
/// Moving or dropping builders in any order is safe: no protect-stack entries
/// are held by the builder, regardless of the number of values pushed.
/// Construction, use and drop must take place on R's main thread (`!Send + !Sync`).
///
/// Return the builder from a `#[miniextendr]` function to return a named list.
/// To keep working with the finished value while R allocates (set a class,
/// pass it to R code, read it back), consume it with
/// [`into_list`](Self::into_list) for a rooted [`BuiltList`], or with
/// [`into_data_frame`](Self::into_data_frame) for a rooted data frame. Empty
/// results have `names = character(0)`. There is no bare [`List`](super::List)
/// finish.
///
/// ```ignore
/// let mut columns = NamedListBuilder::with_capacity(2);
/// columns.push("id", vec![1, 2, 3]);
/// columns.push("value", vec![0.5, 1.5, 2.5]);
/// columns.rename(1, "estimate");
/// let frame = columns.into_data_frame()?;
/// ```
///
/// # Editing a list
///
/// `NamedListBuilder::from(list)` starts with the entries of an R list, and
/// keeps its class and its other attributes, as R's `x$name <- value` does.
/// The list itself does not change:
///
/// ```ignore
/// #[miniextendr]
/// pub fn with_label(model: List, label: &str) -> NamedListBuilder {
///     let mut model = NamedListBuilder::from(model);
///     model.set("label", label);
///     model
/// }
/// ```
pub struct NamedListBuilder {
    values: Preserved,
    names: Vec<String>,
}

impl NamedListBuilder {
    /// Create an empty builder on R's main thread.
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    /// Reserve space for `n` entries on R's main thread.
    pub fn with_capacity(n: usize) -> Self {
        let capacity = super::list_length(n);
        Self {
            // SAFETY: constructor runs on R main thread; the list is rooted
            // before anything else allocates.
            values: Preserved::new(unsafe { SEXP::alloc_list(capacity) }),
            names: Vec::new(),
        }
    }

    /// Convert and append a value, rooting it before any later allocation.
    pub fn push(&mut self, name: impl Into<String>, value: impl IntoR) {
        self.push_sexp(name, value.into_sexp());
    }

    /// Append an existing R value, retaining its attributes and identity.
    ///
    /// The value must be live when passed in. A freshly allocated, unrooted
    /// value can be passed directly: even when growth is needed it is rooted
    /// before the allocation. The builder then keeps it alive independently
    /// of the caller's roots.
    pub fn push_sexp(&mut self, name: impl Into<String>, sexp: SEXP) {
        let index = super::list_length(self.len());
        if index == self.values.xlength() {
            // Growth allocates before the value can enter the container.
            // This temporary precious-list root uses no protect-stack slot.
            let pending = Preserved::new(sexp);
            let capacity = self.len().saturating_mul(2).max(4);
            self.resize(capacity);
            self.values.set_vector_elt(index, pending.as_sexp());
        } else {
            // SET_VECTOR_ELT on this ordinary VECSXP does not allocate.
            self.values.set_vector_elt(index, sexp);
        }
        // Even a user-defined name conversion may allocate in R. Store the
        // value first so it stays rooted throughout that conversion too.
        self.names.push(name.into());
    }

    /// Replace the value of the first entry called `name`, or append one.
    pub fn set(&mut self, name: &str, value: impl IntoR) {
        match self.names.iter().position(|other| other == name) {
            // Storing it does not allocate, so it needs no root before.
            Some(index) => self
                .values
                .set_vector_elt(super::list_length(index), value.into_sexp()),
            None => self.push(name, value),
        }
    }

    /// Set the `class` attribute of the finished list. A data frame has its
    /// own class, whatever is set here.
    pub fn set_class(self, classes: &[&str]) -> Self {
        let class = Preserved::new(classes);
        self.values.set_class(class.as_sexp());
        self
    }

    /// Rename the entry at the zero-based `index`.
    ///
    /// Panics if the index is outside `0..self.len()`.
    pub fn rename(&mut self, index: usize, name: impl Into<String>) {
        self.names[index] = name.into();
    }

    /// Entry names in insertion order.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Edit names without changing the number or order of values.
    pub fn names_mut(&mut self) -> &mut [String] {
        &mut self.names
    }

    /// Number of entries pushed so far.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Whether no entries have been pushed.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Finish as an owned, GC-rooted named list.
    ///
    /// The [`BuiltList`] keeps the list reachable while it lives, so its
    /// attributes can be set and it can be handed to R code before it is
    /// returned.
    pub fn into_list(mut self) -> BuiltList {
        self.finish();
        // SAFETY: `self.values` roots a VECSXP; the handle takes that root over.
        unsafe { BuiltList::from_root(self.values) }
    }

    /// Finish as an owned, GC-rooted data frame with compact `row.names`.
    ///
    /// Returns [`DataFrameError::UnequalLengths`] naming every column whose
    /// row count (`NROW`) differs from the first. No recycling is performed. Zero columns
    /// produce a zero-row frame with `names = character(0)`.
    pub fn into_data_frame(mut self) -> Result<DataFrame, DataFrameError> {
        self.finish();
        // SAFETY: the builder owns a named VECSXP throughout promotion.
        unsafe { super::List::from_raw(*self.values) }.as_data_frame()
    }

    /// Reallocate, keeping both containers rooted until copying is complete.
    fn resize(&mut self, capacity: usize) {
        let mut replacement = Self::with_capacity(capacity);
        for i in 0..super::list_length(self.len()) {
            replacement
                .values
                .set_vector_elt(i, self.values.vector_elt(i));
        }
        // The class, and what else was copied from a list.
        replacement.values.copy_most_attrib(self.values.as_sexp());
        std::mem::swap(&mut self.values, &mut replacement.values);
        // replacement drops the old container's root, after the new one
        // owns every child. Its names Vec is empty.
    }

    fn finish(&mut self) {
        if self.values.len() != self.len() {
            self.resize(self.len());
        }
        let names = Preserved::new(self.names.as_slice());
        self.values.set_names(names.as_sexp());
    }
}

/// A copy of `list` to edit: its entries, and its attributes except `dim` and
/// `dimnames`, which hold only for the old length. An entry without a name is
/// called `""`.
impl From<super::List> for NamedListBuilder {
    fn from(list: super::List) -> Self {
        let from = list.as_sexp();
        let names = list.names();
        let mut out = Self::with_capacity(from.len());
        for i in 0..from.xlength() {
            let name = names.as_ref().and_then(|names| names.string_elt_str(i));
            out.push_sexp(name.unwrap_or(""), from.vector_elt(i));
        }
        out.values.copy_most_attrib(from);
        out
    }
}

impl Default for NamedListBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl IntoR for NamedListBuilder {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;

    fn try_into_sexp(mut self) -> Result<SEXP, Self::Error> {
        self.finish();
        // Releasing the root does not allocate. As with DataFrame, the
        // IntoR caller takes responsibility for the returned SEXP.
        Ok(self.values.into_sexp())
    }

    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        self.try_into_sexp()
    }
}

/// An owned, GC-rooted R list: the plain-list finish of [`NamedListBuilder`].
///
/// The list analogue of [`DataFrame`]: it holds a [`Preserved`] root for
/// as long as it lives (`!Send + !Sync`), dereferences to the
/// [`List`](super::List) view for reads, and returns to R through [`IntoR`].
/// [`set_class`](Self::set_class) and [`set_attr`](Self::set_attr) allocate
/// while the list stays rooted, and return the handle, so a chain is rooted at
/// every link:
///
/// ```ignore
/// let out = columns.into_list().set_class(&["my_result", "list"]);
/// call_r_helper(out.as_sexp()); // `out` keeps the list alive across the call
/// out
/// ```
///
/// A `List` copied out of the handle (`*out`) is an unrooted view: it stays
/// valid only while the handle lives.
pub struct BuiltList {
    view: super::List,
    /// Roots `view`'s list for as long as the handle lives.
    root: Preserved,
}

impl BuiltList {
    /// Take over an existing root of a list.
    ///
    /// # Safety
    ///
    /// `root` holds a VECSXP.
    pub(crate) unsafe fn from_root(root: Preserved) -> Self {
        Self {
            // SAFETY: caller guarantees a VECSXP.
            view: unsafe { super::List::from_raw(root.as_sexp()) },
            root,
        }
    }

    /// Set the `class` attribute.
    pub fn set_class(self, classes: &[&str]) -> Self {
        let class = Preserved::new(classes);
        self.view.as_sexp().set_class(class.as_sexp());
        self
    }

    /// Set the attribute `name` to `value`.
    pub fn set_attr(self, name: &str, value: impl IntoR) -> Self {
        let value = Preserved::new(value);
        // Symbols are never collected.
        let symbol = SEXP::symbol(name);
        self.view.as_sexp().set_attr(symbol, value.as_sexp());
        self
    }
}

/// Immutable UTF-8 attribute template for a generated list. The static
/// owns one preserved vector. Only private copies reach the caller.
#[doc(hidden)]
pub struct StaticStrings {
    labels: &'static [&'static str],
    template: std::sync::OnceLock<SEXP>,
}

impl StaticStrings {
    pub const fn new(labels: &'static [&'static str]) -> Self {
        Self {
            labels,
            template: std::sync::OnceLock::new(),
        }
    }

    fn template(&'static self) -> SEXP {
        match self.template.get() {
            Some(template) => *template,
            None => {
                // Allocation can run R finalizers, even one that calls this
                // code again. Do it outside the lock. Only the winning vector
                // stays preserved for the life of this static.
                let root = Preserved::new(self.labels);
                *self.template.get_or_init(|| {
                    let template = root.as_sexp();
                    std::mem::forget(root);
                    template
                })
            }
        }
    }

    pub(super) fn element(&'static self, index: usize) -> SEXP {
        assert!(index < self.labels.len());
        let index = isize::try_from(index).expect("names index exceeds isize::MAX");
        self.template().string_elt(index)
    }

    fn copy(&'static self) -> SEXP {
        // Share CHARSXPs but never a writable names or class vector.
        self.template().shallow_duplicate()
    }
}

impl BuiltList {
    /// Start a generated list. Caller expressions can extend an outer
    /// protect scope between insertions, so hold the parent independently
    /// of the stack, just as ListAccumulator does.
    #[doc(hidden)]
    #[inline]
    pub fn generated(len: usize, first: Option<SEXP>) -> Self {
        let length = super::list_length(len);
        assert_eq!(first.is_none(), len == 0);
        // SAFETY: conversion runs on R's thread. A fresh first value needs
        // a root across allocation of the parent, even for a one-item list.
        let first = first.map(|value| unsafe { crate::OwnedProtect::new(value) });
        let root = Preserved::new(unsafe { SEXP::alloc_list(length) });
        if let Some(first) = first {
            root.set_vector_elt(0, first.get());
        }
        // SAFETY: the preserved object is the VECSXP allocated above.
        unsafe { Self::from_root(root) }
    }

    /// Install fresh attribute vectors while the parent is rooted. The
    /// caller takes the unrooted view on return, as with `IntoList`.
    #[doc(hidden)]
    #[inline]
    pub fn finish_generated(
        self,
        names: Option<&'static StaticStrings>,
        class: Option<&'static StaticStrings>,
    ) -> super::List {
        if let Some(names) = names {
            self.root.set_names(names.copy());
        }
        if let Some(class) = class {
            self.root.set_class(class.copy());
        }
        self.view
    }
}

impl std::ops::Deref for BuiltList {
    type Target = super::List;
    #[inline]
    fn deref(&self) -> &super::List {
        &self.view
    }
}

impl IntoR for BuiltList {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        // As with DataFrame, the IntoR caller takes responsibility for
        // the returned SEXP.
        Ok(self.root.into_sexp())
    }

    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        Ok(self.root.into_sexp())
    }

    #[inline]
    fn into_sexp(self) -> SEXP {
        self.root.into_sexp()
    }
}

impl std::fmt::Debug for BuiltList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BuiltList")
            .field("len", &self.view.as_sexp().xlength())
            .finish()
    }
}
