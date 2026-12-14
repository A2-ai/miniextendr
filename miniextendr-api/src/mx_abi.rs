//! Rust implementation of the mx_abi C-callable functions.
//!
//! These functions are registered with `R_RegisterCCallable` during package init
//! and loaded by consumer packages via `R_GetCCallable`.
//!
//! This module replaces the C implementation that was previously in `mx_abi.c.in`.

use crate::abi::{SIDECAR_INIT_TAG, SidecarInitVTable, mx_erased, mx_tag};
use crate::gc_protect::OwnedProtect;
use crate::sys::{
    R_ClearExternalPtr, R_ExternalPtrAddr, R_ExternalPtrTag, R_MakeExternalPtr, R_PreserveObject,
    R_RegisterCCallable, R_RegisterCFinalizerEx, Rf_install,
};
use crate::{Rboolean, SEXP, SEXPTYPE, SexpExt};
use std::ffi::CStr;
use std::sync::OnceLock;

/// Reserved tag for trait-ABI storage, distinct from ordinary `ExternalPtr` boxes.
const MX_TAG_NAME: &CStr = c"miniextendr::mx_erased";

/// The tag symbol used to identify miniextendr external pointers.
/// SEXP is Send+Sync so `OnceLock<SEXP>` works directly.
static MX_TAG: OnceLock<SEXP> = OnceLock::new();

/// Get the miniextendr tag symbol, initializing it if needed.
///
/// # Safety
/// Must be called on R's main thread.
#[inline]
pub(crate) unsafe fn get_tag() -> SEXP {
    *MX_TAG.get_or_init(|| unsafe {
        let tag = Rf_install(MX_TAG_NAME.as_ptr());
        R_PreserveObject(tag);
        tag
    })
}

/// Finalizer callback for R's garbage collector.
///
/// Called when an external pointer wrapping `mx_erased` is collected.
/// Invokes the object's drop function to clean up the Rust allocation.
pub(crate) unsafe extern "C-unwind" fn mx_externalptr_finalizer(ptr: SEXP) {
    unsafe {
        debug_assert_eq!(ptr.type_of(), crate::SEXPTYPE::EXTPTRSXP,);
        let erased = R_ExternalPtrAddr(ptr) as *mut mx_erased;
        if !erased.is_null() {
            // Like release_any, detach before user Drop can re-enter R
            // and save or query the owner during destruction.
            R_ClearExternalPtr(ptr);
            let base = (*erased).base;
            if !base.is_null() {
                ((*base).drop)(erased);
            }
        }
    }
}

/// Wrap an erased object pointer in an R external pointer.
///
/// Registered as `"mx_wrap"` via `R_RegisterCCallable`.
///
/// # Safety
///
/// `ptr` must point to a valid `mx_erased` allocated by a miniextendr constructor.
/// Must be called on R's main thread inside an R unwind boundary. R-backed
/// pending sidecar values must stay rooted until this returns. The returned
/// external pointer is unprotected; root it before the next allocation.
#[cfg_attr(not(target_arch = "wasm32"), unsafe(no_mangle))]
pub unsafe extern "C-unwind" fn mx_wrap(ptr: *mut mx_erased) -> SEXP {
    unsafe {
        let tag = get_tag();
        let guard = OwnedProtect::new(R_MakeExternalPtr(ptr.cast(), tag, SEXP::nil()));
        R_RegisterCFinalizerEx(guard.get(), Some(mx_externalptr_finalizer), Rboolean::TRUE);
        // Query the concrete allocation's initializer, without interpreting
        // its Rust fields or changing the shared base-vtable layout.
        let init = ((*(*ptr).base).query)(ptr, SIDECAR_INIT_TAG).cast::<SidecarInitVTable>();
        if !init.is_null() {
            ((*init).init)(ptr, guard.get());
        }
        guard.get()
    }
}

/// Extract an erased object pointer from an R external pointer.
///
/// Returns null if the SEXP is not an external pointer or doesn't carry
/// the miniextendr tag.
///
/// A first lookup after `readRDS()` can allocate while the producer
/// restores the value. A failed decode leaves the address null.
///
/// Registered as `"mx_get"` via `R_RegisterCCallable`.
///
/// # Safety
///
/// `sexp` must stay rooted while using the result. Run on R's main
/// thread where R errors can propagate. Rust callers holding resources
/// across the call need a miniextendr unwind boundary.
#[cfg_attr(not(target_arch = "wasm32"), unsafe(no_mangle))]
pub unsafe extern "C-unwind" fn mx_get(sexp: SEXP) -> *mut mx_erased {
    unsafe {
        if sexp.type_of() != SEXPTYPE::EXTPTRSXP {
            return std::ptr::null_mut();
        }
        if R_ExternalPtrTag(sexp) != get_tag() {
            return std::ptr::null_mut();
        }
        let ptr = R_ExternalPtrAddr(sexp);
        if ptr.is_null() {
            // Only the producer knows the concrete type and its trait registry.
            crate::externalptr::restore_erased(sexp);
            return R_ExternalPtrAddr(sexp).cast();
        }
        ptr.cast()
    }
}

/// Query an object for an interface vtable by tag.
///
/// Returns the vtable pointer, or null if the type does not implement
/// the requested trait.
///
/// The first lookup can allocate while [`mx_get`] restores a saved object.
///
/// Registered as `"mx_query"` via `R_RegisterCCallable`.
///
/// # Safety
///
/// `sexp` must stay rooted while using the result. Run on R's main
/// thread where R errors can propagate. Rust callers holding resources
/// across the call need a miniextendr unwind boundary.
#[cfg_attr(not(target_arch = "wasm32"), unsafe(no_mangle))]
pub unsafe extern "C-unwind" fn mx_query(sexp: SEXP, tag: mx_tag) -> *const std::ffi::c_void {
    unsafe {
        let erased = mx_get(sexp);
        if erased.is_null() {
            return std::ptr::null();
        }
        let base = (*erased).base;
        if base.is_null() {
            return std::ptr::null();
        }
        ((*base).query)(erased, tag)
    }
}

/// Register the mx_* C-callables with R.
///
/// Called during package init (`R_init_*`) to make `mx_wrap`, `mx_get`,
/// and `mx_query` available to consumer packages via `R_GetCCallable`.
///
/// # Safety
///
/// Must be called from R's main thread during package initialization.
/// `pkg_name` must be a valid null-terminated C string.
pub unsafe fn mx_abi_register(pkg_name: &CStr) {
    unsafe {
        // Initialize the tag symbol
        get_tag();

        // Register C-callables for cross-package access.
        // Cast function pointers to DL_FUNC (Option<unsafe extern "C-unwind" fn() -> *mut c_void>).
        R_RegisterCCallable(
            pkg_name.as_ptr(),
            c"mx_wrap".as_ptr(),
            Some(std::mem::transmute::<
                unsafe extern "C-unwind" fn(*mut mx_erased) -> SEXP,
                unsafe extern "C-unwind" fn() -> *mut std::os::raw::c_void,
            >(mx_wrap)),
        );
        R_RegisterCCallable(
            pkg_name.as_ptr(),
            c"mx_get".as_ptr(),
            Some(std::mem::transmute::<
                unsafe extern "C-unwind" fn(SEXP) -> *mut mx_erased,
                unsafe extern "C-unwind" fn() -> *mut std::os::raw::c_void,
            >(mx_get)),
        );
        R_RegisterCCallable(
            pkg_name.as_ptr(),
            c"mx_query".as_ptr(),
            Some(std::mem::transmute::<
                unsafe extern "C-unwind" fn(SEXP, mx_tag) -> *const std::ffi::c_void,
                unsafe extern "C-unwind" fn() -> *mut std::os::raw::c_void,
            >(mx_query)),
        );
    }
}
