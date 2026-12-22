//! Core ALTREP types and registration traits.
//!
//! ## Architecture
//!
//! - **FFI**: Raw setters/types in `crate::sys::altrep`
//! - **Traits**: Safe traits in [`crate::altrep_traits`] (`Altrep`, `AltVec`, `AltInteger`, etc.)
//!   - Required methods: Compiler-enforced by trait definition
//!   - Optional methods: Gated by HAS_* constants, defaults provided
//! - **Bridge**: Generic `extern "C-unwind"` trampolines in [`crate::altrep_bridge`]
//! - **High-level data traits**: [`crate::altrep_data`] (`AltrepLen` +
//!   `Alt*Data`) — implement with `&self` methods instead of raw SEXP.
//! - **SEXP wrapper**: [`crate::altrep_sexp`] — `!Send + !Sync` wrapper that
//!   prevents an ALTREP SEXP from crossing thread boundaries before
//!   materialization.
//! - **Derive**: `#[derive(AltrepInteger)]` / `AltrepReal` / `AltrepLogical`
//!   / `AltrepRaw` / `AltrepString` / `AltrepComplex` / `AltrepList` on a
//!   struct emits everything below: `Altrep`, `AltVec`, the family-specific
//!   trait, `AltrepLen`, `Alt*Data`, an `impl RegisterAltrep`, and the
//!   `R_make_alt*` registration. See the `altrep_derive` module in the
//!   `miniextendr-macros` crate for the attribute reference and validation
//!   rules.
//!
//! ## Two code paths
//!
//! 1. **Field-based derive** (default) — annotate fields with
//!    `#[altrep(len = "field", elt = "field", class = "Name")]` and the
//!    derive handles `length`/`elt`/registration.
//! 2. **Manual** — `#[altrep(manual)]` skips `AltrepLen` / `Alt*Data` so you
//!    hand-roll those traits (custom `elt`, `no_na`, `sum`, …); the
//!    `impl_alt*_from_data!` registration is still emitted.
//!
//! Both paths use [`Altrep::GUARD`](crate::altrep_traits::Altrep::GUARD) for
//! native reads. Allocating bridges always retain RUnwind protection;
//! guard modes are documented on [`crate::altrep_traits`].
//!
//! ## Threading
//!
//! ALTREP callbacks run on R's main thread; the trampolines bridge from C
//! straight back into safe Rust there, with panic / longjmp handling per the
//! chosen guard mode.

use crate::sys::altrep::{
    R_altrep_class_t, R_make_altcomplex_class, R_make_altinteger_class, R_make_altlist_class,
    R_make_altlogical_class, R_make_altraw_class, R_make_altreal_class, R_make_altstring_class,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::CStr;
use std::sync::atomic::{AtomicPtr, Ordering};

/// Base type for ALTREP vectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RBase {
    /// Integer vectors (`INTSXP`).
    Int,
    /// Double vectors (`REALSXP`).
    Real,
    /// Logical vectors (`LGLSXP`).
    Logical,
    /// Raw byte vectors (`RAWSXP`).
    Raw,
    /// Character vectors (`STRSXP`).
    String,
    /// Generic list vectors (`VECSXP`).
    List,
    /// Complex vectors (`CPLXSXP`).
    Complex,
}

impl RBase {
    /// The [`SEXPTYPE`](crate::SEXPTYPE) an ALTREP vector of this base
    /// presents to R.
    pub const fn sexptype(self) -> crate::SEXPTYPE {
        match self {
            RBase::Int => crate::SEXPTYPE::INTSXP,
            RBase::Real => crate::SEXPTYPE::REALSXP,
            RBase::Logical => crate::SEXPTYPE::LGLSXP,
            RBase::Raw => crate::SEXPTYPE::RAWSXP,
            RBase::String => crate::SEXPTYPE::STRSXP,
            RBase::List => crate::SEXPTYPE::VECSXP,
            RBase::Complex => crate::SEXPTYPE::CPLXSXP,
        }
    }
}

/// Trait implemented by ALTREP classes via `#[miniextendr]`.
///
/// This trait is automatically implemented when using the proc-macro with
/// ALTREP attributes (class, pkg, base).
pub trait AltrepClass {
    /// The class name (null-terminated C string).
    const CLASS_NAME: &'static std::ffi::CStr;
    /// The base R type (Int, Real, Logical, etc.).
    const BASE: RBase;
}

/// Registration trait: implemented per type by the macro on struct items.
///
/// The `get_or_init_class` method returns the ALTREP class handle, initializing
/// it on first call and returning the cached handle on subsequent calls.
///
/// This trait combines class creation and method installation into a single
/// `get_or_init_class` call that caches the result.
pub trait RegisterAltrep {
    /// Get the ALTREP class handle, initializing it if this is the first call.
    ///
    /// The implementation should:
    /// 1. Create the class handle via `R_make_alt*` (or via `InferBase::make_class`)
    /// 2. Install methods via `install_*` functions from `altrep_bridge`
    /// 3. Cache the result in a static [`ClassCell`] for a concrete type or through
    ///    [`generic_altrep_class`] for a generic one
    fn get_or_init_class() -> R_altrep_class_t;

    /// The value data1 owns: `self`, or for a field without positions the
    /// index over it (`altrep_data::Indexed`).
    #[doc(hidden)]
    fn into_storage(self) -> impl crate::TypedExternal
    where
        Self: crate::TypedExternal + Sized,
    {
        self
    }

    /// Attach class-specific attributes before returning a fresh vector to R.
    ///
    /// # Safety
    /// `x` is a new, unprotected instance of this class on the R thread.
    /// Protect it before allocating.
    #[doc(hidden)]
    unsafe fn init_attributes(_x: crate::SEXP) {}
}

/// An ALTREP class cached for one load of this DLL.
///
/// Use one static cell per concrete class. R resets the methods on DLL
/// removal even when the OS keeps the image mapped. Package initialization
/// clears these cells before registering classes with the new `DllInfo`.
#[derive(Default)]
pub struct ClassCell(AtomicPtr<crate::sexp::SEXPREC>);

impl ClassCell {
    /// An empty class cache.
    pub const fn new() -> Self {
        Self(AtomicPtr::new(std::ptr::null_mut()))
    }

    /// The registered class, if this DLL load has registered it yet.
    pub(crate) fn get(&self) -> Option<R_altrep_class_t> {
        let ptr = self.0.load(Ordering::Acquire);
        (!ptr.is_null()).then(|| R_altrep_class_t { ptr: ptr.into() })
    }

    /// Return the cached class or make it and install its methods on R's main
    /// thread. R itself preserves every class returned by `R_make_alt*_class`.
    pub fn get_or_init(&'static self, init: impl FnOnce() -> R_altrep_class_t) -> R_altrep_class_t {
        crate::with_r_thread(|| {
            if let Some(class) = self.get() {
                return class;
            }
            // Registration can allocate in R. Hold no borrow across it.
            let class = init();
            CLASS_CELLS.with_borrow_mut(|cells| cells.push(self));
            self.0.store(class.ptr.into(), Ordering::Release);
            class
        })
    }
}

/// Forget the previous registration without altering any existing ALTREP
/// object or releasing R's class roots. Safe to repeat on the first load.
pub(crate) fn clear_class_caches() {
    CLASS_CELLS.with_borrow_mut(|cells| {
        for cell in cells.drain(..) {
            cell.0.store(std::ptr::null_mut(), Ordering::Release);
        }
    });
    GENERIC_CLASSES.with_borrow_mut(HashMap::clear);
    REGISTERED_CLASS_NAMES.with_borrow_mut(HashSet::clear);
}

/// Look up a generic class in this DLL without registering a new one when
/// inspecting an unrelated or foreign ALTREP.
pub(crate) fn registered_generic_class<T: 'static>() -> Option<R_altrep_class_t> {
    GENERIC_CLASSES.with_borrow(|classes| classes.get(&core::any::TypeId::of::<T>()).copied())
}

/// The ALTREP class of one instantiation of a generic type, registered on
/// its first use under the name `name()` returns.
///
/// A `static` in a generic function is one static for every instantiation,
/// and each instantiation needs its own class: R calls the class's methods
/// for one type's data. So the classes live in one map keyed by
/// [`TypeId`](core::any::TypeId), on R's main thread. The derives build the
/// name from the class name and the type's parameters (`Dice_5`); a name
/// that an earlier class already has is an error, since R would confuse
/// the two classes.
///
/// Such a class is made after package initialization, so a fresh R session
/// that reads a saved vector may not have it yet: the derives refuse
/// `serialize` on generic types (#2364), and R saves the plain vector.
///
/// # Panics
///
/// Off R's main thread, or when `name()` is already a registered class name.
pub fn generic_altrep_class<T>(name: impl FnOnce() -> String) -> R_altrep_class_t
where
    T: crate::altrep_data::InferBase + 'static,
{
    crate::with_r_thread(|| {
        let key = core::any::TypeId::of::<T>();
        if let Some(class) = registered_generic_class::<T>() {
            return class;
        }
        let c_name = std::ffi::CString::new(name()).expect("ALTREP class name contains no NUL");
        // Don't hold the map's borrow across R allocation or method installation.
        let class = unsafe { T::make_class(c_name.as_ptr(), crate::AltrepPkgName::as_ptr()) };
        unsafe { T::install_methods(class) };
        GENERIC_CLASSES.with_borrow_mut(|classes| classes.insert(key, class));
        class
    })
}

// region: Runtime dispatch helper for class creation

thread_local! {
    // Class registration and cache resets run on R's main thread.
    static CLASS_CELLS: RefCell<Vec<&'static ClassCell>> = const { RefCell::new(Vec::new()) };
    static GENERIC_CLASSES: RefCell<HashMap<core::any::TypeId, R_altrep_class_t>> =
        RefCell::new(HashMap::new());

    // Per package image, reset on reload. Claim names before calling R: its
    // registry would otherwise overwrite a reader with the same identity.
    static REGISTERED_CLASS_NAMES: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// Create one class for this DLL load, at initialization or on first use.
///
/// # Safety
/// Call on R's main thread with valid, NUL-terminated class and package names.
pub unsafe fn make_class_by_base(
    class_name: *const ::core::ffi::c_char,
    pkg_name: *const ::core::ffi::c_char,
    base: RBase,
) -> R_altrep_class_t {
    let name = unsafe { CStr::from_ptr(class_name) }.to_string_lossy();
    if !REGISTERED_CLASS_NAMES.with_borrow_mut(|names| names.insert(name.to_string())) {
        panic!(
            "miniextendr: duplicate ALTREP class name \"{name}\" — each ALTREP type must have a unique class name within the package"
        );
    }
    let dll = crate::altrep_dll_info();
    let cls = unsafe {
        match base {
            RBase::Int => R_make_altinteger_class(class_name, pkg_name, dll),
            RBase::Real => R_make_altreal_class(class_name, pkg_name, dll),
            RBase::Logical => R_make_altlogical_class(class_name, pkg_name, dll),
            RBase::Raw => R_make_altraw_class(class_name, pkg_name, dll),
            RBase::String => R_make_altstring_class(class_name, pkg_name, dll),
            RBase::List => R_make_altlist_class(class_name, pkg_name, dll),
            RBase::Complex => R_make_altcomplex_class(class_name, pkg_name, dll),
        }
    };
    assert!(
        !cls.ptr.is_null_ptr(),
        "ALTREP class registration failed: R_make_alt{base:?}_class() returned NULL for class {name:?}"
    );
    cls
}
// endregion
