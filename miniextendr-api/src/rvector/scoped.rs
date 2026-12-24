//! Callback-scoped reads of R's pointer vectors.
use super::{RObject, RString, RVector, RVectorElement, call_r_callback, try_charsxp_to_cow};
use crate::{ProtectScope, ReprotectSlot, Root, SEXP, SEXPTYPE, SexpError, SexpExt, SexpNaError};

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
    fn scan_children<C>(
        &self,
        read: impl Fn(SEXP, isize, &ReprotectSlot<'_>) -> Result<C, SexpError> + Copy,
        mut visit: impl FnMut(C) -> Result<(), SexpError>,
    ) -> Result<(), SexpError> {
        let x = self.as_sexp();
        let lazy = self.is_altrep();
        // SAFETY: self confines us to R's thread. The slot belongs to the
        // whole scan and only changes after the previous visitor returns.
        let scope = unsafe { ProtectScope::new() };
        let slot = unsafe { scope.protect_with_index(SEXP::nil()) };
        for i in 0..isize::try_from(self.len()).expect("length from XLENGTH") {
            let get = || {
                if lazy && i >= x.xlength() {
                    return Err("vector shortened after admission".into());
                }
                read(x, i, &slot)
            };
            let value = if lazy || x.type_of() == SEXPTYPE::STRSXP {
                // SAFETY: x and the slot outlive the boundary. Translation
                // and ALTREP dispatch may signal; ordinary VECTOR_ELT cannot.
                unsafe { call_r_callback(get)?? }
            } else {
                get()?
            };
            visit(value)?;
        }
        Ok(())
    }
}

impl ScopedElement for RObject {
    type View<'a> = Root<'a>;
    fn visit(
        source: &RVector<Self>,
        mut visit: impl for<'a> FnMut(Root<'a>) -> Result<(), SexpError>,
    ) -> Result<(), SexpError> {
        source.scan_children(
            |x, i, slot| Ok(unsafe { slot.set(x.vector_elt(i)) }),
            |child| {
                // Nested conversions may themselves retain fresh children.
                // Release those before the next iteration, not after the scan.
                let scope = unsafe { ProtectScope::new() };
                visit(unsafe { scope.rooted(child) })
            },
        )
    }
}

impl<T: ScopedElement> RVector<T> {
    // Only used by the four checked STRSXP readers below. The private Cow
    // borrows the slot's original bytes or owns the UTF-8 translation. Never
    // pass it to the caller: lend just the str until this invocation returns.
    fn scan_text(
        &self,
        mut visit: impl FnMut(Option<&str>) -> Result<(), SexpError>,
    ) -> Result<(), SexpError> {
        self.scan_children(
            |x, i, slot| unsafe {
                let ch = slot.set(x.string_elt(i));
                if ch.is_na_string() {
                    Ok(None)
                } else {
                    try_charsxp_to_cow(ch).map(Some)
                }
            },
            |text| visit(text.as_deref()),
        )
    }
}

macro_rules! text_views {
    ($t:ty) => {
        impl ScopedElement for Option<$t> {
            type View<'a> = Option<&'a str>;
            fn visit(
                source: &RVector<Self>,
                visit: impl for<'a> FnMut(Self::View<'a>) -> Result<(), SexpError>,
            ) -> Result<(), SexpError> {
                source.scan_text(visit)
            }
        }
        impl ScopedElement for $t {
            type View<'a> = &'a str;
            fn visit(
                source: &RVector<Self>,
                mut visit: impl for<'a> FnMut(Self::View<'a>) -> Result<(), SexpError>,
            ) -> Result<(), SexpError> {
                source.scan_text(|s| {
                    visit(s.ok_or(SexpNaError {
                        sexp_type: SEXPTYPE::STRSXP,
                    })?)
                })
            }
        }
    };
}
text_views!(String);
text_views!(RString);
