//! Run code with only a few free protect-stack entries, so that code taking
//! one entry per element overflows on small test inputs.
//!
//! R's protect stack holds `--max-ppsize` entries, 50 000 by default. R
//! refuses a value below 10 000 ("value is too small: ignored") or above
//! 500 000. Code that protects one entry per element of its input (an
//! `Rf_protect` or `OwnedProtect` per element, or a `Vec<SEXP>` whose values
//! each sit on the stack) works on every test input of a few hundred elements
//! and stops at about 50 000 in production with
//! `protect(): protection stack overflow`: an R error of class
//! `c("protectStackOverflowError", "stackOverflowError", "error",
//! "condition")`, raised from a condition R allocated at startup, so a
//! `tryCatch()` catches it.
//!
//! [`with_protect_headroom`] shrinks the headroom instead of the stack: it
//! pushes `R_NilValue` until only `free` entries are left, runs the closure,
//! and pops the fillers. A filler is one pointer write into the stack R
//! allocated at startup, so the fillers cost no memory. Under
//! `with_protect_headroom(1000, ..)` a path holding one entry per element
//! overflows at about 1 000 elements, and an input of a few thousand elements
//! finds it, in any R session, on R's default stack.
//!
//! ```ignore
//! use miniextendr_api::protect_headroom::with_protect_headroom;
//!
//! // The input is built outside: only the call under test runs with the
//! // small headroom.
//! let rows: Vec<Row> = (0..5_000).map(Row::new).collect();
//! let frame = with_protect_headroom(1_000, || rows.into_dataframe());
//! ```
//!
//! R's evaluator takes protect entries too, a few per nested R call. Wrap only
//! the call under test, with its input built outside, and leave room for the R
//! code that call runs: 1 000 free entries is plenty for a `.Call()` through a
//! generated R wrapper, and still far below the 5 000 elements a test can
//! afford.
//!
//! No R API reports the stack's size (`R_PPStackSize` is not part of R's
//! API). [`protect_stack_size`] finds it once per session by pushing until R
//! raises the overflow error, caught.

use std::ffi::c_void;
use std::os::raw::c_int;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::OnceLock;

use crate::{SEXP, sys};

// region: Stack size and depth

/// The number of entries in R's protect stack: `--max-ppsize`, 50 000 unless R
/// was started with another value.
///
/// The first call finds it: it pushes `R_NilValue` until R raises its overflow
/// error, catches the error (`R_tryCatchError` in a top-level context, so no
/// handler of the caller runs), and counts. R resets the stack when it jumps
/// to the handler. Later calls return the stored value.
///
/// While R signals the overflow it raises the limit by 1 000 entries (its red
/// zone) so that calling handlers can run, and restores it when the signal's
/// context ends (`R_signal_protect_error`, `src/main/memory.c`). The count is
/// taken before that, at the limit itself.
///
/// # Panics
///
/// Off R's main thread, or if the push loop stops with an error other than
/// the protect-stack overflow.
pub fn protect_stack_size() -> usize {
    static SIZE: OnceLock<usize> = OnceLock::new();

    /// Pushed past the limit by [`push_until_overflow`].
    struct Count {
        /// The stack depth when the pushing started.
        base: usize,
        /// The entries pushed before R refused one.
        pushed: usize,
    }

    /// Push `R_NilValue` until R raises its overflow error, which jumps out of
    /// here to the `tryCatch()` frame. Holds nothing to drop.
    unsafe extern "C-unwind" fn push_until_overflow(data: *mut c_void) -> SEXP {
        let count = data.cast::<Count>();
        unsafe {
            (*count).base = protect_stack_depth();
            loop {
                sys::Rf_protect(SEXP::nil());
                (*count).pushed += 1;
            }
        }
    }

    *SIZE.get_or_init(|| {
        let mut count = Count { base: 0, pushed: 0 };
        let caught =
            unsafe { crate::expression::try_call(push_until_overflow, (&raw mut count).cast()) };
        match caught {
            Err(error) if error.inherits("protectStackOverflowError") => count.base + count.pushed,
            Err(error) => panic!(
                "finding the protect stack's size: expected R's protect-stack overflow, got: {}",
                error.message()
            ),
            Ok(_) => unreachable!("the push loop only ends with an R error"),
        }
    })
}

/// The number of entries in use on R's protect stack.
///
/// It reads the index `R_ProtectWithIndex` gives a probe entry, then pops the
/// probe. With the stack already full, the probe raises R's overflow error.
///
/// Compare it before and after a call to check that the call leaves the stack
/// as it found it.
///
/// # Panics
///
/// Off R's main thread.
pub fn protect_stack_depth() -> usize {
    let mut index: c_int = 0;
    unsafe {
        sys::R_ProtectWithIndex(SEXP::nil(), &raw mut index);
        sys::Rf_unprotect(1);
    }
    usize::try_from(index).expect("a protect stack index is non-negative")
}

// endregion

// region: The harness

/// Run `f` with at most `free` protect-stack entries left free, and return its
/// value.
///
/// Before `f` runs, `R_NilValue` is pushed until `free` entries are left;
/// after `f`, the fillers are popped. When fewer than `free` entries are free
/// already, nothing is pushed. `f` sees R as it is, apart from the smaller
/// headroom: code that keeps one entry per element of its input now overflows
/// at about `free` elements, with R's `protectStackOverflowError`.
///
/// The stack is restored however `f` ends:
///
/// - a return: the fillers are popped;
/// - a Rust panic: the fillers are popped, then the panic continues
///   ([`resume_unwind`]). An R exit carried as a Rust unwind
///   ([`call_unwinding`](crate::unwind_protect::call_unwinding),
///   [`eval_with_handlers`](crate::expression::eval_with_handlers)) continues
///   the same way, to the boundary that resumes it;
/// - an R error jumping out of `f`: R resets the stack to the depth of the
///   context it jumps to, which lies outside this call, so the fillers go
///   with it.
///
/// `f` must leave the stack as it found it, as any code must: the fillers are
/// popped by count.
///
/// Keep the input outside `f`, and wrap only the call under test: R's
/// evaluator takes protect entries for every nested R call, so R code run
/// inside `f` needs some of the `free` entries. See the
/// [module docs](self).
///
/// # Panics
///
/// Off R's main thread, as [`protect_stack_size`]; and with `f`'s panic.
pub fn with_protect_headroom<R>(free: usize, f: impl FnOnce() -> R) -> R {
    let fillers = protect_stack_size()
        .saturating_sub(protect_stack_depth())
        .saturating_sub(free);
    let pop = c_int::try_from(fillers).expect("R's protect stack holds at most c_int::MAX entries");
    for _ in 0..fillers {
        // Below the limit: R cannot refuse it.
        unsafe { sys::Rf_protect(SEXP::nil()) };
    }
    // Nothing here has a destructor while `f` runs, so an R error jumping
    // over this frame skips nothing. Every caught payload is resumed
    // unchanged, the one correct use of an `RUnwind` caught on R's main
    // thread (`call_unwinding`'s docs).
    let outcome = catch_unwind(AssertUnwindSafe(f));
    unsafe { sys::Rf_unprotect(pop) };
    match outcome {
        Ok(value) => value,
        Err(payload) => resume_unwind(payload),
    }
}

// endregion
