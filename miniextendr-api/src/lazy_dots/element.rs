//! One element of the dots, [`LazyDot`], and the iterator over them,
//! [`LazyDotsIter`]: [`LazyDots::iter`], `for dot in &rest`, and
//! [`LazyDots::get`] by name.

use std::iter::FusedIterator;
use std::ops::Range;

use super::LazyDots;
use crate::SEXP;
use crate::expression::REvalError;

/// One element of a [`LazyDots`]: the dots and an index. [`name`](Self::name)
/// is the entry of [`LazyDots::names`] for the index, and `is_missing_arg`,
/// `expr`, `force`, `try_force` and (built against R >= 4.6) `state` are the
/// `LazyDots` methods of those names for it, so reading the element forces
/// nothing until
/// [`force`](Self::force) or [`try_force`](Self::try_force).
///
/// [`LazyDots::iter`] (or `for dot in &rest`) gives one per element in order,
/// and [`LazyDots::get`] the first element with a given name.
///
/// ```ignore
/// use miniextendr_api::{LazyDots, miniextendr};
///
/// /// The name of each element that is not empty, `..k` for an unnamed one.
/// #[miniextendr]
/// pub fn given(rest: LazyDots) -> Vec<String> {
///     rest.iter()
///         .filter(|dot| !dot.is_missing_arg())
///         .map(|dot| dot.name().map_or_else(|| format!("..{}", dot.index() + 1), str::to_owned))
///         .collect()
/// }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct LazyDot<'d, 'a> {
    /// The dots the element belongs to.
    dots: &'d LazyDots<'a>,
    /// Its 0-based index, below `dots.len()`.
    index: usize,
}

impl<'d, 'a> LazyDot<'d, 'a> {
    /// The element's 0-based index: it is R's `..k` with `k = index + 1`.
    pub fn index(&self) -> usize {
        self.index
    }

    /// The element's name, as written: `None` for an unnamed one. Forces
    /// nothing. The entry of [`LazyDots::names`] for the index, read once per
    /// `LazyDots` value.
    pub fn name(&self) -> Option<&'a str> {
        self.dots.cached_names()[self.index]
    }

    /// Whether the element is empty (`f(a = )`):
    /// [`LazyDots::is_missing_arg`] for the index. Forces nothing.
    pub fn is_missing_arg(&self) -> bool {
        self.dots.is_missing_arg(self.index)
    }

    /// The expression the element was written as: [`LazyDots::expr`] for the
    /// index. Forces nothing; rooted until the `LazyDots` drops.
    pub fn expr(&self) -> SEXP {
        self.dots.expr(self.index)
    }

    /// Force the element and return its value: [`LazyDots::force`] for the
    /// index. An empty element raises R's missing-argument error; check
    /// [`Self::is_missing_arg`] first to accept one.
    pub fn force(&self) -> SEXP {
        self.dots.force(self.index)
    }

    /// [`Self::force`], with an R error returned as `Err(`[`REvalError`]`)`:
    /// [`LazyDots::try_force`] for the index.
    pub fn try_force(&self) -> Result<SEXP, REvalError> {
        self.dots.try_force(self.index)
    }

    /// Whether the element is empty, a value, an unforced promise (with the
    /// environment it will be forced in) or a forced one:
    /// [`LazyDots::state`] for the index. Forces nothing. Built against
    /// R >= 4.6 only, like [`DotState`](super::DotState); the state borrows
    /// the `LazyDots`, which roots a `Delayed` element's environment.
    #[cfg(r_4_6)]
    pub fn state(&self) -> super::DotState<'d> {
        self.dots.state(self.index)
    }
}

/// The elements of a [`LazyDots`] in order, one [`LazyDot`] each: from
/// [`LazyDots::iter`] or `for dot in &rest`. Iterating forces nothing; the
/// count is read when the iterator is made.
#[derive(Clone, Debug)]
pub struct LazyDotsIter<'d, 'a> {
    /// The dots iterated over.
    dots: &'d LazyDots<'a>,
    /// The indices not yet yielded.
    indices: Range<usize>,
}

impl<'d, 'a> Iterator for LazyDotsIter<'d, 'a> {
    type Item = LazyDot<'d, 'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let index = self.indices.next()?;
        Some(LazyDot {
            dots: self.dots,
            index,
        })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.indices.size_hint()
    }
}

impl DoubleEndedIterator for LazyDotsIter<'_, '_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        let index = self.indices.next_back()?;
        Some(LazyDot {
            dots: self.dots,
            index,
        })
    }
}

impl ExactSizeIterator for LazyDotsIter<'_, '_> {}

impl FusedIterator for LazyDotsIter<'_, '_> {}

impl<'d, 'a> IntoIterator for &'d LazyDots<'a> {
    type Item = LazyDot<'d, 'a>;
    type IntoIter = LazyDotsIter<'d, 'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> LazyDots<'a> {
    /// Each element in order, as a [`LazyDot`]. Forces nothing: the iterator
    /// reads the count (`...length()`), and each element is read or forced
    /// only through its own methods. `for dot in &rest` is the same.
    pub fn iter(&self) -> LazyDotsIter<'_, 'a> {
        LazyDotsIter {
            dots: self,
            indices: 0..self.len(),
        }
    }

    /// The first element named exactly `name`, as `[[` picks it from
    /// `list(...)`; `None` when no element has that name. Forces nothing.
    ///
    /// - No partial matching: `get("w")` does not find `width = 1`.
    /// - `""` matches nothing; an unnamed element has no name to match.
    /// - A repeated name (`f(a = 1, a = 2)`) gives the first element with it.
    ///   To refuse repeats, check [`Self::names`], or take `&Dots` with
    ///   `typed_list!`, which refuses them (after forcing every element).
    ///
    /// The names are read on the first call (`...names()`) and kept, so a
    /// loop of lookups reads them once.
    pub fn get(&self, name: &str) -> Option<LazyDot<'_, 'a>> {
        // An unnamed element's entry is `None`, so `""` finds nothing.
        let index = self
            .cached_names()
            .iter()
            .position(|entry| *entry == Some(name))?;
        Some(LazyDot { dots: self, index })
    }
}
