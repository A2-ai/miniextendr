//! Raw FFI bindings to R headers.
//!
//! This module mirrors R's C API closely and is intentionally thin. **You
//! almost never call these directly from user code** — prefer the
//! higher-level wrappers: `SEXP` (in [`crate::sexp`]), [`SexpExt`] (in
//! [`crate::sexp_ext`]), the type vocabulary in [`crate::sexp_types`], plus
//! [`IntoR`], [`TryFromSexp`], [`with_r_thread`], [`with_r_unwind_protect`],
//! and the `#[miniextendr]` proc-macro. The items here exist so those
//! wrappers can be written; treat them as the framework's escape hatch.
//!
//! [`SexpExt`]: crate::sexp_ext::SexpExt
//! [`IntoR`]: crate::IntoR
//! [`TryFromSexp`]: crate::TryFromSexp
//! [`with_r_thread`]: crate::with_r_thread
//! [`with_r_unwind_protect`]: crate::unwind_protect::with_r_unwind_protect
//!
//! # Checked vs `*_unchecked` variants
//!
//! Most non-variadic R API entry points come in two forms thanks to the
//! [`#[r_ffi_checked]`](miniextendr_macros::r_ffi_checked) proc-macro applied
//! to the `unsafe extern "C-unwind"` blocks below:
//!
//! - **Checked** (default — e.g. `Rf_allocVector`, `Rf_protect`, `INTEGER`):
//!   runs on R's main thread through [`crate::with_r_thread`], and panics for
//!   any other caller. **Use these by default.**
//! - **`*_unchecked`** (e.g. `Rf_allocVector_unchecked`): bypass the check.
//!   Calling one off the R main thread is undefined behaviour. They exist for three known-safe contexts:
//!     1. Inside ALTREP callbacks — R is already calling us on the main thread.
//!     2. Inside a [`crate::unwind_protect::with_r_unwind_protect`] body —
//!        the guard has already established main-thread context.
//!     3. Inside a [`crate::with_r_thread`] body — the check would be
//!        redundant.
//!
//! The build-time lint **MXL301** warns about unchecked calls outside
//! known main-thread contexts.
//!
//! # Don't raise R errors directly
//!
//! R's `Rf_error` and `Rf_errorcall` jump past Rust destructors. This
//! module keeps the error binding private to the runtime. In a
//! `#[miniextendr]` function, return `Err(...)`, invoke [`crate::error!`]
//! or panic. The wrapper raises the condition after Rust cleanup
//! (see [`crate::error_value`]).
//!
//! ```compile_fail,E0432
//! use miniextendr_api::sys::Rf_error;
//! ```
//!
//! ```compile_fail,E0432
//! use miniextendr_api::sys::Rf_errorcall;
//! ```
//!
//! ```compile_fail,E0603
//! use miniextendr_api::sys::Rf_error_unchecked;
//! ```
//!
//! ```compile_fail,E0432
//! use miniextendr_api::sys::Rf_errorcall_unchecked;
//! ```
//!
//! # Cross references
//!
//! - [`crate::ffi_guard`] — guard taxonomy.
//! - [`crate::thread`] — R's main thread.
//! - [`crate::altrep_traits`] / [`crate::altrep_bridge`] — guard modes
//!   inside ALTREP callbacks.
//! - [`crate::error_value`] / [`mod@crate::condition`] — panic → R condition
//!   transport.

/// Raw ALTREP C API method type aliases.
pub mod altrep;

// `extern "C-unwind"` signatures below reference the type vocabulary by
// bare name. Bring it into scope as a private `use` (NOT `pub use`) — the
// vocab's canonical home is the crate root (`crate::SEXP`, etc.) and
// `crate::sexp_types` for the niche helpers. Adding these to the public
// API of `sys::` would re-create the bridge.
use crate::sexp::SEXP;
use crate::sexp_types::{R_CFinalizer_t, R_xlen_t, Rboolean, Rbyte, Rcomplex, SEXPTYPE, cetype_t};

// region: Connections types (gated behind `connections` feature)
// WARNING: R's connection API is explicitly marked as UNSTABLE.

/// Opaque R connection implementation (from R_ext/Connections.h).
///
/// This is an opaque type representing R's internal connection structure.
/// The actual structure is explicitly unstable and may change between R versions.
#[cfg(feature = "connections")]
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct Rconnection_impl(::std::os::raw::c_void);

/// Pointer to an R connection handle.
///
/// This is the typed equivalent of R's `Rconnection` type, which is a pointer
/// to the opaque `Rconn` struct. Using this instead of `*mut c_void` provides
/// type safety for connection APIs.
#[cfg(feature = "connections")]
#[allow(non_camel_case_types)]
pub type Rconnection = *mut Rconnection_impl;

/// R connections API version from R's `R_ext/Connections.h` at compile time.
///
/// This is a compile-time constant baked into the Rust FFI bindings when they
/// were generated against a particular R version's headers. It does **not**
/// dynamically probe the running R session.
///
/// From R_ext/Connections.h: "you *must* check the version and proceed only
/// if it matches what you expect. We explicitly reserve the right to change
/// the connection implementation without a compatibility layer."
///
/// Before using any connection APIs, check that this equals the expected version (1).
#[cfg(feature = "connections")]
#[allow(non_upper_case_globals)]
pub const R_CONNECTIONS_VERSION: ::std::os::raw::c_int = 1;

// endregion

use miniextendr_macros::r_ffi_checked;

// Variadic functions bypass the thread check.
#[allow(clashing_extern_declarations)]
unsafe extern "C-unwind" {
    /// Only for runtime boundaries that cannot return a tagged condition.
    #[link_name = "Rf_error"]
    pub(crate) fn Rf_error_unchecked(fmt: *const ::std::os::raw::c_char, ...) -> !;
    /// Unchecked variadic `Rf_warning`; call checked wrapper when possible.
    #[link_name = "Rf_warning"]
    pub fn Rf_warning_unchecked(arg1: *const ::std::os::raw::c_char, ...);
    /// Unchecked variadic `Rprintf`; call checked wrapper when possible.
    #[link_name = "Rprintf"]
    pub fn Rprintf_unchecked(arg1: *const ::std::os::raw::c_char, ...);
    /// Unchecked variadic `REprintf`; call checked wrapper when possible.
    #[link_name = "REprintf"]
    pub fn REprintf_unchecked(arg1: *const ::std::os::raw::c_char, ...);
}

// Console hooks (non-API; declared in Rinterface.h)
#[cfg(feature = "nonapi")]
unsafe extern "C-unwind" {
    #[expect(dead_code, reason = "declared for future use")]
    pub(crate) static ptr_R_WriteConsoleEx: Option<
        unsafe extern "C-unwind" fn(
            *const ::std::os::raw::c_char,
            ::std::os::raw::c_int,
            ::std::os::raw::c_int,
        ),
    >;
}

/// Emit a warning on R's main thread. A calling handler can exit, and
/// `options(warn = 2)` turns the warning into an error. Prefer
/// [`crate::defer_warning!`] to finish Rust work before signalling.
///
/// # Safety
///
/// - Must be called from the R main thread
/// - `fmt` and `arg1` must be valid null-terminated C strings
#[inline(always)]
#[allow(non_snake_case)]
pub unsafe fn Rf_warning(fmt: *const ::std::os::raw::c_char, arg1: *const ::std::os::raw::c_char) {
    if !crate::is_r_main_thread() {
        panic!("Rf_warning called from non-main thread");
    }
    unsafe { Rf_warning_unchecked(fmt, arg1) }
}

/// Checked wrapper for `Rprintf` - panics if called from non-main thread.
///
/// # Safety
///
/// - Must be called from the R main thread
/// - `fmt` and `arg1` must be valid null-terminated C strings
#[inline(always)]
#[allow(non_snake_case)]
pub unsafe fn Rprintf(fmt: *const ::std::os::raw::c_char, arg1: *const ::std::os::raw::c_char) {
    if !crate::is_r_main_thread() {
        panic!("Rprintf called from non-main thread");
    }
    unsafe { Rprintf_unchecked(fmt, arg1) }
}

/// Print to R's stderr (via R_ShowMessage or error console).
///
/// # Safety
///
/// - Must be called from the R main thread
/// - `fmt` and `arg1` must be valid null-terminated C strings
#[inline(always)]
#[allow(non_snake_case)]
pub unsafe fn REprintf(fmt: *const ::std::os::raw::c_char, arg1: *const ::std::os::raw::c_char) {
    if !crate::is_r_main_thread() {
        panic!("REprintf called from non-main thread");
    }
    unsafe { REprintf_unchecked(fmt, arg1) }
}

// Imported R symbols and functions with runtime thread checks enabled.
#[allow(missing_docs)]
#[r_ffi_checked]
#[allow(clashing_extern_declarations)]
unsafe extern "C-unwind" {
    /// The canonical R `NULL` value.
    pub static R_NilValue: SEXP;

    #[doc(alias = "NA_STRING")]
    /// Missing string singleton — encapsulated by SEXP::na_string()
    pub static R_NaString: SEXP;
    /// Empty string CHARSXP — encapsulated by SEXP::blank_string()
    pub static R_BlankString: SEXP;
    /// Symbol for `names` attribute.
    // Attribute symbols — encapsulated by SexpExt methods and SEXP::*_symbol()
    pub static R_NamesSymbol: SEXP;
    pub static R_DimSymbol: SEXP;
    pub static R_DimNamesSymbol: SEXP;
    pub static R_ClassSymbol: SEXP;
    pub static R_RowNamesSymbol: SEXP;
    pub static R_LevelsSymbol: SEXP;
    pub static R_TspSymbol: SEXP;

    /// Global environment (`.GlobalEnv`).
    pub static R_GlobalEnv: SEXP;
    /// Base package namespace environment.
    pub static R_BaseEnv: SEXP;
    /// Empty root environment.
    pub static R_EmptyEnv: SEXP;
    /// Base package namespace — encapsulated by SEXP::base_namespace()
    pub static R_BaseNamespace: SEXP;

    /// The "missing argument" sentinel value.
    ///
    /// When an R function is called without providing a value for a formal
    /// argument, R passes `R_MissingArg` as a placeholder. This is different
    /// from `R_NilValue` (NULL) - a missing argument means "not provided",
    /// while NULL is an explicit value.
    ///
    /// In R: `f <- function(x) missing(x); f()` returns `TRUE`.
    /// Encapsulated by SEXP::missing_arg()
    pub static R_MissingArg: SEXP;

    /// Sentinel returned by `R_getVarEx` (via its `ifnotfound` argument) when
    /// the symbol has no binding in the searched frame(s).
    pub static R_UnboundValue: SEXP;

    // Issue #112 cat. 10: kept pub(crate) — single-caller utilities; wrapping adds no value
    // Rinterface.h
    pub(crate) fn R_FlushConsole();

    // Special logical values (from internal Defn.h, not public API)
    // These are gated behind `nonapi` feature as they may change across R versions.
    #[cfg(feature = "nonapi")]
    /// Non-API TRUE singleton.
    pub static R_TrueValue: SEXP;
    #[cfg(feature = "nonapi")]
    /// Non-API FALSE singleton.
    pub static R_FalseValue: SEXP;
    #[cfg(feature = "nonapi")]
    /// Non-API NA logical singleton.
    pub static R_LogicalNAValue: SEXP;

    // Rinternals.h
    #[doc(alias = "mkChar")]
    pub fn Rf_mkChar(s: *const ::std::os::raw::c_char) -> SEXP;
    #[doc(alias = "mkCharLen")]
    pub fn Rf_mkCharLen(s: *const ::std::os::raw::c_char, len: i32) -> SEXP;
    #[doc(alias = "mkCharLenCE")]
    pub fn Rf_mkCharLenCE(
        x: *const ::std::os::raw::c_char,
        len: ::std::os::raw::c_int,
        ce: cetype_t,
    ) -> SEXP;
    #[doc(alias = "xlength")]
    #[doc(alias = "XLENGTH")]
    pub fn Rf_xlength(x: SEXP) -> R_xlen_t;
    #[doc(alias = "translateCharUTF8")]
    pub fn Rf_translateCharUTF8(x: SEXP) -> *const ::std::os::raw::c_char;
    #[doc(alias = "getCharCE")]
    pub fn Rf_getCharCE(x: SEXP) -> cetype_t;
    #[doc(alias = "charIsASCII")]
    pub fn Rf_charIsASCII(x: SEXP) -> Rboolean;
    #[doc(alias = "charIsUTF8")]
    pub fn Rf_charIsUTF8(x: SEXP) -> Rboolean;
    #[doc(alias = "charIsLatin1")]
    pub fn Rf_charIsLatin1(x: SEXP) -> Rboolean;

    // Issue #112 cat. 3: kept pub(crate) — only called from unwind_protect.rs; users go through with_r_unwind_protect
    pub(crate) fn R_MakeUnwindCont() -> SEXP;
    pub(crate) fn R_ContinueUnwind(cont: SEXP) -> !;
    pub(crate) fn R_UnwindProtect(
        fun: ::std::option::Option<
            unsafe extern "C-unwind" fn(*mut ::std::os::raw::c_void) -> SEXP,
        >,
        fun_data: *mut ::std::os::raw::c_void,
        cleanfun: ::std::option::Option<
            unsafe extern "C-unwind" fn(*mut ::std::os::raw::c_void, Rboolean),
        >,
        cleanfun_data: *mut ::std::os::raw::c_void,
        cont: SEXP,
    ) -> SEXP;

    /// Run a C callback with cleanup on both return and nonlocal R exits.
    pub(crate) fn R_ExecWithCleanup(
        fun: unsafe extern "C-unwind" fn(*mut ::core::ffi::c_void) -> SEXP,
        data: *mut ::core::ffi::c_void,
        clean: unsafe extern "C-unwind" fn(*mut ::core::ffi::c_void),
        clean_data: *mut ::core::ffi::c_void,
    ) -> SEXP;

    /// Version of `R_UnwindProtect` that accepts `extern "C-unwind"` function pointers
    #[link_name = "R_UnwindProtect"]
    pub(crate) fn R_UnwindProtect_C_unwind(
        fun: ::std::option::Option<
            unsafe extern "C-unwind" fn(*mut ::std::os::raw::c_void) -> SEXP,
        >,
        fun_data: *mut ::std::os::raw::c_void,
        cleanfun: ::std::option::Option<
            unsafe extern "C-unwind" fn(*mut ::std::os::raw::c_void, Rboolean),
        >,
        cleanfun_data: *mut ::std::os::raw::c_void,
        cont: SEXP,
    ) -> SEXP;

    // Rinternals.h
    // Issue #112 cat. 2: kept pub(crate) — ExternalPtr<T> encapsulates these for users; raw access needed within externalptr.rs
    #[doc = " External pointer interface"]
    pub(crate) fn R_MakeExternalPtr(p: *mut ::std::os::raw::c_void, tag: SEXP, prot: SEXP) -> SEXP;
    pub fn R_ExternalPtrAddr(s: SEXP) -> *mut ::std::os::raw::c_void;
    pub(crate) fn R_ExternalPtrTag(s: SEXP) -> SEXP;
    pub(crate) fn R_ExternalPtrProtected(s: SEXP) -> SEXP;
    pub(crate) fn R_ClearExternalPtr(s: SEXP);
    pub(crate) fn R_SetExternalPtrAddr(s: SEXP, p: *mut ::std::os::raw::c_void);
    pub(crate) fn R_SetExternalPtrTag(s: SEXP, tag: SEXP);
    pub(crate) fn R_SetExternalPtrProtected(s: SEXP, p: SEXP);
    #[doc = " Added in R 3.4.0"]
    pub fn R_MakeExternalPtrFn(p: DL_FUNC, tag: SEXP, prot: SEXP) -> SEXP;
    pub fn R_ExternalPtrAddrFn(s: SEXP) -> DL_FUNC;
    pub fn R_RegisterFinalizer(s: SEXP, fun: SEXP);
    pub(crate) fn R_RegisterCFinalizer(s: SEXP, fun: R_CFinalizer_t);
    pub fn R_RegisterFinalizerEx(s: SEXP, fun: SEXP, onexit: Rboolean);
    pub(crate) fn R_RegisterCFinalizerEx(s: SEXP, fun: R_CFinalizer_t, onexit: Rboolean);

    // R_ext/Rdynload.h - C-callable interface
    // Issue #112 cat. 10: kept pub(crate) — cross-package ABI helpers used from mx_abi.rs; wrapping adds no value
    /// Register a C-callable function for cross-package access.
    pub(crate) fn R_RegisterCCallable(
        package: *const ::std::os::raw::c_char,
        name: *const ::std::os::raw::c_char,
        fptr: DL_FUNC,
    );
    /// Get a C-callable function from another package.
    pub(crate) fn R_GetCCallable(
        package: *const ::std::os::raw::c_char,
        name: *const ::std::os::raw::c_char,
    ) -> DL_FUNC;

    // region: GC protection
    //
    // R has two GC protection mechanisms with very different cost profiles:
    //
    // ## Protect stack (`Rf_protect` / `Rf_unprotect`)
    //
    // A pre-allocated array (`R_PPStack`) with an integer index (`R_PPStackTop`).
    // Protect pushes: `R_PPStack[R_PPStackTop++] = s`.
    // Unprotect pops: `R_PPStackTop -= n`.
    // **No heap allocation. No GC pressure. Essentially a single memory write.**
    // Use this for temporary protection within a function.
    // Requires LIFO discipline — nested scopes are fine, interleaved are not.
    //
    // ## Precious list (`R_PreserveObject` / `R_ReleaseObject`)
    //
    // A global linked list of CONSXP cells (`R_PreciousList`).
    // Preserve: `CONS(object, R_PreciousList)` — **allocates a cons cell every call**.
    // Release: linear scan of the entire list to find and unlink the object — **O(n)**.
    // (Optional `R_HASH_PRECIOUS` env var enables a 1069-bucket hash table, improving
    // Release to O(bucket_size), but Preserve still allocates.)
    // Use this only for long-lived objects that outlive any single protect scope.
    //
    // ## Cost summary
    //
    // | Operation            | Cost               | Allocates? |
    // |----------------------|--------------------|------------|
    // | `Rf_protect`         | array write        | no         |
    // | `Rf_unprotect(n)`    | integer subtract   | no         |
    // | `Rf_unprotect_ptr`   | scan + shift       | no         |
    // | `R_PreserveObject`   | cons cell alloc    | **yes**    |
    // | `R_ReleaseObject`    | linked list scan   | no (O(n))  |
    // | `R_ProtectWithIndex` | array write + save | no         |
    // | `R_Reprotect`        | array index write  | no         |

    /// Add a SEXP to the protect stack, preventing GC collection.
    ///
    /// **Cost: O(1)** — single array write (`R_PPStack[top++] = s`). No allocation.
    ///
    /// Must be balanced by a corresponding `Rf_unprotect`. The protect stack is
    /// LIFO — nested scopes are safe, but interleaved usage from different scopes
    /// will cause incorrect unprotection.
    #[doc(alias = "PROTECT")]
    #[doc(alias = "protect")]
    pub fn Rf_protect(s: SEXP) -> SEXP;

    /// Pop the top `l` entries from the protect stack.
    ///
    /// **Cost: O(1)** — single integer subtract (`R_PPStackTop -= l`). No allocation.
    ///
    /// The popped SEXPs become eligible for GC. Must match the number of
    /// `Rf_protect` calls in the current scope (LIFO order).
    #[doc(alias = "UNPROTECT")]
    #[doc(alias = "unprotect")]
    pub fn Rf_unprotect(l: ::std::os::raw::c_int);

    /// Remove a specific SEXP from anywhere in the protect stack.
    ///
    /// **Cost: O(k)** — scans backwards from top (k = distance from top), then
    /// shifts remaining entries down. No allocation. R source comment:
    /// *"should be among the top few items"*.
    ///
    /// Unlike `Rf_unprotect`, this is order-independent — it finds and removes
    /// the specific pointer regardless of stack position. Useful when LIFO
    /// discipline cannot be maintained, but more expensive than `Rf_unprotect`.
    #[doc(alias = "UNPROTECT_PTR")]
    pub fn Rf_unprotect_ptr(s: SEXP);

    /// Add a SEXP to the global precious list, preventing GC indefinitely.
    ///
    /// **Cost: O(1) but allocates a CONSXP cell** — creates GC pressure on every
    /// call. The precious list is a global linked list (`R_PreciousList`).
    ///
    /// Use only for long-lived objects (e.g., ExternalPtr stored across R calls).
    /// For temporary protection within a function, prefer `Rf_protect`.
    pub fn R_PreserveObject(object: SEXP);

    /// Remove a SEXP from the global precious list, allowing GC.
    ///
    /// **Cost: O(n)** — linear scan of the entire precious list to find and unlink
    /// the cons cell. With `R_HASH_PRECIOUS` env var, O(bucket_size) average
    /// via a 1069-bucket hash table, but this is off by default.
    pub fn R_ReleaseObject(object: SEXP);

    // endregion
    // Vector allocation functions
    #[doc(alias = "allocVector")]
    pub fn Rf_allocVector(sexptype: SEXPTYPE, length: R_xlen_t) -> SEXP;
    #[doc(alias = "allocMatrix")]
    pub fn Rf_allocMatrix(
        sexptype: SEXPTYPE,
        nrow: ::std::os::raw::c_int,
        ncol: ::std::os::raw::c_int,
    ) -> SEXP;
    #[doc(alias = "allocArray")]
    pub fn Rf_allocArray(sexptype: SEXPTYPE, dims: SEXP) -> SEXP;
    #[doc(alias = "alloc3DArray")]
    pub fn Rf_alloc3DArray(
        sexptype: SEXPTYPE,
        nrow: ::std::os::raw::c_int,
        ncol: ::std::os::raw::c_int,
        nface: ::std::os::raw::c_int,
    ) -> SEXP;

    // Pairlist allocation
    // Issue #112 cat. 10: kept pub(crate) — 2 callers in expression.rs/dots.rs; wrapping adds no value
    #[doc(alias = "allocList")]
    pub(crate) fn Rf_allocList(n: ::std::os::raw::c_int) -> SEXP;
    /// Allocate a language object. Requires R >= 4.4.1; the portable
    /// [`crate::gc_protect::ProtectScope::alloc_lang`] also supports R 4.4.0.
    #[doc(alias = "allocLang")]
    pub fn Rf_allocLang(n: ::std::os::raw::c_int) -> SEXP;
    #[doc(alias = "allocS4Object")]
    pub fn Rf_allocS4Object() -> SEXP;

    // Pairlist construction — encapsulated by PairListExt trait
    pub fn Rf_cons(car: SEXP, cdr: SEXP) -> SEXP;
    pub fn Rf_lcons(car: SEXP, cdr: SEXP) -> SEXP;

    // Attribute manipulation — encapsulated by SexpExt methods
    #[doc(alias = "setAttrib")]
    pub fn Rf_setAttrib(vec: SEXP, name: SEXP, val: SEXP) -> SEXP;

    // Rinternals.h — scalar constructors; encapsulated by SEXP::scalar_*() / scalar_*_unchecked()
    #[doc(alias = "ScalarComplex")]
    pub fn Rf_ScalarComplex(x: Rcomplex) -> SEXP;
    #[doc(alias = "ScalarInteger")]
    pub fn Rf_ScalarInteger(x: ::std::os::raw::c_int) -> SEXP;
    #[doc(alias = "ScalarLogical")]
    pub fn Rf_ScalarLogical(x: ::std::os::raw::c_int) -> SEXP;
    #[doc(alias = "ScalarRaw")]
    pub fn Rf_ScalarRaw(x: Rbyte) -> SEXP;
    #[doc(alias = "ScalarReal")]
    pub fn Rf_ScalarReal(x: f64) -> SEXP;
    #[doc(alias = "ScalarString")]
    pub fn Rf_ScalarString(x: SEXP) -> SEXP;

    // Rinternals.h
    /// Non-API function - use DATAPTR_RO or DATAPTR_OR_NULL instead.
    /// Only available with `nonapi` feature.
    #[cfg(feature = "nonapi")]
    pub(crate) fn DATAPTR(x: SEXP) -> *mut ::std::os::raw::c_void;
    /// Raw binding for [`DATAPTR_RO`]. An R exit longjmps directly.
    #[link_name = "DATAPTR_RO"]
    pub fn DATAPTR_RO_unchecked(x: SEXP) -> *const ::std::os::raw::c_void;
    pub fn DATAPTR_OR_NULL(x: SEXP) -> *const ::std::os::raw::c_void;

    // region: Cons Cell (Pairlist) Accessors
    //
    // R's pairlists (LISTSXP) are cons cells like in Lisp/Scheme. Each node has:
    // - CAR: The value/head element
    // - CDR: The rest/tail of the list (another pairlist or R_NilValue)
    // - TAG: An optional name (symbol) for named lists/arguments
    //
    // Example R pairlist: list(a = 1, b = 2, 3)
    // - First node:  CAR=1,    TAG="a",  CDR=<next node>
    // - Second node: CAR=2,    TAG="b",  CDR=<next node>
    // - Third node:  CAR=3,    TAG=NULL, CDR=R_NilValue
    //
    // Pairlists are used for:
    // - Function arguments (formal parameters and actual arguments)
    // - Language objects (calls)
    // - Dotted pairs in old-style lists
    //
    // The names CAR/CDR come from Lisp:
    // - CAR = "Contents of Address part of Register"
    // - CDR = "Contents of Decrement part of Register" (pronounced "could-er")
    //
    // Modern R mostly uses generic vectors (VECSXP) instead of pairlists,
    // but pairlists are still used internally for function calls.

    // Pairlist accessors — basic ops encapsulated by PairListExt trait,
    // compound accessors (CAAR, CADR, etc.) module-private since no callers exist.
    pub fn CAR(e: SEXP) -> SEXP;
    pub fn CDR(e: SEXP) -> SEXP;
    pub fn CAAR(e: SEXP) -> SEXP;
    pub fn CDAR(e: SEXP) -> SEXP;
    pub fn CADR(e: SEXP) -> SEXP;
    pub fn CDDR(e: SEXP) -> SEXP;
    pub fn CADDR(e: SEXP) -> SEXP;
    pub fn CADDDR(e: SEXP) -> SEXP;
    pub fn CAD4R(e: SEXP) -> SEXP;
    pub fn TAG(e: SEXP) -> SEXP;
    pub fn SET_TAG(x: SEXP, y: SEXP);
    pub fn SETCAR(x: SEXP, y: SEXP) -> SEXP;
    pub fn SETCDR(x: SEXP, y: SEXP) -> SEXP;
    pub fn SETCADR(x: SEXP, y: SEXP) -> SEXP;
    pub fn SETCADDR(x: SEXP, y: SEXP) -> SEXP;
    pub fn SETCADDDR(x: SEXP, y: SEXP) -> SEXP;
    pub fn SETCAD4R(e: SEXP, y: SEXP) -> SEXP;
    pub fn LOGICAL_OR_NULL(x: SEXP) -> *const ::std::os::raw::c_int;
    pub fn INTEGER_OR_NULL(x: SEXP) -> *const ::std::os::raw::c_int;
    pub fn REAL_OR_NULL(x: SEXP) -> *const f64;
    pub fn COMPLEX_OR_NULL(x: SEXP) -> *const Rcomplex;
    pub fn RAW_OR_NULL(x: SEXP) -> *const Rbyte;

    // A true answer certifies the absence of missing values; false is unknown.
    pub fn LOGICAL_NO_NA(x: SEXP) -> ::std::os::raw::c_int;
    pub fn INTEGER_NO_NA(x: SEXP) -> ::std::os::raw::c_int;
    pub fn REAL_NO_NA(x: SEXP) -> ::std::os::raw::c_int;
    pub fn STRING_NO_NA(x: SEXP) -> ::std::os::raw::c_int;

    // Element-wise accessors (ALTREP-aware) — encapsulated by SexpExt methods
    pub fn INTEGER_ELT(x: SEXP, i: R_xlen_t) -> ::std::os::raw::c_int;
    pub fn REAL_ELT(x: SEXP, i: R_xlen_t) -> f64;
    // Region reads (ALTREP-aware): fill up to `n` values starting at `i` into
    // `buf`, returning the number read.
    pub fn INTEGER_GET_REGION(
        x: SEXP,
        i: R_xlen_t,
        n: R_xlen_t,
        buf: *mut ::std::os::raw::c_int,
    ) -> R_xlen_t;
    pub fn REAL_GET_REGION(x: SEXP, i: R_xlen_t, n: R_xlen_t, buf: *mut f64) -> R_xlen_t;
    pub fn LOGICAL_GET_REGION(
        x: SEXP,
        i: R_xlen_t,
        n: R_xlen_t,
        buf: *mut ::std::os::raw::c_int,
    ) -> R_xlen_t;
    pub fn RAW_GET_REGION(x: SEXP, i: R_xlen_t, n: R_xlen_t, buf: *mut Rbyte) -> R_xlen_t;
    pub fn COMPLEX_GET_REGION(x: SEXP, i: R_xlen_t, n: R_xlen_t, buf: *mut Rcomplex) -> R_xlen_t;
    pub fn LOGICAL_ELT(x: SEXP, i: R_xlen_t) -> ::std::os::raw::c_int;
    pub fn COMPLEX_ELT(x: SEXP, i: R_xlen_t) -> Rcomplex;
    pub fn RAW_ELT(x: SEXP, i: R_xlen_t) -> Rbyte;
    pub fn VECTOR_ELT(x: SEXP, i: R_xlen_t) -> SEXP;
    pub fn STRING_ELT(x: SEXP, i: R_xlen_t) -> SEXP;
    pub fn SET_STRING_ELT(x: SEXP, i: R_xlen_t, v: SEXP);
    pub fn SET_LOGICAL_ELT(x: SEXP, i: R_xlen_t, v: ::std::os::raw::c_int);
    pub fn SET_INTEGER_ELT(x: SEXP, i: R_xlen_t, v: ::std::os::raw::c_int);
    pub fn SET_REAL_ELT(x: SEXP, i: R_xlen_t, v: f64);
    pub fn SET_COMPLEX_ELT(x: SEXP, i: R_xlen_t, v: Rcomplex);
    pub fn SET_RAW_ELT(x: SEXP, i: R_xlen_t, v: Rbyte);
    pub fn SET_VECTOR_ELT(x: SEXP, i: R_xlen_t, v: SEXP) -> SEXP;

    // endregion

    // region: SEXP metadata accessors

    /// Get the length of a SEXP as `int` (for short vectors < 2^31).
    ///
    /// For long vectors, use `Rf_xlength()` instead.
    /// Returns 0 for R_NilValue.
    pub fn LENGTH(x: SEXP) -> ::std::os::raw::c_int;

    /// Get the length of a SEXP as `R_xlen_t` (supports long vectors).
    ///
    /// ALTREP-aware: will call ALTREP Length method if needed.
    pub fn XLENGTH(x: SEXP) -> R_xlen_t;

    /// Non-zero if `x` has any attributes (`ATTRIB(x) != R_NilValue`).
    ///
    /// The API replacement for testing `ATTRIB`. R 4.5.0 added it: R 4.4's
    /// libR does not export it, so a package that references it fails to
    /// load there, and it is declared only when building against R >= 4.5
    /// (`r_4_5`, #1905). `SexpExt::has_attributes` works on R 4.4 as well.
    /// Unlike `attributes()`, it ignores the tag names of a pairlist.
    #[cfg(r_4_5)]
    #[doc(alias = "NO_ATTRIB")]
    pub fn ANY_ATTRIB(x: SEXP) -> ::std::os::raw::c_int;

    // Non-API attribute / header-bit accessors. `R CMD check` (R >= 4.6)
    // reports each as a non-API entry point, so they need the `nonapi`
    // feature. The API routes are `SexpExt::has_attributes`,
    // `SexpExt::get_attr` / `SexpExt::set_attr`, `SexpExt::is_object`,
    // `SexpExt::is_identical` and `DUPLICATE_ATTRIB` / `SHALLOW_DUPLICATE_ATTRIB`.

    /// Get the attributes pairlist of a SEXP. Non-API (`nonapi` feature).
    ///
    /// Returns R_NilValue if no attributes. To ask whether there are any
    /// attributes, use `SexpExt::has_attributes`; to read one, use
    /// `SexpExt::get_attr`.
    #[cfg(feature = "nonapi")]
    pub fn ATTRIB(x: SEXP) -> SEXP;

    /// Set the attributes pairlist of a SEXP. Non-API (`nonapi` feature).
    ///
    /// Prefer `SexpExt::set_attr` (one attribute) or `DUPLICATE_ATTRIB` /
    /// `SHALLOW_DUPLICATE_ATTRIB` (copy all of them), which keep the object
    /// bit consistent with the `class` attribute.
    ///
    /// # Safety
    ///
    /// `v` must be a pairlist or R_NilValue
    #[cfg(feature = "nonapi")]
    pub fn SET_ATTRIB(x: SEXP, v: SEXP);

    /// Check if SEXP has the "object" bit set (has a class). Non-API
    /// (`nonapi` feature); use `SexpExt::is_object` (`Rf_isObject`).
    ///
    /// Returns non-zero if object has a class attribute.
    #[cfg(feature = "nonapi")]
    pub fn OBJECT(x: SEXP) -> ::std::os::raw::c_int;

    /// Set the "object" bit. Non-API (`nonapi` feature); setting a `class`
    /// attribute with `SexpExt::set_class` sets it.
    #[cfg(feature = "nonapi")]
    pub fn SET_OBJECT(x: SEXP, v: ::std::os::raw::c_int);

    /// Get the `gp` header bits. Non-API (`nonapi` feature).
    ///
    /// Not a factor's levels: those are the `levels` attribute
    /// (`SexpExt::get_levels`).
    #[cfg(feature = "nonapi")]
    pub fn LEVELS(x: SEXP) -> ::std::os::raw::c_int;

    /// Set the `gp` header bits. Non-API (`nonapi` feature).
    ///
    /// Returns the value that was set.
    #[cfg(feature = "nonapi")]
    pub fn SETLEVELS(x: SEXP, v: ::std::os::raw::c_int) -> ::std::os::raw::c_int;

    // endregion

    // region: ALTREP support — data2 encapsulated by AltrepSexpExt; data1 via standalone helpers

    // Issue #112 cat. 6: pub(crate) — no AltrepSexpExt method yet; available for future callers
    pub(crate) fn ALTREP_CLASS(x: SEXP) -> SEXP;
    pub fn R_altrep_data1(x: SEXP) -> SEXP;
    pub fn R_altrep_data2(x: SEXP) -> SEXP;
    pub fn R_set_altrep_data1(x: SEXP, v: SEXP);
    pub fn R_set_altrep_data2(x: SEXP, v: SEXP);

    /// Check if a SEXP is an ALTREP object (returns non-zero if true).
    ///
    /// Use `SexpExt::is_altrep()` instead of calling this directly.
    pub fn ALTREP(x: SEXP) -> ::std::os::raw::c_int;

    // endregion

    // region: Vector data accessors (mutable pointers)
    // Issue #112 cat. 5: kept pub(crate) — raw pointer access needed in RNativeType impls and scattered callers;
    //   partial migration to SexpExt::as_mut_slice() tracked in follow-up issue

    // Checked wrappers below guard only the ALTREP method dispatch.
    #[link_name = "LOGICAL"]
    pub(crate) fn LOGICAL_unchecked(x: SEXP) -> *mut ::std::os::raw::c_int;
    #[link_name = "INTEGER"]
    pub(crate) fn INTEGER_unchecked(x: SEXP) -> *mut ::std::os::raw::c_int;
    #[link_name = "REAL"]
    pub(crate) fn REAL_unchecked(x: SEXP) -> *mut f64;
    #[link_name = "COMPLEX"]
    pub(crate) fn COMPLEX_unchecked(x: SEXP) -> *mut Rcomplex;
    #[link_name = "RAW"]
    pub(crate) fn RAW_unchecked(x: SEXP) -> *mut Rbyte;

    // endregion

    // region: User interrupt and utilities

    // utils.h
    pub fn R_CheckUserInterrupt();

    // endregion

    // region: Type checking — encapsulated by SexpExt::type_of()

    pub fn TYPEOF(x: SEXP) -> SEXPTYPE;

    // endregion

    // Symbol creation and access
    #[doc(alias = "install")]
    pub fn Rf_install(name: *const ::std::os::raw::c_char) -> SEXP;
    /// Get the print name (CHARSXP) of a symbol (SYMSXP)
    pub fn PRINTNAME(x: SEXP) -> SEXP;
    /// Get the C string pointer from a CHARSXP — encapsulated by SexpExt::r_char()
    #[doc(alias = "CHAR")]
    pub fn R_CHAR(x: SEXP) -> *const ::std::os::raw::c_char;

    // Attribute access
    // Attribute accessors — encapsulated by SexpExt methods
    /// Read an attribute from an object by symbol (e.g. `R_NamesSymbol`).
    ///
    /// Returns `R_NilValue` if the attribute is not set.
    #[doc(alias = "getAttrib")]
    pub fn Rf_getAttrib(vec: SEXP, name: SEXP) -> SEXP;
    /// Set the `names` attribute; returns the updated object.
    #[doc(alias = "namesgets")]
    pub fn Rf_namesgets(vec: SEXP, val: SEXP) -> SEXP;
    /// Set the `dim` attribute; returns the updated object.
    #[doc(alias = "dimgets")]
    pub fn Rf_dimgets(vec: SEXP, val: SEXP) -> SEXP;

    // Duplication
    #[doc(alias = "duplicate")]
    pub fn Rf_duplicate(s: SEXP) -> SEXP;
    #[doc(alias = "shallow_duplicate")]
    pub fn Rf_shallow_duplicate(s: SEXP) -> SEXP;

    // Object comparison
    /// Check if two R objects are identical (deep semantic equality).
    ///
    /// This is the C implementation of R's `identical()` function.
    ///
    /// # Flags
    ///
    /// Use the `IDENT_*` constants below. Flags are inverted: set bit = disable that check.
    ///
    /// **Default from R**: `IDENT_USE_CLOENV` (16) - ignore closure environments
    ///
    /// # Returns
    ///
    /// `TRUE` if identical, `FALSE` otherwise.
    ///
    /// # Performance
    ///
    /// Fast-path: Returns `TRUE` immediately if pointers are equal.
    pub fn R_compute_identical(x: SEXP, y: SEXP, flags: ::std::os::raw::c_int) -> Rboolean;
}

/// Flags for `R_compute_identical` (bitmask, inverted logic: set bit = disable check).
pub const IDENT_NUM_AS_BITS: ::std::os::raw::c_int = 1;
/// Treat all NAs as identical (ignore NA payload differences).
pub const IDENT_NA_AS_BITS: ::std::os::raw::c_int = 2;
/// Compare attributes in order (not as a set).
pub const IDENT_ATTR_BY_ORDER: ::std::os::raw::c_int = 4;
/// Include bytecode in comparison.
pub const IDENT_USE_BYTECODE: ::std::os::raw::c_int = 8;
/// Include closure environments in comparison.
pub const IDENT_USE_CLOENV: ::std::os::raw::c_int = 16;
/// Include source references in comparison.
pub const IDENT_USE_SRCREF: ::std::os::raw::c_int = 32;
/// Compare external pointers as references (not by address).
pub const IDENT_EXTPTR_AS_REF: ::std::os::raw::c_int = 64;

// Additional checked R API declarations used by conversion and reflection code.
#[allow(missing_docs)]
#[r_ffi_checked]
unsafe extern "C-unwind" {
    // Type coercion — encapsulated by SexpExt methods
    #[doc(alias = "asLogical")]
    pub fn Rf_asLogical(x: SEXP) -> ::std::os::raw::c_int;
    #[doc(alias = "asInteger")]
    pub fn Rf_asInteger(x: SEXP) -> ::std::os::raw::c_int;
    #[doc(alias = "asReal")]
    pub fn Rf_asReal(x: SEXP) -> f64;
    #[doc(alias = "asChar")]
    pub fn Rf_asChar(x: SEXP) -> SEXP;
    #[doc(alias = "coerceVector")]
    pub fn Rf_coerceVector(v: SEXP, sexptype: SEXPTYPE) -> SEXP;

    // Matrix utilities — no callers outside ffi.rs
    #[doc(alias = "nrows")]
    pub fn Rf_nrows(x: SEXP) -> ::std::os::raw::c_int;
    #[doc(alias = "ncols")]
    pub fn Rf_ncols(x: SEXP) -> ::std::os::raw::c_int;

    // Inheritance checking — encapsulated by SexpExt::inherits_class()
    #[doc(alias = "inherits")]
    pub fn Rf_inherits(x: SEXP, klass: *const ::std::os::raw::c_char) -> Rboolean;

    // Type checking predicates — encapsulated by SexpExt type-check methods
    #[doc(alias = "isNull")]
    pub fn Rf_isNull(s: SEXP) -> Rboolean;
    #[doc(alias = "isSymbol")]
    pub fn Rf_isSymbol(s: SEXP) -> Rboolean;
    #[doc(alias = "isLogical")]
    pub fn Rf_isLogical(s: SEXP) -> Rboolean;
    #[doc(alias = "isReal")]
    pub fn Rf_isReal(s: SEXP) -> Rboolean;
    #[doc(alias = "isComplex")]
    pub fn Rf_isComplex(s: SEXP) -> Rboolean;
    #[doc(alias = "isExpression")]
    pub fn Rf_isExpression(s: SEXP) -> Rboolean;
    #[doc(alias = "isEnvironment")]
    pub fn Rf_isEnvironment(s: SEXP) -> Rboolean;
    #[doc(alias = "isString")]
    pub fn Rf_isString(s: SEXP) -> Rboolean;

    // Composite type checking (from inline functions)
    #[doc(alias = "isArray")]
    pub fn Rf_isArray(s: SEXP) -> Rboolean;
    #[doc(alias = "isMatrix")]
    pub fn Rf_isMatrix(s: SEXP) -> Rboolean;
    #[doc(alias = "isList")]
    pub fn Rf_isList(s: SEXP) -> Rboolean;
    #[doc(alias = "isNewList")]
    pub fn Rf_isNewList(s: SEXP) -> Rboolean;
    #[doc(alias = "isPairList")]
    pub fn Rf_isPairList(s: SEXP) -> Rboolean;
    #[doc(alias = "isFunction")]
    pub fn Rf_isFunction(s: SEXP) -> Rboolean;
    #[doc(alias = "isPrimitive")]
    pub fn Rf_isPrimitive(s: SEXP) -> Rboolean;
    #[doc(alias = "isLanguage")]
    pub fn Rf_isLanguage(s: SEXP) -> Rboolean;
    #[doc(alias = "isDataFrame")]
    pub fn Rf_isDataFrame(s: SEXP) -> Rboolean;
    #[doc(alias = "isFactor")]
    pub fn Rf_isFactor(s: SEXP) -> Rboolean;
    #[doc(alias = "isInteger")]
    pub fn Rf_isInteger(s: SEXP) -> Rboolean;
    #[doc(alias = "isObject")]
    pub fn Rf_isObject(s: SEXP) -> Rboolean;

    // Pairlist utilities
    #[doc(alias = "elt")]
    pub fn Rf_elt(list: SEXP, i: ::std::os::raw::c_int) -> SEXP;
    #[doc(alias = "lastElt")]
    pub fn Rf_lastElt(list: SEXP) -> SEXP;
    #[doc(alias = "nthcdr")]
    pub fn Rf_nthcdr(list: SEXP, n: ::std::os::raw::c_int) -> SEXP;
    #[doc(alias = "listAppend")]
    pub fn Rf_listAppend(s: SEXP, t: SEXP) -> SEXP;

    // More attribute setters (using R's "gets" suffix convention)
    //
    // See "Attribute access" section above for explanation of the "gets" suffix.
    // These are setter functions equivalent to R's `attr(x) <- value` syntax.

    /// Set the class attribute of a vector.
    ///
    /// Equivalent to R's `class(vec) <- klass` syntax.
    /// The "gets" suffix indicates this is a setter function.
    ///
    /// # Returns
    ///
    /// Returns the modified vector (like all "*gets" functions).
    #[doc(alias = "classgets")]
    pub fn Rf_classgets(vec: SEXP, klass: SEXP) -> SEXP;

    /// Set the dimnames attribute of an array/matrix.
    ///
    /// Equivalent to R's `dimnames(vec) <- val` syntax.
    /// The "gets" suffix indicates this is a setter function.
    ///
    /// # Returns
    ///
    /// Returns the modified vector.
    #[doc(alias = "dimnamesgets")]
    pub fn Rf_dimnamesgets(vec: SEXP, val: SEXP) -> SEXP;
    // Issue #112 cat. 10: kept pub(crate) — 2 callers each in factor.rs/matrix helpers; wrapping adds no value
    #[doc(alias = "GetRowNames")]
    pub(crate) fn Rf_GetRowNames(dimnames: SEXP) -> SEXP;
    #[doc(alias = "GetColNames")]
    pub(crate) fn Rf_GetColNames(dimnames: SEXP) -> SEXP;

    // Environment operations
    /// Raw binding lookup. The caller must handle R exits from active bindings.
    #[cfg(r_4_5)]
    #[link_name = "R_getVarEx"]
    pub fn R_getVarEx_unchecked(sym: SEXP, rho: SEXP, inherits: Rboolean, ifnotfound: SEXP)
    -> SEXP;
    #[doc(alias = "defineVar")]
    pub fn Rf_defineVar(symbol: SEXP, value: SEXP, rho: SEXP);
    #[doc(alias = "setVar")]
    pub fn Rf_setVar(symbol: SEXP, value: SEXP, rho: SEXP);
    #[doc(alias = "findFun")]
    pub fn Rf_findFun(symbol: SEXP, rho: SEXP) -> SEXP;

    /// Find a registered namespace by name. **Longjmps on error** — prefer
    /// `REnv::package_namespace()` which wraps this safely.
    #[doc(alias = "FindNamespace")]
    pub fn R_FindNamespace(info: SEXP) -> SEXP;

    // Issue #112 cat. 9: kept pub(crate) — R_GetCurrentEnv used from s4_helpers.rs
    /// Return the current execution environment (innermost closure on call
    /// stack, or `R_GlobalEnv` if none).
    #[doc(alias = "GetCurrentEnv")]
    pub(crate) fn R_GetCurrentEnv() -> SEXP;

    // Evaluation
    #[doc(alias = "eval")]
    pub fn Rf_eval(expr: SEXP, rho: SEXP) -> SEXP;
    #[doc(alias = "applyClosure")]
    pub fn Rf_applyClosure(
        call: SEXP,
        op: SEXP,
        args: SEXP,
        rho: SEXP,
        suppliedvars: SEXP,
        check: Rboolean,
    ) -> SEXP;
    pub fn R_tryEval(expr: SEXP, env: SEXP, error_occurred: *mut ::std::os::raw::c_int) -> SEXP;
    // Kept pub(crate): the safe entries are `RCall::eval` / `r_eval_str`
    // (expression.rs), which combine the two below, and
    // `try_eval_with_handlers`, which runs `R_tryCatchError` alone inside its
    // own `R_UnwindProtect`.
    /// Run `fun(data)` in a new top-level context: the caller's condition
    /// handlers and restarts are hidden from it, and any jump out of it
    /// (an unhandled error, an interrupt, an `abort` restart) stops here.
    /// `TRUE` when `fun` returned, `FALSE` after such a jump.
    #[doc(alias = "ToplevelExec")]
    pub(crate) fn R_ToplevelExec(
        fun: ::std::option::Option<unsafe extern "C-unwind" fn(*mut ::std::os::raw::c_void)>,
        data: *mut ::std::os::raw::c_void,
    ) -> Rboolean;
    /// Call `body(bdata)` with an exiting handler for conditions of class
    /// `error`: on such a condition, `handler(cond, hdata)` runs after the
    /// unwind and its value is returned. Built on R's `tryCatch()`, so the
    /// caller's handlers stay visible to `body` (wrap it in
    /// [`R_ToplevelExec`] to hide them).
    #[doc(alias = "tryCatchError")]
    pub(crate) fn R_tryCatchError(
        body: ::std::option::Option<
            unsafe extern "C-unwind" fn(*mut ::std::os::raw::c_void) -> SEXP,
        >,
        bdata: *mut ::std::os::raw::c_void,
        handler: ::std::option::Option<
            unsafe extern "C-unwind" fn(SEXP, *mut ::std::os::raw::c_void) -> SEXP,
        >,
        hdata: *mut ::std::os::raw::c_void,
    ) -> SEXP;
    pub fn R_forceAndCall(e: SEXP, n: ::std::os::raw::c_int, rho: SEXP) -> SEXP;

    /// Parse R source text into an EXPRSXP (a list of parsed expressions).
    ///
    /// `text` is a STRSXP holding the source, `n` is the number of expressions
    /// to parse (`-1` for all), `status` receives the [`ParseStatus`] outcome,
    /// and `srcfile` is a srcref/`R_NilValue`. Allocates; protect the result.
    ///
    /// Prefer the safe [`crate::expression::r_eval_str`] wrapper, which does the
    /// STRSXP construction, status check, and protection bookkeeping for you.
    #[doc(alias = "ParseVector")]
    pub fn R_ParseVector(
        text: SEXP,
        n: ::std::os::raw::c_int,
        status: *mut ParseStatus,
        srcfile: SEXP,
    ) -> SEXP;
}

/// Outcome of [`R_ParseVector`] (from `R_ext/Parse.h`).
///
/// `PARSE_NULL` is never returned by `R_ParseVector`; the meaningful success
/// value is [`ParseStatus::PARSE_OK`]. The remaining variants indicate parse
/// failures (`PARSE_ERROR`), incomplete input (`PARSE_INCOMPLETE`), or
/// end-of-input (`PARSE_EOF`).
#[allow(non_camel_case_types)]
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseStatus {
    /// Never returned by `R_ParseVector`; the default-initialized sentinel.
    PARSE_NULL,
    /// Parse succeeded.
    PARSE_OK,
    /// Input ended mid-expression (e.g. an unbalanced delimiter).
    PARSE_INCOMPLETE,
    /// A syntax error was encountered.
    PARSE_ERROR,
    /// End of input reached with no further expressions.
    PARSE_EOF,
}

// region: Connections API (R_ext/Connections.h)
//
// Gated behind `connections` feature because R's connection API is explicitly UNSTABLE.
// From R_ext/Connections.h:
//   "IMPORTANT: we do not expect future connection APIs to be
//    backward-compatible so if you use this, you *must* check the
//    version and proceeds only if it matches what you expect.
//
//    We explicitly reserve the right to change the connection
//    implementation without a compatibility layer."
//
// Use with caution and always check R_CONNECTIONS_VERSION.
// Issue #112 cat. 8: kept pub(crate) — feature-gated behind `connections`; behind Connection type for users
#[r_ffi_checked]
#[cfg(feature = "connections")]
unsafe extern "C-unwind" {
    /// Create a new custom connection.
    ///
    /// R 4.6 made it (experimental) API; R 4.4 and 4.5 export it, but
    /// `R CMD check` notes it there as a non-API call. So it is declared
    /// only built against R >= 4.6 (`r_4_6`) or with the `nonapi` feature.
    ///
    /// # WARNING
    ///
    /// This API is UNSTABLE. Check `R_CONNECTIONS_VERSION` before use.
    /// The connection implementation may change without notice.
    ///
    /// # Safety
    ///
    /// - `description`, `mode`, and `class_name` must be valid C strings
    /// - `ptr` must be a valid pointer to store the connection handle
    #[cfg(any(r_4_6, feature = "nonapi"))]
    pub(crate) fn R_new_custom_connection(
        description: *const ::std::os::raw::c_char,
        mode: *const ::std::os::raw::c_char,
        class_name: *const ::std::os::raw::c_char,
        ptr: *mut Rconnection,
    ) -> SEXP;

    /// Read from a connection.
    ///
    /// # WARNING
    ///
    /// This API is UNSTABLE and may change.
    ///
    /// # Safety
    ///
    /// - `con` must be a valid Rconnection handle
    /// - `buf` must be a valid buffer with at least `n` bytes
    pub(crate) fn R_ReadConnection(
        con: Rconnection,
        buf: *mut ::std::os::raw::c_void,
        n: usize,
    ) -> usize;

    /// Write to a connection.
    ///
    /// # WARNING
    ///
    /// This API is UNSTABLE and may change.
    ///
    /// # Safety
    ///
    /// - `con` must be a valid Rconnection handle
    /// - `buf` must contain at least `n` valid bytes
    pub(crate) fn R_WriteConnection(
        con: Rconnection,
        buf: *const ::std::os::raw::c_void,
        n: usize,
    ) -> usize;

    /// Get a connection from a SEXP.
    ///
    /// # WARNING
    ///
    /// This API is UNSTABLE and may change.
    /// Added in R 3.3.0.
    ///
    /// # Safety
    ///
    /// - `sConn` must be a valid connection SEXP
    pub(crate) fn R_GetConnection(sConn: SEXP) -> Rconnection;
}
// endregion: Connections API

/// Check if a SEXP is an S4 object.
///
/// # Safety
///
/// - `arg1` must be a valid SEXP
#[allow(non_snake_case)]
pub unsafe fn Rf_isS4(arg1: SEXP) -> Rboolean {
    unsafe extern "C-unwind" {
        #[link_name = "Rf_isS4"]
        pub fn Rf_isS4_original(arg1: SEXP) -> u32;
    }

    unsafe {
        if Rf_isS4_original(arg1) == 0 {
            Rboolean::FALSE
        } else {
            Rboolean::TRUE
        }
    }
}

// region: registration!

#[repr(C)]
#[derive(Debug)]
/// Opaque dynamic library descriptor from R.
pub struct DllInfo(::std::os::raw::c_void);

/// Generic dynamic library function pointer.
///
/// R defines this as `void *(*)(void)` - a function taking no arguments and
/// returning `void*`. This is used for method registration and external pointer
/// functions. The actual function signatures vary; callers cast to the appropriate
/// concrete function type before calling.
///
/// We use `fn() -> *mut c_void` to match R's signature. The function pointer is
/// stored generically and cast to the appropriate type when called by R.
#[allow(non_camel_case_types)]
pub type DL_FUNC =
    ::std::option::Option<unsafe extern "C-unwind" fn() -> *mut ::std::os::raw::c_void>;

/// Type descriptor for native primitive arguments in .C/.Fortran calls.
///
/// This is used in `R_CMethodDef` and `R_FortranMethodDef` to specify
/// argument types for type checking.
#[allow(non_camel_case_types)]
pub type R_NativePrimitiveArgType = ::std::os::raw::c_uint;

/// Method definition for .C interface routines.
///
/// Used to register C functions callable via `.C()` from R.
#[repr(C)]
#[derive(Debug, Copy, Clone)]
#[allow(non_camel_case_types)]
#[allow(non_snake_case)]
pub struct R_CMethodDef {
    /// Exported symbol name.
    pub name: *const ::std::os::raw::c_char,
    /// Function pointer implementing the routine.
    pub fun: DL_FUNC,
    /// Declared arity.
    pub numArgs: ::std::os::raw::c_int,
    /// Optional array of argument types for type checking. May be null.
    pub types: *const R_NativePrimitiveArgType,
}

/// Method definition for .Fortran interface routines.
///
/// Structurally identical to `R_CMethodDef`.
#[allow(non_camel_case_types)]
pub type R_FortranMethodDef = R_CMethodDef;

/// Method definition for .Call interface routines.
///
/// Used to register C functions callable via `.Call()` from R.
/// Unlike `.C()` routines, `.Call()` functions receive and return SEXP values directly.
#[repr(C)]
#[derive(Debug, Copy, Clone)]
#[allow(non_camel_case_types)]
#[allow(non_snake_case)]
pub struct R_CallMethodDef {
    /// Exported symbol name.
    pub name: *const ::std::os::raw::c_char,
    /// Function pointer implementing the routine.
    pub fun: DL_FUNC,
    /// Declared arity.
    pub numArgs: ::std::os::raw::c_int,
}

// SAFETY: `name` points to a static CStr literal, `fun` is a function pointer.
// Both are valid for program lifetime and safe to read from any thread.
unsafe impl Sync for R_CallMethodDef {}
unsafe impl Send for R_CallMethodDef {}

/// Method definition for .External interface routines.
///
/// Structurally identical to `R_CallMethodDef`.
#[allow(non_camel_case_types)]
pub type R_ExternalMethodDef = R_CallMethodDef;

// Checked routine registration API declarations.
// Issue #112 cat. 7: kept pub(crate) — only called from init.rs during package init; not worth a wrapper type
#[allow(missing_docs)]
#[r_ffi_checked]
#[allow(clashing_extern_declarations)]
unsafe extern "C-unwind" {
    pub(crate) fn R_registerRoutines(
        info: *mut DllInfo,
        croutines: *const R_CMethodDef,
        callRoutines: *const R_CallMethodDef,
        fortranRoutines: *const R_FortranMethodDef,
        externalRoutines: *const R_ExternalMethodDef,
    ) -> ::std::os::raw::c_int;

    pub(crate) fn R_useDynamicSymbols(info: *mut DllInfo, value: Rboolean) -> Rboolean;
    pub(crate) fn R_forceSymbols(info: *mut DllInfo, value: Rboolean) -> Rboolean;
}

// endregion

// region: Non-API encoding/locale state (Defn.h)

/// Non-API encoding / locale helpers from R's `Defn.h`.
///
/// These are not part of the stable R API and may break across R versions.
///
/// Only symbols R's shared library actually **exports** may be declared here.
/// `Defn.h` marks most locale globals `extern0` (= `attribute_hidden`) —
/// referencing one of those (e.g. `known_to_be_utf8`, `latin1locale`,
/// `R_nativeEncoding`) compiles fine but aborts `dyn.load` of any binary that
/// carries the reference: data relocations resolve eagerly at load, whether or
/// not the code path ever runs. That made every `nonapi` build un-loadable
/// (caught by the feature-legs CI, audit A5). `utf8locale`, `mbcslocale`, and
/// `known_to_be_latin1` are plain `extern` and exported (verified against
/// R 4.6's libR).
#[cfg(feature = "nonapi")]
pub mod nonapi_encoding {
    use super::r_ffi_checked;

    // Issue #112 cat. 10: kept pub(crate) — nonapi encoding helpers; single-caller utilities in encoding.rs
    #[r_ffi_checked]
    #[allow(clashing_extern_declarations)]
    unsafe extern "C-unwind" {
        // Locale flags (exported, non-hidden)
        pub(crate) static utf8locale: super::Rboolean;
        pub(crate) static mbcslocale: super::Rboolean;
        pub(crate) static known_to_be_latin1: super::Rboolean;
    }
}

// endregion

// region: Inline Helper Functions (Rust implementations of R's inline functions)

// A data pointer can be read directly for an ordinary vector. For ALTREP,
// asking for contiguous storage may run a class method that exits through R.
// Catch that exit at the accessor so the converter and its caller unwind.
#[inline]
unsafe fn checked_dataptr<P: Copy>(x: SEXP, get: unsafe extern "C-unwind" fn(SEXP) -> P) -> P {
    struct Request<P> {
        x: SEXP,
        get: unsafe extern "C-unwind" fn(SEXP) -> P,
        result: Option<P>,
    }

    unsafe extern "C-unwind" fn access<P: Copy>(data: *mut std::ffi::c_void) -> SEXP {
        let request = unsafe { &mut *data.cast::<Request<P>>() };
        request.result = Some(unsafe { (request.get)(request.x) });
        SEXP::nil()
    }

    crate::with_r_thread(|| unsafe {
        if !crate::unwind_protect::Boundary::active() || ALTREP_unchecked(x) == 0 {
            return get(x);
        }

        // Acquiring the continuation can allocate. Keep x rooted until the
        // pointer is returned, and never pass a data pointer back as a SEXP.
        let _input = crate::OwnedProtect::new(x);
        let mut request = Request {
            x,
            get,
            result: None,
        };
        crate::unwind_protect::call_unwinding(access::<P>, (&raw mut request).cast());
        request
            .result
            .expect("a returning accessor set the pointer")
    })
}

/// Request a read-only pointer to contiguous storage. Within a miniextendr
/// boundary, an R exit from an ALTREP method unwinds the Rust caller.
///
/// # Safety
/// Supply a valid R vector on R's main thread. Keep it rooted while using
/// the pointer. An exit outside a miniextendr boundary longjmps directly.
/// Use [`DATAPTR_RO_unchecked`] for a raw call from a foreign frame.
#[allow(non_snake_case)]
#[inline]
pub unsafe fn DATAPTR_RO(x: SEXP) -> *const std::ffi::c_void {
    unsafe { checked_dataptr(x, DATAPTR_RO_unchecked) }
}

#[allow(non_snake_case)]
#[inline]
pub(crate) unsafe fn LOGICAL(x: SEXP) -> *mut ::std::os::raw::c_int {
    unsafe { checked_dataptr(x, LOGICAL_unchecked) }
}

#[allow(non_snake_case)]
#[inline]
pub(crate) unsafe fn INTEGER(x: SEXP) -> *mut ::std::os::raw::c_int {
    unsafe { checked_dataptr(x, INTEGER_unchecked) }
}

#[allow(non_snake_case)]
#[inline]
pub(crate) unsafe fn REAL(x: SEXP) -> *mut f64 {
    unsafe { checked_dataptr(x, REAL_unchecked) }
}

#[allow(non_snake_case)]
#[inline]
pub(crate) unsafe fn COMPLEX(x: SEXP) -> *mut Rcomplex {
    unsafe { checked_dataptr(x, COMPLEX_unchecked) }
}

#[allow(non_snake_case)]
#[inline]
pub(crate) unsafe fn RAW(x: SEXP) -> *mut Rbyte {
    unsafe { checked_dataptr(x, RAW_unchecked) }
}

/// Read a binding, forcing promises and active bindings. Within a miniextendr
/// boundary an R exit unwinds Rust locals before R resumes. R 4.5 and later.
///
/// # Safety
/// Valid R objects on R's main thread. The result is unprotected.
/// An R exit outside a miniextendr boundary longjmps directly. Use
/// [`R_getVarEx_unchecked`] in a foreign callback that needs a raw R exit.
#[cfg(r_4_5)]
#[allow(non_snake_case)]
#[doc(alias = "getVarEx")]
pub unsafe fn R_getVarEx(sym: SEXP, rho: SEXP, inherits: Rboolean, ifnotfound: SEXP) -> SEXP {
    struct Lookup {
        symbol: SEXP,
        env: SEXP,
        inherits: Rboolean,
        default: SEXP,
    }
    unsafe extern "C-unwind" fn lookup(data: *mut std::ffi::c_void) -> SEXP {
        let args = unsafe { &*data.cast::<Lookup>() };
        unsafe { R_getVarEx_unchecked(args.symbol, args.env, args.inherits, args.default) }
    }

    crate::with_r_thread(|| unsafe {
        if !crate::unwind_protect::Boundary::active() {
            return R_getVarEx_unchecked(sym, rho, inherits, ifnotfound);
        }
        // Acquiring the private continuation can allocate.
        let _inputs = [sym, rho, ifnotfound].map(|input| crate::OwnedProtect::new(input));
        let mut args = Lookup {
            symbol: sym,
            env: rho,
            inherits,
            default: ifnotfound,
        };
        crate::unwind_protect::call_unwinding(lookup, (&raw mut args).cast())
    })
}

/// Create a length-1 string vector from a C string.
///
/// Rust equivalent of R's inline `Rf_mkString(s)`, which is
/// shorthand for `ScalarString(mkChar(s))`.
///
/// # Safety
///
/// - `s` must be a valid null-terminated C string
/// - Must be called from R's main thread
/// - Result must be protected from GC
#[doc(alias = "mkString")]
#[allow(non_snake_case)]
#[inline]
pub unsafe fn Rf_mkString(s: *const ::std::os::raw::c_char) -> SEXP {
    unsafe {
        let charsxp = Rf_mkChar(s);
        let protected = Rf_protect(charsxp);
        let result = Rf_ScalarString(protected);
        Rf_unprotect(1);
        result
    }
}

/// Build a pairlist with 1 element.
///
/// Rust equivalent of R's inline `Rf_list1(s)`.
///
/// # Safety
///
/// - `s` must be a valid SEXP
/// - Must be called from R's main thread
/// - Result must be protected from GC
#[doc(alias = "list1")]
#[allow(non_snake_case)]
#[inline]
pub unsafe fn Rf_list1(s: SEXP) -> SEXP {
    unsafe { Rf_cons(s, R_NilValue) }
}

/// Build a pairlist with 2 elements.
///
/// Rust equivalent of R's inline `Rf_list2(s, t)`.
///
/// # Safety
///
/// - Both SEXPs must be valid
/// - Must be called from R's main thread
/// - Result must be protected from GC
#[doc(alias = "list2")]
#[allow(non_snake_case)]
#[inline]
pub unsafe fn Rf_list2(s: SEXP, t: SEXP) -> SEXP {
    unsafe { Rf_cons(s, Rf_cons(t, R_NilValue)) }
}

/// Build a pairlist with 3 elements.
///
/// Rust equivalent of R's inline `Rf_list3(s, t, u)`.
///
/// # Safety
///
/// - All SEXPs must be valid
/// - Must be called from R's main thread
/// - Result must be protected from GC
#[doc(alias = "list3")]
#[allow(non_snake_case)]
#[inline]
pub unsafe fn Rf_list3(s: SEXP, t: SEXP, u: SEXP) -> SEXP {
    unsafe { Rf_cons(s, Rf_cons(t, Rf_cons(u, R_NilValue))) }
}

/// Build a pairlist with 4 elements.
///
/// Rust equivalent of R's inline `Rf_list4(s, t, u, v)`.
///
/// # Safety
///
/// - All SEXPs must be valid
/// - Must be called from R's main thread
/// - Result must be protected from GC
#[doc(alias = "list4")]
#[allow(non_snake_case)]
#[inline]
pub unsafe fn Rf_list4(s: SEXP, t: SEXP, u: SEXP, v: SEXP) -> SEXP {
    unsafe { Rf_cons(s, Rf_cons(t, Rf_cons(u, Rf_cons(v, R_NilValue)))) }
}

/// Build a language object (call) with 1 element (the function).
///
/// Rust equivalent of R's inline `Rf_lang1(s)`.
/// Creates a call like `f()` where `s` is the function.
///
/// # Safety
///
/// - `s` must be a valid SEXP (typically a symbol or closure)
/// - Must be called from R's main thread
/// - Result must be protected from GC
#[doc(alias = "lang1")]
#[allow(non_snake_case)]
#[inline]
pub unsafe fn Rf_lang1(s: SEXP) -> SEXP {
    unsafe { Rf_lcons(s, R_NilValue) }
}

/// Build a language object (call) with function and 1 argument.
///
/// Rust equivalent of R's inline `Rf_lang2(s, t)`.
/// Creates a call like `f(arg)` where `s` is the function and `t` is the argument.
///
/// # Safety
///
/// - Both SEXPs must be valid
/// - Must be called from R's main thread
/// - Result must be protected from GC
#[doc(alias = "lang2")]
#[allow(non_snake_case)]
#[inline]
pub unsafe fn Rf_lang2(s: SEXP, t: SEXP) -> SEXP {
    unsafe { Rf_lcons(s, Rf_list1(t)) }
}

/// Build a language object (call) with function and 2 arguments.
///
/// Rust equivalent of R's inline `Rf_lang3(s, t, u)`.
/// Creates a call like `f(arg1, arg2)`.
///
/// # Safety
///
/// - All SEXPs must be valid
/// - Must be called from R's main thread
/// - Result must be protected from GC
#[doc(alias = "lang3")]
#[allow(non_snake_case)]
#[inline]
pub unsafe fn Rf_lang3(s: SEXP, t: SEXP, u: SEXP) -> SEXP {
    unsafe { Rf_lcons(s, Rf_list2(t, u)) }
}

/// Build a language object (call) with function and 3 arguments.
///
/// Rust equivalent of R's inline `Rf_lang4(s, t, u, v)`.
/// Creates a call like `f(arg1, arg2, arg3)`.
///
/// # Safety
///
/// - All SEXPs must be valid
/// - Must be called from R's main thread
/// - Result must be protected from GC
#[doc(alias = "lang4")]
#[allow(non_snake_case)]
#[inline]
pub unsafe fn Rf_lang4(s: SEXP, t: SEXP, u: SEXP, v: SEXP) -> SEXP {
    unsafe { Rf_lcons(s, Rf_list3(t, u, v)) }
}

/// Build a language object (call) with function and 4 arguments.
///
/// Rust equivalent of R's inline `Rf_lang5(s, t, u, v, w)`.
/// Creates a call like `f(arg1, arg2, arg3, arg4)`.
///
/// # Safety
///
/// - All SEXPs must be valid
/// - Must be called from R's main thread
/// - Result must be protected from GC
#[doc(alias = "lang5")]
#[allow(non_snake_case)]
#[inline]
pub unsafe fn Rf_lang5(s: SEXP, t: SEXP, u: SEXP, v: SEXP, w: SEXP) -> SEXP {
    unsafe { Rf_lcons(s, Rf_list4(t, u, v, w)) }
}

/// Build a language object (call) with function and 5 arguments.
///
/// Rust equivalent of R's inline `Rf_lang6(s, t, u, v, w, x)`.
/// Creates a call like `f(arg1, arg2, arg3, arg4, arg5)`.
///
/// # Safety
///
/// - All SEXPs must be valid
/// - Must be called from R's main thread
/// - Result must be protected from GC
#[doc(alias = "lang6")]
#[allow(non_snake_case)]
#[inline]
pub unsafe fn Rf_lang6(s: SEXP, t: SEXP, u: SEXP, v: SEXP, w: SEXP, x: SEXP) -> SEXP {
    unsafe {
        let protected = Rf_protect(s);
        let list = Rf_cons(t, Rf_list4(u, v, w, x));
        let result = Rf_lcons(protected, list);
        Rf_unprotect(1);
        result
    }
}

// endregion

// region: RNG functions (R_ext/Random.h)

/// RNG type enum from R_ext/Random.h
#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, Hash, PartialEq, Eq)]
#[allow(non_camel_case_types)]
pub enum RNGtype {
    /// Wichmann-Hill generator.
    WICHMANN_HILL = 0,
    /// Marsaglia-Multicarry generator.
    MARSAGLIA_MULTICARRY = 1,
    /// Super-Duper generator.
    SUPER_DUPER = 2,
    /// Mersenne Twister generator.
    MERSENNE_TWISTER = 3,
    /// Knuth TAOCP generator.
    KNUTH_TAOCP = 4,
    /// User-supplied uniform generator.
    USER_UNIF = 5,
    /// Knuth TAOCP 2002 variant.
    KNUTH_TAOCP2 = 6,
    /// L'Ecuyer-CMRG generator.
    LECUYER_CMRG = 7,
}

/// Normal distribution generator type enum from R_ext/Random.h
#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, Hash, PartialEq, Eq)]
#[allow(non_camel_case_types)]
#[expect(clippy::upper_case_acronyms, reason = "R's C names (R_ext/Random.h)")]
pub enum N01type {
    /// Legacy buggy Kinderman-Ramage method.
    BUGGY_KINDERMAN_RAMAGE = 0,
    /// Ahrens-Dieter method.
    AHRENS_DIETER = 1,
    /// Box-Muller transform.
    BOX_MULLER = 2,
    /// User-supplied normal generator.
    USER_NORM = 3,
    /// Inversion method.
    INVERSION = 4,
    /// Fixed Kinderman-Ramage method.
    KINDERMAN_RAMAGE = 5,
}

/// Discrete uniform sample method enum from R_ext/Random.h
#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, Hash, PartialEq, Eq)]
#[allow(non_camel_case_types)]
#[expect(clippy::upper_case_acronyms, reason = "R's C names (R_ext/Random.h)")]
pub enum Sampletype {
    /// Rounding method for integer sampling.
    ROUNDING = 0,
    /// Rejection sampling method.
    REJECTION = 1,
}

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Save the current RNG state from R's global state.
    ///
    /// Must be called before using `unif_rand()`, `norm_rand()`, etc.
    /// The state is restored with `PutRNGstate()`. The safe forms are
    /// [`RngGuard`](crate::rng::RngGuard), [`with_rng`](crate::rng::with_rng)
    /// and `#[miniextendr(rng)]`.
    ///
    /// # Example
    ///
    /// ```ignore
    /// unsafe {
    ///     GetRNGstate();
    ///     let x = unif_rand();
    ///     let y = norm_rand();
    ///     PutRNGstate();
    /// }
    /// ```
    pub fn GetRNGstate();

    /// Restore the RNG state to R's global state.
    ///
    /// Must be called after using `unif_rand()`, `norm_rand()`, etc.
    /// to ensure R's `.Random.seed` is updated.
    pub fn PutRNGstate();

    /// Generate a uniform random number in (0, 1).
    ///
    /// # Important
    ///
    /// Must call `GetRNGstate()` before and `PutRNGstate()` after. The safe
    /// form is [`RngGuard::unif_rand`](crate::rng::RngGuard::unif_rand).
    pub fn unif_rand() -> f64;

    /// Generate a standard normal random number (mean 0, sd 1).
    ///
    /// # Important
    ///
    /// Must call `GetRNGstate()` before and `PutRNGstate()` after. The safe
    /// form is [`RngGuard::norm_rand`](crate::rng::RngGuard::norm_rand).
    pub fn norm_rand() -> f64;

    /// Generate an exponential random number with rate 1.
    ///
    /// # Important
    ///
    /// Must call `GetRNGstate()` before and `PutRNGstate()` after. The safe
    /// form is [`RngGuard::exp_rand`](crate::rng::RngGuard::exp_rand).
    pub fn exp_rand() -> f64;

    /// Generate a uniform random index in [0, dn).
    ///
    /// Used for sampling without bias for large n.
    ///
    /// # Important
    ///
    /// Must call `GetRNGstate()` before and `PutRNGstate()` after. The safe
    /// form is [`RngGuard::unif_index`](crate::rng::RngGuard::unif_index).
    pub fn R_unif_index(dn: f64) -> f64;

    /// Get the current discrete uniform sample method.
    pub fn R_sample_kind() -> Sampletype;
}

// endregion

// region: Rmath distribution functions (Rmath.h)
//
// Unless `MATHLIB_STANDALONE` is defined, `Rmath.h` remaps the short names
// (`dnorm` -> `dnorm4` -> `Rf_dnorm4`, `pnorm` -> `pnorm5` -> `Rf_pnorm5`,
// `qnorm` -> `qnorm5` -> `Rf_qnorm5`, `qchisq` -> `Rf_qchisq`); these are the
// symbols libR exports, with these prototypes, from the R 4.4 floor on.
// `tools:::funAPI()` lists all four as `api` (R 4.6 and R-devel 4.7) and none
// is in `tools:::nonAPI` (R 4.4 to 4.7), so they need no feature gate.
//
// These are the scalar C routines, not the vectorised `stats::` functions:
// arguments are passed through unchanged (the `lower_tail` / `log_p` flags
// select R's own tail and log-scale code paths), and NA, NaN and infinite
// inputs come back as R's C code computes them.

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Normal density: `dnorm(x, mean = mu, sd = sigma, log = give_log)`.
    ///
    /// `Rf_dnorm4` from `Rmath.h` (the `dnorm` and `dnorm4` macros resolve
    /// to it). A non-zero `give_log` returns the log density.
    ///
    /// # R conditions
    ///
    /// An invalid `sigma` (negative) returns `NaN` without a warning: nmath
    /// does not report domain errors, and the "NaNs produced" warning that
    /// `stats::dnorm` gives comes from R's vectorised wrapper. nmath reports
    /// other problems (precision loss, non-convergence) through R's
    /// `warning()`, and under `options(warn = 2)` a warning becomes an R
    /// error, which longjmps.
    ///
    /// # Safety
    ///
    /// Call on R's main thread with an unwind guard between this call
    /// and any Rust frame with values to drop. [`crate::rmath::dnorm`]
    /// checks the thread and supplies the guard.
    pub fn Rf_dnorm4(x: f64, mu: f64, sigma: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Normal distribution function:
    /// `pnorm(x, mean = mu, sd = sigma, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// `Rf_pnorm5` from `Rmath.h` (the `pnorm` and `pnorm5` macros resolve
    /// to it). `lower_tail = 0` computes the upper tail `P[X > x]` directly
    /// (accurate far into the tail, unlike `1 - P[X <= x]`); a non-zero
    /// `log_p` returns the log probability.
    ///
    /// # R conditions
    ///
    /// An invalid `sigma` (negative) returns `NaN` without a warning (nmath
    /// does not report domain errors). nmath reports other problems through
    /// R's `warning()`, and under `options(warn = 2)` a warning becomes an R
    /// error, which longjmps.
    ///
    /// # Safety
    ///
    /// Call on R's main thread with an unwind guard between this call
    /// and any Rust frame with values to drop. [`crate::rmath::pnorm`]
    /// checks the thread and supplies the guard.
    pub fn Rf_pnorm5(
        x: f64,
        mu: f64,
        sigma: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Normal quantile function:
    /// `qnorm(p, mean = mu, sd = sigma, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// `Rf_qnorm5` from `Rmath.h` (the `qnorm` and `qnorm5` macros resolve
    /// to it). With a non-zero `log_p`, `p` is a log probability; with
    /// `lower_tail = 0`, `p` is an upper-tail probability. `p = 0` and
    /// `p = 1` (or `-Inf` / `0` on the log scale) return `-Inf` / `Inf` as
    /// the tail requires.
    ///
    /// # R conditions
    ///
    /// A `p` outside `[0, 1]` (outside `[-Inf, 0]` on the log scale) or a
    /// negative `sigma` at an interior probability returns `NaN` without a
    /// warning. nmath reports other problems through R's
    /// `warning()`, and under `options(warn = 2)` a warning becomes an R
    /// error, which longjmps.
    ///
    /// # Safety
    ///
    /// Call on R's main thread with an unwind guard between this call
    /// and any Rust frame with values to drop. [`crate::rmath::qnorm`]
    /// checks the thread and supplies the guard.
    pub fn Rf_qnorm5(
        p: f64,
        mu: f64,
        sigma: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Chi-squared quantile function:
    /// `qchisq(p, df, lower.tail = lower_tail, log.p = log_p)` (central only;
    /// `stats::qchisq` with `ncp` calls a different routine).
    ///
    /// `Rf_qchisq` from `Rmath.h` (the `qchisq` macro resolves to it). It is
    /// R's gamma quantile with shape `df / 2` and scale `2`. The flags have
    /// the same meaning as for [`Rf_qnorm5`].
    ///
    /// # R conditions
    ///
    /// A `p` outside the probability range or negative `df` at an interior
    /// probability returns `NaN` without a warning. The gamma
    /// quantile iterates, and nmath reports non-convergence or precision
    /// loss in it (and in the gamma distribution function it calls) through
    /// R's `warning()`; under `options(warn = 2)` that warning becomes an R
    /// error, which longjmps.
    ///
    /// # Safety
    ///
    /// Call on R's main thread with an unwind guard between this call
    /// and any Rust frame with values to drop. [`crate::rmath::qchisq`]
    /// checks the thread and supplies the guard.
    pub fn Rf_qchisq(
        p: f64,
        df: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;
}

// endregion

// region: Optimisation (R_ext/Applic.h)
//
// `R_ext/Applic.h` lists `lbfgsb` under "Entry points in the R API" (no `Rf_`
// prefix), libR exports it with this prototype from the R 4.4 floor on,
// `tools:::funAPI()` lists it as `api` (R 4.6 and R-devel 4.7), and it is not
// in `tools:::nonAPI` (R 4.4 to 4.7), so it needs no feature gate. Only the
// raw ABI is declared here; there is no safe adapter.

/// Objective callback type for R's optimisers: `optimfn` in `R_ext/Applic.h`,
/// `typedef double optimfn(int n, double *par, void *ex)`.
///
/// Called with the parameter count, a pointer to `n` parameter values, and
/// the `ex` pointer given to the optimiser; returns the objective value.
/// [`lbfgsb`] requires a finite value: it raises an R error otherwise.
///
/// A Rust panic must not unwind out of the callback through R's C frames:
/// catch it inside the callback (`std::panic::catch_unwind`), store the
/// payload in the `ex` state, return a finite value, and resume the panic
/// after the optimiser returns.
#[allow(non_camel_case_types)]
pub type optimfn = unsafe extern "C-unwind" fn(
    n: ::std::os::raw::c_int,
    par: *mut f64,
    ex: *mut ::std::os::raw::c_void,
) -> f64;

/// Gradient callback type for R's optimisers: `optimgr` in `R_ext/Applic.h`,
/// `typedef void optimgr(int n, double *par, double *gr, void *ex)`.
///
/// Called with the parameter count, a pointer to `n` parameter values, a
/// pointer to `n` gradient slots to fill, and the `ex` pointer given to the
/// optimiser. The panic rule of [`optimfn`] applies: catch it inside, store
/// the payload in `ex`, fill the slots (zeros will do), resume afterwards.
#[allow(non_camel_case_types)]
pub type optimgr = unsafe extern "C-unwind" fn(
    n: ::std::os::raw::c_int,
    par: *mut f64,
    gr: *mut f64,
    ex: *mut ::std::os::raw::c_void,
);

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Bound-constrained limited-memory BFGS minimiser: `lbfgsb` in
    /// `R_ext/Applic.h`, the routine behind `optim(method = "L-BFGS-B")`.
    /// For Rust closures and checked bounds use [`crate::optim::lbfgsb`].
    ///
    /// # Arguments
    ///
    /// - `n`: number of parameters. With `n = 0` it calls `fn_(0, u, ex)`
    ///   once and returns `fail = 0`, `fncount = 1`, `grcount = 0` and the
    ///   message `"NOTHING TO DO"`.
    /// - `m`: number of correction pairs kept (`optim`'s `lmm`, default 5).
    /// - `x`: `n` starting values; overwritten with the solution.
    /// - `l`, `u`: `n` lower and upper bounds, read where `nbd` says so.
    /// - `nbd`: `n` bound codes: `0` unbounded, `1` lower bound only, `2`
    ///   both bounds, `3` upper bound only. Code `2` with `l[i] == u[i]`
    ///   fixes parameter `i`.
    /// - `fmin`: receives the last objective value computed, the one at the
    ///   returned `x` on convergence. It is not meaningful when the input
    ///   checks fail (`fail = 52` before any evaluation).
    /// - `fn_`, `gr`: objective and gradient callbacks. Both are required
    ///   (R calls them unconditionally).
    /// - `fail`: receives `0` (converged), `1` (`maxit` reached; the message
    ///   is then `"NEW_X"`), `51` (a `"WARNING: ..."` from the line search)
    ///   or `52` (an `"ERROR: ..."`, such as an invalid `nbd` code or
    ///   `l[i] > u[i]` under code `2`).
    /// - `ex`: passed unchanged to both callbacks.
    /// - `factr`: relative-reduction tolerance in units of machine epsilon
    ///   (`optim`'s default `1e7`).
    /// - `pgtol`: projected-gradient tolerance (with `optim`'s default `0`
    ///   only an exactly zero projected gradient stops on it).
    /// - `fncount`, `grcount`: receive the evaluation counts (R stores the
    ///   same count in both, except with `n = 0`: see `n` above).
    /// - `maxit`: iteration limit.
    /// - `msg`: caller-owned buffer of at least 60 bytes (C `char msg[60]`);
    ///   receives a NUL-terminated status such as
    ///   `"CONVERGENCE: REL_REDUCTION_OF_F <= FACTR*EPSMCH"`.
    /// - `trace`: `0` is silent; `1` to `6` print progress through `Rprintf`.
    /// - `nreport`: progress interval in iterations. It must be at least `1`
    ///   even when `trace = 0`.
    ///
    /// The routine keeps a limited-memory approximation of the inverse
    /// Hessian internally and does not return it. That approximation is a
    /// search device, not an inferential covariance: compute the Hessian at
    /// the optimum (as `stats::optimHess` does) for standard errors.
    ///
    /// # Safety
    ///
    /// - `x`, `l`, `u` and `nbd` must be valid for `n` elements, `msg` must
    ///   be writable for 60 bytes, and the other out-pointers must be valid.
    ///   `ex` must stay valid for the whole call: the callbacks receive it
    ///   on every evaluation.
    /// - `lbfgsb` raises R errors itself (an R longjmp): when
    ///   `nreport <= 0`, and when the objective returns a non-finite value
    ///   ("L-BFGS-B needs finite values of 'fn'"). Call it where such a
    ///   longjmp is caught: a `#[miniextendr]` function body, or
    ///   [`with_r_unwind_protect`](crate::unwind_protect::with_r_unwind_protect).
    ///   `#[r_ffi_checked]` gives the main-thread check only, not an
    ///   unwind guard.
    /// - The callbacks must not let a Rust panic unwind through `lbfgsb`'s
    ///   frames (see [`optimfn`]).
    /// - The workspace comes from `R_alloc` / `S_alloc`, R's transient
    ///   allocation stack. R reclaims it when the enclosing `.Call` returns;
    ///   outside `.Call`, bracket the call with [`vmaxget`] / [`vmaxset`].
    #[allow(clippy::too_many_arguments)]
    pub fn lbfgsb(
        n: ::std::os::raw::c_int,
        m: ::std::os::raw::c_int,
        x: *mut f64,
        l: *mut f64,
        u: *mut f64,
        nbd: *mut ::std::os::raw::c_int,
        fmin: *mut f64,
        fn_: optimfn,
        gr: optimgr,
        fail: *mut ::std::os::raw::c_int,
        ex: *mut ::std::os::raw::c_void,
        factr: f64,
        pgtol: f64,
        fncount: *mut ::std::os::raw::c_int,
        grcount: *mut ::std::os::raw::c_int,
        maxit: ::std::os::raw::c_int,
        msg: *mut ::std::os::raw::c_char,
        trace: ::std::os::raw::c_int,
        nreport: ::std::os::raw::c_int,
    );
}

// endregion

// region: BLAS and LAPACK (R_ext/BLAS.h, R_ext/Lapack.h), `blas-lapack` feature
//
// The BLAS and LAPACK that R itself was built with (`libRblas` / `libRlapack`
// or an external library chosen at R's configure time). `tools:::funAPI()`
// lists every routine here as API (`R_ext/BLAS.h`, `R_ext/Lapack.h`), and
// each has the same prototype in the headers of R 4.4 to 4.7. The
// `blas-lapack` feature gates them only because they live in libraries a
// package must link itself:
// `PKG_LIBS = $(LAPACK_LIBS) $(BLAS_LIBS) $(FLIBS)`.
//
// The ABI is Fortran's, as `R_ext/RS.h` and `R_ext/BLAS.h` spell it:
//
// - Symbol: `F77_NAME(dgemm)` is `dgemm_`. `Rconfig.h` defines
//   `HAVE_F77_UNDERSCORE` on every current R platform (macOS, Linux, Windows
//   and webR).
// - Every declared argument is a pointer, scalars included.
// - Each CHARACTER argument adds a hidden length, passed by value after all
//   the declared arguments, in the order of the character arguments (`FCLEN`
//   in the prototypes, `FCONE` = `(FC_LEN_T)1` at call sites). See
//   [`FC_LEN_T`].
// - INTEGER is `BLAS_INT` / `La_INT`, which the headers define as `int`
//   unless `ILP64` is defined. R never defines it, and R's configure requires
//   a 32-bit Fortran INTEGER equal to C `int`. There is no ILP64 variant
//   here: the assertion below refuses a target where `c_int` is not 32-bit.
//
// R replaces the BLAS/LAPACK invalid-argument handler `xerbla` with one that
// raises an R error ("BLAS/LAPACK routine 'DGEMM ' gave error code ...", in
// `src/main/print.c`), so an invalid argument longjmps out of the routine
// instead of returning. The safe adapters in [`crate::linalg`] validate every
// argument before calling.

/// Type of the hidden CHARACTER-length arguments of R's Fortran BLAS/LAPACK:
/// `FC_LEN_T` in R's `Rconfig.h`.
///
/// gfortran (since version 8) and LLVM flang pass the length of each
/// CHARACTER argument as an extra by-value argument after the declared
/// ones. R's configure probes the Fortran compiler and defines `FC_LEN_T` as
/// `size_t`, and since R 4.3.0 `R_ext/BLAS.h` and `R_ext/Lapack.h` declare
/// one `FC_LEN_T` per character argument by default (`USE_FC_LEN_T`).
/// `usize` is `size_t` on every target R runs on: the macOS, Linux and
/// Windows `Rconfig.h` define
/// `FC_LEN_T size_t`, and so does webR's, where `size_t` is 32 bits (its
/// `libRblas.so` exports `dgemm_` with 15 `i32` parameters: 13 declared
/// arguments and two lengths).
///
/// Omitting the lengths, as the `blas-sys` / `lapack-sys` crates do, is
/// undefined behaviour with these compilers and a link-time signature
/// mismatch on webR. Pass `1` for each single-character flag, as `FCONE`
/// does.
#[allow(non_camel_case_types)]
#[cfg(feature = "blas-lapack")]
pub type FC_LEN_T = usize;

// R's BLAS/LAPACK INTEGER is C `int` (32-bit); see the region comment.
#[cfg(feature = "blas-lapack")]
const _: () = assert!(
    ::std::mem::size_of::<::std::os::raw::c_int>() == 4,
    "R's BLAS/LAPACK use a 32-bit INTEGER (C int); ILP64 is not supported"
);

#[cfg(feature = "blas-lapack")]
#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// General matrix product: `C := alpha * op(A) * op(B) + beta * C`,
    /// `F77_NAME(dgemm)` from `R_ext/BLAS.h` (the routine behind R's `%*%`).
    ///
    /// All matrices are column-major. `op(X)` is `X` when its flag is
    /// `b'N'` (or `b'n'`) and `X'` when it is `b'T'` / `b'C'`.
    ///
    /// # Arguments
    ///
    /// - `transa`, `transb`: pointers to one ASCII flag character each.
    /// - `m`, `n`, `k`: `op(A)` is `m x k`, `op(B)` is `k x n`, `C` is
    ///   `m x n`.
    /// - `alpha`, `beta`: scalars. With `*beta == 0.0`, `C` need not be
    ///   initialised (NaNs in it are not propagated).
    /// - `a`, `lda`: `A` is `lda x ka` with `ka = k` for `'N'` and `ka = m`
    ///   for `'T'`; `lda >= max(1, rows of A)` (`m` for `'N'`, `k` for
    ///   `'T'`).
    /// - `b`, `ldb`: `B` is `ldb x kb` with `kb = n` for `'N'` and `kb = k`
    ///   for `'T'`; `ldb >= max(1, rows of B)` (`k` for `'N'`, `n` for
    ///   `'T'`).
    /// - `c`, `ldc`: `C` is `ldc x n`, `ldc >= max(1, m)`; overwritten with
    ///   the result.
    /// - `transa_len`, `transb_len`: the hidden lengths of `transa` and
    ///   `transb` ([`FC_LEN_T`]); pass `1` each.
    ///
    /// Non-finite inputs are not guaranteed to propagate: a BLAS may skip a
    /// term whose multiplier is zero, so `0 * Inf` or `0 * NaN` can vanish.
    /// R's `%*%` checks for NA/NaN first and uses its own loop in that case
    /// (`options(matprod = "default")`).
    ///
    /// # Safety
    ///
    /// - Every pointer must be valid for the reads (and, for `c`, writes)
    ///   the dimensions imply, `c` must not overlap `a` or `b`, and nothing
    ///   may mutate `a` or `b` during the call.
    /// - An invalid argument (a flag other than N/T/C, a negative dimension,
    ///   a leading dimension that is too small) makes R's `xerbla` raise an
    ///   R error, which longjmps over the Rust frames. Validate the
    ///   arguments first, as [`crate::linalg::matrix_product`] does, or call
    ///   it where such a longjmp is caught: a `#[miniextendr]` function
    ///   body, or
    ///   [`with_r_unwind_protect`](crate::unwind_protect::with_r_unwind_protect).
    ///   `#[r_ffi_checked]` gives the main-thread check only, not an
    ///   unwind guard.
    /// - Call it from R's main thread in a process where R is initialised:
    ///   `xerbla` is R's.
    ///   A standalone binary must start R first (`miniextendr-engine`).
    #[allow(clippy::too_many_arguments)]
    pub fn dgemm_(
        transa: *const ::std::os::raw::c_char,
        transb: *const ::std::os::raw::c_char,
        m: *const ::std::os::raw::c_int,
        n: *const ::std::os::raw::c_int,
        k: *const ::std::os::raw::c_int,
        alpha: *const f64,
        a: *const f64,
        lda: *const ::std::os::raw::c_int,
        b: *const f64,
        ldb: *const ::std::os::raw::c_int,
        beta: *const f64,
        c: *mut f64,
        ldc: *const ::std::os::raw::c_int,
        transa_len: FC_LEN_T,
        transb_len: FC_LEN_T,
    );

    /// Inner product of two vectors of `n` doubles: `F77_NAME(ddot)` from
    /// `R_ext/BLAS.h`.
    ///
    /// `incx` and `incy` are the steps between elements, 1 for adjacent
    /// ones. A step of -1 walks its vector backwards from the end. With
    /// `n <= 0` the result is 0.
    ///
    /// # Safety
    ///
    /// Call on R's main thread. `dx` and `dy` must be valid for
    /// `1 + (n - 1) * |step|` reads.
    pub fn ddot_(
        n: *const ::std::os::raw::c_int,
        dx: *const f64,
        incx: *const ::std::os::raw::c_int,
        dy: *const f64,
        incy: *const ::std::os::raw::c_int,
    ) -> f64;

    /// Add a multiple of one vector to another, `y := da * x + y`:
    /// `F77_NAME(daxpy)` from `R_ext/BLAS.h`.
    ///
    /// `n` and the steps are as for [`ddot_`]. With `n <= 0` nothing
    /// happens. With `*da == 0.0` `y` may be left alone, even where `x` is
    /// NaN.
    ///
    /// # Safety
    ///
    /// Call on R's main thread. `dx` must be valid for
    /// `1 + (n - 1) * |step|` reads and `dy` for as many reads and writes by
    /// its own step, and they must not overlap.
    pub fn daxpy_(
        n: *const ::std::os::raw::c_int,
        da: *const f64,
        dx: *const f64,
        incx: *const ::std::os::raw::c_int,
        dy: *mut f64,
        incy: *const ::std::os::raw::c_int,
    );

    /// Scale a vector in place, `x := alpha * x`: `F77_NAME(dscal)` from
    /// `R_ext/BLAS.h`.
    ///
    /// `n` is the number of elements and `incx` the step between them. With
    /// `n <= 0` or `incx <= 0` nothing happens. With `*alpha == 0.0` some
    /// BLAS store zeros without looking at `x`, so a NaN there may vanish.
    ///
    /// # Safety
    ///
    /// Call on R's main thread. `dx` must be valid for
    /// `1 + (n - 1) * incx` reads and writes.
    pub fn dscal_(
        n: *const ::std::os::raw::c_int,
        alpha: *const f64,
        dx: *mut f64,
        incx: *const ::std::os::raw::c_int,
    );

    /// The Euclidean norm of a vector, computed so that no square overflows
    /// or underflows: `F77_NAME(dnrm2)` from `R_ext/BLAS.h`.
    ///
    /// `n` is the number of elements and `incx` the step between them. With
    /// `n <= 0` the result is 0.
    ///
    /// # Safety
    ///
    /// Call on R's main thread. `dx` must be valid for
    /// `1 + (n - 1) * incx` reads.
    pub fn dnrm2_(
        n: *const ::std::os::raw::c_int,
        dx: *const f64,
        incx: *const ::std::os::raw::c_int,
    ) -> f64;

    /// General matrix-vector product, `y := alpha * op(A) x + beta * y`:
    /// `F77_NAME(dgemv)` from `R_ext/BLAS.h`.
    ///
    /// `trans` selects `A` (`N`) or `A'` (`T`, `C`). `a` is `m x n`,
    /// column-major, with `lda >= max(1, m)`. `x` has as many elements as
    /// `op(A)` has columns and `y` as many as it has rows; `incx` and `incy`
    /// are the steps between them and not zero. With `*beta == 0.0`, `y`
    /// need not be initialised.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap and 1 for the
    /// hidden length. R's `xerbla` raises an R error (a longjmp) on an
    /// invalid argument.
    #[allow(clippy::too_many_arguments)]
    pub fn dgemv_(
        trans: *const ::std::os::raw::c_char,
        m: *const ::std::os::raw::c_int,
        n: *const ::std::os::raw::c_int,
        alpha: *const f64,
        a: *const f64,
        lda: *const ::std::os::raw::c_int,
        x: *const f64,
        incx: *const ::std::os::raw::c_int,
        beta: *const f64,
        y: *mut f64,
        incy: *const ::std::os::raw::c_int,
        trans_len: FC_LEN_T,
    );

    /// Symmetric rank-k product `C := alpha * A A' + beta * C` or
    /// `C := alpha * A' A + beta * C`: `F77_NAME(dsyrk)` from
    /// `R_ext/BLAS.h` (the routine behind `base::crossprod()`).
    ///
    /// `trans` selects `A A'` (`N`, with an `n x k` `A`) or `A' A` (`T` or
    /// `C`, with a `k x n` `A`). `C` is `n x n`; only the triangle `uplo`
    /// names (`U` or `L`) is read and written. `lda` is at least the number
    /// of rows of `A` and `ldc >= max(1, n)`. With `*beta == 0.0`, `C` need
    /// not be initialised.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap and 1 for both
    /// hidden lengths. R's `xerbla` raises an R error (a longjmp) on an
    /// invalid argument.
    #[allow(clippy::too_many_arguments)]
    pub fn dsyrk_(
        uplo: *const ::std::os::raw::c_char,
        trans: *const ::std::os::raw::c_char,
        n: *const ::std::os::raw::c_int,
        k: *const ::std::os::raw::c_int,
        alpha: *const f64,
        a: *const f64,
        lda: *const ::std::os::raw::c_int,
        beta: *const f64,
        c: *mut f64,
        ldc: *const ::std::os::raw::c_int,
        uplo_len: FC_LEN_T,
        trans_len: FC_LEN_T,
    );

    /// Triangular solve with several right-hand sides, `op(A) X = alpha B` or
    /// `X op(A) = alpha B`: `F77_NAME(dtrsm)` from `R_ext/BLAS.h` (the
    /// routine behind `base::backsolve()`).
    ///
    /// `side` puts `A` on the left (`L`, `A` is `m x m`) or the right (`R`,
    /// `n x n`). `uplo` names the triangle of `a` that is read, `transa`
    /// selects `A` (`N`) or `A'` (`T`, `C`), and with `diag = U` the diagonal
    /// is taken as ones and not read. `b` is `ldb x n` with
    /// `ldb >= max(1, m)` and is overwritten with `X`. A zero on the diagonal
    /// is not reported: it divides.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap and 1 for each
    /// of the four hidden lengths. R's `xerbla` raises an R error (a
    /// longjmp) on an invalid argument.
    #[allow(clippy::too_many_arguments)]
    pub fn dtrsm_(
        side: *const ::std::os::raw::c_char,
        uplo: *const ::std::os::raw::c_char,
        transa: *const ::std::os::raw::c_char,
        diag: *const ::std::os::raw::c_char,
        m: *const ::std::os::raw::c_int,
        n: *const ::std::os::raw::c_int,
        alpha: *const f64,
        a: *const f64,
        lda: *const ::std::os::raw::c_int,
        b: *mut f64,
        ldb: *const ::std::os::raw::c_int,
        side_len: FC_LEN_T,
        uplo_len: FC_LEN_T,
        transa_len: FC_LEN_T,
        diag_len: FC_LEN_T,
    );

    /// Solve `A X = B` for a general square `A` by LU factorisation with
    /// partial pivoting: `F77_NAME(dgesv)` from `R_ext/Lapack.h` (the
    /// routine behind `base::solve()`).
    ///
    /// All matrices are column-major. DGESV has no character arguments, so
    /// no hidden lengths.
    ///
    /// # Arguments
    ///
    /// - `n`: order of `A` (rows of `B`).
    /// - `nrhs`: number of right-hand sides (columns of `B`).
    /// - `a`, `lda`: `A`, `lda x n` with `lda >= max(1, n)`. Overwritten with
    ///   the factors `L` (unit diagonal not stored) and `U` of `A = P L U`.
    /// - `ipiv`: `n` pivot indices (1-based): row `i` was interchanged with
    ///   row `ipiv[i - 1]`.
    /// - `b`, `ldb`: `B`, `ldb x nrhs` with `ldb >= max(1, n)`. Overwritten
    ///   with the solution `X` when `*info == 0`.
    /// - `info`: receives `0` on success, or `i > 0` when `U(i, i)` is
    ///   exactly zero: `A` is singular, the factorisation is complete but `X`
    ///   was not computed. A negative value would report an invalid
    ///   argument, but under R `xerbla` raises an R error instead (see
    ///   Safety).
    ///
    /// Only an exactly zero pivot is reported: a nearly singular `A` returns
    /// `info = 0` and an inaccurate `X`. `base::solve()` additionally
    /// estimates the reciprocal condition number (`dgecon`) and errors below
    /// `tol`; DGESV does not.
    ///
    /// # Safety
    ///
    /// - `a` must be valid for `lda * n` reads and writes, `b` for
    ///   `ldb * nrhs`, `ipiv` for `n` writes, and none of them may overlap.
    /// - An invalid argument (a negative `n` or `nrhs`, `lda` or `ldb` below
    ///   `max(1, n)`) makes R's `xerbla` raise an R error, which longjmps
    ///   over the Rust frames. Validate the arguments first, as
    ///   [`crate::linalg::solve`] does, or call it where such a longjmp is
    ///   caught: a `#[miniextendr]` function body, or
    ///   [`with_r_unwind_protect`](crate::unwind_protect::with_r_unwind_protect).
    ///   `#[r_ffi_checked]` gives the main-thread check only, not an
    ///   unwind guard.
    /// - Call it from R's main thread in a process where R is initialised:
    ///   `xerbla` is R's.
    ///   A standalone binary must start R first (`miniextendr-engine`).
    #[allow(clippy::too_many_arguments)]
    pub fn dgesv_(
        n: *const ::std::os::raw::c_int,
        nrhs: *const ::std::os::raw::c_int,
        a: *mut f64,
        lda: *const ::std::os::raw::c_int,
        ipiv: *mut ::std::os::raw::c_int,
        b: *mut f64,
        ldb: *const ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
    );

    /// LU factorisation `A = P L U` of a general `m x n` matrix with partial
    /// pivoting: `F77_NAME(dgetrf)` from `R_ext/Lapack.h`.
    ///
    /// `a` (`lda x n`, `lda >= max(1, m)`) is overwritten with `L` (unit
    /// diagonal not stored) and `U`, and `ipiv` receives `min(m, n)` pivot
    /// indices (1-based). A positive `info = i` means that `U(i, i)` is
    /// exactly zero: the factorisation is complete, but dividing by `U`
    /// fails.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap. R's `xerbla`
    /// raises an R error (a longjmp) on an invalid argument.
    pub fn dgetrf_(
        m: *const ::std::os::raw::c_int,
        n: *const ::std::os::raw::c_int,
        a: *mut f64,
        lda: *const ::std::os::raw::c_int,
        ipiv: *mut ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
    );

    /// A norm of a general `m x n` matrix: `F77_NAME(dlange)` from
    /// `R_ext/Lapack.h` (the routine behind `base::norm()`).
    ///
    /// `norm` selects the largest absolute value (`M`), the one norm (`1`,
    /// `O`: largest column sum), the infinity norm (`I`: largest row sum) or
    /// the Frobenius norm (`F`, `E`). `a` is `lda x n` with
    /// `lda >= max(1, m)` and is only read. `work` is used for `I` alone,
    /// which needs `m` doubles.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap and 1 for the
    /// hidden length. DLANGE checks no argument: another flag gives an
    /// undefined result.
    pub fn dlange_(
        norm: *const ::std::os::raw::c_char,
        m: *const ::std::os::raw::c_int,
        n: *const ::std::os::raw::c_int,
        a: *const f64,
        lda: *const ::std::os::raw::c_int,
        work: *mut f64,
        norm_len: FC_LEN_T,
    ) -> f64;

    /// Estimate the reciprocal condition number of a square matrix from its
    /// LU factors: `F77_NAME(dgecon)` from `R_ext/Lapack.h` (the routine
    /// behind `base::rcond()` and the `tol` check of `base::solve()`).
    ///
    /// `norm` selects the one norm (`1`, `O`) or the infinity norm (`I`).
    /// `a` (`lda x n`) holds the factors from [`dgetrf_`] or [`dgesv_`], and
    /// `anorm` the same norm of the original matrix ([`dlange_`]). `rcond`
    /// receives the estimate. `work` needs `4 * n` doubles and `iwork` `n`
    /// integers.
    ///
    /// A NaN `anorm` is an invalid argument: depending on the LAPACK version
    /// DGECON calls `xerbla` or returns `info = -5`. LAPACK 3.12 also
    /// returns `info = -5` for an infinite one and `info = 1` when the
    /// estimate is not a number.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap and 1 for the
    /// hidden length. R's `xerbla` raises an R error (a longjmp) on an
    /// invalid argument.
    #[allow(clippy::too_many_arguments)]
    pub fn dgecon_(
        norm: *const ::std::os::raw::c_char,
        n: *const ::std::os::raw::c_int,
        a: *const f64,
        lda: *const ::std::os::raw::c_int,
        anorm: *const f64,
        rcond: *mut f64,
        work: *mut f64,
        iwork: *mut ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
        norm_len: FC_LEN_T,
    );

    /// Cholesky factorisation of a symmetric positive definite matrix:
    /// `F77_NAME(dpotrf)` from `R_ext/Lapack.h` (the routine behind
    /// `base::chol()`).
    ///
    /// `uplo` names the triangle that is read and overwritten with the
    /// factor: `U` for `A = U' U`, `L` for `A = L L'`. The other triangle of
    /// `a` (`lda x n`, `lda >= max(1, n)`) is left alone. A positive
    /// `info = i` means that the leading minor of order `i` is not positive,
    /// so there is no factor.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap and 1 for the
    /// hidden length. R's `xerbla` raises an R error (a longjmp) on an
    /// invalid argument.
    pub fn dpotrf_(
        uplo: *const ::std::os::raw::c_char,
        n: *const ::std::os::raw::c_int,
        a: *mut f64,
        lda: *const ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
        uplo_len: FC_LEN_T,
    );

    /// Solve `A X = B` from the Cholesky factor of `A`: `F77_NAME(dpotrs)`
    /// from `R_ext/Lapack.h`.
    ///
    /// `uplo` says which factor `a` (`lda x n`) holds, as for [`dpotrf_`].
    /// `b` is `ldb x nrhs` with `ldb >= max(1, n)` and is overwritten with
    /// `X`. A zero on the factor's diagonal is not reported: it divides.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap and 1 for the
    /// hidden length. R's `xerbla` raises an R error (a longjmp) on an
    /// invalid argument.
    #[allow(clippy::too_many_arguments)]
    pub fn dpotrs_(
        uplo: *const ::std::os::raw::c_char,
        n: *const ::std::os::raw::c_int,
        nrhs: *const ::std::os::raw::c_int,
        a: *const f64,
        lda: *const ::std::os::raw::c_int,
        b: *mut f64,
        ldb: *const ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
        uplo_len: FC_LEN_T,
    );

    /// Invert a symmetric positive definite matrix from its Cholesky factor:
    /// `F77_NAME(dpotri)` from `R_ext/Lapack.h` (the routine behind
    /// `base::chol2inv()`).
    ///
    /// The factor in the `uplo` triangle of `a` (`lda x n`) is overwritten
    /// with the same triangle of the inverse; the other triangle is left
    /// alone. A positive `info = i` means that the factor's diagonal element
    /// `(i, i)` is zero and there is no inverse.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap and 1 for the
    /// hidden length. R's `xerbla` raises an R error (a longjmp) on an
    /// invalid argument.
    pub fn dpotri_(
        uplo: *const ::std::os::raw::c_char,
        n: *const ::std::os::raw::c_int,
        a: *mut f64,
        lda: *const ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
        uplo_len: FC_LEN_T,
    );

    /// Triangular solve `op(A) X = B` that looks for a zero on the diagonal
    /// first: `F77_NAME(dtrtrs)` from `R_ext/Lapack.h`.
    ///
    /// The flags are those of [`dtrsm_`] with `A` on the left. `a` is
    /// `lda x n` with `lda >= max(1, n)`; `b` is `ldb x nrhs` with
    /// `ldb >= max(1, n)` and is overwritten with `X`. A positive `info = i`
    /// means that `A(i, i)` is exactly zero and `b` was left alone.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap and 1 for each
    /// of the three hidden lengths. R's `xerbla` raises an R error (a
    /// longjmp) on an invalid argument.
    #[allow(clippy::too_many_arguments)]
    pub fn dtrtrs_(
        uplo: *const ::std::os::raw::c_char,
        trans: *const ::std::os::raw::c_char,
        diag: *const ::std::os::raw::c_char,
        n: *const ::std::os::raw::c_int,
        nrhs: *const ::std::os::raw::c_int,
        a: *const f64,
        lda: *const ::std::os::raw::c_int,
        b: *mut f64,
        ldb: *const ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
        uplo_len: FC_LEN_T,
        trans_len: FC_LEN_T,
        diag_len: FC_LEN_T,
    );

    /// QR factorisation with column pivoting, `A P = Q R`, of a general
    /// `m x n` matrix: `F77_NAME(dgeqp3)` from `R_ext/Lapack.h` (the routine
    /// behind `base::qr(LAPACK = TRUE)`).
    ///
    /// `a` (`lda x n`, `lda >= max(1, m)`) is overwritten with `R` on and
    /// above the diagonal and the reflectors that make up `Q` below it, and
    /// `tau` receives their `min(m, n)` scalar factors. On entry a nonzero
    /// `jpvt[j]` moves column `j` to the front and fixes it there, and zero
    /// leaves it free; on exit column `j` of `A P` is column `jpvt[j]`
    /// (1-based) of `A`. `work` holds `lwork >= 3 * n + 1` doubles; with
    /// `lwork = -1` only the best size is computed and stored in `work[0]`.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap. R's `xerbla`
    /// raises an R error (a longjmp) on an invalid argument.
    #[allow(clippy::too_many_arguments)]
    pub fn dgeqp3_(
        m: *const ::std::os::raw::c_int,
        n: *const ::std::os::raw::c_int,
        a: *mut f64,
        lda: *const ::std::os::raw::c_int,
        jpvt: *mut ::std::os::raw::c_int,
        tau: *mut f64,
        work: *mut f64,
        lwork: *const ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
    );

    /// Multiply a matrix by the `Q` of a QR factorisation without forming
    /// `Q`: `F77_NAME(dormqr)` from `R_ext/Lapack.h`.
    ///
    /// The `m x n` matrix `c` (`ldc >= max(1, m)`) is overwritten with
    /// `op(Q) C` (`side = L`) or `C op(Q)` (`side = R`), where `trans`
    /// selects `Q` (`N`) or `Q'` (`T`). `a` and `tau` hold `k` reflectors
    /// from [`dgeqp3_`]; the order of `Q` (`m` for `L`, `n` for `R`) is at
    /// least `k` and at most `lda`. `work` holds `lwork >= max(1, n)` doubles
    /// for `L` and `max(1, m)` for `R`; with `lwork = -1` only the best size
    /// is computed and stored in `work[0]`.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap and 1 for both
    /// hidden lengths. R's `xerbla` raises an R error (a longjmp) on an
    /// invalid argument.
    #[allow(clippy::too_many_arguments)]
    pub fn dormqr_(
        side: *const ::std::os::raw::c_char,
        trans: *const ::std::os::raw::c_char,
        m: *const ::std::os::raw::c_int,
        n: *const ::std::os::raw::c_int,
        k: *const ::std::os::raw::c_int,
        a: *const f64,
        lda: *const ::std::os::raw::c_int,
        tau: *const f64,
        c: *mut f64,
        ldc: *const ::std::os::raw::c_int,
        work: *mut f64,
        lwork: *const ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
        side_len: FC_LEN_T,
        trans_len: FC_LEN_T,
    );

    /// Form the first `n` columns of the `m x m` `Q` of a QR factorisation:
    /// `F77_NAME(dorgqr)` from `R_ext/Lapack.h`.
    ///
    /// On entry the first `k` columns of `a` (`lda x n`, `lda >= max(1, m)`)
    /// and `tau` hold `k` reflectors from [`dgeqp3_`]; on exit `a` holds the
    /// columns of `Q`. The sizes must satisfy `k <= n <= m`. `work` holds
    /// `lwork >= max(1, n)` doubles; with `lwork = -1` only the best size is
    /// computed and stored in `work[0]`.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap. R's `xerbla`
    /// raises an R error (a longjmp) on an invalid argument.
    #[allow(clippy::too_many_arguments)]
    pub fn dorgqr_(
        m: *const ::std::os::raw::c_int,
        n: *const ::std::os::raw::c_int,
        k: *const ::std::os::raw::c_int,
        a: *mut f64,
        lda: *const ::std::os::raw::c_int,
        tau: *const f64,
        work: *mut f64,
        lwork: *const ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
    );

    /// Singular value decomposition `A = U diag(s) V'` of a general `m x n`
    /// matrix by divide and conquer: `F77_NAME(dgesdd)` from
    /// `R_ext/Lapack.h` (the routine behind `base::svd()`).
    ///
    /// `a` is `lda x n` with `lda >= max(1, m)` and is destroyed. `s`
    /// receives the `min(m, n)` singular values in descending order. `jobz`
    /// selects the vectors in `u` (`U`, with `ldu >= m`) and `vt` (`V'`,
    /// `ldvt x n`):
    ///
    /// - `N`: none.
    /// - `S`: the first `min(m, n)` columns of `U` and rows of `V'`, with
    ///   `ldvt >= min(m, n)`.
    /// - `A`: all `m` columns and `n` rows, with `ldvt >= n`.
    /// - `O`: as `S`, but the longer of the two is written over `a`: `U` for
    ///   `m >= n`, else `V'`.
    ///
    /// A matrix that is not asked for is not referenced, but its leading
    /// dimension must be at least 1.
    ///
    /// With `k = min(m, n)`, `work` holds
    /// `lwork >= 3 * k + max(max(m, n), 7 * k)` doubles for `N` and
    /// `4 * k * k + 7 * k + max(m, n)` cover `S` and `A`; with `lwork = -1`
    /// only the best size is computed and stored in `work[0]`. `iwork` holds
    /// `8 * k` integers. A positive `info` means that it did not converge.
    /// Some LAPACK versions return `info = -4` for a NaN in `a`.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap and 1 for the
    /// hidden length. R's `xerbla` raises an R error (a longjmp) on an
    /// invalid argument.
    #[allow(clippy::too_many_arguments)]
    pub fn dgesdd_(
        jobz: *const ::std::os::raw::c_char,
        m: *const ::std::os::raw::c_int,
        n: *const ::std::os::raw::c_int,
        a: *mut f64,
        lda: *const ::std::os::raw::c_int,
        s: *mut f64,
        u: *mut f64,
        ldu: *const ::std::os::raw::c_int,
        vt: *mut f64,
        ldvt: *const ::std::os::raw::c_int,
        work: *mut f64,
        lwork: *const ::std::os::raw::c_int,
        iwork: *mut ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
        jobz_len: FC_LEN_T,
    );

    /// Eigenvalues, and optionally eigenvectors, of a general real matrix:
    /// `F77_NAME(dgeev)` from `R_ext/Lapack.h` (the routine behind
    /// `base::eigen(symmetric = FALSE)`).
    ///
    /// `jobvl` and `jobvr` ask for the left and the right eigenvectors (`V`)
    /// or not (`N`). `a` is `lda x n` with `lda >= max(1, n)` and is
    /// destroyed. `wr` and `wi` receive the real and imaginary parts of the
    /// `n` eigenvalues; a pair of conjugates is adjacent, positive imaginary
    /// part first. `vl` (`ldvl x n`) and `vr` (`ldvr x n`) receive the
    /// vectors: a real one fills its column, and a pair at `j` and `j + 1`
    /// is column `j` plus and minus `i` times column `j + 1`. A matrix that
    /// is not asked for is not referenced, but its leading dimension must be
    /// at least 1.
    ///
    /// `work` holds `lwork >= 3 * n` doubles, `4 * n` with vectors; with
    /// `lwork = -1` only the best size is computed and stored in `work[0]`.
    /// A positive `info = i` means that the QR algorithm failed, and only
    /// the eigenvalues after the `i`-th are right.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap and 1 for both
    /// hidden lengths. R's `xerbla` raises an R error (a longjmp) on an
    /// invalid argument.
    #[allow(clippy::too_many_arguments)]
    pub fn dgeev_(
        jobvl: *const ::std::os::raw::c_char,
        jobvr: *const ::std::os::raw::c_char,
        n: *const ::std::os::raw::c_int,
        a: *mut f64,
        lda: *const ::std::os::raw::c_int,
        wr: *mut f64,
        wi: *mut f64,
        vl: *mut f64,
        ldvl: *const ::std::os::raw::c_int,
        vr: *mut f64,
        ldvr: *const ::std::os::raw::c_int,
        work: *mut f64,
        lwork: *const ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
        jobvl_len: FC_LEN_T,
        jobvr_len: FC_LEN_T,
    );

    /// All or some eigenvalues, and optionally eigenvectors, of a real
    /// symmetric matrix: `F77_NAME(dsyevr)` from `R_ext/Lapack.h` (the
    /// routine behind `base::eigen(symmetric = TRUE)`).
    ///
    /// `jobz` asks for eigenvectors (`V`) or not (`N`). `range` selects all
    /// eigenvalues (`A`), those in `(vl, vu]` (`V`) or the `il`-th to the
    /// `iu`-th smallest (`I`); what the flag does not use is not referenced.
    /// `uplo` names the triangle of `a` (`lda x n`, `lda >= max(1, n)`) that
    /// is read and destroyed. `abstol` is the absolute error tolerance; 0
    /// uses the default.
    ///
    /// `m` receives the number of eigenvalues found, and the first `m`
    /// elements of `w`, which holds `n`, receive them in ascending order.
    /// The first `m` columns of `z` (`ldz >= n`, `n` columns are always
    /// enough) receive the eigenvectors; without them `z` is not referenced,
    /// but `ldz` must be at least 1. `isuppz` holds `2 * max(1, m)` integers.
    ///
    /// `work` holds `lwork >= max(1, 26 * n)` doubles and `iwork`
    /// `liwork >= max(1, 10 * n)` integers; with either length `-1` only the
    /// best sizes are computed and stored in `work[0]` and `iwork[0]`. A
    /// positive `info` is an internal error.
    ///
    /// # Safety
    ///
    /// Call on R's main thread in a process where R is initialised, with
    /// valid buffers of the sizes above that do not overlap and 1 for each
    /// of the three hidden lengths. R's `xerbla` raises an R error (a
    /// longjmp) on an invalid argument.
    #[allow(clippy::too_many_arguments)]
    pub fn dsyevr_(
        jobz: *const ::std::os::raw::c_char,
        range: *const ::std::os::raw::c_char,
        uplo: *const ::std::os::raw::c_char,
        n: *const ::std::os::raw::c_int,
        a: *mut f64,
        lda: *const ::std::os::raw::c_int,
        vl: *const f64,
        vu: *const f64,
        il: *const ::std::os::raw::c_int,
        iu: *const ::std::os::raw::c_int,
        abstol: *const f64,
        m: *mut ::std::os::raw::c_int,
        w: *mut f64,
        z: *mut f64,
        ldz: *const ::std::os::raw::c_int,
        isuppz: *mut ::std::os::raw::c_int,
        work: *mut f64,
        lwork: *const ::std::os::raw::c_int,
        iwork: *mut ::std::os::raw::c_int,
        liwork: *const ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
        jobz_len: FC_LEN_T,
        range_len: FC_LEN_T,
        uplo_len: FC_LEN_T,
    );

    /// Compute the spectrum of a real symmetric matrix with LAPACK's DSYEV.
    ///
    /// `jobz` selects eigenvalues alone (`N`) or also eigenvectors (`V`).
    /// `uplo` selects the upper (`U`) or lower (`L`) triangle. On success
    /// `w` holds ascending values and, for `V`, the columns of `a` hold
    /// their orthonormal eigenvectors. Positive `info` means nonconvergence.
    ///
    /// # Safety
    ///
    /// Call on R's main thread with valid, non-overlapping buffers. Supply
    /// one character per flag and pass 1 for both hidden lengths. For
    /// `n >= 0`, `a` holds `lda * n` column-major doubles with `lda >= max(1,n)`,
    /// `w` holds `n` doubles, and `work` holds `lwork >= max(1,3*n-1)` doubles.
    /// A workspace query (`lwork = -1`) needs just one writable double in
    /// `work`. R's `xerbla` can raise an R error on invalid arguments. See
    /// [`crate::linalg::symmetric_eigen`] for the checked buffer interface.
    #[allow(clippy::too_many_arguments)]
    pub fn dsyev_(
        jobz: *const ::std::os::raw::c_char,
        uplo: *const ::std::os::raw::c_char,
        n: *const ::std::os::raw::c_int,
        a: *mut f64,
        lda: *const ::std::os::raw::c_int,
        w: *mut f64,
        work: *mut f64,
        lwork: *const ::std::os::raw::c_int,
        info: *mut ::std::os::raw::c_int,
        jobz_len: FC_LEN_T,
        uplo_len: FC_LEN_T,
    );
}

// endregion

// region: Memory allocation (R_ext/Memory.h)

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Get the current R memory stack watermark.
    ///
    /// Use with `vmaxset()` to restore memory stack state.
    /// Memory allocated with `R_alloc()` between `vmaxget()` and `vmaxset()`
    /// will be freed when `vmaxset()` is called.
    ///
    /// # Example
    ///
    /// ```ignore
    /// unsafe {
    ///     let watermark = vmaxget();
    ///     let buf = R_alloc(100, 1);
    ///     // ... use buf ...
    ///     vmaxset(watermark); // frees buf
    /// }
    /// ```
    pub fn vmaxget() -> *mut ::std::os::raw::c_void;

    /// Set the R memory stack watermark, freeing memory allocated since the mark.
    ///
    /// # Safety
    ///
    /// `ovmax` must be a value returned by `vmaxget()` called earlier in the
    /// same R evaluation context.
    pub fn vmaxset(ovmax: *const ::std::os::raw::c_void);

    /// Run the R garbage collector.
    ///
    /// Forces a full garbage collection cycle.
    pub fn R_gc();

    /// Check if the garbage collector is currently running.
    ///
    /// Returns non-zero if GC is in progress.
    pub fn R_gc_running() -> ::std::os::raw::c_int;

    /// Allocate memory on R's memory stack.
    ///
    /// This memory is automatically freed when the calling R function returns,
    /// or can be freed earlier with `vmaxset()`.
    ///
    /// # Parameters
    ///
    /// - `nelem`: Number of elements to allocate
    /// - `eltsize`: Size of each element in bytes
    ///
    /// # Returns
    ///
    /// Pointer to allocated memory (as `char*` for compatibility with S).
    pub fn R_alloc(nelem: usize, eltsize: ::std::os::raw::c_int) -> *mut ::std::os::raw::c_char;

    /// Allocate an array of long doubles on R's memory stack.
    ///
    /// # Parameters
    ///
    /// - `nelem`: Number of long double elements to allocate
    ///
    /// The pointer is opaque because C's `long double` has a platform-specific
    /// size and alignment. Pass it to C or cast it to a type matching the
    /// target's `long double` before indexing the array.
    pub fn R_allocLD(nelem: usize) -> *mut ::std::os::raw::c_void;

    /// S compatibility: allocate zeroed memory on R's memory stack.
    ///
    /// # Parameters
    ///
    /// - `nelem`: Number of elements
    /// - `eltsize`: Size of each element
    pub fn S_alloc(
        nelem: ::std::os::raw::c_long,
        eltsize: ::std::os::raw::c_int,
    ) -> *mut ::std::os::raw::c_char;

    /// S compatibility: reallocate memory on R's memory stack.
    ///
    /// # Safety
    ///
    /// `ptr` must have been allocated by `S_alloc`.
    pub fn S_realloc(
        ptr: *mut ::std::os::raw::c_char,
        newsize: ::std::os::raw::c_long,
        oldsize: ::std::os::raw::c_long,
        eltsize: ::std::os::raw::c_int,
    ) -> *mut ::std::os::raw::c_char;

    /// GC-aware malloc.
    ///
    /// Triggers GC if allocation fails, then retries.
    /// Memory must be freed with `free()`.
    pub fn R_malloc_gc(size: usize) -> *mut ::std::os::raw::c_void;

    /// GC-aware calloc.
    ///
    /// Triggers GC if allocation fails, then retries.
    /// Memory must be freed with `free()`.
    pub fn R_calloc_gc(nelem: usize, eltsize: usize) -> *mut ::std::os::raw::c_void;

    /// GC-aware realloc.
    ///
    /// Triggers GC if allocation fails, then retries.
    /// Memory must be freed with `free()`.
    pub fn R_realloc_gc(
        ptr: *mut ::std::os::raw::c_void,
        size: usize,
    ) -> *mut ::std::os::raw::c_void;
}

// endregion

// region: Sorting and utility functions (R_ext/Utils.h)

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Sort an integer vector in place (ascending order).
    ///
    /// # Parameters
    ///
    /// - `x`: Pointer to integer array
    /// - `n`: Number of elements
    pub fn R_isort(x: *mut ::std::os::raw::c_int, n: ::std::os::raw::c_int);

    /// Sort a double vector in place (ascending order).
    ///
    /// # Parameters
    ///
    /// - `x`: Pointer to double array
    /// - `n`: Number of elements
    pub fn R_rsort(x: *mut f64, n: ::std::os::raw::c_int);

    /// Sort a complex vector in place.
    ///
    /// # Parameters
    ///
    /// - `x`: Pointer to Rcomplex array
    /// - `n`: Number of elements
    pub fn R_csort(x: *mut Rcomplex, n: ::std::os::raw::c_int);

    /// Sort doubles in descending order, carrying along an index array.
    ///
    /// # Parameters
    ///
    /// - `a`: Pointer to double array (sorted in place, descending)
    /// - `ib`: Pointer to integer array (permuted alongside `a`)
    /// - `n`: Number of elements
    #[doc(alias = "revsort")]
    pub fn Rf_revsort(a: *mut f64, ib: *mut ::std::os::raw::c_int, n: ::std::os::raw::c_int);

    /// Sort doubles with index array.
    ///
    /// # Parameters
    ///
    /// - `x`: Pointer to double array (sorted in place)
    /// - `indx`: Pointer to integer array (permuted alongside `x`)
    /// - `n`: Number of elements
    pub fn rsort_with_index(
        x: *mut f64,
        indx: *mut ::std::os::raw::c_int,
        n: ::std::os::raw::c_int,
    );

    /// Partial sort integers (moves k-th smallest to position k).
    ///
    /// # Parameters
    ///
    /// - `x`: Pointer to integer array
    /// - `n`: Number of elements
    /// - `k`: Target position (0-indexed)
    #[doc(alias = "iPsort")]
    pub fn Rf_iPsort(
        x: *mut ::std::os::raw::c_int,
        n: ::std::os::raw::c_int,
        k: ::std::os::raw::c_int,
    );

    /// Partial sort doubles (moves k-th smallest to position k).
    ///
    /// # Parameters
    ///
    /// - `x`: Pointer to double array
    /// - `n`: Number of elements
    /// - `k`: Target position (0-indexed)
    #[doc(alias = "rPsort")]
    pub fn Rf_rPsort(x: *mut f64, n: ::std::os::raw::c_int, k: ::std::os::raw::c_int);

    /// Partial sort complex numbers.
    ///
    /// # Parameters
    ///
    /// - `x`: Pointer to Rcomplex array
    /// - `n`: Number of elements
    /// - `k`: Target position (0-indexed)
    #[doc(alias = "cPsort")]
    pub fn Rf_cPsort(x: *mut Rcomplex, n: ::std::os::raw::c_int, k: ::std::os::raw::c_int);

    /// Quicksort doubles in place.
    ///
    /// # Parameters
    ///
    /// - `v`: Pointer to double array
    /// - `i`: Start index (1-indexed for R compatibility)
    /// - `j`: End index (1-indexed)
    pub fn R_qsort(v: *mut f64, i: usize, j: usize);

    /// Quicksort doubles with index array.
    ///
    /// # Parameters
    ///
    /// - `v`: Pointer to double array
    /// - `indx`: Pointer to index array (permuted alongside v)
    /// - `i`: Start index (1-indexed)
    /// - `j`: End index (1-indexed)
    pub fn R_qsort_I(
        v: *mut f64,
        indx: *mut ::std::os::raw::c_int,
        i: ::std::os::raw::c_int,
        j: ::std::os::raw::c_int,
    );

    /// Quicksort integers in place.
    ///
    /// # Parameters
    ///
    /// - `iv`: Pointer to integer array
    /// - `i`: Start index (1-indexed)
    /// - `j`: End index (1-indexed)
    pub fn R_qsort_int(iv: *mut ::std::os::raw::c_int, i: usize, j: usize);

    /// Quicksort integers with index array.
    ///
    /// # Parameters
    ///
    /// - `iv`: Pointer to integer array
    /// - `indx`: Pointer to index array
    /// - `i`: Start index (1-indexed)
    /// - `j`: End index (1-indexed)
    pub fn R_qsort_int_I(
        iv: *mut ::std::os::raw::c_int,
        indx: *mut ::std::os::raw::c_int,
        i: ::std::os::raw::c_int,
        j: ::std::os::raw::c_int,
    );

    /// Expand a filename, resolving `~` and environment variables.
    ///
    /// # Returns
    ///
    /// Pointer to expanded path (in R's internal buffer, do not free).
    pub fn R_ExpandFileName(s: *const ::std::os::raw::c_char) -> *const ::std::os::raw::c_char;

    /// Convert string to double, always using '.' as decimal point.
    ///
    /// Also accepts "NA" as input, returning NA_REAL.
    pub fn R_atof(str: *const ::std::os::raw::c_char) -> f64;

    /// Convert string to double with end pointer, using '.' as decimal point.
    ///
    /// Like `strtod()` but locale-independent.
    pub fn R_strtod(c: *const ::std::os::raw::c_char, end: *mut *mut ::std::os::raw::c_char)
    -> f64;

    /// Generate a temporary filename.
    ///
    /// # Parameters
    ///
    /// - `prefix`: Filename prefix
    /// - `tempdir`: Directory for temp file
    ///
    /// # Returns
    ///
    /// Newly allocated string (must be freed with `R_free_tmpnam`).
    pub fn R_tmpnam(
        prefix: *const ::std::os::raw::c_char,
        tempdir: *const ::std::os::raw::c_char,
    ) -> *mut ::std::os::raw::c_char;

    /// Generate a temporary filename with extension.
    ///
    /// # Parameters
    ///
    /// - `prefix`: Filename prefix
    /// - `tempdir`: Directory for temp file
    /// - `fileext`: File extension (e.g., ".txt")
    ///
    /// # Returns
    ///
    /// Newly allocated string (must be freed with `R_free_tmpnam`).
    pub fn R_tmpnam2(
        prefix: *const ::std::os::raw::c_char,
        tempdir: *const ::std::os::raw::c_char,
        fileext: *const ::std::os::raw::c_char,
    ) -> *mut ::std::os::raw::c_char;

    /// Free a temporary filename allocated by `R_tmpnam` or `R_tmpnam2`.
    pub fn R_free_tmpnam(name: *mut ::std::os::raw::c_char);

    /// Check for R stack overflow.
    ///
    /// Throws an R error if stack is nearly exhausted.
    pub fn R_CheckStack();

    /// Check for R stack overflow with extra space requirement.
    ///
    /// # Parameters
    ///
    /// - `extra`: Additional bytes needed
    pub fn R_CheckStack2(extra: usize);

    /// Find the interval containing a value (binary search).
    ///
    /// Used for interpolation and binning.
    ///
    /// # Parameters
    ///
    /// - `xt`: Sorted breakpoints array
    /// - `n`: Number of breakpoints
    /// - `x`: Value to find
    /// - `rightmost_closed`: If TRUE, rightmost interval is closed
    /// - `all_inside`: If TRUE, out-of-bounds values map to endpoints
    /// - `ilo`: Initial guess for interval (1-indexed)
    /// - `mflag`: Output flag (see R documentation)
    ///
    /// # Returns
    ///
    /// Interval index (1-indexed).
    pub fn findInterval(
        xt: *const f64,
        n: ::std::os::raw::c_int,
        x: f64,
        rightmost_closed: Rboolean,
        all_inside: Rboolean,
        ilo: ::std::os::raw::c_int,
        mflag: *mut ::std::os::raw::c_int,
    ) -> ::std::os::raw::c_int;

    /// Extended interval finding with left-open option.
    #[allow(clippy::too_many_arguments)]
    pub fn findInterval2(
        xt: *const f64,
        n: ::std::os::raw::c_int,
        x: f64,
        rightmost_closed: Rboolean,
        all_inside: Rboolean,
        left_open: Rboolean,
        ilo: ::std::os::raw::c_int,
        mflag: *mut ::std::os::raw::c_int,
    ) -> ::std::os::raw::c_int;

    /// Find column maxima in a matrix.
    ///
    /// # Parameters
    ///
    /// - `matrix`: Column-major matrix data
    /// - `nr`: Number of rows
    /// - `nc`: Number of columns
    /// - `maxes`: Output array for column maxima indices (1-indexed)
    /// - `ties_meth`: How to handle ties (1=first, 2=random, 3=last)
    pub fn R_max_col(
        matrix: *const f64,
        nr: *const ::std::os::raw::c_int,
        nc: *const ::std::os::raw::c_int,
        maxes: *mut ::std::os::raw::c_int,
        ties_meth: *const ::std::os::raw::c_int,
    );

    /// Check if a string represents FALSE in R.
    ///
    /// Recognizes "FALSE", "false", "False" and "F".
    ///
    /// Experimental API since R 4.5. Earlier versions require the `nonapi` feature.
    #[cfg(any(r_4_5, feature = "nonapi"))]
    #[doc(alias = "StringFalse")]
    pub fn Rf_StringFalse(s: *const ::std::os::raw::c_char) -> Rboolean;

    /// Check if a string represents TRUE in R.
    ///
    /// Recognizes "TRUE", "true", "True" and "T".
    ///
    /// Experimental API since R 4.5. Earlier versions require the `nonapi` feature.
    #[cfg(any(r_4_5, feature = "nonapi"))]
    #[doc(alias = "StringTrue")]
    pub fn Rf_StringTrue(s: *const ::std::os::raw::c_char) -> Rboolean;

    /// Check if a string is blank (empty or only whitespace).
    ///
    /// Experimental API since R 4.5. Earlier versions require the `nonapi` feature.
    #[cfg(any(r_4_5, feature = "nonapi"))]
    #[doc(alias = "isBlankString")]
    pub fn Rf_isBlankString(s: *const ::std::os::raw::c_char) -> Rboolean;
}

// endregion

// region: Additional Rinternals.h functions

#[r_ffi_checked]
unsafe extern "C-unwind" {
    // String/character functions

    /// Create a CHARSXP with specified encoding.
    ///
    /// # Parameters
    ///
    /// - `s`: C string
    /// - `encoding`: Character encoding (CE_UTF8, CE_LATIN1, etc.)
    // Issue #112 cat. 10: kept pub(crate) — 2 callers in encoding.rs; wrapping adds no value
    #[doc(alias = "mkCharCE")]
    pub(crate) fn Rf_mkCharCE(s: *const ::std::os::raw::c_char, encoding: cetype_t) -> SEXP;

    /// Get the number of characters in a string/character.
    ///
    /// # Parameters
    ///
    /// - `x`: A string SEXP
    /// - `ntype`: Type of count (0=bytes, 1=chars, 2=width)
    /// - `allowNA`: Whether to allow NA values
    /// - `keepNA`: Whether to keep NA in result
    /// - `msg_name`: Name for error messages
    ///
    /// # Returns
    ///
    /// Character count or -1 on error.
    pub fn R_nchar(
        x: SEXP,
        ntype: ::std::os::raw::c_int,
        allowNA: Rboolean,
        keepNA: Rboolean,
        msg_name: *const ::std::os::raw::c_char,
    ) -> ::std::os::raw::c_int;

    /// Convert SEXPTYPE to C string name.
    ///
    /// Returns a string like "INTSXP", "REALSXP", etc.
    #[doc(alias = "type2char")]
    pub fn Rf_type2char(sexptype: SEXPTYPE) -> *const ::std::os::raw::c_char;

    /// Print an R value to the console.
    ///
    /// Uses R's standard print method for the object.
    #[doc(alias = "PrintValue")]
    pub fn Rf_PrintValue(x: SEXP);

    // Environment functions

    /// Create a new environment.
    ///
    /// # Parameters
    ///
    /// - `enclos`: Enclosing environment
    /// - `hash`: Whether to use a hash table
    /// - `size`: Initial hash table size (if hash is TRUE)
    // Issue #112 cat. 10: kept pub(crate) — 2 callers in environment.rs; wrapping adds no value
    pub(crate) fn R_NewEnv(enclos: SEXP, hash: Rboolean, size: ::std::os::raw::c_int) -> SEXP;

    /// Check if a variable exists in an environment frame.
    ///
    /// Does not search enclosing environments. Forces no promise and calls
    /// no active binding: it only looks the symbol up in the frame (a user
    /// database environment asks its table's `exists` hook).
    pub fn R_existsVarInFrame(rho: SEXP, symbol: SEXP) -> Rboolean;

    /// The enclosing environment of `env`, R's `parent.env(env)`. R 4.5.0
    /// added it to the API, so it is declared only when building against
    /// R >= 4.5 (`r_4_5`); for R 4.4, evaluate `base::parent.env()`. The
    /// empty environment's parent is `NULL` here, where `parent.env()`
    /// raises an error.
    #[cfg(r_4_5)]
    #[doc(alias = "parent.env")]
    pub fn R_ParentEnv(env: SEXP) -> SEXP;

    /// Remove a variable from an environment frame.
    ///
    /// # Returns
    ///
    /// The removed value, or R_NilValue if not found.
    pub fn R_removeVarFromFrame(symbol: SEXP, env: SEXP) -> SEXP;

    /// Get the top-level environment.
    ///
    /// Walks up enclosing environments until reaching a top-level env
    /// (global, namespace, or base).
    #[doc(alias = "topenv")]
    pub fn Rf_topenv(target: SEXP, envir: SEXP) -> SEXP;

    // Matching functions

    /// Match elements of first vector in second vector.
    ///
    /// Like R's `match()` function.
    ///
    /// # Parameters
    ///
    /// - `x`: Vector of values to match
    /// - `table`: Vector to match against
    /// - `nomatch`: Value to return for non-matches
    ///
    /// # Returns
    ///
    /// Integer vector of match positions (1-indexed, nomatch for non-matches).
    #[doc(alias = "match")]
    pub fn Rf_match(x: SEXP, table: SEXP, nomatch: ::std::os::raw::c_int) -> SEXP;

    // Duplication and copying

    /// Copy most attributes from source to target.
    ///
    /// Copies all attributes except names, dim, and dimnames.
    #[doc(alias = "copyMostAttrib")]
    pub fn Rf_copyMostAttrib(source: SEXP, target: SEXP);

    /// Find first duplicated element.
    ///
    /// # Parameters
    ///
    /// - `x`: Vector to search
    /// - `fromLast`: If TRUE, search from end
    ///
    /// # Returns
    ///
    /// 0 if no duplicates, otherwise 1-indexed position of first duplicate.
    #[doc(alias = "any_duplicated")]
    pub fn Rf_any_duplicated(x: SEXP, fromLast: Rboolean) -> R_xlen_t;

    // S4 functions

    /// Convert to an S4 object.
    ///
    /// # Parameters
    ///
    /// - `object`: Object to convert
    /// - `flag`: Conversion flag
    #[doc(alias = "asS4")]
    pub fn Rf_asS4(object: SEXP, flag: Rboolean, complete: ::std::os::raw::c_int) -> SEXP;

    /// Get the S3 class of an S4 object.
    #[doc(alias = "S3Class")]
    pub fn Rf_S3Class(object: SEXP) -> SEXP;

    // Option access

    /// Get an R option value.
    ///
    /// Equivalent to `getOption("name")` in R.
    ///
    /// # Parameters
    ///
    /// - `tag`: Symbol for option name
    #[doc(alias = "GetOption1")]
    pub fn Rf_GetOption1(tag: SEXP) -> SEXP;

    /// Get the `digits` option.
    ///
    /// Returns the value of `getOption("digits")`.
    #[doc(alias = "GetOptionDigits")]
    pub fn Rf_GetOptionDigits() -> ::std::os::raw::c_int;

    /// Get the `width` option.
    ///
    /// Returns the value of `getOption("width")`.
    #[doc(alias = "GetOptionWidth")]
    pub(crate) fn Rf_GetOptionWidth() -> ::std::os::raw::c_int;

    // Factor functions

    /// Check if a factor is ordered.
    #[doc(alias = "isOrdered")]
    pub fn Rf_isOrdered(s: SEXP) -> Rboolean;

    /// Check if a factor is unordered.
    #[doc(alias = "isUnordered")]
    pub fn Rf_isUnordered(s: SEXP) -> Rboolean;

    /// Check if a vector is unsorted.
    ///
    /// # Parameters
    ///
    /// - `x`: Vector to check
    /// - `strictly`: If TRUE, check for strictly increasing
    #[doc(alias = "isUnsorted")]
    pub fn Rf_isUnsorted(x: SEXP, strictly: Rboolean) -> ::std::os::raw::c_int;

    // Expression and evaluation

    /// Substitute in an expression.
    ///
    /// Like R's `substitute()` function.
    #[doc(alias = "substitute")]
    pub fn Rf_substitute(lang: SEXP, rho: SEXP) -> SEXP;

    /// Set vector length.
    ///
    /// For short vectors (length < 2^31).
    #[doc(alias = "lengthgets")]
    pub fn Rf_lengthgets(x: SEXP, newlen: R_xlen_t) -> SEXP;

    /// Set vector length (long vector version).
    #[doc(alias = "xlengthgets")]
    pub fn Rf_xlengthgets(x: SEXP, newlen: R_xlen_t) -> SEXP;

    // Protection (indexed — see cost table in the "GC protection" region above)

    /// Protect a SEXP and record its stack index for later `R_Reprotect`.
    ///
    /// **Cost: O(1)** — same array write as `Rf_protect`, plus stores the index.
    /// No allocation. Use when you need to replace a protected value in-place
    /// (e.g., inside a loop that allocates) without unprotect/re-protect churn.
    #[doc(alias = "PROTECT_WITH_INDEX")]
    pub fn R_ProtectWithIndex(s: SEXP, index: *mut ::std::os::raw::c_int);

    /// Replace the SEXP at a previously recorded protect stack index.
    ///
    /// **Cost: O(1)** — direct array write (`R_PPStack[index] = s`). No allocation.
    ///
    /// # Safety
    ///
    /// `index` must be from a previous `R_ProtectWithIndex` call and the
    /// stack must not have been unprotected past that index.
    #[doc(alias = "REPROTECT")]
    pub fn R_Reprotect(s: SEXP, index: ::std::os::raw::c_int);

    // Weak references

    /// Create a weak reference.
    ///
    /// # Parameters
    ///
    /// - `key`: The key object (weak reference target)
    /// - `val`: The value to associate
    /// - `fin`: Finalizer function (or R_NilValue)
    /// - `onexit`: Whether to run finalizer on R exit
    pub fn R_MakeWeakRef(key: SEXP, val: SEXP, fin: SEXP, onexit: Rboolean) -> SEXP;

    /// Create a weak reference with C finalizer.
    pub fn R_MakeWeakRefC(key: SEXP, val: SEXP, fin: R_CFinalizer_t, onexit: Rboolean) -> SEXP;

    /// Get the key from a weak reference.
    pub fn R_WeakRefKey(w: SEXP) -> SEXP;

    /// Get the value from a weak reference.
    pub fn R_WeakRefValue(w: SEXP) -> SEXP;

    /// Run pending finalizers.
    pub fn R_RunPendingFinalizers();

    // Conversion list/vector

    /// Convert a pairlist to a generic vector (list).
    #[doc(alias = "PairToVectorList")]
    pub fn Rf_PairToVectorList(x: SEXP) -> SEXP;

    /// Convert a generic vector (list) to a pairlist.
    #[doc(alias = "VectorToPairList")]
    pub fn Rf_VectorToPairList(x: SEXP) -> SEXP;

    // Install with CHARSXP

    /// Install a symbol from a CHARSXP.
    ///
    /// Like `Rf_install()` but takes a CHARSXP instead of C string.
    #[doc(alias = "installChar")]
    pub fn Rf_installChar(x: SEXP) -> SEXP;
}

// endregion

// region: Dots API (Rinternals.h, R >= 4.6)

/// [`R_GetDotType`]: the element is a value, not a promise (a constant a
/// byte-compiled caller passed).
#[cfg(r_4_6)]
#[expect(non_upper_case_globals, reason = "R's C name (Rinternals.h)")]
pub const R_DotTypeValue: ::std::os::raw::c_int = 0;
/// [`R_GetDotType`]: the element is the missing argument, an empty slot
/// (`f(a = )`).
#[cfg(r_4_6)]
#[expect(non_upper_case_globals, reason = "R's C name (Rinternals.h)")]
pub const R_DotTypeMissing: ::std::os::raw::c_int = 1;
/// [`R_GetDotType`]: the element is a promise not yet forced.
#[cfg(r_4_6)]
#[expect(non_upper_case_globals, reason = "R's C name (Rinternals.h)")]
pub const R_DotTypeDelayed: ::std::os::raw::c_int = 2;
/// [`R_GetDotType`]: the element is a promise already forced.
#[cfg(r_4_6)]
#[expect(non_upper_case_globals, reason = "R's C name (Rinternals.h)")]
pub const R_DotTypeForced: ::std::os::raw::c_int = 3;

// R 4.6.0 added these entry points, so they are declared only when building
// against R >= 4.6 (`r_4_6`, #1898); R 4.4 and 4.5 lack the symbols.
// `LazyDots` reads the dots through them.
//
// Each looks in the given frame only (no enclosing environment), takes a
// 1-based index `i` (element `..i`), and longjmps when the frame has no
// `...`, its binding is not a dots list, or `i` is out of range. The promise
// accessors follow a chain of promises (forwarded dots) to the innermost one.
#[cfg(r_4_6)]
#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// The number of elements in `env`'s own `...` (0 for an empty one).
    /// **Longjmps** when `env` has no `...` binding.
    pub fn R_DotsLength(env: SEXP) -> ::std::os::raw::c_int;

    /// The names of `env`'s own `...`: `NULL` when no element is named, else
    /// a fresh character vector with `""` for an unnamed element.
    /// **Longjmps** when `env` has no `...` binding.
    pub fn R_DotsNames(env: SEXP) -> SEXP;

    /// The state of element `i`, one of [`R_DotTypeValue`],
    /// [`R_DotTypeMissing`], [`R_DotTypeDelayed`], [`R_DotTypeForced`]. A
    /// promise chain reports its innermost promise. Bound as `c_int`, R's
    /// `R_DotType_t` enum, so a state a later R adds is a value to match, not
    /// undefined behaviour.
    pub fn R_GetDotType(i: ::std::os::raw::c_int, env: SEXP) -> ::std::os::raw::c_int;

    /// The value of element `i`: R evaluates a promise (a plain `eval`, which
    /// forces it) or the missing argument (an error), and returns any other
    /// element as it is, evaluating nothing.
    pub fn R_DotsElt(i: ::std::os::raw::c_int, env: SEXP) -> SEXP;

    /// The expression of element `i`, an unforced promise (the innermost
    /// one's). **Longjmps** on an element in any other state.
    pub fn R_DotDelayedExpression(i: ::std::os::raw::c_int, env: SEXP) -> SEXP;

    /// The environment element `i`, an unforced promise, will be evaluated
    /// in (the innermost promise's). R clears it when it forces the promise.
    /// **Longjmps** on an element in any other state.
    pub fn R_DotDelayedEnvironment(i: ::std::os::raw::c_int, env: SEXP) -> SEXP;

    /// The expression of element `i`, a forced promise (the innermost
    /// one's). **Longjmps** on an element in any other state.
    pub fn R_DotForcedExpression(i: ::std::os::raw::c_int, env: SEXP) -> SEXP;
}

// endregion
