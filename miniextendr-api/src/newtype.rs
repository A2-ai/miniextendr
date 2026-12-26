//! Container conversions for newtypes and string-parsed types.
//!
//! `#[derive(TryFromSexp)]` / `#[derive(IntoR)]` on a single-field newtype
//! (`struct UserId(Uuid)`) emit the scalar forwarding impls *and* a small marker
//! impl from this module. The container blankets here then light up
//! `Vec<UserId>`, `Option<UserId>`, and `Vec<Option<UserId>>` automatically — the
//! newtype inherits the inner type's exact SEXPTYPE checks, NA policy, error
//! text and `TryFromSexp::CHARACTER_ONLY` in every shape.
//!
//! A type parsed from an R string gets the same three shapes from
//! [`try_from_sexp_via_str_parse!`](crate::try_from_sexp_via_str_parse), which
//! implements [`TryFromSexpElement`] with
//! [`ParsedRStr`](crate::from_r::ParsedRStr) as the inner type (#1766).
//! `#[derive(RFactor)]` and [`#[as_factor]`](crate::as_factor)
//! implement [`TryFromSexpElement`] and [`IntoRNewtype`] with
//! [`FactorValue`](crate::factor::FactorValue) as the inner type, so the
//! containers read and write factors (#2365, #2370).
//!
//! # The containers forward; a check refuses
//!
//! The containers never call the element's own `TryFromSexp::try_from_sexp`.
//! `Option<T>` reads `Option<T::Inner>`, `Vec<T>` reads `Vec<T::Inner>` and
//! `Vec<Option<T>>` reads `Vec<Option<T::Inner>>`, each wrapping what it
//! read with [`TryFromSexpElement::from_inner`]. So an element's scalar
//! `try_from_sexp` must be the inner type's followed by `from_inner`, which
//! is what the derive emits, and refusing values a type's inner type
//! accepts belongs in [`TryFromSexpElement::check_sexp`], not in
//! `try_from_sexp`. The check runs on the R value before it is read, in the
//! scalar `try_from_sexp`, for `Option<T>` on any input but `NULL` and a
//! plain `NA` that reads as `None` (both are "not given", #2305), and for `Vec<T>` /
//! `Vec<Option<T>>` where R keeps the element's class.
//! `#[derive(TryFromSexp)]` takes it as `#[try_from_sexp(validate = path)]`
//! (#1815).
//!
//! # Where a `Vec`'s check runs: the inner container decides
//!
//! An atomic vector keeps one class for all its elements, on the vector; a
//! list of R objects keeps a class on each element. So the `Vec` blankets
//! don't run the check themselves: they pass `T::check_sexp` to the inner
//! container's hidden
//! [`TryFromSexp::__mx_try_from_sexp_with_check`]
//! (#1837). Its default runs the check once on the whole input, which every
//! atomic inner container keeps. `Vec<List>` and `Vec<Option<List>>` override
//! it to run the check on each element (but `NULL`) and to report every
//! failing element in one error, with its position. The blankets override it
//! too, adding their own check after the one they are given, so a newtype of a
//! newtype over `List` checks each element, outer check first, as its scalar
//! does.
//!
//! This keeps one blanket per container slot and one element trait: the
//! choice follows the inner type, through an impl that only `miniextendr-api`
//! can write (`Vec<List>`), not a second marker trait a downstream type could
//! implement next to `TryFromSexpElement`. The `Option<T>` blanket runs the
//! check itself: a scalar keeps its class on itself whatever its inner type.
//!
//! # Why the markers live here and not in the derive
//!
//! A downstream crate cannot write `impl TryFromSexp for Vec<MyNewtype>`: `Vec` /
//! `Option` are not `#[fundamental]`, so the local newtype is "covered" and the
//! orphan rule (E0117) forbids it. The container impls must live in
//! `miniextendr-api`, keyed on a marker trait the derive *can* legally implement
//! downstream (foreign trait + local `Self`). The blankets below are those
//! container impls (#844).
//!
//! [`TryFromSexpElement`], [`IntoRNewtype`], [`IntoROptionElement`] and [`IntoRVecElement`] are
//! **plumbing**: they are emitted by the derives and by
//! `try_from_sexp_via_str_parse!`, not implemented by hand. Implementing them
//! manually is supported but unusual. A hand-written [`TryFromSexpElement`]
//! also needs a `TryFromSexp` impl on the type for `Option<T>` to convert (the
//! derive and the macro emit both), and that impl must keep the forwarding
//! rule above: call [`TryFromSexpElement::check_sexp`], then convert the inner
//! type and wrap it, and nothing else, since no container ever runs it.
//!
//! [`IntoROptionElement`]: crate::newtype::IntoROptionElement
//!
//! # One element trait per direction
//!
//! Each `TryFromSexp` container slot (`Vec<T>`, `Option<T>`, `Vec<Option<T>>`)
//! holds exactly one blanket, keyed on [`TryFromSexpElement`]. A second blanket
//! on another public trait (say, a parse trait) would collide with it (E0119):
//! a downstream type could implement both, so coherence cannot prove them
//! disjoint. So every non-built-in element goes through this one trait, and
//! what differs is the inner type the containers read first: the newtype's
//! field type, or `ParsedRStr<T>` for a string-parsed type, whose container
//! impls in `from_r` hold the NA policy and the batched element errors.
//!
//! Every container's error is [`SexpError`]: the inner container's error
//! converts into it, and so does a check's refusal
//! ([`SexpError::Condition`], carrying
//! its own classes). The inner containers that exist are all `miniextendr-api`
//! impls (the orphan rule keeps the rest out), and each one's error is a
//! `SexpError` or converts into one.
//!
//! The blankets bound the inner type through the hidden `VecInner` /
//! `OptionInner` / `VecOptionInner` helpers rather than
//! `Vec<T::Inner>: TryFromSexp`. For a type that is not an element,
//! `T::Inner` cannot be normalized; with the projection as the bound's self
//! type, the solver gives up on it at once and reports
//! `T: TryFromSexpElement` as unsatisfied (E0277). Spelled
//! `Vec<T::Inner>: TryFromSexp`, the same bound sent the solver through
//! every `Vec<_>` impl (`Vec<Vec<_>>` nests one level per step) until it
//! overflowed (E0275, #1682). [`Nullable<T>`](crate::Nullable) bounds `T`
//! through [`NullableInner`](crate::nullable::NullableInner) for the same
//! reason (#2880).
//!
//! # Shared outbound container impls
//!
//! - **`IntoR for Vec<T>`.** This slot has exactly one
//!   blanket and `MatchArg` already needs it (`Vec<MyEnum>` → STRSXP, or a
//!   factor for an `RFactor` enum). Rather
//!   than a second, conflicting `Vec<T>` blanket (E0119), both paths funnel
//!   through [`IntoRVecElement`]: `MatchArg` types reach it via a bridge blanket
//!   in `match_arg.rs`, newtypes and classes via concrete impls emitted by
//!   `#[derive(IntoR)]` and `#[derive(ExternalPtr)]` respectively.
//!   A type that is *both* a `MatchArg` enum and an `IntoR`
//!   newtype is a coherence error — don't derive both on one type.
//! - **`IntoR for Option<T>`.** [`IntoROptionElement`] chooses the representation
//!   of the whole optional value, including its absence policy. The derives
//!   implement it on each concrete type. A blanket over [`IntoRNewtype`] or
//!   `MatchArg` would overlap the reference case, since a downstream crate
//!   can implement either trait on `&LocalType` (#844, #2367).
//!
//! `Vec<Option<T>>` uses [`crate::newtype::IntoROptionVecElement`] to forward
//! newtypes and factors to their inner vector. A concrete impl from
//! `#[derive(ExternalPtr)]` builds a list of pointers with `NULL` for missing
//! elements (#1374).
//!
//! `TryFromSexp for Vec<T>` / `Option<T>` / `Vec<Option<T>>` are coherence-free:
//! no other blanket occupies those slots.
//! The concrete `TryFromSexp for Vec<List>` / `Vec<Option<List>>` impls sit
//! beside them because `List` is not a `TryFromSexpElement`, and no other
//! crate can make it one (both are `miniextendr-api`'s).

use crate::SEXP;
use crate::from_r::{ElementCheck, NativeBorrow, SexpError, TryFromSexp, no_element_check};
use crate::into_r::IntoR;

// region: marker traits (emitted by the derives, not hand-written)

/// The element side of the `TryFromSexp` impls for `Vec<T>`, `Option<T>` and
/// `Vec<Option<T>>` (R → Rust).
///
/// Each container of `Self` is read as the same container of
/// [`Inner`](Self::Inner), then every element is wrapped with
/// [`from_inner`](Self::from_inner): `Vec<Self>` reads `Vec<Self::Inner>`,
/// `Option<Self>` reads `Option<Self::Inner>`, and `Vec<Option<Self>>` reads
/// `Vec<Option<Self::Inner>>`. Each shape exists when the inner container
/// converts, independently of the other two, and keeps its NA policy and
/// metadata (`NATIVE_BORROW`, `CHARACTER_ONLY`); its error converts into
/// [`SexpError`].
///
/// # Forwarding
///
/// No container calls `<Self as TryFromSexp>::try_from_sexp`. They read the
/// inner type and wrap it, so the element's own `try_from_sexp`, when it has
/// one, must do the same: [`check_sexp`](Self::check_sexp), then the inner
/// type's conversion, then [`from_inner`](Self::from_inner). Anything else
/// it did would hold for a scalar argument and silently not for
/// `Option<Self>`, `Vec<Self>` or `Vec<Option<Self>>`. A value the inner type
/// accepts but `Self` refuses is refused in `check_sexp`, which every shape
/// runs.
///
/// Emitted by `#[derive(TryFromSexp)]` (the inner type is the newtype's field;
/// `#[try_from_sexp(validate = path)]` gives the check), by
/// [`try_from_sexp_via_str_parse!`](crate::try_from_sexp_via_str_parse)
/// (the inner type is [`ParsedRStr<Self>`](crate::from_r::ParsedRStr)) and
/// by `#[derive(RFactor)]` (the inner type is
/// [`FactorValue<Self>`](crate::factor::FactorValue), #2365). See the module
/// docs for why they share this one trait.
#[diagnostic::on_unimplemented(
    message = "this `Vec`, `Option` or `Nullable` of `{Self}` has no conversion from R",
    label = "`{Self}` does not implement `TryFromSexpElement`",
    note = "`Vec<T>`, `Option<T>`, `Nullable<T>` and `Vec<Option<T>>` convert from R for the built-in types, `#[derive(TryFromSexp)]` newtypes over a type whose container converts, `#[derive(RFactor)]` enums, and types given `try_from_sexp_via_str_parse!`",
    note = "for `Option<T>` or `Nullable<T>` of a type with a hand-written `TryFromSexp`, implement `TryFromSexpElement` by hand too, with `type Inner = SEXP` and the check in `check_sexp`"
)]
pub trait TryFromSexpElement: Sized {
    /// The type whose containers are read first.
    type Inner;

    /// Wrap an inner value into `Self`.
    fn from_inner(inner: Self::Inner) -> Self;

    /// Refuse an R value before it is read: `Err` for a value the inner type
    /// would accept but `Self` must not, such as a number that carries a unit
    /// class (`difftime`, `Date`, `POSIXct`).
    ///
    /// Called with the input of every shape, before its inner conversion: by
    /// the scalar `TryFromSexp` (the derive's calls it), for `Option<Self>`
    /// on any input but `NULL` and a plain `NA`, and for `Vec<Self>` and `Vec<Option<Self>>` where R keeps
    /// the element's class: once on the whole vector for an atomic inner
    /// type, on each element (but `NULL`) for a list of R objects
    /// (`Self::Inner` is `List`, or a newtype over it). It sees the value as
    /// R holds it, attributes and all, before anything is read from it.
    ///
    /// `NULL` for `Option<Self>` is "not given" and is never checked. A plain
    /// `NA` is not checked either when `Option<Self::Inner>` reads it as
    /// `None`, as it does for a scalar such as `f64` (#2305). When
    /// `Option<Self::Inner>` reads it as a value, as it does for `SEXP` and
    /// `Vec<Option<bool>>`, the check runs on it after that read (#2879).
    ///
    /// Return an [`RError`](crate::condition::RError), or any
    /// [`RConditionData`](crate::condition::RConditionData) type, with `?`
    /// or `.into()` to give the refusal its own classes and fields
    /// ([`SexpError::Condition`]). As an
    /// argument error it keeps the wrapper's context: `'<p>' must be
    /// <expected>: <message>`, the classes before the crate's
    /// `conversion_error_class`, `e$param` and `e$rust_type`. A plain
    /// `SexpError` (`SexpError::InvalidValue`) works too, with no classes.
    ///
    /// The default accepts every value; it is what the derive emits without
    /// `validate` and what a string-parsed type has.
    #[inline]
    fn check_sexp(_sexp: SEXP) -> Result<(), SexpError> {
        Ok(())
    }
}

/// Unwrap a forwarding newtype into its inner value (Rust → R).
/// [`IntoROptionVecElement`] uses this to convert `Vec<Option<Self::Inner>>`.
///
/// Emitted by `#[derive(IntoR)]` (the inner type is the newtype's field) and
/// by `#[derive(RFactor)]` (the inner type is
/// [`FactorValue<Self>`](crate::factor::FactorValue), whose
/// `Vec<Option<_>>` is a factor, #2365).
pub trait IntoRNewtype {
    /// The wrapped inner type, whose conversions are forwarded to.
    type Inner;

    /// Unwrap the newtype into its inner value.
    fn into_inner(self) -> Self::Inner;
}

/// The representation of an optional return value. The shared `Option<T>`
/// conversion below applies when this representation converts. Keeping
/// the bound on the projection also avoids recursive container lookup (#1682).
///
/// A newtype forwards to `Option<Inner>`, a choice to `Option<&str>`, a
/// factor to `Option<FactorValue<T>>` and a reference to [`crate::Nullable`].
pub trait IntoROptionElement: Sized {
    /// The value whose `IntoR` supplies both the conversion and its error type.
    type Repr;

    /// Convert both `Some` and `None` to that representation.
    fn option_repr(value: Option<Self>) -> Self::Repr;
}

/// A fixed-size array can copy an R-native slice or read enum values. The
/// slice writer supplies the matching representation for `[T; N]` without
/// allocating an intermediate `Vec<T>`. Only native arrays read borrowed
/// storage. A factor's integer codes are never reinterpreted as Rust enums.
///
/// Implemented for every `RNativeType`, for the numbers exchanged as text
/// (`i128`, `u128`, `num_rational::Ratio`) and concretely by
/// `#[derive(MatchArg)]`, `#[derive(RFactor)]` and `#[as_factor]`. A second blanket on
/// `MatchArg` would overlap the native one for a type implementing both traits.
#[doc(hidden)]
pub trait ArrayElement: Sized + 'static {
    /// Whether the array accepts only character or factor input.
    const CHARACTER_ONLY: bool;

    fn array_from_sexp<const N: usize>(sexp: SEXP) -> Result<[Self; N], SexpError>;

    fn slice_into_sexp(values: &[Self]) -> SEXP;

    /// # Safety
    /// The caller must be on R's main thread.
    unsafe fn slice_into_sexp_unchecked(values: &[Self]) -> SEXP {
        Self::slice_into_sexp(values)
    }
}

/// How a `Vec<Self>` becomes a single R vector SEXP.
///
/// This is the shared element-marker behind the **one** `impl<T: …> IntoR for
/// Vec<T>` blanket slot. Implemented concretely per type — by `#[derive(IntoR)]`
/// for newtypes (forwarding to `Vec<Inner>`), and by the `MatchArg` bridge in
/// `match_arg.rs` for `match.arg` enums (STRSXP by variant name; a factor for
/// `#[derive(RFactor)]` and `#[as_factor]`, which override the
/// hook the bridge calls, #2365). See the module docs for why this cannot be two
/// competing blankets.
pub trait IntoRVecElement: Sized {
    /// [`IntoR::OUTLIVES_CALL`] of `Vec<Self>`.
    const OUTLIVES_CALL: bool = false;

    /// Convert all elements into one R vector SEXP.
    fn elements_into_sexp(values: Vec<Self>) -> SEXP;
}

/// How `Vec<Option<Self>>` converts to R. One blanket covers both
/// [`IntoRNewtype`] and the concrete impls from `#[derive(ExternalPtr)]`.
/// The representation determines the error type and missing-value policy.
pub trait IntoROptionVecElement: Sized {
    /// The inner vector for forwarding types, or the finished list for classes.
    type Repr;

    /// Convert the whole vector so a class can root pointers directly in the list.
    fn option_vec_repr(values: Vec<Option<Self>>) -> Self::Repr;
}

impl<T: IntoRNewtype> IntoROptionVecElement for T {
    type Repr = Vec<Option<T::Inner>>;

    #[inline]
    fn option_vec_repr(values: Vec<Option<Self>>) -> Self::Repr {
        values
            .into_iter()
            .map(|opt| opt.map(T::into_inner))
            .collect()
    }
}

// endregion

// region: container helpers (bound on the inner type itself, #1682)

/// Expose only the access mode of the inner container (#1682).
#[doc(hidden)]
pub trait VecAccess {
    type Access: crate::from_r::access::Mode;
}
impl<I> VecAccess for I
where
    Vec<I>: TryFromSexp,
{
    type Access = <Vec<I> as TryFromSexp>::Access;
}

/// `Vec<Self>: TryFromSexp` with an error that converts into [`SexpError`],
/// with `Self` as the bound's self type.
///
/// Plumbing for the `Vec<T>` blanket below: see the module docs (#1682).
pub(crate) trait VecInner: Sized + VecAccess {
    /// `<Vec<Self> as TryFromSexp>::NATIVE_BORROW`.
    const VEC_NATIVE_BORROW: Option<NativeBorrow>;
    /// `<Vec<Self> as TryFromSexp>::CHARACTER_ONLY`.
    const VEC_CHARACTER_ONLY: bool;
    /// `<Vec<Self> as TryFromSexp>::R_EXPECTATION`.
    const VEC_EXPECTATION: Option<&'static str>;
    /// `<Vec<Self> as TryFromSexp>::__mx_try_from_sexp_with_check`: the
    /// vector, with `check` run where `Vec<Self>` keeps an element's class.
    unsafe fn vec_try_from_sexp(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Vec<Self>, SexpError>;
    /// `<Vec<Self> as TryFromSexp>::__mx_try_from_sexp_unchecked_with_check`.
    ///
    /// # Safety
    ///
    /// As [`TryFromSexp::try_from_sexp_unchecked`].
    unsafe fn vec_try_from_sexp_unchecked(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Vec<Self>, SexpError>;
}

impl<I> VecInner for I
where
    Vec<I>: TryFromSexp,
    <Vec<I> as TryFromSexp>::Error: Into<SexpError>,
{
    const VEC_NATIVE_BORROW: Option<NativeBorrow> = <Vec<I> as TryFromSexp>::NATIVE_BORROW;
    const VEC_CHARACTER_ONLY: bool = <Vec<I> as TryFromSexp>::CHARACTER_ONLY;
    const VEC_EXPECTATION: Option<&'static str> = <Vec<I> as TryFromSexp>::R_EXPECTATION;

    #[inline]
    unsafe fn vec_try_from_sexp(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Vec<Self>, SexpError> {
        unsafe { <Vec<I> as TryFromSexp>::__mx_try_from_sexp_with_check(sexp, check) }
    }

    #[inline]
    unsafe fn vec_try_from_sexp_unchecked(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Vec<Self>, SexpError> {
        unsafe { <Vec<I> as TryFromSexp>::__mx_try_from_sexp_unchecked_with_check(sexp, check) }
    }
}

/// Expose only the access mode of the inner container (#1682).
#[doc(hidden)]
pub trait OptionAccess {
    type Access: crate::from_r::access::Mode;
}
impl<I> OptionAccess for I
where
    Option<I>: TryFromSexp,
{
    type Access = <Option<I> as TryFromSexp>::Access;
}

/// `Option<Self>: TryFromSexp` with an error that converts into
/// [`SexpError`], with `Self` as the bound's self type.
///
/// Plumbing for the `Option<T>` blanket below: see the module docs (#1682).
pub(crate) trait OptionInner: Sized + OptionAccess {
    /// `<Option<Self> as TryFromSexp>::NATIVE_BORROW`.
    const OPTION_NATIVE_BORROW: Option<NativeBorrow>;
    /// `<Option<Self> as TryFromSexp>::CHARACTER_ONLY`.
    const OPTION_CHARACTER_ONLY: bool;
    /// `<Option<Self> as TryFromSexp>::R_EXPECTATION`.
    const OPTION_EXPECTATION: Option<&'static str>;
    /// `<Option<Self> as TryFromSexp>::try_from_sexp`, its error as a
    /// [`SexpError`].
    unsafe fn option_try_from_sexp(sexp: SEXP) -> Result<Option<Self>, SexpError>;
    /// `<Option<Self> as TryFromSexp>::try_from_sexp_unchecked`, its error as
    /// a [`SexpError`].
    ///
    /// # Safety
    ///
    /// As [`TryFromSexp::try_from_sexp_unchecked`].
    unsafe fn option_try_from_sexp_unchecked(sexp: SEXP) -> Result<Option<Self>, SexpError>;
}

impl<I> OptionInner for I
where
    Option<I>: TryFromSexp,
    <Option<I> as TryFromSexp>::Error: Into<SexpError>,
{
    const OPTION_NATIVE_BORROW: Option<NativeBorrow> = <Option<I> as TryFromSexp>::NATIVE_BORROW;
    const OPTION_CHARACTER_ONLY: bool = <Option<I> as TryFromSexp>::CHARACTER_ONLY;
    const OPTION_EXPECTATION: Option<&'static str> = <Option<I> as TryFromSexp>::R_EXPECTATION;

    #[inline]
    unsafe fn option_try_from_sexp(sexp: SEXP) -> Result<Option<Self>, SexpError> {
        unsafe { <Option<I> as TryFromSexp>::__mx_read(sexp) }.map_err(Into::into)
    }

    #[inline]
    unsafe fn option_try_from_sexp_unchecked(sexp: SEXP) -> Result<Option<Self>, SexpError> {
        unsafe { <Option<I> as TryFromSexp>::try_from_sexp_unchecked(sexp) }.map_err(Into::into)
    }
}

/// Expose only the access mode of the inner container (#1682).
#[doc(hidden)]
pub trait VecOptionAccess {
    type Access: crate::from_r::access::Mode;
}
impl<I> VecOptionAccess for I
where
    Vec<Option<I>>: TryFromSexp,
{
    type Access = <Vec<Option<I>> as TryFromSexp>::Access;
}

/// `Vec<Option<Self>>: TryFromSexp` with an error that converts into
/// [`SexpError`], with `Self` as the bound's self type.
///
/// Plumbing for the `Vec<Option<T>>` blanket below: see the module docs
/// (#1682).
pub(crate) trait VecOptionInner: Sized + VecOptionAccess {
    /// `<Vec<Option<Self>> as TryFromSexp>::NATIVE_BORROW`.
    const VEC_OPTION_NATIVE_BORROW: Option<NativeBorrow>;
    /// `<Vec<Option<Self>> as TryFromSexp>::CHARACTER_ONLY`.
    const VEC_OPTION_CHARACTER_ONLY: bool;
    /// `<Vec<Option<Self>> as TryFromSexp>::R_EXPECTATION`.
    const VEC_OPTION_EXPECTATION: Option<&'static str>;
    /// `<Vec<Option<Self>> as TryFromSexp>::__mx_try_from_sexp_with_check`:
    /// the vector, with `check` run where `Vec<Option<Self>>` keeps an
    /// element's class.
    unsafe fn vec_option_try_from_sexp(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Vec<Option<Self>>, SexpError>;
    /// `<Vec<Option<Self>> as TryFromSexp>::__mx_try_from_sexp_unchecked_with_check`.
    ///
    /// # Safety
    ///
    /// As [`TryFromSexp::try_from_sexp_unchecked`].
    unsafe fn vec_option_try_from_sexp_unchecked(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Vec<Option<Self>>, SexpError>;
}

impl<I> VecOptionInner for I
where
    Vec<Option<I>>: TryFromSexp,
    <Vec<Option<I>> as TryFromSexp>::Error: Into<SexpError>,
{
    const VEC_OPTION_NATIVE_BORROW: Option<NativeBorrow> =
        <Vec<Option<I>> as TryFromSexp>::NATIVE_BORROW;
    const VEC_OPTION_CHARACTER_ONLY: bool = <Vec<Option<I>> as TryFromSexp>::CHARACTER_ONLY;
    const VEC_OPTION_EXPECTATION: Option<&'static str> =
        <Vec<Option<I>> as TryFromSexp>::R_EXPECTATION;

    #[inline]
    unsafe fn vec_option_try_from_sexp(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Vec<Option<Self>>, SexpError> {
        unsafe { <Vec<Option<I>> as TryFromSexp>::__mx_try_from_sexp_with_check(sexp, check) }
    }

    #[inline]
    unsafe fn vec_option_try_from_sexp_unchecked(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Vec<Option<Self>>, SexpError> {
        unsafe {
            <Vec<Option<I>> as TryFromSexp>::__mx_try_from_sexp_unchecked_with_check(sexp, check)
        }
    }
}

// endregion

// region: IntoR for Vec<T> — the unified element-marker blanket

/// The single `IntoR for Vec<T>` blanket, shared by `MatchArg` enums and
/// `#[derive(IntoR)]` newtypes via [`IntoRVecElement`]. Coexists with the
/// concrete `impl IntoR for Vec<i32>` (etc.) impls: `IntoRVecElement` is
/// crate-local, so coherence proves the foreign R-native types do not implement
/// it.
impl<T: IntoRVecElement> IntoR for Vec<T> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = T::OUTLIVES_CALL;

    #[inline]
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }

    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        self.try_into_sexp()
    }

    #[inline]
    fn into_sexp(self) -> SEXP {
        T::elements_into_sexp(self)
    }
}

// endregion

// region: TryFromSexp container blankets (R → Rust)

// The `Vec` blankets hand `T::check_sexp`, after the check of any enclosing
// newtype, to the inner container's `__mx_try_from_sexp_with_check`, which
// runs it where that container keeps an element's class: once on the whole
// input for an atomic vector, on each element for a list of R objects
// (#1837). They then wrap what was read with `T::from_inner`. `Option<T>`
// runs the check itself, on a non-`NULL` input. None calls
// `T::try_from_sexp`: see "Forwarding" on `TryFromSexpElement`.

impl<T: TryFromSexpElement> TryFromSexp for Vec<T>
where
    T::Inner: VecInner,
{
    crate::from_r::access::scoped!(<T::Inner as VecAccess>::Access);

    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> = <T::Inner as VecInner>::VEC_NATIVE_BORROW;
    const CHARACTER_ONLY: bool = <T::Inner as VecInner>::VEC_CHARACTER_ONLY;
    const R_EXPECTATION: Option<&'static str> = <T::Inner as VecInner>::VEC_EXPECTATION;

    #[inline]
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        unsafe { Self::__mx_try_from_sexp_with_check(sexp, &no_element_check) }
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        unsafe { Self::__mx_try_from_sexp_unchecked_with_check(sexp, &no_element_check) }
    }

    #[inline]
    unsafe fn __mx_try_from_sexp_with_check(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Self, SexpError> {
        let check = |x: SEXP| {
            check(x)?;
            T::check_sexp(x)
        };
        Ok(
            unsafe { <T::Inner as VecInner>::vec_try_from_sexp(sexp, &check) }?
                .into_iter()
                .map(T::from_inner)
                .collect(),
        )
    }

    #[inline]
    unsafe fn __mx_try_from_sexp_unchecked_with_check(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Self, SexpError> {
        let check = |x: SEXP| {
            check(x)?;
            T::check_sexp(x)
        };
        Ok(
            unsafe { <T::Inner as VecInner>::vec_try_from_sexp_unchecked(sexp, &check) }?
                .into_iter()
                .map(T::from_inner)
                .collect(),
        )
    }
}

// `T: TryFromSexp` lets `__mx_has_na` ask the element itself
// (`TryFromSexpElement` has no inner accessor, and an override cannot add a
// bound, E0276). The derive and the str-parse macro always emit both impls.
impl<T: TryFromSexpElement + TryFromSexp> TryFromSexp for Option<T>
where
    T::Inner: OptionInner,
{
    crate::from_r::access::scoped!(<T::Inner as OptionAccess>::Access);

    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> = <T::Inner as OptionInner>::OPTION_NATIVE_BORROW;
    const CHARACTER_ONLY: bool = <T::Inner as OptionInner>::OPTION_CHARACTER_ONLY;
    const R_EXPECTATION: Option<&'static str> = <T::Inner as OptionInner>::OPTION_EXPECTATION;
    // `NULL` (`None`) is "not given" and passes `no_na`.
    #[inline]
    fn __mx_has_na(&self) -> bool {
        self.as_ref().is_some_and(T::__mx_has_na)
    }

    // `NULL` and a plain `NA` that reads as `None` (#2305) are "not given",
    // so the check skips them. The inner `Option` decides what a plain `NA`
    // reads as: `None` for a scalar, a refusal for a list, and a value for
    // `SEXP` or a logical vector. That value is checked after it is read
    // (#2879).
    #[inline]
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        let maybe_absent = crate::from_r::is_null_or_plain_na(sexp);
        if !maybe_absent {
            T::check_sexp(sexp)?;
        }
        let inner = unsafe { <T::Inner as OptionInner>::option_try_from_sexp(sexp) }?;
        if maybe_absent && inner.is_some() {
            T::check_sexp(sexp)?;
        }
        Ok(inner.map(T::from_inner))
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        let maybe_absent = unsafe { crate::from_r::is_null_or_plain_na_unchecked(sexp) };
        if !maybe_absent {
            T::check_sexp(sexp)?;
        }
        let inner = unsafe { <T::Inner as OptionInner>::option_try_from_sexp_unchecked(sexp) }?;
        if maybe_absent && inner.is_some() {
            T::check_sexp(sexp)?;
        }
        Ok(inner.map(T::from_inner))
    }
}

impl<T: TryFromSexpElement> TryFromSexp for Vec<Option<T>>
where
    T::Inner: VecOptionInner,
{
    crate::from_r::access::scoped!(<T::Inner as VecOptionAccess>::Access);

    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> =
        <T::Inner as VecOptionInner>::VEC_OPTION_NATIVE_BORROW;
    const CHARACTER_ONLY: bool = <T::Inner as VecOptionInner>::VEC_OPTION_CHARACTER_ONLY;
    const R_EXPECTATION: Option<&'static str> =
        <T::Inner as VecOptionInner>::VEC_OPTION_EXPECTATION;

    #[inline]
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        unsafe { Self::__mx_try_from_sexp_with_check(sexp, &no_element_check) }
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        unsafe { Self::__mx_try_from_sexp_unchecked_with_check(sexp, &no_element_check) }
    }

    #[inline]
    unsafe fn __mx_try_from_sexp_with_check(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Self, SexpError> {
        let check = |x: SEXP| {
            check(x)?;
            T::check_sexp(x)
        };
        Ok(
            unsafe { <T::Inner as VecOptionInner>::vec_option_try_from_sexp(sexp, &check) }?
                .into_iter()
                .map(|opt| opt.map(T::from_inner))
                .collect(),
        )
    }

    #[inline]
    unsafe fn __mx_try_from_sexp_unchecked_with_check(
        sexp: SEXP,
        check: &ElementCheck<'_>,
    ) -> Result<Self, SexpError> {
        let check = |x: SEXP| {
            check(x)?;
            T::check_sexp(x)
        };
        Ok(unsafe {
            <T::Inner as VecOptionInner>::vec_option_try_from_sexp_unchecked(sexp, &check)
        }?
        .into_iter()
        .map(|opt| opt.map(T::from_inner))
        .collect())
    }
}

// endregion

// region: IntoR container blankets (Rust → R) for Option and Vec<Option>

impl<T: IntoROptionElement> IntoR for Option<T>
where
    T::Repr: IntoR,
{
    type Error = <T::Repr as IntoR>::Error;
    const OUTLIVES_CALL: bool = <T::Repr as IntoR>::OUTLIVES_CALL;

    #[inline]
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        T::option_repr(self).try_into_sexp()
    }

    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        unsafe { T::option_repr(self).try_into_sexp_unchecked() }
    }

    #[inline]
    fn into_sexp(self) -> SEXP {
        T::option_repr(self).into_sexp()
    }

    #[inline]
    unsafe fn into_sexp_unchecked(self) -> SEXP {
        unsafe { T::option_repr(self).into_sexp_unchecked() }
    }
}

impl<T: IntoROptionVecElement> IntoR for Vec<Option<T>>
where
    T::Repr: IntoR,
{
    type Error = <T::Repr as IntoR>::Error;
    const OUTLIVES_CALL: bool = <T::Repr as IntoR>::OUTLIVES_CALL;

    #[inline]
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        T::option_vec_repr(self).try_into_sexp()
    }

    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        unsafe { T::option_vec_repr(self).try_into_sexp_unchecked() }
    }

    #[inline]
    fn into_sexp(self) -> SEXP {
        T::option_vec_repr(self).into_sexp()
    }

    #[inline]
    unsafe fn into_sexp_unchecked(self) -> SEXP {
        unsafe { T::option_vec_repr(self).into_sexp_unchecked() }
    }
}

// endregion
