//! Error handling helpers for R API calls.
//!
//! ## User-facing path: tagged condition SEXP
//!
//! Every `#[miniextendr]` function runs inside
//! [`with_r_unwind_protect`](crate::unwind_protect::with_r_unwind_protect).
//! Rust panics and user-raised conditions (`error!()`, `warning!()`, `message!()`,
//! `condition!()`) are caught, packaged as a tagged SEXP, and returned normally.
//! The generated R wrapper inspects the SEXP and raises the appropriate R
//! condition with `rust_*` class layering. **No `Rf_error` longjmp happens on
//! this path.**
//!
//! User code should use:
//! - `panic!()` — for unrecoverable Rust errors (becomes `rust_error` in R)
//! - `error!()` / `warning!()` / `message!()` / `condition!()` — for structured
//!   R conditions (see [`mod@crate::condition`])
//!
//! See [`crate::error_value`] for the tagged-SEXP layout, the
//! `unwrap_in_r` option for `Result` values, and the
//! PROTECT-discipline gotcha that R-devel surfaces.
//!
//! ## When `Rf_error` still fires (framework-internal)
//!
//! The runtime calls `Rf_error` in two places. ALTREP `RustUnwind` callbacks
//! have no SEXP return slot for a panic, so their `GuardMode::CatchUnwind`
//! guard calls `r_stop`. The loader also has a fixed-message fallback for a
//! panic that escapes the normal package initialization guard.
//!
//! Trait-ABI vtable shims panic on arity, borrow and conversion failures inside
//! `with_r_unwind_protect_shim`, which returns a tagged condition SEXP.
//!
//! ALTREP `RUnwind` callbacks now route through
//! `with_r_unwind_protect_sourced` → `raise_rust_condition_via_stop`, which
//! raises the condition a generated wrapper would (`rust_*` class layering,
//! `kind`, `data` fields) without going through `r_stop`.
//!
//! `r_stop` is `pub(crate)` — no user code should depend on it.
//!
//! # Example
//!
//! ```ignore
//! use miniextendr_api::miniextendr;
//!
//! #[miniextendr]
//! fn validate_input(x: i32) -> i32 {
//!     assert!(x >= 0, "x must be non-negative, got {x}");
//!     x * 2
//! }
//! ```

/// Raise an R error via `Rf_error` (longjmp). **Crate-internal only.**
///
/// Survives at the one guard site where there is no SEXP slot to return
/// through: [`crate::ffi_guard::guarded_ffi_call`] with `GuardMode::CatchUnwind`
/// (ALTREP `RustUnwind` callbacks).
///
/// User code should use `panic!()` (caught by the framework and converted to a
/// `rust_error` R condition) or the structured condition macros `error!()` /
/// `warning!()` / `message!()` / `condition!()`.
#[inline]
pub(crate) fn r_stop(msg: &str) -> ! {
    // Replace interior NUL bytes (user-derived messages can contain them); `CString::new`
    // would otherwise reject them, and a panic here would abort the process.
    let c_msg = std::ffi::CString::new(msg.replace('\0', "\u{fffd}")).unwrap_or_default();

    crate::with_r_thread(|| unsafe {
        crate::sys::Rf_error_unchecked(c"%s".as_ptr(), c_msg.as_ptr());
    })
}

/// Raise an R warning with the given message.
///
/// Panics off R's main thread. A handler can exit and `options(warn = 2)`
/// turns the warning into an error, skipping Rust destructors. Prefer
/// [`crate::defer_warning!`] to finish Rust work before signalling.
#[inline]
pub fn r_warning(msg: &str) {
    // NUL-safe (see r_stop)
    let c_msg = std::ffi::CString::new(msg.replace('\0', "\u{fffd}")).unwrap_or_default();

    crate::with_r_thread(|| unsafe {
        crate::sys::Rf_warning_unchecked(c"%s".as_ptr(), c_msg.as_ptr());
    });
}

/// Print a message to R's console (internal implementation).
/// Panics off R's main thread.
#[doc(hidden)]
#[inline]
pub fn _r_print_str(msg: &str) {
    // NUL-safe (see r_stop)
    let c_msg = std::ffi::CString::new(msg.replace('\0', "\u{fffd}")).unwrap_or_default();

    crate::with_r_thread(|| unsafe {
        crate::sys::Rprintf_unchecked(c"%s".as_ptr(), c_msg.as_ptr());
    });
}

/// Print a newline to R's console (internal implementation).
/// Panics off R's main thread.
#[doc(hidden)]
#[inline]
pub fn _r_print_newline() {
    crate::with_r_thread(|| unsafe {
        crate::sys::Rprintf_unchecked(c"\n".as_ptr());
    });
}

/// Print to R's console (like `print!`).
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::r_print;
///
/// r_print!("Hello ");
/// r_print!("value: {}", 42);
/// ```
#[macro_export]
macro_rules! r_print {
    () => {};
    ($($arg:tt)*) => {
        $crate::error::_r_print_str(&::std::format!($($arg)*))
    };
}

/// Print to R's console with a newline (like `println!`).
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::r_println;
///
/// r_println!();  // just a newline
/// r_println!("Hello, world!");
/// r_println!("value: {}", 42);
/// ```
#[macro_export]
macro_rules! r_println {
    () => {
        $crate::error::_r_print_newline()
    };
    ($($arg:tt)*) => {{
        $crate::error::_r_print_str(&::std::format!($($arg)*));
        $crate::error::_r_print_newline();
    }};
}
