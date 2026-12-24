//! Concrete argument types inferred from an inherited trait method.
//!
//! Metadata describes the R-facing shape, but a copied Rust path may name a
//! private declaration-local alias. This zero-sized witness gets its type from
//! the actual method item instead. Conversion errors remain concrete at the
//! generated call site, preserving the condition-class probes.

use crate::externalptr::{ExternalPtr, ExternalPtrMut, ExternalPtrRef, TypedExternal};
use crate::from_r::prepared::Prepared;
use crate::from_r::{NativeBorrow, SexpError};
use crate::gc_protect::Root;
use crate::{SEXP, TryFromRoot, TryFromSexp};
use core::marker::PhantomData;

/// A borrowed external argument's type (`&T`, `&mut T`, `ExternalPtrRef<'_,
/// T>`, `ExternalPtrMut<'_, T>`): the `T` whose handle the generated wrapper
/// converts the argument to, then borrows (#2106, #2134).
#[doc(hidden)]
pub trait ExternalArgument {
    /// The external value the argument borrows.
    type Value: TypedExternal;
}

impl<T: TypedExternal> ExternalArgument for &T {
    type Value = T;
}

impl<T: TypedExternal> ExternalArgument for &mut T {
    type Value = T;
}

impl<T: TypedExternal> ExternalArgument for ExternalPtrRef<'_, T> {
    type Value = T;
}

impl<T: TypedExternal> ExternalArgument for ExternalPtrMut<'_, T> {
    type Value = T;
}

#[expect(
    clippy::unused_self,
    reason = "a zero-sized type witness: &self only names T at the generated call site"
)]
impl<A: ExternalArgument> Argument<A> {
    /// The handle of a borrowed external argument, converted as a
    /// wrapper converts a `&T` it can name (`from_r::__mx_external_arg`).
    pub fn external_handle(&self, input: SEXP) -> Result<ExternalPtr<A::Value>, SexpError> {
        crate::from_r::__mx_external_arg(input)
    }
}

#[expect(
    clippy::unused_self,
    reason = "a zero-sized type witness: &self only names T at the generated call site"
)]
impl<A: ExternalArgument> Argument<Option<A>> {
    /// [`Argument::external_handle`] for an `Option`: `NULL` is `None`.
    pub fn optional_external_handle(
        &self,
        input: SEXP,
    ) -> Result<Option<ExternalPtr<A::Value>>, SexpError> {
        crate::from_r::__mx_optional_external_arg(input)
    }
}

#[expect(
    clippy::unused_self,
    reason = "a zero-sized type witness: &self only names T at the generated call site"
)]
impl<A: ExternalArgument> Argument<crate::Nullable<A>> {
    /// Read the optional handle before borrowing its value into a Nullable.
    pub fn optional_external_handle(
        &self,
        input: SEXP,
    ) -> Result<Option<ExternalPtr<A::Value>>, SexpError> {
        crate::from_r::__mx_optional_external_arg(input)
    }
}

#[expect(
    clippy::unused_self,
    reason = "a zero-sized type witness: &self only names T at the generated call site"
)]
impl<A: ExternalArgument> Argument<Vec<A>> {
    /// The handles of a list of borrowed external arguments (#2104).
    pub fn external_handle_list(
        &self,
        input: SEXP,
    ) -> Result<Vec<ExternalPtr<A::Value>>, SexpError> {
        crate::from_r::__mx_external_list_arg(input)
    }
}

#[expect(
    clippy::unused_self,
    reason = "a zero-sized type witness: &self only names T at the generated call site"
)]
impl<A: ExternalArgument> Argument<Option<Vec<A>>> {
    /// [`Argument::external_handle_list`] for an `Option`: `NULL` is `None`.
    pub fn optional_external_handle_list(
        &self,
        input: SEXP,
    ) -> Result<Option<Vec<ExternalPtr<A::Value>>>, SexpError> {
        crate::from_r::__mx_optional_external_list_arg(input)
    }
}

#[expect(
    clippy::unused_self,
    reason = "a zero-sized type witness: &self only names T at the generated call site"
)]
impl<A: ExternalArgument> Argument<crate::Nullable<Vec<A>>> {
    /// Read the optional handles before borrowing their values into a Nullable.
    pub fn optional_external_handle_list(
        &self,
        input: SEXP,
    ) -> Result<Option<Vec<ExternalPtr<A::Value>>>, SexpError> {
        crate::from_r::__mx_optional_external_list_arg(input)
    }
}

/// An inferred method argument type, used only by generated wrappers.
#[doc(hidden)]
pub struct Argument<T>(PhantomData<fn() -> T>);

#[expect(
    clippy::unused_self,
    reason = "a zero-sized type witness: &self only names T at the generated call site"
)]
impl<T> Argument<T> {
    /// Construct a type witness without constructing an argument.
    pub const NEW: Self = Self(PhantomData);

    /// Witness the type of a converted argument, including any type alias.
    pub fn of(_: &T) -> Self {
        Self::NEW
    }

    /// Convert through the inferred type's ordinary converter.
    ///
    /// # Safety
    /// The caller must uphold the corresponding checked wrapper contract
    /// on [`TryFromSexp`], including storage lifetime and alias checks.
    pub unsafe fn convert(&self, input: SEXP) -> Result<T, T::Error>
    where
        T: TryFromSexp,
    {
        unsafe { T::__mx_read(input) }
    }

    /// Prepare the conversion for the second pass of the alias check, which
    /// learns the arm an `Either` takes (#1504).
    pub unsafe fn prepare<'call>(&self, input: Root<'call>) -> Prepared<'call, T>
    where
        T: TryFromSexp + 'call,
    {
        unsafe { T::__mx_prepare(input) }
    }

    /// Convert an argument the alias check may have prepared.
    ///
    /// # Safety
    ///
    /// Same rooting and alias requirements as [`crate::from_r::prepared::convert`].
    pub unsafe fn convert_prepared(
        &self,
        prepared: Prepared<'_, T>,
        input: SEXP,
    ) -> Result<T, T::Error>
    where
        T: TryFromSexp,
    {
        unsafe { crate::from_r::prepared::convert(prepared, input) }
    }

    /// Convert a borrow whose lifetime is tied to the wrapper's root.
    pub fn rooted<'a>(&self, input: Root<'a>) -> Result<T, T::Error>
    where
        T: TryFromRoot<'a>,
    {
        T::try_from_root(input)
    }

    /// Retain the children of an inferred shared list before alias checks.
    pub fn retain<'a>(&self, input: Root<'a>) -> Prepared<'a, T, T::Error>
    where
        T: TryFromRoot<'a> + 'a,
    {
        crate::from_r::prepared::retain(input)
    }

    /// Convert that list after the retained children have been checked.
    ///
    /// # Safety
    ///
    /// Same requirements as [`crate::from_r::prepared::convert_rooted`].
    pub unsafe fn convert_rooted<'a>(
        &self,
        prepared: Prepared<'_, T, T::Error>,
        input: Root<'a>,
    ) -> Result<T, T::Error>
    where
        T: TryFromRoot<'a>,
    {
        unsafe { crate::from_r::prepared::convert_rooted(prepared, input) }
    }

    /// Refuse, when the wrapper is compiled, a `coerce` argument taken as
    /// `&mut` whose converter declares no `NATIVE_BORROW`: the alias check
    /// would skip it (#2110). A wrapper that can name the type asserts the
    /// same in a `const` item.
    pub fn require_native_borrow(&self)
    where
        T: TryFromSexp,
    {
        const {
            assert!(
                T::NATIVE_BORROW.is_some(),
                "`coerce` on a `&mut` parameter needs its `TryFromSexp` impl to declare \
                 `NATIVE_BORROW`: the wrapper's alias check reads it before any reference exists"
            );
        }
    }

    /// The ordinary converter's alias-preflight metadata.
    pub fn native_borrow(&self) -> Option<NativeBorrow>
    where
        T: TryFromSexp,
    {
        T::NATIVE_BORROW
    }

    /// The rooted converter's alias-preflight metadata.
    pub fn rooted_native_borrow<'a>(&self) -> Option<NativeBorrow>
    where
        T: TryFromRoot<'a>,
    {
        T::NATIVE_BORROW
    }

    /// The ordinary converter's R-facing diagnostic expectation.
    pub fn expectation(&self) -> Option<&'static str>
    where
        T: TryFromSexp,
    {
        T::R_EXPECTATION
    }
}
