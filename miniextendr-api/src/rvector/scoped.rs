//! Callback-scoped reads and edits of R's pointer vectors.
use std::borrow::Cow;

use super::{RObject, RString, RVector, RVectorElement, call_r_callback, try_charsxp_to_cow};
use crate::{ProtectScope, Root, SEXP, SEXPTYPE, SexpError, SexpExt, SexpNaError};

/// The view a character or list element can lend to [`RVector::try_for_each`].
/// The lifetime is fresh for each callback; it does not extend to the next read.
pub trait ScopedElement: RVectorElement {
    /// `&str`, `Option<&str>` or a list child's [`Root`].
    type View<'a>;

    #[doc(hidden)]
    fn visit(
        source: &RVector<Self>,
        visit: impl for<'a> FnMut(Self::View<'a>) -> Result<(), SexpError>,
    ) -> Result<(), SexpError>;
}

// Only character slots carry a decoded view. For lists the SEXP is the child.
type Child<'a> = (SEXP, Option<&'a str>);

impl<T: ScopedElement> RVector<T> {
    /// Inspect one string or list child at a time without retaining every child.
    /// `String` and `RString` lend `&str`; optional strings lend `Option<&str>`;
    /// `RObject` lends a `Root` usable with [`TryFromRoot`](crate::TryFromRoot).
    /// A translation owns UTF-8 bytes only for that callback. The first read
    /// or visitor error stops the scan without touching the tail. For owned
    /// elements or independent roots use [`Self::get`] or [`Self::iter`].
    ///
    /// ```compile_fail,E0521
    /// # use miniextendr_api::{RString, RVector};
    /// fn escape(x: &RVector<RString>) {
    ///     let mut saved = None;
    ///     x.try_for_each(|s| { saved = Some(s); Ok(()) }).unwrap();
    /// }
    /// ```
    ///
    /// ```compile_fail,E0521
    /// # use miniextendr_api::{RObject, RVector};
    /// fn escape(x: &RVector<RObject>) {
    ///     let mut saved = None;
    ///     x.try_for_each(|child| { saved = Some(child); Ok(()) }).unwrap();
    /// }
    /// ```
    pub fn try_for_each(
        &self,
        visit: impl for<'a> FnMut(T::View<'a>) -> Result<(), SexpError>,
    ) -> Result<(), SexpError> {
        T::visit(self, visit)
    }

    // Only the read runs inside the R exit boundary, never the user callback.
    // Replace the child *inside* that boundary: a provider can return an
    // uncached SEXP, and even an ordinary parent can change during reentry.
    fn scan_children(
        &self,
        batch: bool,
        mut visit: impl FnMut(isize, Result<Child<'_>, SexpError>) -> Result<(), SexpError>,
    ) -> Result<(), SexpError> {
        let x = self.as_sexp();
        let lazy = self.is_altrep();
        let text = x.type_of() == SEXPTYPE::STRSXP;
        // SAFETY: self confines us to R's thread. The slot belongs to the
        // whole scan and only changes after the previous visitor returns.
        let scope = unsafe { ProtectScope::new() };
        let slot = unsafe { scope.protect_with_index(SEXP::nil()) };
        for i in 0..isize::try_from(self.len()).expect("length from XLENGTH") {
            let get = || {
                if lazy && i >= x.xlength() {
                    return Err("vector shortened after admission".into());
                }
                // SAFETY: admission checked STRSXP or VECSXP. Protect the child
                // before decoding, including before any encoding translation.
                let ch = unsafe { slot.set(super::child(x, i, batch)?) };
                if !text {
                    return Ok((ch, None));
                }
                let decoded = if ch.is_na_string() {
                    None
                } else {
                    Some(unsafe { try_charsxp_to_cow(ch)? })
                };
                Ok((ch, decoded))
            };
            let value = if lazy || text {
                // SAFETY: x and the slot outlive the boundary. Translation
                // and ALTREP dispatch may signal; ordinary VECTOR_ELT cannot.
                unsafe { call_r_callback(get) }.unwrap_or_else(|e| Err(e.into()))
            } else {
                get()
            };
            // The Cow never escapes this iteration. Lend its bytes only until
            // the next read, whether they belong to R or to a translation.
            match value {
                Ok((child, decoded)) => visit(i, Ok((child, decoded.as_deref())))?,
                Err(err) => visit(i, Err(err))?,
            }
        }
        Ok(())
    }

    fn edit_children(
        &mut self,
        mut write: impl FnMut(SEXP, isize, Child<'_>) -> Result<(), SexpError>,
    ) -> Result<(), SexpError> {
        self.transaction(|source| {
            let kind = source.as_sexp().type_of();
            let n = isize::try_from(source.len()).expect("length from XLENGTH");
            // SAFETY: R initializes every pointer slot. Root the destination
            // before reading any children of the checked character or list input.
            let dst = unsafe { call_r_callback(|| crate::sys::Rf_allocVector(kind, n))? };
            let out = unsafe { Self::from_storage(dst, source.len()) };
            let mut errors = super::ElementErrors::default();
            source.scan_children(true, |i, value| {
                if let Err(e) = value.and_then(|v| write(dst, i, v)) {
                    errors.push(usize::try_from(i).unwrap(), e);
                }
                Ok(())
            })?;
            errors.into_result(out, "element")
        })
    }
}

impl ScopedElement for RObject {
    type View<'a> = Root<'a>;

    fn visit(
        source: &RVector<Self>,
        mut visit: impl for<'a> FnMut(Root<'a>) -> Result<(), SexpError>,
    ) -> Result<(), SexpError> {
        source.scan_children(false, |_, child| {
            // Release nested conversion roots after each callback.
            let scope = unsafe { ProtectScope::new() };
            visit(unsafe { scope.rooted(child?.0) })
        })
    }
}

impl RVector<RObject> {
    /// Borrow each list child. Return `None` to keep that exact child, or
    /// `Some(obj)` to replace it, even with R NULL. Slots are never removed.
    /// As with [`Self::try_update`], failures are batched and the original
    /// handle survives. Changes inside shared children are not undone.
    pub fn try_update_with(
        &mut self,
        mut edit: impl FnMut(Root<'_>) -> Result<Option<RObject>, SexpError>,
    ) -> Result<(), SexpError> {
        self.edit_children(|dst, i, (child, _)| {
            let scope = unsafe { ProtectScope::new() };
            let replacement = edit(unsafe { scope.rooted(child) })?;
            dst.set_vector_elt(i, replacement.as_ref().map_or(child, RObject::as_sexp));
            Ok(())
        })
    }
}

impl<T: ScopedElement> RVector<T> {
    fn edit_text(
        &mut self,
        mut edit: impl for<'a> FnMut(Option<&'a str>) -> Result<Option<Cow<'a, str>>, SexpError>,
    ) -> Result<(), SexpError> {
        self.edit_children(|dst, i, (ch, input)| {
            let replacement = edit(input)?;
            match replacement {
                None => dst.set_string_elt(i, SEXP::na_string()),
                // Borrowed can be a prefix, substring or even a static literal.
                Some(Cow::Borrowed(s)) if input == Some(s) => dst.set_string_elt(i, ch),
                Some(value) => {
                    let s = value.as_ref();
                    // Keep the Cow outside the unwind boundary. Install the
                    // interned string before the next possible allocation.
                    unsafe {
                        call_r_callback(|| {
                            dst.set_string_elt(i, RString::intern(s)?);
                            Ok::<(), SexpError>(())
                        })??
                    };
                }
            }
            Ok(())
        })
    }
}

// Use concrete signatures: a View<'a> projection alone cannot bind the
// lifetime in the returned Cow (E0582).
macro_rules! text_views {
    ($t:ty) => {
        impl ScopedElement for Option<$t> {
            type View<'a> = Option<&'a str>;
            fn visit(
                source: &RVector<Self>,
                mut visit: impl for<'a> FnMut(Self::View<'a>) -> Result<(), SexpError>,
            ) -> Result<(), SexpError> {
                source.scan_children(false, |_, value| visit(value?.1))
            }
        }
        impl ScopedElement for $t {
            type View<'a> = &'a str;
            fn visit(
                source: &RVector<Self>,
                mut visit: impl for<'a> FnMut(Self::View<'a>) -> Result<(), SexpError>,
            ) -> Result<(), SexpError> {
                source.scan_children(false, |_, value| {
                    visit(value?.1.ok_or(SexpNaError { sexp_type: SEXPTYPE::STRSXP })?)
                })
            }
        }
        impl RVector<Option<$t>> {
            /// Borrow and edit nullable text. `None` writes NA. Returning the
            /// same borrowed text keeps the original R encoding; substrings
            /// and owned replacements are interned. Errors are batched and
            /// leave the handle unchanged, as in [`Self::try_update`].
            pub fn try_update_with(
                &mut self,
                edit: impl for<'a> FnMut(Option<&'a str>) -> Result<Option<Cow<'a, str>>, SexpError>,
            ) -> Result<(), SexpError> {
                self.edit_text(edit)
            }
        }
        impl RVector<$t> {
            /// Borrow and edit text. Returning the same borrowed text keeps
            /// the original R encoding; substrings and owned replacements
            /// are interned. Missing input and edit errors are batched and
            /// leave the handle unchanged, as in [`Self::try_update`].
            pub fn try_update_with(
                &mut self,
                mut edit: impl FnMut(&str) -> Result<Cow<'_, str>, SexpError>,
            ) -> Result<(), SexpError> {
                self.edit_text(|s| {
                    edit(s.ok_or(SexpNaError { sexp_type: SEXPTYPE::STRSXP })?).map(Some)
                })
            }
        }
    };
}
text_views!(String);
text_views!(RString);
