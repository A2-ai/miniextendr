//! ALTREP vectors read from a slice field: what `#[derive(Altrep)]` builds.
//!
//! `#[derive(Altrep)]` on a struct with one array, `Vec<T>`, `Box<[T]>` or
//! `&'static [T]` field, a shared (`Rc` / `Arc` / `Cow`) slice, a `VecDeque`
//! or a `BinaryHeap` implements [`AltrepSlice`] for it: the struct names the
//! field and its element type. A field without positions (a list, set or
//! map) implements [`Walk`] instead, and [`Indexed`] makes it an
//! `AltrepSlice`. Everything else comes from the impls here, one per ALTREP
//! trait, chosen by the element's [`AltrepElement::Family`]:
//!
//! | Element | R vector | `Family` |
//! |---|---|---|
//! | `i32`, `f64`, `u8`, `RLogical`, `Rcomplex` | that type; R reads the Rust slice | the type's family |
//! | `#[derive(RNativeType)]` newtype | its inner type's; R reads the Rust slice | the inner type's |
//! | `bool` | logical | [`family::Logical`] |
//! | `String` | character | [`family::Character`] |
//! | `#[derive(RFactor)]` enum | factor (codes, `levels`, `class`) | [`family::Integer`] |
//! | `#[derive(MatchArg)]` enum | character (the choice names) | [`family::Character`] |
//! | `Option<T>` for `bool`, `RLogical`, `f64`, `Rcomplex`, `String`, or either enum | missing slots become `NA` | same as `T` |
//!
//! Each trait has exactly one impl over `T: AltrepSlice`. Rust doesn't tell
//! impls apart by an associated type, so two impls of one trait for
//! different families would conflict; the family-specific traits
//! (`AltInteger`, `AltReal`, ...) are different traits, and the shared ones
//! (`Altrep`, `AltVec`, `InferBase`) dispatch through [`AltrepFamily`].
//!
//! A native element (`AltrepElement::NATIVE`) lets R read the slice in place.
//! R writes through the pointer when the slice is owned; a `&'static [T]`
//! field is copied into an R vector (the class's data2) before R writes, so
//! the borrowed data is never written. For a shared snapshot even a read-only
//! pointer request creates a private R cache: no pointer aliases the producer.

use crate::altrep::RBase;
use crate::altrep_data::{
    AltComplexData, AltIntegerData, AltLogicalData, AltRawData, AltRealData, AltStringData,
    AltrepExtract, AltrepLen, InferBase, Logical,
};
use crate::externalptr::TypedExternal;
use crate::sys::altrep::R_altrep_class_t;
use crate::{RLogical, RNativeType, Rcomplex, SEXP};

// region: The owner and element traits

/// A projected field can be read under an owner borrow or from the R
/// values saved just before mutation. The latter need no `Clone` on `T`.
#[doc(hidden)]
pub enum SliceValues<'a, T: AltrepElement> {
    Field(&'a [T]),
    Deque(&'a std::collections::VecDeque<T>),
    // A field of a row is indexed but never a contiguous &[T].
    Rows(usize, &'a dyn std::ops::Index<usize, Output = T>),
    Frozen(&'a [<T::Family as AltrepFamily>::Owned]),
}

impl<'a, T: AltrepElement> SliceValues<'a, T> {
    fn len(&self) -> usize {
        match self {
            Self::Field(values) => values.len(),
            Self::Deque(values) => values.len(),
            Self::Rows(len, _) => *len,
            Self::Frozen(values) => values.len(),
        }
    }

    fn get(&self, i: usize) -> <T::Family as AltrepFamily>::Value<'a> {
        match *self {
            Self::Field(values) => values[i].altrep_value(),
            Self::Deque(values) => values[i].altrep_value(),
            Self::Rows(_, values) => values[i].altrep_value(),
            Self::Frozen(values) => T::Family::read(&values[i]),
        }
    }
}

/// A struct whose ALTREP vector is the elements of one slice field.
///
/// `#[derive(Altrep)]` implements it; there is no reason to write it by hand.
/// The element type picks the R vector through [`AltrepElement::Family`]:
/// `i32`, `f64`, `u8`, `RLogical`, `Rcomplex` and `#[derive(RNativeType)]`
/// newtypes are read in place, `bool` makes a logical, `String` a character,
/// a `#[derive(RFactor)]` enum a factor and a `#[derive(MatchArg)]` enum a
/// character of its choice names.
pub trait AltrepSlice: TypedExternal + Sized {
    /// The element type; its [`AltrepElement::Family`] picks the R vector type.
    type Element: AltrepElement;

    /// Immutable shared storage. Element and region reads use the source;
    /// the first pointer request (even read-only) publishes a private R cache.
    /// Duplicates share only the source and copy any existing cache.
    const SNAPSHOT: bool = false;

    /// The number of elements. [`Indexed`] counts the collection instead, so
    /// that R can read the length without building the index.
    fn source_len(&self) -> usize {
        self.with_slice(|values| values.len())
    }

    /// Read a slice under a temporary borrow, without publishing an address.
    fn with_slice<R>(&self, read: impl FnOnce(SliceValues<'_, Self::Element>) -> R) -> R {
        read(self.altrep_slice())
    }

    /// The elements, with storage stable for the whole borrow. Projected
    /// slices override this to freeze the values before lending them.
    fn altrep_slice(&self) -> SliceValues<'_, Self::Element> {
        SliceValues::Field(self.source_slice().expect("direct slice field"))
    }

    /// In-place storage, if available without borrowing another owner.
    fn source_slice(&self) -> Option<&[Self::Element]>;

    /// The elements, for R to write through when they are native; `None`
    /// for borrowed data, which R gets a copy of instead.
    fn altrep_slice_mut(&mut self) -> Option<&mut [Self::Element]>;
}

/// The R value of an element `E` borrowed for `'a`.
#[doc(hidden)]
pub type ValueOf<'a, E> = <<E as AltrepElement>::Family as AltrepFamily>::Value<'a>;

/// A struct whose vector is walked, not indexed: its field is a list, set or
/// map, which has no element `i`. `Part` is what the walk gives, [`Elements`]
/// or a map's [`Names`]; both walk the field in its own order, so they line
/// up. The derives implement it.
#[doc(hidden)]
pub trait Walk<Part: 'static>: TypedExternal + Sized {
    /// Picks the R vector, as [`AltrepSlice::Element`] does.
    type Element: AltrepElement;

    /// The R values, in the field's own order.
    fn walk(&self) -> impl ExactSizeIterator<Item = ValueOf<'_, Self::Element>>;
}

/// The elements of a [`Walk`] field: a map's values.
#[doc(hidden)]
pub struct Elements;

/// The keys of a map [`Walk`] field.
#[doc(hidden)]
pub struct Names;

/// Positions for a [`Walk`] field. The first element read walks the field
/// once and keeps the R value of each element; the length never does.
///
/// The index is Rust memory because R calls `Elt` where it expects no
/// allocation of its own, so filling an R vector there could collect an
/// object the caller still uses. A pointer request copies the index into an R
/// vector, as for any snapshot. R duplicates share the struct and the index.
///
/// `source` is an external pointer to the struct, so its `Ref` accessor and
/// sidecar fields work as for every other struct.
#[doc(hidden)]
pub struct Indexed<T: Walk<Part>, Part: 'static = Elements> {
    pub source: crate::ExternalPtr<T>,
    index:
        core::cell::OnceCell<Vec<<<T::Element as AltrepElement>::Family as AltrepFamily>::Owned>>,
}

impl<T: Walk<Elements>> From<T> for Indexed<T> {
    fn from(value: T) -> Self {
        Self {
            source: crate::ExternalPtr::new(value),
            index: core::cell::OnceCell::new(),
        }
    }
}

impl<T: Walk<Part>, Part: 'static> TypedExternal for Indexed<T, Part> {
    const TYPE_NAME: &'static str = T::TYPE_NAME;
    const TYPE_NAME_CSTR: &'static [u8] = T::TYPE_NAME_CSTR;
    const TYPE_ID_CSTR: &'static [u8] = T::TYPE_ID_CSTR;
}

impl<T: Walk<Part>, Part: 'static> AltrepSlice for Indexed<T, Part> {
    type Element = T::Element;
    const SNAPSHOT: bool = true;

    fn source_len(&self) -> usize {
        self.source.borrow().walk().len()
    }

    fn altrep_slice(&self) -> SliceValues<'_, Self::Element> {
        SliceValues::Frozen(self.index.get_or_init(|| {
            // An element's conversion is user code: release the borrow on an
            // R exit too, so that the next read can walk again.
            super::core::with_data_borrow(self.source.borrow(), |source| {
                source
                    .walk()
                    .map(<FamilyOf<Self> as AltrepFamily>::freeze)
                    .collect()
            })
        }))
    }

    fn source_slice(&self) -> Option<&[Self::Element]> {
        None
    }

    fn altrep_slice_mut(&mut self) -> Option<&mut [Self::Element]> {
        None
    }
}

// The struct's own derive registers the class over its elements.
impl<T: Walk<Names>> crate::altrep::RegisterAltrep for Indexed<T, Names> {
    fn get_or_init_class() -> R_altrep_class_t {
        crate::altrep::generic_altrep_class::<Self>(|| core::any::type_name::<Self>().to_owned())
    }
}

/// Name a new vector over a map field by the map's keys. The names are a
/// lazy character vector over the same struct: no key is copied before R
/// reads a name.
///
/// # Safety
/// `x` is a new ALTREP over an `Indexed<T>`, on R's main thread. It is
/// protected here.
#[doc(hidden)]
pub unsafe fn set_map_altrep_names<T: Walk<Elements> + Walk<Names>>(x: SEXP) {
    use crate::{IntoR, SexpExt};

    unsafe {
        let x = crate::OwnedProtect::new(x);
        let source = Indexed::<T>::with_altrep_data(x.get(), |data| data.source.same_object());
        let names = Indexed::<T, Names> {
            source,
            index: core::cell::OnceCell::new(),
        };
        let names = crate::OwnedProtect::new(crate::Altrep(names).into_sexp());
        x.get().set_names(names.get());
    }
}

// These owners never expose their Rust representation as R storage. R
// duplicates can share the original values, not the writable R cache.
trait Converted: AltrepElement {}
impl<T: crate::MatchArg + AltrepElement> Converted for T {}
impl<T: crate::MatchArg + AltrepElement> Converted for Option<T> where T::Family: Missing {}
impl Converted for Option<f64> {}
impl Converted for Option<Rcomplex> {}
impl Converted for Option<RLogical> {}
impl Converted for Option<bool> {}

macro_rules! converted_owner {
    ({$($gen:tt)*} $owner:ty, $element:ty) => {
        converted_owner!({$($gen)*} $owner, $element,
            fn source_slice(&self) -> Option<&[Self::Element]> { Some(self.as_ref()) }
        );
    };
    ({$($gen:tt)*} $owner:ty, $element:ty, $($reads:item)+) => {
        impl<$($gen)*> AltrepSlice for $owner {
            type Element = $element;
            const SNAPSHOT: bool = true;

            $($reads)+
            fn altrep_slice_mut(&mut self) -> Option<&mut [Self::Element]> { None }
        }

        impl<$($gen)*> crate::altrep::RegisterAltrep for $owner {
            fn get_or_init_class() -> R_altrep_class_t {
                crate::altrep::generic_altrep_class::<Self>(|| std::any::type_name::<Self>().to_owned())
            }

            unsafe fn init_attributes(x: SEXP) {
                unsafe { set_slice_altrep_attributes::<Self>(x) };
            }
        }
    };
}
converted_owner!({T: Converted} Vec<T>, T);
converted_owner!({T: Converted} Box<[T]>, T);
converted_owner!({T: Converted, const N: usize} [T; N], T);
// Vec<Option<String>> already has a serializable built-in class.
converted_owner!({} Box<[Option<String>]>, Option<String>);
converted_owner!({const N: usize} [Option<String>; N], Option<String>);

// A single registered owner for immutable sources whose converted slots live
// in R. Keep the actual owner (including its weak references) in data1.
pub(crate) enum SharedSlice<T: 'static> {
    Rc(std::rc::Rc<[T]>),
    Arc(std::sync::Arc<[T]>),
    Static(&'static [T]),
}

impl<T> AsRef<[T]> for SharedSlice<T> {
    fn as_ref(&self) -> &[T] {
        match self {
            Self::Rc(v) => v,
            Self::Arc(v) => v,
            Self::Static(v) => v,
        }
    }
}

impl<T> std::ops::Index<usize> for SharedSlice<T> {
    type Output = T;
    fn index(&self, i: usize) -> &T {
        &self.as_ref()[i]
    }
}

impl<T> TypedExternal for SharedSlice<T> {
    const TYPE_NAME: &'static str = "SharedSlice";
    const TYPE_NAME_CSTR: &'static [u8] = b"SharedSlice\0";
    const TYPE_ID_CSTR: &'static [u8] = b"miniextendr_api::SharedSlice\0";
}

converted_owner!({T: Converted} SharedSlice<T>, T);
converted_owner!({} SharedSlice<Option<String>>, Option<String>);

impl crate::IntoRAltrep for SharedSlice<Option<i32>> {
    fn into_sexp_altrep(self) -> SEXP {
        super::optional::into_optional_altrep(self.as_ref().len(), self)
    }
}

macro_rules! shared_nullable {
    ($owner:ty, $variant:ident) => {
        impl<T: 'static> crate::IntoRAltrep for $owner
        where
            SharedSlice<Option<T>>: crate::IntoRAltrep,
        {
            fn into_sexp_altrep(self) -> SEXP {
                SharedSlice::$variant(self).into_sexp_altrep()
            }
        }
    };
}
shared_nullable!(std::rc::Rc<[Option<T>]>, Rc);
shared_nullable!(std::sync::Arc<[Option<T>]>, Arc);
shared_nullable!(&'static [Option<T>], Static);

// A deque keeps its ring: element `i` is in one of its two segments.
macro_rules! converted_ring {
    ({$($gen:tt)*} $element:ty) => {
        converted_owner!({$($gen)*} std::collections::VecDeque<$element>, $element,
            fn source_slice(&self) -> Option<&[Self::Element]> { None }
            fn altrep_slice(&self) -> SliceValues<'_, Self::Element> { SliceValues::Deque(self) }
        );
    };
}
converted_ring!({T: Converted} T);
converted_ring!({} String);
converted_ring!({} bool);
converted_ring!({} RLogical);
converted_ring!({} Option<String>);

/// The R form of one element of a `#[derive(Altrep)]` slice.
///
/// The `RFactor`, `MatchArg` and `RNativeType` derives implement it, and the
/// api does for `i32`, `f64`, `u8`, `RLogical`, `Rcomplex`, `bool` and
/// `String`. It is not meant to be implemented by hand.
///
/// # Safety
///
/// When [`NATIVE`](Self::NATIVE) is `true`, `Self` has the size and alignment
/// of the family's R storage element (`i32`, `f64`, `RLogical`, `u8`,
/// `Rcomplex`) and every bit pattern of it is a valid `Self`: R reads, and
/// for an owned slice writes, a `[Self]` in place.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no R vector form for `#[derive(Altrep)]`",
    label = "no R vector form for this element type",
    note = "an enum element takes `#[derive(RFactor)]` (a factor) or `#[derive(MatchArg)]` (a character vector); a `#[repr(transparent)]` newtype of `i32`, `f64`, `u8`, `RLogical` or `Rcomplex` takes `#[derive(RNativeType)]`",
    note = "for a mapping only you know, implement `Coerce<i32>` (or `Coerce<f64>`, `Coerce<Rboolean>`, `Coerce<u8>`, `Coerce<Rcomplex>`) for the element and derive the matching family (`#[derive(AltrepInteger)]`, ...) instead"
)]
pub unsafe trait AltrepElement: Sized + 'static {
    /// Which R vector the elements make.
    type Family: AltrepFamily;

    /// Whether R can read a `[Self]` in place (see the trait's safety section).
    const NATIVE: bool = false;

    /// The element's R value.
    fn altrep_value(&self) -> <Self::Family as AltrepFamily>::Value<'_>;

    /// A factor element's levels: a preserved `STRSXP`, set as the vector's
    /// `levels` attribute along with `class = "factor"`. On R's main thread.
    fn altrep_levels() -> Option<SEXP> {
        None
    }
}

/// The R vector types an [`AltrepElement`] can make.
pub mod family {
    /// An integer vector (`INTSXP`); factors too.
    pub struct Integer;
    /// A double vector (`REALSXP`).
    pub struct Real;
    /// A logical vector (`LGLSXP`).
    pub struct Logical;
    /// A raw vector (`RAWSXP`).
    pub struct Raw;
    /// A complex vector (`CPLXSXP`).
    pub struct Complex;
    /// A character vector (`STRSXP`).
    pub struct Character;
}

mod sealed {
    pub trait Sealed {}
}

/// What each [`family`] contributes to a slice ALTREP class. Sealed: the
/// families in [`family`] are the only ones.
pub trait AltrepFamily: sealed::Sealed + 'static {
    /// The element's R value: `i32`, `f64`, `Logical`, `u8`, `Rcomplex`, or
    /// `Option<&str>` (`None` is `NA`).
    type Value<'a>;

    /// The detached representation of one R element.
    type Owned: 'static;
    /// Copy the R value, not any unrelated state in the Rust element.
    fn freeze(value: Self::Value<'_>) -> Self::Owned;
    /// Borrow an element of a detached generation.
    fn read(value: &Self::Owned) -> Self::Value<'_>;

    /// The R base type.
    const BASE: RBase;

    /// Install the class methods.
    ///
    /// # Safety
    /// `cls` is a class of this family, on R's main thread.
    unsafe fn install<T>(cls: R_altrep_class_t)
    where
        T: AltrepSlice,
        T::Element: AltrepElement<Family = Self>;

    /// The `Dataptr` method.
    ///
    /// # Safety
    /// `x` is a live ALTREP of `T`, on R's main thread.
    unsafe fn dataptr<T>(x: SEXP, writable: bool) -> *mut core::ffi::c_void
    where
        T: AltrepSlice,
        T::Element: AltrepElement<Family = Self>;

    /// The `Dataptr_or_null` method.
    ///
    /// # Safety
    /// As for [`dataptr`](Self::dataptr).
    unsafe fn dataptr_or_null<T>(x: SEXP) -> *const core::ffi::c_void
    where
        T: AltrepSlice,
        T::Element: AltrepElement<Family = Self>;
}

/// The family of `T`'s elements.
type FamilyOf<T> = <<T as AltrepSlice>::Element as AltrepElement>::Family;
// endregion

// region: Families

/// `Dataptr` for a numeric family with R storage `S`: the materialized copy
/// once there is one, else the Rust slice for a native element (owned only,
/// when R asks to write), else a copy R owns from then on.
///
/// # Safety
/// `x` is a live ALTREP of `T`, on R's main thread; `S` is the family's storage.
unsafe fn native_dataptr<T, S>(x: SEXP, writable: bool) -> *mut core::ffi::c_void
where
    T: AltrepSlice,
    S: RNativeType,
{
    unsafe {
        if let Some(ptr) = crate::altrep_data::cached_numeric_dataptr::<S>(x, writable) {
            return ptr;
        }
        if !T::SNAPSHOT && <T::Element as AltrepElement>::NATIVE {
            if !writable {
                // R reads only: the shared borrow serves an owned and a
                // borrowed slice alike.
                return T::with_altrep_data(x, |data| {
                    data.source_slice()
                        .expect("direct native field")
                        .as_ptr()
                        .cast_mut()
                        .cast()
                });
            }
            if let Some(ptr) = T::with_altrep_data_mut(x, |data| {
                data.altrep_slice_mut()
                    .map(|values| values.as_mut_ptr().cast())
            }) {
                return ptr;
            }
        }
        crate::altrep_data::materialize_altrep_data2::<S>(x, writable)
    }
}

/// `Dataptr_or_null` for a numeric family: a pointer only where reading one
/// costs nothing.
///
/// # Safety
/// As for [`native_dataptr`].
unsafe fn native_dataptr_or_null<T>(x: SEXP) -> *const core::ffi::c_void
where
    T: AltrepSlice,
{
    unsafe {
        if let Some(data2) = crate::altrep_data::materialized_altrep_data2(x) {
            return crate::sys::DATAPTR_RO(data2);
        }
        if !T::SNAPSHOT && <T::Element as AltrepElement>::NATIVE {
            return T::with_altrep_data(x, |data| {
                data.source_slice()
                    .expect("direct native field")
                    .as_ptr()
                    .cast()
            });
        }
        core::ptr::null()
    }
}

/// The elements as R's storage type, when they have its layout.
fn native_slice<T: AltrepSlice, S>(owner: &T) -> Option<&[S]> {
    if !T::Element::NATIVE {
        return None;
    }
    owner.source_slice().map(|values| {
        // SAFETY: a NATIVE element has the layout of the family's storage
        // (the `AltrepElement` contract); callers pass that storage as `S`.
        unsafe { core::slice::from_raw_parts(values.as_ptr().cast::<S>(), values.len()) }
    })
}

macro_rules! numeric_family {
    ($family:ident, $value:ty, $storage:ty, $base:ident, $install:ident) => {
        impl sealed::Sealed for family::$family {}

        impl AltrepFamily for family::$family {
            type Value<'a> = $value;
            type Owned = $value;
            fn freeze(value: $value) -> $value {
                value
            }
            fn read(value: &$value) -> $value {
                *value
            }
            const BASE: RBase = RBase::$base;

            unsafe fn install<T>(cls: R_altrep_class_t)
            where
                T: AltrepSlice,
                T::Element: AltrepElement<Family = Self>,
            {
                unsafe {
                    crate::altrep_bridge::install_base::<T>(cls);
                    crate::altrep_bridge::install_vec::<T>(cls);
                    crate::altrep_bridge::$install::<T>(cls);
                }
            }

            unsafe fn dataptr<T>(x: SEXP, writable: bool) -> *mut core::ffi::c_void
            where
                T: AltrepSlice,
                T::Element: AltrepElement<Family = Self>,
            {
                unsafe { native_dataptr::<T, $storage>(x, writable) }
            }

            unsafe fn dataptr_or_null<T>(x: SEXP) -> *const core::ffi::c_void
            where
                T: AltrepSlice,
                T::Element: AltrepElement<Family = Self>,
            {
                unsafe { native_dataptr_or_null::<T>(x) }
            }
        }
    };
}

numeric_family!(Integer, i32, i32, Int, install_int);
numeric_family!(Real, f64, f64, Real, install_real);
numeric_family!(Logical, Logical, RLogical, Logical, install_lgl);
numeric_family!(Raw, u8, u8, Raw, install_raw);
numeric_family!(Complex, Rcomplex, Rcomplex, Complex, install_cplx);

impl sealed::Sealed for family::Character {}

impl AltrepFamily for family::Character {
    type Value<'a> = Option<&'a str>;
    type Owned = Option<Box<str>>;
    fn freeze(value: Option<&str>) -> Self::Owned {
        value.map(Box::from)
    }
    fn read(value: &Self::Owned) -> Option<&str> {
        value.as_deref()
    }
    const BASE: RBase = RBase::String;

    unsafe fn install<T>(cls: R_altrep_class_t)
    where
        T: AltrepSlice,
        T::Element: AltrepElement<Family = Self>,
    {
        unsafe {
            crate::altrep_bridge::install_base::<T>(cls);
            crate::altrep_bridge::install_vec::<T>(cls);
            crate::altrep_bridge::install_str::<T>(cls);
        }
    }

    unsafe fn dataptr<T>(x: SEXP, writable: bool) -> *mut core::ffi::c_void
    where
        T: AltrepSlice,
        T::Element: AltrepElement<Family = Self>,
    {
        unsafe { crate::altrep_impl::altstring_dataptr::<T>(x, writable) }
    }

    unsafe fn dataptr_or_null<T>(x: SEXP) -> *const core::ffi::c_void
    where
        T: AltrepSlice,
        T::Element: AltrepElement<Family = Self>,
    {
        unsafe { crate::altrep_impl::altstring_dataptr_or_null(x) }
    }
}
// endregion

// region: Elements the api knows

macro_rules! native_element {
    ($ty:ty, $family:ident, |$value:ident| $r_value:expr) => {
        // SAFETY: the family's own storage type.
        unsafe impl AltrepElement for $ty {
            type Family = family::$family;
            const NATIVE: bool = true;

            #[inline]
            fn altrep_value(&self) -> <Self::Family as AltrepFamily>::Value<'_> {
                let $value = *self;
                $r_value
            }
        }
    };
}

native_element!(i32, Integer, |v| v);
native_element!(f64, Real, |v| v);
native_element!(u8, Raw, |v| v);
native_element!(Rcomplex, Complex, |v| v);
native_element!(RLogical, Logical, |v| Logical::from(v));

// SAFETY: not NATIVE.
unsafe impl AltrepElement for bool {
    type Family = family::Logical;

    #[inline]
    fn altrep_value(&self) -> Logical {
        Logical::from_bool(*self)
    }
}

// SAFETY: not NATIVE.
unsafe impl AltrepElement for String {
    type Family = family::Character;

    #[inline]
    fn altrep_value(&self) -> Option<&str> {
        Some(self.as_str())
    }
}

// A missing factor is a missing integer code, not an extra level. The
// character family uses None, not the literal string "NA".
trait Missing: AltrepFamily {
    fn missing<'a>() -> Self::Value<'a>;
}
impl Missing for family::Integer {
    fn missing<'a>() -> Self::Value<'a> {
        i32::R_NA
    }
}
impl Missing for family::Character {
    fn missing<'a>() -> Self::Value<'a> {
        None
    }
}

// SAFETY: never NATIVE, even if an Option happens to have the size of T.
unsafe impl<T: crate::MatchArg + AltrepElement> AltrepElement for Option<T>
where
    T::Family: Missing,
{
    type Family = T::Family;
    fn altrep_value(&self) -> <Self::Family as AltrepFamily>::Value<'_> {
        self.as_ref()
            .map_or_else(T::Family::missing, T::altrep_value)
    }
    fn altrep_levels() -> Option<SEXP> {
        T::altrep_levels()
    }
}

macro_rules! optional_element {
    ($ty:ty, $na:expr) => {
        // SAFETY: callbacks convert the value, never cast Option storage.
        unsafe impl AltrepElement for Option<$ty> {
            type Family = <$ty as AltrepElement>::Family;
            fn altrep_value(&self) -> <Self::Family as AltrepFamily>::Value<'_> {
                self.as_ref().map_or($na, AltrepElement::altrep_value)
            }
        }
    };
}
optional_element!(f64, f64::R_NA);
optional_element!(Rcomplex, Rcomplex::R_NA);
optional_element!(bool, Logical::Na);
optional_element!(RLogical, Logical::Na);
optional_element!(String, None);
// endregion

// region: Data traits

impl<T: AltrepSlice> AltrepLen for T {
    fn altrep_len(&self) -> usize {
        self.source_len()
    }
}

// A projection may have to acquire an owner borrow. Do that once per
// region, not once for every element of a bulk scan.
macro_rules! slice_region {
    ($storage:ty $(, $convert:ident)?) => {
        fn get_region(&self, start: usize, len: usize, buf: &mut [$storage]) -> usize {
            self.with_slice(|values| {
                super::fill_region(start, len, values.len(), buf, |i| {
                    values.get(i)$(.$convert())?
                })
            })
        }
    };
}

impl<T> AltIntegerData for T
where
    T: AltrepSlice,
    T::Element: AltrepElement<Family = family::Integer>,
{
    slice_region!(i32);
    numeric_summaries!(AltIntegerData, slice);

    fn elt(&self, i: usize) -> i32 {
        self.with_slice(|values| values.get(i))
    }

    fn as_slice(&self) -> Option<&[i32]> {
        native_slice(self)
    }
}

impl<T> AltRealData for T
where
    T: AltrepSlice,
    T::Element: AltrepElement<Family = family::Real>,
{
    slice_region!(f64);
    numeric_summaries!(AltRealData, slice);

    fn elt(&self, i: usize) -> f64 {
        self.with_slice(|values| values.get(i))
    }

    fn as_slice(&self) -> Option<&[f64]> {
        native_slice(self)
    }
}

impl<T> AltLogicalData for T
where
    T: AltrepSlice,
    T::Element: AltrepElement<Family = family::Logical>,
{
    slice_region!(i32, to_r_int);

    fn elt(&self, i: usize) -> Logical {
        self.with_slice(|values| values.get(i))
    }

    fn as_r_slice(&self) -> Option<&[i32]> {
        // `RLogical` is transparent over `i32` and takes every bit pattern.
        native_slice(self)
    }
}

impl<T> AltRawData for T
where
    T: AltrepSlice,
    T::Element: AltrepElement<Family = family::Raw>,
{
    slice_region!(u8);

    fn elt(&self, i: usize) -> u8 {
        self.with_slice(|values| values.get(i))
    }

    fn as_slice(&self) -> Option<&[u8]> {
        native_slice(self)
    }
}

impl<T> AltComplexData for T
where
    T: AltrepSlice,
    T::Element: AltrepElement<Family = family::Complex>,
{
    slice_region!(Rcomplex);

    fn elt(&self, i: usize) -> Rcomplex {
        self.with_slice(|values| values.get(i))
    }

    fn as_slice(&self) -> Option<&[Rcomplex]> {
        native_slice(self)
    }
}

impl<T> AltStringData for T
where
    T: AltrepSlice,
    T::Element: AltrepElement<Family = family::Character>,
{
    fn elt(&self, i: usize) -> Option<&str> {
        self.altrep_slice().get(i)
    }

    fn with_elt<R>(&self, i: usize, read: impl FnOnce(Option<&str>) -> R) -> R {
        self.with_slice(|values| read(values.get(i)))
    }
}
// endregion

// region: Low-level traits

crate::__impl_altrep_base!({T} T {T: AltrepSlice}, RUnwind, extra = {
    const HAS_DUPLICATE: bool = T::SNAPSHOT;
    fn duplicate(x: SEXP, _deep: bool) -> SEXP {
        // R registers this hook only for immutable snapshot fields.
        unsafe { crate::altrep_impl::duplicate_altrep_snapshot(x) }
    }
});

impl<T: AltrepSlice> crate::altrep_traits::AltVec for T {
    const HAS_DATAPTR: bool = true;

    fn dataptr(x: SEXP, writable: bool) -> *mut core::ffi::c_void {
        unsafe { <FamilyOf<T> as AltrepFamily>::dataptr::<T>(x, writable) }
    }

    const HAS_DATAPTR_OR_NULL: bool = true;

    fn dataptr_or_null(x: SEXP) -> *const core::ffi::c_void {
        unsafe { <FamilyOf<T> as AltrepFamily>::dataptr_or_null::<T>(x) }
    }
}

crate::__impl_altinteger_methods!({T} T {T: AltrepSlice, <T as AltrepSlice>::Element: AltrepElement<Family = family::Integer>});
crate::__impl_altreal_methods!({T} T {T: AltrepSlice, <T as AltrepSlice>::Element: AltrepElement<Family = family::Real>});
crate::__impl_altlogical_methods!({T} T {T: AltrepSlice, <T as AltrepSlice>::Element: AltrepElement<Family = family::Logical>});
crate::__impl_altraw_methods!({T} T {T: AltrepSlice, <T as AltrepSlice>::Element: AltrepElement<Family = family::Raw>});
crate::__impl_altcomplex_methods!({T} T {T: AltrepSlice, <T as AltrepSlice>::Element: AltrepElement<Family = family::Complex>});
crate::__impl_altstring_methods!({T} T {T: AltrepSlice, <T as AltrepSlice>::Element: AltrepElement<Family = family::Character>});

impl<T: AltrepSlice> InferBase for T {
    const BASE: RBase = <FamilyOf<T> as AltrepFamily>::BASE;

    unsafe fn install_methods(cls: R_altrep_class_t) {
        unsafe { <FamilyOf<T> as AltrepFamily>::install::<T>(cls) }
    }
}
// endregion

// region: Conversion

/// Give a new slice ALTREP its element's attributes: `levels` and
/// `class = "factor"` for a factor element, nothing otherwise.
///
/// # Safety
/// `x` is a new ALTREP of `T`, on R's main thread. It is protected here.
#[doc(hidden)]
pub unsafe fn set_slice_altrep_attributes<T: AltrepSlice>(x: SEXP) {
    use crate::SexpExt;

    // Protected before the levels are read: the first read builds the levels
    // vector, which allocates. Setting an attribute allocates its cell too.
    // The levels and the class vector are preserved.
    let x = unsafe { crate::OwnedProtect::new(x) };
    if let Some(levels) = <T::Element as AltrepElement>::altrep_levels() {
        x.get().set_levels(levels);
        x.get().set_class(crate::factor::factor_class_sexp());
    }
}

/// The elements as the family's R storage `S`, when `E` is `S`: the
/// zero-copy view the family derives use for an element of the family's
/// own type (an `i32` element of `#[derive(AltrepInteger)]`).
#[doc(hidden)]
#[inline]
pub fn native_view<E: 'static, S: 'static>(values: &[E]) -> Option<&[S]> {
    (core::any::TypeId::of::<E>() == core::any::TypeId::of::<S>()).then(|| {
        // SAFETY: `E` and `S` are the same type.
        unsafe { core::slice::from_raw_parts(values.as_ptr().cast::<S>(), values.len()) }
    })
}

/// The mutable form of [`native_view`].
#[doc(hidden)]
#[inline]
pub fn native_view_mut<E: 'static, S: 'static>(values: &mut [E]) -> Option<&mut [S]> {
    (core::any::TypeId::of::<E>() == core::any::TypeId::of::<S>()).then(|| {
        // SAFETY: `E` and `S` are the same type.
        unsafe { core::slice::from_raw_parts_mut(values.as_mut_ptr().cast::<S>(), values.len()) }
    })
}
// endregion

#[cfg(test)]
mod tests;
