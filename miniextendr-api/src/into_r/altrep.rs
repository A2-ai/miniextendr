//! ALTREP marker type (`Altrep<T>` / `Lazy<T>`).
//!
//! Wrapping a value in `Altrep(value)` opts into ALTREP representation
//! instead of eager copy when returned from a `#[miniextendr]` function.
//!
//! `Lazy<T>` also handles rows: the frame is ordinary, its columns can be ALTREP.
//!
//! # Tradeoff
//!
//! Bare vector returns copy by default. A package can set `altrep_min_bytes`
//! under `[package.metadata.miniextendr]` to transfer large native buffers
//! automatically. Reach for `Altrep<Vec<T>>` regardless of that setting when the
//! vector is large and most callers index into a small slice; stay on the
//! eager path for short vectors and anything R will scan end-to-end anyway
//! (the ALTREP dispatch per element is not free). Failure mode of wrapping
//! a tiny vector in `Altrep`: you pay per-element callback overhead for no
//! benefit.
//!
//! For derive-driven ALTREP classes (rather than this on-demand wrapper),
//! see the `#[derive(AltrepInteger)]` family.

use crate::into_r::{IntoR, IntoRAltrep};

/// Marker type to opt-in to ALTREP representation for types that have both
/// eager-copy and ALTREP implementations.
///
/// The marker supports unsized views such as `&Altrep<[i32]>`. Converting a
/// value into R still requires a sized owner with registered callbacks; use
/// `Altrep<Box<[i32]>>` or `Box<Altrep<[i32]>>` for an owned slice.
///
/// The marker deliberately does not dereference to its owner. Otherwise, when
/// an owner has no ALTREP implementation, method lookup can silently select
/// the owner's eager conversion. Access the value through `.0` or call
/// [`into_inner`](Self::into_inner) to remove the marker explicitly.
///
/// ```compile_fail
/// use miniextendr_api::{Altrep, IntoR};
/// let _ = Altrep(42_i32).into_sexp();
/// ```
///
/// ```compile_fail
/// use miniextendr_api::{Altrep, IntoR};
/// let _ = Altrep("text").try_into_sexp();
/// ```
///
/// # Motivation
///
/// Types like `Vec<i32>` have two possible conversions to R:
/// 1. **Eager copy** (default): copies all data to R immediately
/// 2. **ALTREP**: keeps data in Rust, provides it on-demand to R
///
/// `Vec<i32>::into_sexp()` always copies. A generated return can instead
/// transfer large native vectors when the package sets `altrep_min_bytes`.
/// Wrap in `Altrep<T>` to transfer independently of the threshold.
///
/// # Example
///
/// ```no_run
/// use miniextendr_api::{miniextendr, Altrep};
///
/// // Returns an ALTREP-backed integer vector (data stays in Rust)
/// #[miniextendr]
/// fn altrep_vec() -> Altrep<Vec<i32>> {
///     Altrep((0..1_000_000).collect())
/// }
///
/// // With default package settings, copies into a regular R vector.
/// #[miniextendr]
/// fn regular_vec() -> Vec<i32> {
///     (0..1_000_000).collect()
/// }
/// ```
///
/// # Supported Types
///
/// `Altrep<T>` uses [`IntoRAltrep`]. Most owners select their ALTREP class
/// by type, through the blanket implementation for types that implement both:
/// - [`RegisterAltrep`](crate::altrep::RegisterAltrep) - for ALTREP class registration
/// - [`TypedExternal`](crate::externalptr::TypedExternal) - for wrapping in ExternalPtr
///
/// Built-in supported types:
/// - `Vec<i32>`, `Vec<f64>`, `Vec<bool>`, `Vec<u8>`, `Vec<String>`
/// - `Vec<T>`, `Box<[T]>` and `[T; N]` for derived `RFactor` or `MatchArg`
///   enums. Codes or strings are converted on demand.
/// - The same containers of `Option<T>` for those enums, `bool`, `RLogical`,
///   `f64`, `Rcomplex`, `String` and `i32`. Optional integers scan for
///   `Some(i32::MIN)` to choose doubles rather than lose that value to NA.
/// - `Box<[i32]>`, `Box<[f64]>`, `Box<[bool]>`, `Box<[u8]>`, `Box<[String]>`
/// - `VecDeque<T>`, `BinaryHeap<T>`, `LinkedList<T>`, `BTreeSet<T>` and
///   `HashSet<T>` for the same elements, in the collection's own order
/// - `BTreeMap`, `HashMap` and `IndexMap` with `String` keys: a named list
///   with lazy names. A value converts when R first reads it, so its type has
///   to promise [`IntoR::OUTLIVES_CALL`]; **otherwise it does not compile**. A
///   type with a handwritten `IntoR` has to set that constant.
/// - [`NamedVector`](crate::NamedVector) of those maps: a named atomic vector
/// - `Rc<[T]>` / `Arc<[T]>` for `i32`, `f64`, `u8`, `Rcomplex`, `RLogical`, `bool`, `String`
/// - `&'static [T]` for `i32`, `f64`, `u8`, `RLogical`, `Rcomplex`, `bool`,
///   `String` and `&'static str`
/// - `[T; N]` for `i32`, `f64`, `u8`, `Rcomplex`, `RLogical`, `bool`, `String`
/// - `AltrepBuffer<T>` for native `i32`, `f64`, `u8`, `Rcomplex`, `RLogical`
/// - `Range<i32>`, `Range<i64>`, `Range<f64>`
/// - `Vec<RLogical>`, `Box<[RLogical]>`, `Cow<'static, [RLogical]>`
/// - `Vec<Box<str>>` / `Vec<Rc<str>>` / `Vec<Arc<str>>`, also with optional elements
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Altrep<T: ?Sized>(pub T);

/// Defer conversion of vector elements or the fields of a data frame.
///
/// `Lazy::new` only takes ownership. On return to R, a vector uses its
/// [`Altrep`] conversion. A `Vec<Row>` derived with `DataFrameRow` becomes
/// an ordinary frame over shared rows when the schema permits projection.
/// Unsupported schemas are rejected at compile time. Use [`crate::IntoDataFrame`]
/// for eager conversion or [`crate::NamedListBuilder`] to mix ready and projected columns.
///
/// ```
/// use miniextendr_api::{DataFrameRow, Lazy};
/// #[derive(DataFrameRow)]
/// struct Reading { id: i32, label: Option<String> }
/// let rows = Lazy::new(vec![Reading { id: 1, label: None }]);
/// assert_eq!(rows.into_inner()[0].id, 1);
/// ```
#[derive(Clone, Copy)]
pub struct Lazy<T> {
    value: T,
    convert: fn(T) -> Result<crate::SEXP, crate::DataFrameError>,
}

// Rust cannot prove that a Vec of rows isn't also a registered ALTREP
// vector. Infer the disjoint writer at construction. The returned marker
// carries one function pointer per result, not a vtable or per-row dispatch.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no lazy R conversion",
    note = "use an ALTREP vector or a DataFrameRow with projectable fields; use IntoDataFrame for eager rows or NamedListBuilder for mixed columns"
)]
#[doc(hidden)]
pub trait LazySource<Kind> {
    fn into_lazy_sexp(self) -> Result<crate::SEXP, crate::DataFrameError>;
}

#[diagnostic::do_not_recommend]
impl<T: IntoRAltrep> LazySource<crate::altrep_sexp::AltrepSexp> for T {
    fn into_lazy_sexp(self) -> Result<crate::SEXP, crate::DataFrameError> {
        Ok(self.into_sexp_altrep())
    }
}

impl<T> Lazy<T> {
    /// Choose the conversion without allocating an R object or reading a field.
    pub fn new<Kind>(value: T) -> Self
    where
        T: LazySource<Kind>,
    {
        Self {
            value,
            convert: T::into_lazy_sexp,
        }
    }

    /// Recover the original Rust value without conversion.
    pub fn into_inner(self) -> T {
        self.value
    }
}

impl<T> IntoR for Lazy<T> {
    type Error = crate::DataFrameError;

    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        (self.convert)(self.value)
    }
}

impl<T> Altrep<T> {
    /// Create a new ALTREP marker wrapper.
    #[inline]
    pub fn new(value: T) -> Self {
        Altrep(value)
    }

    /// Unwrap and return the inner value.
    #[inline]
    pub fn into_inner(self) -> T {
        self.0
    }

    /// Convert to R ALTREP and wrap in [`AltrepSexp`](crate::altrep_sexp::AltrepSexp) (`!Send + !Sync`).
    ///
    /// This creates the ALTREP SEXP and wraps it in an `AltrepSexp` that
    /// prevents the result from being sent to non-R threads. Use this when
    /// you need to keep the ALTREP vector in Rust code and want compile-time
    /// thread safety guarantees.
    ///
    /// For returning directly to R from `#[miniextendr]` functions, use
    /// `Altrep<T>` as the return type (which implements `IntoR`) or call
    /// `.into_sexp()` / `.into_sexp_altrep()` instead.
    pub fn into_altrep_sexp(self) -> crate::altrep_sexp::AltrepSexp
    where
        T: IntoRAltrep,
    {
        crate::altrep_sexp::AltrepSexp::try_wrap(self.into_sexp())
            .expect("IntoRAltrep must produce an ALTREP vector")
    }
}

impl<T: ?Sized> Altrep<T> {
    /// Remove a boxed marker without copying or reallocating its contents.
    ///
    /// Slice lengths and trait-object metadata are preserved.
    pub fn into_boxed_inner(self: Box<Self>) -> Box<T> {
        let raw = Box::into_raw(self);
        // SAFETY: Altrep is repr(transparent) with exactly one field. The field
        // has the same allocation layout and metadata as the wrapper. Project
        // the raw pointer to preserve mutable provenance; transfer ownership once.
        unsafe { Box::from_raw(core::ptr::addr_of_mut!((*raw).0)) }
    }
}

/// A boxed unsized marker uses the same owned backend as `Altrep<Box<T>>`.
impl<T: ?Sized> IntoR for Box<Altrep<T>>
where
    Box<T>: IntoRAltrep,
{
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = <Altrep<Box<T>> as IntoR>::OUTLIVES_CALL;

    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Altrep(self.into_boxed_inner()).try_into_sexp()
    }

    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        unsafe { Altrep(self.into_boxed_inner()).try_into_sexp_unchecked() }
    }
}

impl<T> From<T> for Altrep<T> {
    #[inline]
    fn from(value: T) -> Self {
        Altrep(value)
    }
}

/// Convert `Altrep<T>` to R using ALTREP representation.
///
/// This creates an ALTREP object where the data stays in Rust and is
/// provided to R on-demand through ALTREP callbacks.
impl<T: IntoRAltrep> IntoR for Altrep<T> {
    type Error = std::convert::Infallible;
    // R reads the owner after the call in any case.
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        Ok(unsafe { self.into_sexp_unchecked() })
    }
    fn into_sexp(self) -> crate::SEXP {
        self.0.into_sexp_altrep()
    }
    unsafe fn into_sexp_unchecked(self) -> crate::SEXP {
        unsafe { self.0.into_sexp_altrep_unchecked() }
    }
}

// Most owners have one class per Rust type. Value-dependent conversions
// instead choose a concrete owner before entering this registration path.
impl<T> IntoRAltrep for T
where
    T: crate::altrep::RegisterAltrep + crate::externalptr::TypedExternal,
{
    fn into_sexp_altrep(self) -> crate::SEXP {
        let cls = <T as crate::altrep::RegisterAltrep>::get_or_init_class();
        let ext_ptr = crate::externalptr::ExternalPtr::new(self.into_storage());
        let data1 = ext_ptr.as_sexp();
        // Protect data1 across new_altrep — it may allocate and trigger GC.
        unsafe {
            crate::sys::Rf_protect_unchecked(data1);
            let out = cls.new_altrep(data1, crate::SEXP::nil());
            crate::sys::Rf_unprotect_unchecked(1);
            T::init_attributes(out);
            out
        }
    }
    unsafe fn into_sexp_altrep_unchecked(self) -> crate::SEXP {
        let cls = <T as crate::altrep::RegisterAltrep>::get_or_init_class();
        let ext_ptr =
            unsafe { crate::externalptr::ExternalPtr::new_unchecked(self.into_storage()) };
        let data1 = ext_ptr.as_sexp();
        unsafe {
            crate::sys::Rf_protect_unchecked(data1);
            let out = cls.new_altrep_unchecked(data1, crate::SEXP::nil());
            crate::sys::Rf_unprotect_unchecked(1);
            T::init_attributes(out);
            out
        }
    }
}

/// Convert `AltrepSexp` to R by returning the inner SEXP.
///
/// This allows `AltrepSexp` to be used as a return type from `#[miniextendr]`
/// functions, transparently passing the ALTREP SEXP back to R.
impl IntoR for crate::altrep_sexp::AltrepSexp {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> crate::SEXP {
        // Safety: returning to R which is always the main thread context
        unsafe { self.as_raw() }
    }
}
// endregion

#[cfg(test)]
mod tests;
